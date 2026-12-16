//! Host-neutral construction of the P1 Core service graph.

use std::sync::{Arc, Mutex};

use crate::audio::{AudioEngine, AUDIO_OUTPUT_DEVICE_SETTING};
use crate::credentials::CredentialStore;
use crate::local_api::LocalApiService;
use crate::logging::{self, persisted_log_level, LoggingHandle, LOG_LEVEL_SETTING_KEY};
#[cfg(not(feature = "test-provider"))]
use crate::media::CachedMediaPreparer;
use crate::media::{MediaPreparer, PlaybackSourceResolver};
use crate::mv_proxy::MvStreamProxy;
use crate::player::{PlayerService, PlayerSnapshot};
use crate::plugin::ExtensionHost;
use crate::provider_profiles::ProviderProfileManager;
use crate::storage::StorageService;
use crate::system_media::{SystemMediaIntegration, SystemMediaStartConfig};
use crate::{CoreBootstrapError, CoreConfig, HostCommandPublisher};
use yaqmc_provider_api::{MusicProvider, ProviderRegistry};
use yaqmc_provider_qqmusic::create_intree_provider;

pub struct CoreBootstrapInputs {
    pub credentials: Arc<dyn CredentialStore>,
    pub audio: Arc<dyn AudioEngine>,
    pub runtime: tokio::runtime::Handle,
    pub windows_hwnd: Option<isize>,
    pub windows_start_error: Option<String>,
    pub plugin_fallback_dir: std::path::PathBuf,
    pub log_fallback_dir: std::path::PathBuf,
}

pub(crate) struct CoreServices {
    pub storage: Arc<StorageService>,
    pub plugins: Arc<ExtensionHost>,
    pub logging: Arc<LoggingHandle>,
    pub credentials: Arc<dyn CredentialStore>,
    pub providers: Arc<ProviderRegistry>,
    pub provider_profiles: Arc<ProviderProfileManager>,
    pub qq_music: Arc<dyn MusicProvider>,
    pub audio: Arc<dyn AudioEngine>,
    pub player: Arc<PlayerService>,
    pub continuation: Arc<crate::continuation::ContinuationService>,
    pub statistics: Arc<crate::statistics::StatisticsService>,
    pub local_api: Arc<LocalApiService>,
    pub mv_proxy: Arc<MvStreamProxy>,
    pub system_media: Mutex<Option<Arc<SystemMediaIntegration>>>,
    pub runtime: tokio::runtime::Handle,
    pub windows_hwnd: Option<isize>,
    pub windows_start_error: Option<String>,
}

impl CoreServices {
    pub(crate) fn construct(
        config: &CoreConfig,
        inputs: CoreBootstrapInputs,
        app_version: &str,
    ) -> Result<Self, CoreBootstrapError> {
        let storage = Arc::new(
            StorageService::open(
                config.paths.data_dir.clone(),
                config.paths.cache_dir.clone(),
            )
            .map_err(CoreBootstrapError::from_error)?,
        );
        #[cfg(feature = "plugins")]
        let plugins = match ExtensionHost::open_for_app(
            config.paths.data_dir.join("plugins"),
            app_version,
        ) {
            Ok(host) => Arc::new(host),
            Err(error) => {
                tracing::error!(target: "plugin.host", error = %error, "plugin host could not open");
                Arc::new(
                    ExtensionHost::open_for_app(inputs.plugin_fallback_dir, app_version)
                        .map_err(CoreBootstrapError::from_error)?,
                )
            }
        };
        #[cfg(not(feature = "plugins"))]
        let plugins = Arc::new(
            ExtensionHost::open_for_app(config.paths.data_dir.join("plugins"), app_version)
                .map_err(CoreBootstrapError::from_error)?,
        );
        let level = std::env::var("YAQMC_LOG_LEVEL")
            .ok()
            .and_then(|value| logging::LogLevel::parse(&value))
            .unwrap_or_else(|| {
                persisted_log_level(
                    storage
                        .get_setting(LOG_LEVEL_SETTING_KEY)
                        .ok()
                        .flatten()
                        .as_deref(),
                )
            });
        let logging = Arc::new(
            logging::init(config.paths.log_dir.clone(), level).unwrap_or_else(|_| {
                logging::init(inputs.log_fallback_dir, level).expect("secondary log directory")
            }),
        );
        let credentials = inputs.credentials;
        let qq_music = create_intree_provider(
            Arc::clone(&storage),
            Arc::clone(&credentials),
            config.paths.cache_dir.join("fixture-media"),
        )
        .map_err(CoreBootstrapError::from_error)?;
        let providers = Arc::new(
            ProviderRegistry::new("qqmusic", [Arc::clone(&qq_music)])
                .map_err(CoreBootstrapError::from_error)?,
        );
        let provider_profiles = Arc::new(
            ProviderProfileManager::open(
                Arc::clone(&storage),
                Arc::clone(&credentials),
                Arc::clone(&providers),
                config.paths.cache_dir.join("fixture-media"),
                &inputs.runtime,
            )
            .map_err(CoreBootstrapError::from_error)?,
        );
        #[cfg(feature = "plugins")]
        plugins
            .attach_provider_runtime(
                Arc::clone(&providers),
                Arc::clone(&credentials),
                config.paths.cache_dir.join("plugin-components"),
                inputs.runtime.clone(),
            )
            .map_err(CoreBootstrapError::from_error)?;
        let audio = inputs.audio;
        if let Ok(Some(device_id)) = storage.get_setting(AUDIO_OUTPUT_DEVICE_SETTING) {
            if let Err(error) = audio.set_output_device(&device_id) {
                tracing::warn!(target: "audio", error = %error, "saved output device is unavailable; using the system default");
            }
        }
        #[cfg(feature = "test-provider")]
        let resolver: Arc<dyn PlaybackSourceResolver> =
            Arc::new(crate::media::TestPlaybackSourceResolver);
        #[cfg(not(feature = "test-provider"))]
        let resolver: Arc<dyn PlaybackSourceResolver> = providers.clone();
        #[cfg(feature = "test-provider")]
        let preparer: Arc<dyn MediaPreparer> = Arc::new(crate::media::PassthroughMediaPreparer);
        #[cfg(not(feature = "test-provider"))]
        let preparer: Arc<dyn MediaPreparer> = Arc::new(CachedMediaPreparer::new(
            qq_music.media_http_client(),
            Arc::clone(&storage),
        ));
        let player = Arc::new(PlayerService::with_runtime(
            audio.clone(),
            resolver,
            preparer,
        ));
        let statistics = crate::statistics::StatisticsService::new(Arc::clone(&storage))
            .map_err(CoreBootstrapError::from_error)?;
        player.set_event_observer(statistics.clone());
        let continuation = crate::continuation::ContinuationService::new(
            Arc::clone(&player),
            Arc::clone(&providers),
        );
        continuation.start_monitor(&inputs.runtime);
        if let Ok(Some(snapshot)) = storage.load_queue::<PlayerSnapshot>() {
            let providers = Arc::clone(&providers);
            let player = Arc::clone(&player);
            let runtime = inputs.runtime.clone();
            std::thread::spawn(move || {
                runtime.block_on(providers.remember_scoped_songs(&snapshot.queue));
                runtime.block_on(player.restore(snapshot));
            })
            .join()
            .expect("queue restore");
        }
        let local_api = LocalApiService::new(
            config.paths.local_api_config_path.clone(),
            Arc::clone(&player),
            Arc::clone(&credentials),
        )
        .map_err(CoreBootstrapError::from_error)?;
        let mv_proxy = Arc::new(MvStreamProxy::new());

        Ok(Self {
            storage,
            plugins,
            logging,
            credentials,
            providers,
            provider_profiles,
            qq_music,
            audio,
            player,
            continuation,
            statistics,
            local_api,
            mv_proxy,
            system_media: Mutex::new(None),
            runtime: inputs.runtime,
            windows_hwnd: inputs.windows_hwnd,
            windows_start_error: inputs.windows_start_error,
        })
    }

    pub(crate) fn start_system_media(
        &self,
        host_commands: HostCommandPublisher,
    ) -> Arc<SystemMediaIntegration> {
        let mut slot = self
            .system_media
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = slot.as_ref() {
            return Arc::clone(existing);
        }
        let integration = SystemMediaIntegration::start(
            SystemMediaStartConfig {
                windows_hwnd: self.windows_hwnd,
                windows_start_error: self.windows_start_error.clone(),
                runtime: self.runtime.clone(),
                host_commands,
            },
            Arc::clone(&self.player),
        );
        *slot = Some(Arc::clone(&integration));
        integration
    }
}
