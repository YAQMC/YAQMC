//! Host-neutral ownership seams for the YAQMC application core.

pub mod app_preferences;
pub mod audio;
pub mod continuation;
pub mod credentials;
mod device_playback;
pub mod diagnostics;
pub mod fullscreen_watch;
pub mod issue_reporter;
#[cfg(feature = "local-api")]
pub mod local_api;
#[cfg(not(feature = "local-api"))]
#[path = "local_api_unavailable.rs"]
pub mod local_api;
pub mod logging;
pub mod media;
pub mod mv_proxy;
pub mod pidfile;
pub mod platform;
mod play_report;
pub mod playback_session;
pub mod playback_types;
pub mod player;
pub mod plugin;
#[cfg(feature = "protected-hls")]
pub mod protected_hls;
pub mod provider_profiles;
pub mod server;
pub mod statistics;
pub mod storage;
pub mod streaming;
#[cfg(feature = "system-media")]
pub mod system_media;
#[cfg(not(feature = "system-media"))]
#[path = "system_media_unavailable.rs"]
pub mod system_media;

mod bootstrap;

#[cfg(test)]
mod system_media_runtime_tests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::{error::Error, fmt, path::PathBuf};

use tokio::sync::{broadcast, watch};

const HOST_COMMAND_CHANNEL_CAPACITY: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CorePaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
    pub local_api_config_path: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoreConfig {
    pub paths: CorePaths,
    pub release_channel: String,
    pub build_commit: String,
}

#[derive(Clone, Eq, PartialEq)]
pub enum HostCommand {
    RaiseMainWindow,
    Quit,
    /// Lyric surfaces should hide (`true`) or restore (`false`) for a
    /// foreground-fullscreen app. Serialized as `{ "surfaceAutoHide": bool }`.
    SurfaceAutoHide(bool),
    /// Open the provider-owned protected media page in a hidden host window.
    OpenProtectedHls {
        session_id: u64,
        page_url: String,
    },
    /// Close the protected media window if it still belongs to this session.
    CloseProtectedHls {
        session_id: u64,
    },
}

impl fmt::Debug for HostCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RaiseMainWindow => formatter.write_str("RaiseMainWindow"),
            Self::Quit => formatter.write_str("Quit"),
            Self::SurfaceAutoHide(hidden) => formatter
                .debug_tuple("SurfaceAutoHide")
                .field(hidden)
                .finish(),
            Self::OpenProtectedHls { session_id, .. } => formatter
                .debug_struct("OpenProtectedHls")
                .field("session_id", session_id)
                .field("page_url", &"[redacted]")
                .finish(),
            Self::CloseProtectedHls { session_id } => formatter
                .debug_struct("CloseProtectedHls")
                .field("session_id", session_id)
                .finish(),
        }
    }
}

/// Closed, non-blocking sender for the host-control commands Core may request.
///
/// The host subscribes before enabling any native callback source. A missing
/// subscriber is deliberately logged and ignored: losing a raise/quit delivery
/// must not turn a player or native-media callback into an application error.
#[derive(Clone)]
pub struct HostCommandPublisher {
    sender: broadcast::Sender<HostCommand>,
}

impl Default for HostCommandPublisher {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(HOST_COMMAND_CHANNEL_CAPACITY);
        Self { sender }
    }
}

impl HostCommandPublisher {
    pub fn subscribe(&self) -> broadcast::Receiver<HostCommand> {
        self.sender.subscribe()
    }

    /// Returns whether at least one host subscriber accepted the command.
    pub fn publish(&self, command: HostCommand) -> bool {
        match self.sender.send(command) {
            Ok(_) => true,
            Err(error) => {
                let command = error.0;
                tracing::debug!(target: "host.command", ?command, "host command had no active subscriber");
                false
            }
        }
    }
}

#[derive(Debug)]
pub enum CoreBootstrapError {
    Failed(String),
}

impl CoreBootstrapError {
    pub(crate) fn from_error(error: impl fmt::Display) -> Self {
        Self::Failed(error.to_string())
    }
}

impl fmt::Display for CoreBootstrapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl Error for CoreBootstrapError {}

pub use bootstrap::CoreBootstrapInputs;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostCommandRequestError {
    NoSubscribers,
}

impl fmt::Display for HostCommandRequestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSubscribers => formatter.write_str("no host command subscriber is available"),
        }
    }
}

impl Error for HostCommandRequestError {}

pub struct CoreHandle {
    pub(crate) device_playback: device_playback::DevicePlaybackService,
    pub(crate) play_report: Arc<play_report::PlayReportService>,
    pub(crate) comment_requests: server::comment_requests::CommentRequests,
    config: CoreConfig,
    host_command_publisher: HostCommandPublisher,
    shutdown_state: watch::Sender<bool>,
    is_shutdown: AtomicBool,
    services: Arc<bootstrap::CoreServices>,
}

impl CoreHandle {
    pub fn config(&self) -> &CoreConfig {
        &self.config
    }

    pub fn subscribe_host_commands(&self) -> broadcast::Receiver<HostCommand> {
        self.host_command_publisher.subscribe()
    }

    pub fn host_command_publisher(&self) -> HostCommandPublisher {
        self.host_command_publisher.clone()
    }

    pub fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown_state.subscribe()
    }

    pub fn request_host_control(
        &self,
        command: HostCommand,
    ) -> Result<(), HostCommandRequestError> {
        self.host_command_publisher
            .publish(command)
            .then_some(())
            .ok_or(HostCommandRequestError::NoSubscribers)
    }

    pub fn is_shutdown(&self) -> bool {
        self.is_shutdown.load(Ordering::Acquire)
    }

    pub fn shutdown(&self) {
        if !self.is_shutdown.swap(true, Ordering::AcqRel) {
            self.comment_requests.cancel_all();
            self.services.statistics.shutdown();
            self.shutdown_state.send_replace(true);
        }
    }

    pub fn storage(&self) -> Arc<crate::storage::StorageService> {
        Arc::clone(&self.services.storage)
    }

    pub fn plugins(&self) -> Arc<crate::plugin::ExtensionHost> {
        Arc::clone(&self.services.plugins)
    }

    pub fn logging(&self) -> Arc<crate::logging::LoggingHandle> {
        Arc::clone(&self.services.logging)
    }

    pub fn credentials(&self) -> Arc<dyn crate::credentials::CredentialStore> {
        Arc::clone(&self.services.credentials)
    }

    pub fn providers(&self) -> Arc<yaqmc_provider_api::ProviderRegistry> {
        Arc::clone(&self.services.providers)
    }

    pub fn provider_profiles(&self) -> Arc<crate::provider_profiles::ProviderProfileManager> {
        Arc::clone(&self.services.provider_profiles)
    }

    pub fn qq_music(&self) -> Arc<dyn yaqmc_provider_api::MusicProvider> {
        Arc::clone(&self.services.qq_music)
    }

    pub fn audio(&self) -> Arc<dyn crate::audio::AudioEngine> {
        Arc::clone(&self.services.audio)
    }

    pub fn player(&self) -> Arc<crate::player::PlayerService> {
        Arc::clone(&self.services.player)
    }

    pub fn continuation(&self) -> Arc<crate::continuation::ContinuationService> {
        Arc::clone(&self.services.continuation)
    }

    pub fn statistics(&self) -> Arc<crate::statistics::StatisticsService> {
        Arc::clone(&self.services.statistics)
    }

    pub fn local_api(&self) -> Arc<crate::local_api::LocalApiService> {
        Arc::clone(&self.services.local_api)
    }

    pub(crate) fn mv_proxy(&self) -> Arc<crate::mv_proxy::MvStreamProxy> {
        Arc::clone(&self.services.mv_proxy)
    }

    pub fn system_media(&self) -> Arc<crate::system_media::SystemMediaIntegration> {
        self.services
            .system_media
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .expect("start_system_media must run after the host subscribes to host commands")
    }

    pub fn start_system_media(&self) -> Arc<crate::system_media::SystemMediaIntegration> {
        self.services
            .start_system_media(self.host_command_publisher.clone())
    }
}

pub fn bootstrap(
    config: CoreConfig,
    inputs: CoreBootstrapInputs,
) -> Result<CoreHandle, CoreBootstrapError> {
    bootstrap_for_app(config, inputs, env!("CARGO_PKG_VERSION"))
}

/// Starts Core for a host application whose release version differs from the crate version.
pub fn bootstrap_for_app(
    config: CoreConfig,
    inputs: CoreBootstrapInputs,
    app_version: &str,
) -> Result<CoreHandle, CoreBootstrapError> {
    let (shutdown_state, _) = watch::channel(false);
    let host_command_publisher = HostCommandPublisher::default();
    let runtime = inputs.runtime.clone();
    let services = bootstrap::CoreServices::construct(&config, inputs, app_version)?;

    let handle = CoreHandle {
        comment_requests: Default::default(),
        device_playback: Default::default(),
        play_report: Default::default(),
        config,
        host_command_publisher,
        shutdown_state,
        is_shutdown: AtomicBool::new(false),
        services: Arc::new(services),
    };
    fullscreen_watch::maybe_spawn_platform_watch(
        &runtime,
        handle.host_command_publisher.clone(),
        handle.subscribe_shutdown(),
    );
    handle.device_playback.start_sharing(&handle, &runtime);
    handle.play_report.clone().start(
        handle.services.clone(),
        handle.subscribe_shutdown(),
        &runtime,
    );
    Ok(handle)
}
