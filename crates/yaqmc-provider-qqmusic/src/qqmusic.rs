use crate::qmc::EncryptedMediaKey;
use async_trait::async_trait;
#[cfg(test)]
use base64::Engine as _;
#[cfg(test)]
use md5::{Digest as Md5Digest, Md5};
use quick_xml::escape::unescape;
use reqwest::Client;
#[cfg(test)]
use reqwest::RequestBuilder;
#[cfg(test)]
use reqwest::{header, StatusCode};
#[cfg(test)]
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::{json, Value};
use sha2::Sha256;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use tokio::sync::{Mutex as AsyncMutex, RwLock};
use tokio_util::sync::CancellationToken;

pub mod account;
mod artwork;
mod auth;
mod cache;
mod clock;
mod credential_slots;
mod device_playback;
mod discovery;
mod entitlement;
mod oauth;
mod play_report;
mod quality_inventory;
mod redaction;
mod transport;

use yaqmc_provider_api::DEFAULT_PROFILE_ID;
pub use yaqmc_provider_api::{
    Album, AreaArtist, AreaFeed, CatalogProviderCapabilities, Category, DiscoverFeed, FeaturedCard,
    FeaturedRelease, HomeFeed, LibrarySnapshot, MediaCollection, NewMv, Playlist, PlaylistOwner,
    Podcast,
};
use yaqmc_provider_api::{
    AlbumPreview, AlbumSummary, Artist, ArtistCatalogKind, ArtistCatalogPage, ArtistPreview,
    ArtistSummary, AudioCodec, AudioFormat, AudioFormatInfo, AudioQuality, CacheStats,
    CatalogSearchKind, CredentialStore, LyricDocument, LyricLine, LyricMetadata, LyricSyncMode,
    LyricWord, MusicVideo, MvPlaybackSource, MvPreview, PlaybackCapability, PlaybackEpochGuard,
    PlaybackLocation, PlaybackSourceError, PlaybackSourceResolver, PlaylistPreview,
    ProviderProfileKey, ProviderStorage, ProviderStorageExt, ProviderTrackReference,
    ResolvedPlaybackSource, SearchResult, Song, SongAvailability, SpawnBlockingCredentialStore,
};
pub use yaqmc_provider_api::{
    AudioQualityPreference, PlaybackFallbackReason, PlaybackSourceSelection,
};

use artwork::{artwork_for_album, artwork_from_provider_url, is_allowed_artwork_url};

use account::{
    AccountEntitlement, AccountListeningStatistics, AccountListeningStatisticsDetail,
    AccountListeningStatisticsDetailRequest, AccountPlaylistDetail, AccountPlaylistSummary,
    AccountSnapshot, CollectPlaylistRequest, CreatePlaylistRequest, DeletePlaylistRequest,
    EntitlementTier, FavoriteMutationRequest, FavoriteMutationResult, MembershipState, Page,
    PhoneLoginCodeResult, PlaylistMutationResult, PlaylistTrackMutationRequest, ProviderErrorCode,
    QQMusicAccountService, RemotePlayHistoryItem, RemotePlayHistorySource, RenamePlaylistRequest,
};
use auth::{QQMusicAuthService, TransportQQMusicAuthProtocol};
use clock::{Clock, SystemClock};
use entitlement::{
    candidates_for_lookup, choose_source, ClientCapabilityState, PreviewRange, SourceCandidate,
    VkeyAvailability,
};
use quality_inventory::CatalogFileSizes;
use transport::{QqTransport, ReqwestQqTransport};

pub(crate) use auth::{SessionRecord, FALLBACK_SESSION_LIFETIME_MS};
pub(crate) use cache::OpaqueAccountScope;
pub(crate) use entitlement::normalize_account_entitlement;
pub use oauth::{url_matches_oauth_allowlist, OAuthLaunch, OAuthLoginProvider, OAuthPrepareResult};

#[cfg(test)]
pub(crate) use crate::qmapi::transport::QQ_MUSICU_URL;
#[cfg(test)]
#[allow(dead_code)]
const QQ_MUSICS_URL: &str = "https://u.y.qq.com/cgi-bin/musics.fcg";
#[cfg(test)]
const QQ_EVKEY_MODULE_KEY: &str = "music.vkey.GetEVkey.CgiGetEVkey";
const DEFAULT_TOPLIST_ID: u64 = 62;
const DISCOVER_TOPLIST_IDS: [u64; 8] = [26, 27, 4, 3, 5, 6, 62, 57];
const METADATA_TTL_MS: u64 = 15 * 60 * 1_000;
const ENTITY_TTL_MS: u64 = 24 * 60 * 60 * 1_000;
const LYRIC_TTL_MS: u64 = 30 * 24 * 60 * 60 * 1_000;
const SEARCH_RATE_LIMIT_RETRY_DELAY: Duration = Duration::from_millis(750);
/// `SongSearch.tag` value used by QQ Music for the original-version (原唱) badge.
const SEARCH_SONG_TAG_ORIGINAL: i64 = 11;
const GUEST_HOME_CACHE_KEY: &str = "qqmusic:home:v17:guest";
const DISCOVER_CACHE_KEY: &str = "qqmusic:discover:v3";

/// 首页 web feed 里“推荐歌单”所在的 shelf id.
///
/// 同一个 feed 会混装几种性质完全不同的 shelf (2026-12 实测, `direction=0`):
/// - `201` `为你打造`: 每日30首 / 新歌推荐 / 听歌排行 等账号功能入口;
/// - `202` `最近常听`: **账号自己的歌单**, 不是推荐;
/// - `203`: 广场推荐给所有人的歌单, 这才该进“推荐歌单”;
/// - `204`: “更多为你推荐”跳转入口卡.
///
/// 早先的实现收下所有 `type=500` 卡片, 于是 `202` 的自建/收藏歌单排在了最前面.
const RECOMMENDED_SONGLIST_SHELF_IDS: [i64; 1] = [203];

/// 首页“推荐歌单”展示几首歌单.
///
/// 官方 PC 客户端该区段是两排、每排 6 个, 每页 feed 恰好也从 shelf 203 下发 6 张卡,
/// 所以取 12 首需要翻两页.
const HOME_RECOMMENDED_SONGLIST_COUNT: u32 = 12;

/// 首页第一排最多补几张入口卡 (百万收藏 / 歌手漫游 …).
const HOME_SHORTCUT_LIMIT: usize = 4;

/// 歌单详情/预览的缓存位置: 官方 AI 歌单的曲目随账号变化, 登录后必须按账号隔离.
fn playlist_cache_location(session: Option<&SessionRecord>, id: &str) -> (String, &'static str) {
    match session {
        Some(session) => (
            format!(
                "qqmusic:account:{}:playlist:{id}",
                session.account_cache_scope.as_str()
            ),
            cache::ACCOUNT_CACHE_KIND,
        ),
        None => (id.to_owned(), "metadata"),
    }
}

/// 用当前会话 cookie 构造 qm-api-rs 凭证 (与 `daily_songlist` 同一口径).
fn session_credential(session: &QQSession) -> Result<qqmusic_api::Credential, QQMusicError> {
    crate::qmapi::credential::credential_from_uin_and_cookie(
        &session.uin,
        &session.cookie_header,
        None,
        unix_timestamp_ms().saturating_add(FALLBACK_SESSION_LIFETIME_MS),
    )
}

fn home_cache_location(session: Option<&SessionRecord>) -> (String, &'static str) {
    match session {
        Some(session) => (
            format!(
                "qqmusic:account:{}:home-v17",
                session.account_cache_scope.as_str()
            ),
            cache::ACCOUNT_CACHE_KIND,
        ),
        None => (GUEST_HOME_CACHE_KEY.to_owned(), "metadata"),
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider_id: String,
    pub display_name: String,
    pub connection: String,
    pub message: String,
    pub preferred_quality: AudioQualityPreference,
    pub capabilities: CatalogProviderCapabilities,
}

struct QQSession {
    uin: String,
    cookie_header: String,
}

impl From<&SessionRecord> for QQSession {
    fn from(session: &SessionRecord) -> Self {
        Self {
            uin: session.uin.clone(),
            cookie_header: session.cookie_header.clone(),
        }
    }
}

#[derive(Deserialize)]
struct StoredQueueSnapshot {
    queue: Vec<Song>,
}

/// 决定首页推荐区段要展示的栏目标题.
///
/// 服务端下发的标题由 `title_template` + `title_content` 拼成 (手机端规则:
/// `title_template.replaceFirst("{String}", title_content)`), 其中 `title_content`
/// 可能是账号昵称、歌手名或歌名. 官方客户端会原样展示, 例如
/// “「昵称」，这是你的惊喜好歌✨”“听「某歌手」的也在听”, 这里同样保留全文;
/// 只有在整条标题就是一个昵称、没有任何文案时返回 `None`, 避免栏目标题只剩用户名,
/// 此时由前端回退到本地文案.
fn home_radar_heading(composed: &str, account_nickname: Option<&str>) -> Option<String> {
    let heading = composed.trim();
    if heading.is_empty() {
        return None;
    }
    if let Some(nickname) = account_nickname {
        let nickname = nickname.trim();
        if !nickname.is_empty() && heading.to_lowercase() == nickname.to_lowercase() {
            return None;
        }
    }
    Some(heading.to_owned())
}

impl From<SessionRecord> for QQSession {
    fn from(session: SessionRecord) -> Self {
        Self {
            uin: session.uin,
            cookie_header: session.cookie_header,
        }
    }
}

#[derive(Debug, Error)]
pub enum QQMusicError {
    #[error("QQ Music is unreachable")]
    Offline,
    #[error("the QQ Music request timed out")]
    Timeout,
    #[error("QQ Music rate-limited this request")]
    RateLimited,
    #[error("QQ Music rejected the comment operation: {0}")]
    CommentRejected(String),
    #[error("the QQ Music response no longer matches the expected schema")]
    SchemaChanged,
    #[error("the QQ Music response was malformed")]
    MalformedResponse,
    #[error("the requested QQ Music item is unavailable")]
    NotFound,
    #[error("the QQ Music playlist reference contains an invalid provider identifier")]
    InvalidPlaylistIdentifier,
    #[error("this QQ Music account collection is not supported")]
    UnsupportedAccountCollection,
    #[error("the QQ Music request was invalid")]
    InvalidRequest,
    #[error("the QQ Music operation is intentionally unsupported")]
    UnsupportedOperation,
    #[error("the QQ Music session expired")]
    AuthenticationExpired,
    #[error("QQ Music rejected this authorization request")]
    AuthorizationRejected,
    #[error("the phone verification code is invalid")]
    VerificationCodeInvalid,
    #[error("QQ Music has reached the login device limit")]
    DeviceLimit,
    #[error("the QQ Music protocol response was invalid")]
    Protocol,
    #[error("the requested QQ Music playlist is not accessible to this account")]
    Unavailable,
    #[error("the QQ Music operation outcome is unknown")]
    OutcomeUnknown,
    #[error("the QQ Music operation was cancelled")]
    Cancelled,
    #[error("another mutation for this QQ Music entity is already running")]
    MutationInProgress,
    #[error("the account is not entitled to this media")]
    EntitlementUnavailable,
    #[error("the account entitlement could not be confirmed")]
    EntitlementUnknown,
    #[error("the native client does not support this media source")]
    ClientUnsupported,
    #[error("local provider storage failed")]
    Storage,
}

impl QQMusicError {
    pub fn error_code(&self) -> ProviderErrorCode {
        match self {
            Self::Offline => ProviderErrorCode::Offline,
            Self::Timeout => ProviderErrorCode::Timeout,
            Self::RateLimited => ProviderErrorCode::RateLimited,
            Self::CommentRejected(_) => ProviderErrorCode::InvalidRequest,
            Self::SchemaChanged => ProviderErrorCode::SchemaChanged,
            Self::MalformedResponse | Self::Protocol => ProviderErrorCode::MalformedResponse,
            Self::Unavailable => ProviderErrorCode::Unavailable,
            Self::NotFound => ProviderErrorCode::SongUnavailable,
            Self::InvalidPlaylistIdentifier => ProviderErrorCode::InvalidPlaylistIdentifier,
            Self::UnsupportedAccountCollection => ProviderErrorCode::UnsupportedAccountCollection,
            Self::InvalidRequest => ProviderErrorCode::InvalidRequest,
            Self::UnsupportedOperation => ProviderErrorCode::UnsupportedOperation,
            Self::AuthenticationExpired => ProviderErrorCode::AuthenticationExpired,
            Self::AuthorizationRejected => ProviderErrorCode::AuthorizationRejected,
            Self::VerificationCodeInvalid => ProviderErrorCode::VerificationCodeInvalid,
            Self::DeviceLimit => ProviderErrorCode::DeviceLimit,
            Self::OutcomeUnknown => ProviderErrorCode::ProviderFailure,
            Self::Cancelled => ProviderErrorCode::Cancelled,
            Self::MutationInProgress => ProviderErrorCode::MutationInProgress,
            Self::EntitlementUnavailable => ProviderErrorCode::EntitlementUnavailable,
            Self::EntitlementUnknown => ProviderErrorCode::EntitlementUnknown,
            Self::ClientUnsupported => ProviderErrorCode::ClientUnsupported,
            Self::Storage => ProviderErrorCode::StorageFailure,
        }
    }

    pub fn code(&self) -> &'static str {
        self.error_code().as_str()
    }

    pub fn retryable(&self) -> bool {
        matches!(self, Self::Offline | Self::Timeout | Self::RateLimited)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderCommandError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl From<QQMusicError> for ProviderCommandError {
    fn from(error: QQMusicError) -> Self {
        Self {
            code: error.code().to_owned(),
            message: error.to_string(),
            retryable: error.retryable(),
        }
    }
}

pub type ProviderResult<T> = Result<T, ProviderCommandError>;

struct HomeBuildStamp {
    cache_key: String,
    completed_at: Instant,
}

pub struct QQMusicService {
    profile: ProviderProfileKey,
    client: QQMusicClient,
    device_playback_client: qqmusic_api::Client,
    device_playback_generation: std::sync::Mutex<Option<u64>>,
    clock: Arc<dyn Clock>,
    auth: Arc<QQMusicAuthService>,
    account: Arc<QQMusicAccountService>,
    storage: Arc<dyn ProviderStorage>,
    preferred_quality: RwLock<AudioQualityPreference>,
    current_quality_override: RwLock<Option<(String, AudioQualityPreference)>>,
    fixture_root: PathBuf,
    fixture_guard: AsyncMutex<()>,
    home_guard: AsyncMutex<()>,
    home_last_build: std::sync::Mutex<Option<HomeBuildStamp>>,
    restore_guard: AsyncMutex<()>,
    restore_completed: AtomicBool,
    session_invalid: AtomicBool,
}

fn song_matches_profile(song: &Song, profile: &ProviderProfileKey) -> bool {
    song.provider.as_ref().is_some_and(|provider| {
        provider.provider_id == profile.provider_id && provider.profile_id == profile.profile_id
    })
}

impl QQMusicService {
    fn validate_profile(profile: ProviderProfileKey) -> Result<ProviderProfileKey, QQMusicError> {
        let profile = ProviderProfileKey::new(&profile.provider_id, &profile.profile_id)
            .map_err(|_| QQMusicError::InvalidRequest)?;
        if profile.provider_id != "qqmusic" {
            return Err(QQMusicError::InvalidRequest);
        }
        Ok(profile)
    }

    fn preferred_quality_key(profile: &ProviderProfileKey) -> String {
        format!("preferred-quality:qqmusic:{}", profile.profile_id)
    }

    fn load_preferred_quality(
        storage: &dyn ProviderStorage,
        profile: &ProviderProfileKey,
    ) -> Result<AudioQualityPreference, QQMusicError> {
        let scoped_key = Self::preferred_quality_key(profile);
        let scoped = storage
            .get_setting(&scoped_key)
            .map_err(|_| QQMusicError::Storage)?;
        if let Some(value) = scoped {
            return Ok(AudioQualityPreference::from_setting(Some(value)));
        }
        if profile.profile_id != DEFAULT_PROFILE_ID {
            return Ok(AudioQualityPreference::Automatic);
        }
        let legacy = storage
            .get_setting("preferred-quality")
            .map_err(|_| QQMusicError::Storage)?;
        if let Some(value) = legacy.clone() {
            // Migration is idempotent. Keep the legacy value readable for
            // older callers while making the profile slot authoritative.
            storage
                .set_setting(&scoped_key, &value)
                .map_err(|_| QQMusicError::Storage)?;
        }
        Ok(AudioQualityPreference::from_setting(legacy))
    }

    pub fn new<S>(
        storage: Arc<S>,
        credentials: Arc<dyn CredentialStore>,
        fixture_root: PathBuf,
    ) -> Result<Self, QQMusicError>
    where
        S: ProviderStorage + 'static,
    {
        let profile = ProviderProfileKey::default_profile("qqmusic")
            .expect("QQ Music default profile is a static valid key");
        Self::new_for_profile(storage, credentials, fixture_root, profile)
    }

    /// Build an isolated QQ Music service for one validated provider profile.
    pub fn new_for_profile<S>(
        storage: Arc<S>,
        credentials: Arc<dyn CredentialStore>,
        fixture_root: PathBuf,
        profile: ProviderProfileKey,
    ) -> Result<Self, QQMusicError>
    where
        S: ProviderStorage + 'static,
    {
        let profile = Self::validate_profile(profile)?;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let account_transport: Arc<dyn QqTransport> =
            Arc::new(ReqwestQqTransport::new(Arc::clone(&clock))?);
        Self::new_with_runtime_for_profile(
            storage,
            credentials,
            fixture_root,
            account_transport,
            clock,
            profile,
        )
    }

    #[allow(dead_code, reason = "used by deterministic in-module runtime tests")]
    pub(crate) fn new_with_runtime<S>(
        storage: Arc<S>,
        credentials: Arc<dyn CredentialStore>,
        fixture_root: PathBuf,
        account_transport: Arc<dyn QqTransport>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, QQMusicError>
    where
        S: ProviderStorage + 'static,
    {
        let profile = ProviderProfileKey::default_profile("qqmusic")
            .expect("QQ Music default profile is a static valid key");
        Self::new_with_runtime_for_profile(
            storage,
            credentials,
            fixture_root,
            account_transport,
            clock,
            profile,
        )
    }

    pub(crate) fn new_with_runtime_for_profile<S>(
        storage: Arc<S>,
        credentials: Arc<dyn CredentialStore>,
        fixture_root: PathBuf,
        account_transport: Arc<dyn QqTransport>,
        clock: Arc<dyn Clock>,
        profile: ProviderProfileKey,
    ) -> Result<Self, QQMusicError>
    where
        S: ProviderStorage + 'static,
    {
        let profile = Self::validate_profile(profile)?;
        let slots = credential_slots::QQMusicCredentialSlots::new(profile.clone())
            .map_err(|_| QQMusicError::InvalidRequest)?;
        let credentials: Arc<dyn CredentialStore> = Arc::new(
            credential_slots::ProfileCredentialStore::new(credentials, slots),
        );
        let storage: Arc<dyn ProviderStorage> = storage;
        let preferred_quality = Self::load_preferred_quality(storage.as_ref(), &profile)?;
        let auth_protocol = Arc::new(TransportQQMusicAuthProtocol::new(
            Arc::clone(&account_transport),
            Arc::clone(&clock),
        ));
        let auth = Arc::new(QQMusicAuthService::new(
            auth_protocol,
            SpawnBlockingCredentialStore::new(Arc::clone(&credentials)),
            Arc::clone(&clock),
            Arc::clone(&storage),
        ));
        let account = Arc::new(QQMusicAccountService::new(
            Arc::clone(&account_transport),
            Arc::clone(&clock),
            Arc::clone(&storage),
            Arc::clone(&auth),
        ));
        Ok(Self {
            device_playback_generation: std::sync::Mutex::new(None),
            device_playback_client: device_playback::new_client(
                &profile,
                &storage,
                Arc::clone(&account_transport),
            )?,
            profile,
            client: QQMusicClient::new()?,
            clock,
            auth,
            account,
            storage,
            preferred_quality: RwLock::new(preferred_quality),
            current_quality_override: RwLock::new(None),
            fixture_root,
            fixture_guard: AsyncMutex::new(()),
            home_guard: AsyncMutex::new(()),
            home_last_build: std::sync::Mutex::new(None),
            restore_guard: AsyncMutex::new(()),
            restore_completed: AtomicBool::new(false),
            session_invalid: AtomicBool::new(false),
        })
    }

    pub fn http_client(&self) -> Client {
        self.client.http.clone()
    }

    /// The validated provider/profile identity owning this service instance.
    pub fn profile_key(&self) -> &ProviderProfileKey {
        &self.profile
    }

    pub fn capabilities(&self) -> CatalogProviderCapabilities {
        CatalogProviderCapabilities {
            search: true,
            album: true,
            artist: true,
            playlist: true,
            lyrics: true,
            word_timed_lyrics: true,
            streaming: true,
            quality_selection: true,
        }
    }

    pub async fn status(&self) -> ProviderStatus {
        let connection = match self.client.toplist(DEFAULT_TOPLIST_ID, 1).await {
            Ok(_) => "online",
            Err(_) => {
                let session = self.auth.current_session().await;
                let (cache_key, _) = home_cache_location(session.as_ref());
                if self
                    .storage
                    .get_json::<HomeFeed>(&cache_key, true)
                    .ok()
                    .flatten()
                    .is_some()
                {
                    "cached"
                } else {
                    "offline"
                }
            }
        };
        ProviderStatus {
            provider_id: "qqmusic".to_owned(),
            display_name: "QQ Music".to_owned(),
            connection: connection.to_owned(),
            message: match connection {
                "online" => "Public catalog access is available.",
                "cached" => "QQ Music is unreachable; cached catalog data remains available.",
                _ => "QQ Music is currently unreachable. Offline fixtures remain available for development.",
            }
            .to_owned(),
            preferred_quality: *self.preferred_quality.read().await,
            capabilities: self.capabilities(),
        }
    }

    pub async fn set_preferred_quality(
        &self,
        quality: AudioQualityPreference,
    ) -> Result<ProviderStatus, QQMusicError> {
        let scoped_key = Self::preferred_quality_key(&self.profile);
        self.storage
            .set_setting(&scoped_key, quality.as_setting())
            .map_err(|_| QQMusicError::Storage)?;
        *self.preferred_quality.write().await = quality;
        Ok(self.status().await)
    }

    pub async fn set_current_quality(
        &self,
        track_id: String,
        quality: AudioQualityPreference,
    ) -> Result<(), QQMusicError> {
        if track_id.trim().is_empty() {
            return Err(QQMusicError::InvalidRequest);
        }
        *self.current_quality_override.write().await = Some((track_id, quality));
        Ok(())
    }

    async fn playback_quality_for(&self, track_id: &str) -> AudioQualityPreference {
        let preferred = *self.preferred_quality.read().await;
        let mut current = self.current_quality_override.write().await;
        match current.as_ref() {
            Some((override_track_id, quality)) if override_track_id == track_id => *quality,
            Some(_) => {
                *current = None;
                preferred
            }
            None => preferred,
        }
    }

    pub async fn account_snapshot(&self) -> AccountSnapshot {
        let snapshot = self.auth.snapshot().await;
        if snapshot.revision == 0 {
            // 前端启动后的首次账号快照可能早于 Core 的恢复任务; 等恢复落定,
            // 避免界面先拿到 guest 再跳成 authenticated.
            self.ensure_account_restored().await;
            return self.auth.snapshot().await;
        }
        snapshot
    }

    pub async fn refresh_account(&self) -> Result<AccountSnapshot, QQMusicError> {
        let snapshot = self.auth.revalidate().await?;
        self.account.clear_runtime_state().await;
        Ok(snapshot)
    }

    pub(crate) fn account_generation(&self) -> u64 {
        self.auth.generation()
    }

    pub async fn favorite_songs(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<Page<Song>, QQMusicError> {
        let page = self.account.favorite_songs(cursor, limit).await?;
        self.account.remember_songs(&page.items).await;
        Ok(page)
    }

    pub async fn account_playlists(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<Page<AccountPlaylistSummary>, QQMusicError> {
        self.account.playlists(cursor, limit).await
    }

    pub async fn account_playlist_tracks(
        &self,
        playlist: AccountPlaylistSummary,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<AccountPlaylistDetail, QQMusicError> {
        let detail = self
            .account
            .playlist_tracks(playlist, cursor, limit)
            .await?;
        self.account.remember_songs(&detail.tracks.items).await;
        Ok(detail)
    }

    pub async fn listening_statistics(&self) -> Result<AccountListeningStatistics, QQMusicError> {
        self.account.listening_statistics().await
    }

    pub async fn listening_statistics_detail(
        &self,
        request: AccountListeningStatisticsDetailRequest,
    ) -> Result<AccountListeningStatisticsDetail, QQMusicError> {
        let detail = self.account.listening_statistics_detail(request).await?;
        self.account.remember_songs(&detail.tracks).await;
        Ok(detail)
    }

    pub async fn account_recently_played(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<Page<RemotePlayHistoryItem>, QQMusicError> {
        let limit = limit.clamp(1, 100);
        let remote = self.account.recently_played(cursor.clone(), limit).await;
        // Legacy playback history is provider-only. Do not expose it to a
        // non-default profile until storage has a profile-aware schema.
        let local = if self.profile.profile_id == DEFAULT_PROFILE_ID {
            self.local_recent_history(if cursor.is_none() { limit } else { 0 })?
        } else {
            Vec::new()
        };
        let page = match remote {
            Ok(page) => merge_recent_history(page, local, limit),
            Err(error) if recent_history_fallback_eligible(&error) => {
                let snapshot = self.auth.snapshot().await;
                Page {
                    total: Some(local.len() as u64),
                    items: local,
                    next_cursor: None,
                    fetched_at_ms: unix_timestamp_ms(),
                    stale: false,
                    auth_revision: snapshot.revision,
                }
            }
            Err(error) => return Err(error),
        };
        self.account
            .remember_songs(page.items.iter().map(|item| &item.song))
            .await;
        Ok(page)
    }

    fn local_recent_history(&self, limit: u32) -> Result<Vec<RemotePlayHistoryItem>, QQMusicError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        if let Ok(Some(snapshot)) = self.storage.load_queue::<StoredQueueSnapshot>() {
            for song in snapshot.queue {
                if let Some(provider) = song
                    .provider
                    .as_ref()
                    .filter(|_| song_matches_profile(&song, &self.profile))
                {
                    self.storage
                        .backfill_playback_history_snapshot_for_profile(
                            &self.profile,
                            &provider.track_id,
                            &song,
                        )
                        .map_err(|_| QQMusicError::Storage)?;
                }
            }
        }
        self.storage
            .load_playback_history_for_profile::<Song>(&self.profile, limit)
            .map_err(|_| QQMusicError::Storage)
            .map(|history| {
                history
                    .into_iter()
                    .map(|(song, played_at_ms)| RemotePlayHistoryItem {
                        song,
                        played_at_ms: Some(played_at_ms),
                        source: RemotePlayHistorySource::LocalPlayback,
                    })
                    .collect()
            })
    }

    pub async fn set_favorite(
        &self,
        request: FavoriteMutationRequest,
    ) -> Result<FavoriteMutationResult, QQMusicError> {
        self.account.set_favorite(request).await
    }

    #[doc(hidden)]
    pub async fn remember_songs<'a>(&self, songs: impl IntoIterator<Item = &'a Song>) {
        self.account.remember_songs(songs).await;
    }

    pub async fn create_playlist(
        &self,
        request: CreatePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.account.create_playlist(request).await
    }

    pub async fn rename_playlist(
        &self,
        request: RenamePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.account.rename_playlist(request).await
    }

    pub async fn add_playlist_track(
        &self,
        request: PlaylistTrackMutationRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.account.add_playlist_track(request).await
    }

    pub async fn remove_playlist_track(
        &self,
        request: PlaylistTrackMutationRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.account.remove_playlist_track(request).await
    }

    pub async fn delete_playlist(
        &self,
        request: DeletePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.account.delete_playlist(request).await
    }

    pub async fn set_playlist_collected(
        &self,
        request: CollectPlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.account.set_playlist_collected(request).await
    }

    pub async fn start_qr_login(&self) -> Result<AccountSnapshot, QQMusicError> {
        self.auth.start().await
    }

    pub async fn start_mobile_login(&self) -> Result<AccountSnapshot, QQMusicError> {
        self.auth.start_mobile().await
    }

    pub async fn send_phone_login_code(
        &self,
        phone: String,
        country_code: u32,
    ) -> Result<PhoneLoginCodeResult, QQMusicError> {
        self.auth.send_phone_login_code(&phone, country_code).await
    }

    pub async fn complete_phone_login(
        &self,
        attempt_id: &str,
        auth_code: String,
    ) -> Result<AccountSnapshot, QQMusicError> {
        self.auth.complete_phone_login(attempt_id, &auth_code).await
    }

    #[doc(hidden)]
    pub async fn start_oauth_login(
        &self,
        provider: OAuthLoginProvider,
    ) -> Result<OAuthLaunch, QQMusicError> {
        self.auth.start_oauth(provider).await
    }

    #[doc(hidden)]
    pub async fn complete_oauth_login(
        &self,
        attempt_id: &str,
        provider: OAuthLoginProvider,
        callback_url: reqwest::Url,
    ) -> Result<AccountSnapshot, QQMusicError> {
        self.auth
            .complete_oauth_callback(attempt_id, provider, callback_url)
            .await
    }

    #[doc(hidden)]
    pub async fn complete_oauth_login_callback(
        &self,
        attempt_id: &str,
        callback_url: reqwest::Url,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let provider = self
            .auth
            .oauth_provider(attempt_id)
            .await
            .ok_or(QQMusicError::Cancelled)?;
        self.complete_oauth_login(attempt_id, provider, callback_url)
            .await
    }

    #[doc(hidden)]
    pub async fn cancel_oauth_login(
        &self,
        attempt_id: &str,
    ) -> Result<AccountSnapshot, QQMusicError> {
        self.auth.cancel(attempt_id).await
    }

    pub async fn heartbeat_qr_login(
        &self,
        attempt_id: String,
        owner_lease_id: String,
    ) -> Result<AccountSnapshot, QQMusicError> {
        self.auth.heartbeat(&attempt_id, &owner_lease_id).await
    }

    #[doc(hidden)]
    pub async fn is_oauth_login(&self, attempt_id: &str) -> bool {
        self.auth.is_oauth_attempt(attempt_id).await
    }

    pub async fn cancel_qr_login(
        &self,
        attempt_id: String,
    ) -> Result<AccountSnapshot, QQMusicError> {
        self.auth.cancel(&attempt_id).await
    }

    pub async fn refresh_qr_login(
        &self,
        attempt_id: Option<String>,
    ) -> Result<AccountSnapshot, QQMusicError> {
        self.auth.refresh(attempt_id.as_deref()).await
    }

    pub async fn restore_session(&self) {
        self.ensure_account_restored().await;
    }

    /// 会话恢复只跑一次: 启动时 Core 的恢复任务和首页请求可能同时到达,
    /// 二者共享同一份恢复结果, 避免首页先按游客构建一遍、恢复后再整页重建.
    async fn ensure_account_restored(&self) {
        if self.restore_completed.load(Ordering::Acquire) {
            return;
        }
        // 正在进行的登录或已恢复的内存会话不能被冷启动恢复覆盖.
        if matches!(
            self.auth.snapshot().await.state_name(),
            "authenticated" | "starting-login" | "waiting-for-scan" | "waiting-for-confirmation"
        ) {
            self.restore_completed.store(true, Ordering::Release);
            return;
        }
        let _guard = self.restore_guard.lock().await;
        if self.restore_completed.load(Ordering::Acquire) {
            return;
        }
        if matches!(
            self.auth.snapshot().await.state_name(),
            "authenticated" | "starting-login" | "waiting-for-scan" | "waiting-for-confirmation"
        ) {
            self.restore_completed.store(true, Ordering::Release);
            return;
        }
        match self.auth.restore().await {
            Ok(snapshot) => {
                self.restore_completed.store(true, Ordering::Release);
                tracing::info!(
                    target: "qqmusic.auth",
                    state = snapshot.state_name(),
                    "restored account session"
                );
            }
            Err(error) => tracing::warn!(
                target: "qqmusic.auth",
                error = %error,
                "account session restore failed"
            ),
        }
    }

    #[doc(hidden)]
    pub fn cancel_login_owner_on_runtime(
        &self,
        reason: &'static str,
        handle: &tokio::runtime::Handle,
    ) -> bool {
        self.auth.cancel_login_owner_on_runtime(reason, handle)
    }

    pub async fn sign_out(&self) -> Result<AccountSnapshot, QQMusicError> {
        let result = self.auth.logout().await;
        self.account.clear_runtime_state().await;
        self.session_invalid.store(false, Ordering::Release);
        result
    }

    pub async fn search(
        &self,
        query: String,
        kind: CatalogSearchKind,
        page: u32,
        limit: u32,
    ) -> Result<SearchResult, QQMusicError> {
        self.search_with_cancellation(query, kind, page, limit, CancellationToken::new())
            .await
    }

    fn select_mv_mp4_source(
        url_set: &qqmusic_api::models::mv::MvUrlSet,
    ) -> Option<(&qqmusic_api::models::mv::MvUrlItem, &str)> {
        // QQ Music exposes `url` as an unsigned download entry which currently
        // answers 403 on current CDN hosts. The signed `freeflow_url` path is the
        // browser-playable form and supports range requests. Prefer that bucket
        // across all quality variants before falling back to compatibility paths.
        Self::select_mv_mp4_source_from(&url_set.mp4, |source| &source.freeflow_url)
            .or_else(|| Self::select_mv_mp4_source_from(&url_set.mp4, |source| &source.comm_url))
            .or_else(|| Self::select_mv_mp4_source_from(&url_set.mp4, |source| &source.url))
    }

    fn select_mv_mp4_source_from<'a>(
        sources: &'a [qqmusic_api::models::mv::MvUrlItem],
        urls: impl Fn(&'a qqmusic_api::models::mv::MvUrlItem) -> &'a [String],
    ) -> Option<(&'a qqmusic_api::models::mv::MvUrlItem, &'a str)> {
        sources
            .iter()
            .filter(|source| source.code == 0)
            .filter_map(|source| Self::select_mv_mp4_url(urls(source)).map(|url| (source, url)))
            .max_by_key(|(source, _)| source.file_size)
    }

    fn select_mv_mp4_url(urls: &[String]) -> Option<&str> {
        urls.iter()
            .map(String::as_str)
            .find(|url| !url.trim().is_empty() && url.starts_with("https://"))
            .or_else(|| {
                urls.iter()
                    .map(String::as_str)
                    .find(|url| !url.trim().is_empty())
            })
    }

    pub async fn music_video(&self, id: String) -> Result<MvPlaybackSource, QQMusicError> {
        let media_id = catalog_entity_mid(&id, "qqmusic:mv:")?.to_owned();
        if media_id.is_empty() {
            return Err(QQMusicError::InvalidRequest);
        }
        let session = self.auth.current_session().await;
        let credential = session
            .as_ref()
            .and_then(|session| crate::qmapi::credential::credential_from_session(session).ok());
        let client =
            crate::qmapi::qmapi_client_with(credential.clone(), Some(qqmusic_api::Platform::Web))
                .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let ids = [media_id.clone()];
        let urls = client
            .mv
            .get_mv_urls(&ids)
            .await
            .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let url_set = urls
            .data
            .get(&media_id)
            .or_else(|| urls.data.values().next())
            .ok_or(QQMusicError::NotFound)?;
        let (source, upstream_url) =
            Self::select_mv_mp4_source(url_set).ok_or(QQMusicError::NotFound)?;
        let upstream_url = upstream_url.to_owned();

        let detail = client.mv.get_detail(&ids).await.ok().and_then(|response| {
            response
                .data
                .get(&media_id)
                .or_else(|| response.data.values().next())
                .cloned()
        });
        let discovered = if detail.is_none() {
            self.discover(false).await.ok().and_then(|feed| {
                feed.new_mvs
                    .into_iter()
                    .find(|mv| strip_entity_prefix(&mv.id, "qqmusic:mv:") == media_id.as_str())
            })
        } else {
            None
        };
        let title = detail
            .as_ref()
            .map(|detail| {
                clean_text(if detail.base.name.trim().is_empty() {
                    &detail.base.title
                } else {
                    &detail.base.name
                })
            })
            .filter(|title| !title.is_empty())
            .or_else(|| discovered.as_ref().map(|mv| mv.title.clone()))
            .unwrap_or_else(|| "Music video".to_owned());
        let artist = detail
            .as_ref()
            .and_then(|detail| {
                detail.singers.iter().find_map(|singer| {
                    singer
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .map(clean_text)
                        .filter(|name| !name.is_empty())
                })
            })
            .or_else(|| discovered.as_ref().map(|mv| mv.artist.clone()))
            .unwrap_or_default();
        let cover = detail
            .as_ref()
            .map(|detail| detail.cover_pic.as_str())
            .filter(|cover| !cover.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| discovered.as_ref().map(|mv| mv.cover.clone()))
            .unwrap_or_default();
        let duration_ms = detail
            .as_ref()
            .map(|detail| u64::try_from(detail.duration).unwrap_or_default())
            .filter(|duration| *duration > 0)
            .map(|duration| duration.saturating_mul(1_000))
            .or_else(|| discovered.as_ref().map(|mv| mv.duration_ms))
            .unwrap_or_else(|| {
                u64::try_from(url_set.duration)
                    .unwrap_or_default()
                    .saturating_mul(1_000)
            });
        let description = detail
            .as_ref()
            .map(|detail| clean_text(&detail.desc))
            .unwrap_or_default();
        let play_count = detail
            .as_ref()
            .and_then(|detail| u64::try_from(detail.playcnt).ok())
            .unwrap_or_default();
        let mut headers = vec![
            ("Referer".to_owned(), "https://y.qq.com/".to_owned()),
            ("Origin".to_owned(), "https://y.qq.com".to_owned()),
            (
                "User-Agent".to_owned(),
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_owned(),
            ),
        ];
        if let Some(cookie_header) = session
            .as_ref()
            .map(|session| session.cookie_header.trim())
            .filter(|cookie_header| !cookie_header.is_empty())
        {
            headers.push(("Cookie".to_owned(), cookie_header.to_owned()));
        }
        Ok(MvPlaybackSource {
            video: MusicVideo {
                id: entity_id("qqmusic:mv:", &media_id),
                title,
                artist,
                artwork: artwork_from_provider_url(&cover, "Music video", color_for(&media_id)),
                duration_ms,
                description,
                play_count,
                stream_url: String::new(),
            },
            upstream_url,
            headers,
            mime_type: "video/mp4".to_owned(),
            content_length: u64::try_from(source.file_size).unwrap_or_default(),
        })
    }

    pub(crate) async fn search_with_cancellation(
        &self,
        query: String,
        kind: CatalogSearchKind,
        page: u32,
        limit: u32,
        cancellation: CancellationToken,
    ) -> Result<SearchResult, QQMusicError> {
        let query = query.trim().to_owned();
        if query.is_empty() {
            return Ok(empty_search_result(query, kind));
        }
        if cancellation.is_cancelled() {
            return Err(QQMusicError::Cancelled);
        }
        let page = page.max(1);
        let limit = limit.clamp(1, 30);
        let key = search_cache_key(&query, kind, page, limit);
        if let Some(result) = self
            .storage
            .get_json::<SearchResult>(&key, false)
            .map_err(|_| QQMusicError::Storage)?
            .filter(|result| search_result_matches(result, &query, kind, page))
        {
            self.account
                .remember_songs(search_result_songs(&result))
                .await;
            return Ok(result);
        }

        self.storage
            .record_search("qqmusic", &query)
            .map_err(|_| QQMusicError::Storage)?;
        let credential =
            self.auth.current_session().await.and_then(|session| {
                crate::qmapi::credential::credential_from_session(&session).ok()
            });
        match self
            .client
            .search_with_credential(&query, kind, page, limit, credential, cancellation)
            .await
        {
            Ok(result) => {
                self.storage
                    .put_json(&key, "metadata", &result, METADATA_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                self.account
                    .remember_songs(search_result_songs(&result))
                    .await;
                Ok(result)
            }
            Err(error) => {
                let result = self
                    .storage
                    .get_json::<SearchResult>(&key, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .filter(|result| search_result_matches(result, &query, kind, page))
                    .ok_or(error)?;
                self.account
                    .remember_songs(search_result_songs(&result))
                    .await;
                Ok(result)
            }
        }
    }

    pub async fn song(&self, id: String) -> Result<Song, QQMusicError> {
        let mid = catalog_entity_mid(&id, "qqmusic:track:")?;
        let key = format!("qqmusic:track:{mid}");
        if let Some(song) = self
            .storage
            .get_json::<Song>(&key, false)
            .map_err(|_| QQMusicError::Storage)?
        {
            self.account
                .remember_songs(std::slice::from_ref(&song))
                .await;
            return Ok(song);
        }
        let result = crate::qmapi::catalog::song(&self.client.catalog, mid)
            .await
            .and_then(|raw| normalize_qm_song(raw, 1).ok_or(QQMusicError::NotFound));
        match result {
            Ok(song) => {
                self.storage
                    .put_json(&key, "metadata", &song, ENTITY_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                self.account
                    .remember_songs(std::slice::from_ref(&song))
                    .await;
                Ok(song)
            }
            Err(error) => {
                let song = self
                    .storage
                    .get_json::<Song>(&key, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .ok_or(error)?;
                self.account
                    .remember_songs(std::slice::from_ref(&song))
                    .await;
                Ok(song)
            }
        }
    }

    pub async fn album(&self, id: String) -> Result<Album, QQMusicError> {
        let mid = catalog_entity_mid(&id, "qqmusic:album:")?;
        let key = album_cache_key(mid);
        if let Some(album) = self
            .storage
            .get_json::<Album>(&key, false)
            .map_err(|_| QQMusicError::Storage)?
        {
            self.account.remember_songs(&album.tracks).await;
            return Ok(album);
        }
        let result = crate::qmapi::catalog::album(&self.client.catalog, mid)
            .await
            .and_then(|catalog| normalize_qm_album(mid, catalog));
        match result {
            Ok(album) => {
                self.storage
                    .put_json(&key, "metadata", &album, ENTITY_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                self.account.remember_songs(&album.tracks).await;
                Ok(album)
            }
            Err(error) => {
                let album = self
                    .storage
                    .get_json::<Album>(&key, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .ok_or(error)?;
                self.account.remember_songs(&album.tracks).await;
                Ok(album)
            }
        }
    }

    pub async fn artist(&self, id: String) -> Result<Artist, QQMusicError> {
        let mid = catalog_entity_mid(&id, "qqmusic:artist:")?;
        let key = artist_cache_key(mid);
        if let Some(artist) = self
            .storage
            .get_json::<Artist>(&key, false)
            .map_err(|_| QQMusicError::Storage)?
        {
            self.account.remember_songs(&artist.top_songs).await;
            return Ok(artist);
        }
        let result = crate::qmapi::catalog::artist(&self.client.catalog, mid)
            .await
            .and_then(|catalog| normalize_qm_artist(mid, catalog));
        match result {
            Ok(artist) => {
                self.storage
                    .put_json(&key, "metadata", &artist, ENTITY_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                self.account.remember_songs(&artist.top_songs).await;
                Ok(artist)
            }
            Err(error) => {
                let artist = self
                    .storage
                    .get_json::<Artist>(&key, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .ok_or(error)?;
                self.account.remember_songs(&artist.top_songs).await;
                Ok(artist)
            }
        }
    }

    pub async fn artist_catalog(
        &self,
        id: String,
        kind: ArtistCatalogKind,
        page: u32,
        limit: u32,
    ) -> Result<ArtistCatalogPage, QQMusicError> {
        let mid = catalog_entity_mid(&id, "qqmusic:artist:")?;
        let artist_id = entity_id("qqmusic:artist:", mid);
        let page = page.max(1);
        let limit = limit.clamp(1, 30);
        let key = artist_catalog_cache_key(mid, kind, page, limit);
        if let Some(result) = self
            .storage
            .get_json::<ArtistCatalogPage>(&key, false)
            .map_err(|_| QQMusicError::Storage)?
            .filter(|result| artist_catalog_result_matches(result, &artist_id, kind, page))
        {
            self.account
                .remember_songs(artist_catalog_result_songs(&result))
                .await;
            return Ok(result);
        }

        let result = crate::qmapi::catalog::artist_catalog_page(
            &self.client.catalog,
            mid,
            kind,
            page,
            limit,
        )
        .await
        .map(|raw| normalize_qm_artist_catalog_page(mid, page, limit, raw));
        match result {
            Ok(result) => {
                self.storage
                    .put_json(&key, "metadata", &result, METADATA_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                self.account
                    .remember_songs(artist_catalog_result_songs(&result))
                    .await;
                Ok(result)
            }
            Err(error) => {
                let result = self
                    .storage
                    .get_json::<ArtistCatalogPage>(&key, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .filter(|result| artist_catalog_result_matches(result, &artist_id, kind, page))
                    .ok_or(error)?;
                self.account
                    .remember_songs(artist_catalog_result_songs(&result))
                    .await;
                Ok(result)
            }
        }
    }

    pub async fn playlist(&self, id: String) -> Result<Playlist, QQMusicError> {
        let session = self.auth.current_session().await;
        let (key, kind) = playlist_cache_location(session.as_ref(), &id);
        if let Some(playlist) = self
            .storage
            .get_json::<Playlist>(&key, false)
            .map_err(|_| QQMusicError::Storage)?
        {
            self.account.remember_songs(&playlist.tracks).await;
            return Ok(playlist);
        }
        let result = if let Some(top_id) = id.strip_prefix("qqmusic:toplist:") {
            self.client
                .toplist(top_id.parse().map_err(|_| QQMusicError::NotFound)?, 30)
                .await
        } else {
            // 官方 AI 歌单的曲目按账号编排, 必须带登录凭证才和客户端一致.
            let credential = session
                .as_ref()
                .map(QQSession::from)
                .as_ref()
                .map(session_credential)
                .transpose()?;
            self.client
                .playlist(strip_entity_prefix(&id, "qqmusic:playlist:"), credential)
                .await
        };
        match result {
            Ok(playlist) => {
                self.storage
                    .put_json(&key, kind, &playlist, METADATA_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                self.account.remember_songs(&playlist.tracks).await;
                Ok(playlist)
            }
            Err(error) => {
                let playlist = self
                    .storage
                    .get_json::<Playlist>(&key, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .ok_or(error)?;
                self.account.remember_songs(&playlist.tracks).await;
                Ok(playlist)
            }
        }
    }

    fn home_build_finished_since(&self, cache_key: &str, request_started: Instant) -> bool {
        self.home_last_build
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|stamp| {
                stamp.cache_key == cache_key && stamp.completed_at >= request_started
            })
    }

    pub async fn home(&self, refresh: bool) -> Result<HomeFeed, QQMusicError> {
        let request_started = Instant::now();
        let _home_lock = self.home_guard.lock().await;
        // 启动时首页请求可能早于 Core 的账号恢复任务到达. 先等恢复落定,
        // 否则会先按游客构建一遍, 恢复完成后又整页重建.
        self.ensure_account_restored().await;
        let session = self.auth.current_session().await;
        let (cache_key, cache_kind) = home_cache_location(session.as_ref());
        if !refresh {
            if let Some(feed) = self
                .storage
                .get_json::<HomeFeed>(&cache_key, false)
                .map_err(|_| QQMusicError::Storage)?
            {
                tracing::info!(
                    target: "qqmusic",
                    songlists = feed.recommended_songlists.len(),
                    "home feed served from cache"
                );
                self.remember_home_songs(&feed).await;
                return Ok(feed);
            }
        } else if self.home_build_finished_since(&cache_key, request_started) {
            // 等待构建锁期间另一份请求已经完成了同一账号的新鲜构建:
            // 直接复用那份结果, 不把排队的刷新再跑一遍完整网络流程.
            if let Some(feed) = self
                .storage
                .get_json::<HomeFeed>(&cache_key, false)
                .map_err(|_| QQMusicError::Storage)?
            {
                tracing::info!(
                    target: "qqmusic",
                    songlists = feed.recommended_songlists.len(),
                    "home refresh reused a build that finished while waiting"
                );
                self.remember_home_songs(&feed).await;
                return Ok(feed);
            }
        }
        match self.build_home(session).await {
            Ok(feed) => {
                self.storage
                    .put_json(&cache_key, cache_kind, &feed, METADATA_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                *self
                    .home_last_build
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(HomeBuildStamp {
                    cache_key,
                    completed_at: Instant::now(),
                });
                self.remember_home_songs(&feed).await;
                Ok(feed)
            }
            Err(error) => {
                let feed = self
                    .storage
                    .get_json(&cache_key, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .ok_or(error)?;
                self.remember_home_songs(&feed).await;
                Ok(feed)
            }
        }
    }

    pub async fn discover(&self, refresh: bool) -> Result<DiscoverFeed, QQMusicError> {
        if !refresh {
            if let Some(feed) = self
                .storage
                .get_json::<DiscoverFeed>(DISCOVER_CACHE_KEY, false)
                .map_err(|_| QQMusicError::Storage)?
            {
                tracing::info!(
                    target: "qqmusic",
                    charts = feed.charts.len(),
                    "discover feed served from cache"
                );
                return Ok(feed);
            }
        }
        match self.build_discover().await {
            Ok(feed) => {
                self.storage
                    .put_json(DISCOVER_CACHE_KEY, "metadata", &feed, METADATA_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                Ok(feed)
            }
            Err(error) => {
                let feed = self
                    .storage
                    .get_json(DISCOVER_CACHE_KEY, true)
                    .map_err(|_| QQMusicError::Storage)?
                    .ok_or(error)?;
                Ok(feed)
            }
        }
    }

    async fn remember_home_songs(&self, feed: &HomeFeed) {
        self.account
            .remember_songs(
                feed.featured
                    .album
                    .tracks
                    .iter()
                    .chain(
                        feed.recently_played
                            .iter()
                            .flat_map(|collection| match collection {
                                MediaCollection::Album(album) => album.tracks.iter(),
                                MediaCollection::Playlist(playlist) => playlist.tracks.iter(),
                            }),
                    )
                    .chain(
                        feed.made_for_you
                            .iter()
                            .flat_map(|playlist| playlist.tracks.iter()),
                    )
                    .chain(
                        feed.new_releases
                            .iter()
                            .flat_map(|album| album.tracks.iter()),
                    )
                    .chain(
                        feed.guess_songlist
                            .iter()
                            .flat_map(|playlist| playlist.tracks.iter()),
                    )
                    .chain(
                        feed.recommended_songlists
                            .iter()
                            .flat_map(|playlist| playlist.tracks.iter()),
                    )
                    .chain(
                        feed.daily_songlist
                            .iter()
                            .flat_map(|playlist| playlist.tracks.iter()),
                    )
                    .chain(
                        feed.new_song_songlist
                            .iter()
                            .flat_map(|playlist| playlist.tracks.iter()),
                    )
                    .chain(feed.radar_songs.iter()),
            )
            .await;
    }

    async fn build_home(&self, session: Option<SessionRecord>) -> Result<HomeFeed, QQMusicError> {
        let chart = self.client.toplist(DEFAULT_TOPLIST_ID, 18).await?;
        let first = chart.tracks.first().ok_or(QQMusicError::NotFound)?;
        let first_half = chart.tracks.iter().take(9).cloned().collect::<Vec<_>>();
        let second_half = chart.tracks.iter().skip(9).cloned().collect::<Vec<_>>();
        let chart_artwork = chart.artwork.clone();
        let rising = Playlist {
            id: "qqmusic:toplist:62".to_owned(),
            title: "QQ Music Rising Chart".to_owned(),
            description: chart.description.clone(),
            owner: PlaylistOwner {
                id: "qqmusic".to_owned(),
                display_name: "QQ Music".to_owned(),
            },
            artwork: chart_artwork.clone(),
            updated_label: chart.updated_label.clone(),
            tracks: first_half,
        };
        let preview_mix = Playlist {
            id: "qqmusic:generated:preview-mix".to_owned(),
            title: "Current discoveries".to_owned(),
            description: "A live provider selection. Guest playback uses full public streams where available and official previews otherwise.".to_owned(),
            owner: PlaylistOwner {
                id: "qqmusic".to_owned(),
                display_name: "QQ Music".to_owned(),
            },
            artwork: chart_artwork,
            updated_label: "Updated from QQ Music".to_owned(),
            tracks: second_half,
        };

        let mut grouped: BTreeMap<String, (AlbumSummary, Vec<ArtistSummary>, Vec<Song>)> =
            BTreeMap::new();
        for song in &chart.tracks {
            let entry = grouped
                .entry(song.album.id.clone())
                .or_insert_with(|| (song.album.clone(), song.artists.clone(), Vec::new()));
            entry.2.push(song.clone());
        }
        let new_releases = grouped
            .into_values()
            .take(4)
            .map(|(summary, artists, songs)| album_from_songs(&summary, &artists, songs))
            .collect();

        let session = session.map(QQSession::from);
        let session_ref = session.as_ref();
        // 首页各区段彼此独立: 最多三路并发, 既缩短冷启动/手动刷新等待,
        // 又避免把所有请求同时打向 QQ 音乐触发限流.
        let (
            recommended_songlists,
            (radar_title_raw, radar_songs, entry_cards),
            (featured_album, guess_tracks, daily_songlist, new_song_result),
        ) = tokio::join!(
            async {
                match self
                    .client
                    .recommend_songlists(session_ref, HOME_RECOMMENDED_SONGLIST_COUNT)
                    .await
                {
                    Ok(songlists) => songlists,
                    Err(error) => {
                        tracing::warn!(target: "qqmusic", %error, "home recommended songlists failed; leaving the section empty");
                        Vec::new()
                    }
                }
            },
            // 首页“延伸聆听”改用手机端 minister 推荐 (shelf 207, 36 首), 匿名与登录态均可.
            // 该推荐为账号级、无种子歌曲; 标题优先用服务端下发文案 (如“大家都在听”).
            async {
                match self.client.minister_recommend(session_ref, &[]).await {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::warn!(target: "qqmusic", %error, "home minister recommendations failed; leaving the section empty");
                        (None, Vec::new(), Vec::new())
                    }
                }
            },
            async {
                let featured_album = match self.album(first.album.id.clone()).await {
                    Ok(album) => album,
                    Err(_) => album_from_songs(&first.album, &first.artists, vec![first.clone()]),
                };
                let guess_tracks = match self.client.guess_recommend(session_ref, 10).await {
                    Ok(tracks) => tracks,
                    Err(error) => {
                        tracing::warn!(target: "qqmusic", %error, "home guess-you-like failed; falling back to new songs");
                        match self.client.general_newsongs().await {
                            Ok(tracks) => tracks,
                            Err(error) => {
                                tracing::warn!(target: "qqmusic", %error, "home guess-you-like fallback failed; leaving the section empty");
                                Vec::new()
                            }
                        }
                    }
                };
                let daily_songlist = match session_ref {
                    Some(session) => match self.client.daily_songlist(session).await {
                        Ok(playlist) if !playlist.tracks.is_empty() => Some(playlist),
                        Ok(_) => None,
                        Err(error) => {
                            tracing::warn!(target: "qqmusic", %error, "home daily recommendation failed; leaving the section empty");
                            None
                        }
                    },
                    None => None,
                };
                let new_song_result = match self.client.new_song_recommend(session_ref, 30).await {
                    Ok(result) => result,
                    Err(error) => {
                        tracing::debug!(target: "qqmusic", %error, "home new-song card failed; leaving the section out");
                        (None, Vec::new())
                    }
                };
                (
                    featured_album,
                    guess_tracks,
                    daily_songlist,
                    new_song_result,
                )
            }
        );
        let guess_songlist = (!guess_tracks.is_empty()).then(|| {
            let artwork = guess_tracks
                .first()
                .map(|song| song.artwork.clone())
                .unwrap_or_else(|| {
                    artwork_from_provider_url("", "Guess you like", color_for("guess"))
                });
            Playlist {
                id: playlist_id("generated-guess"),
                title: "Guess you like".to_owned(),
                description: "A personalized pick refreshed for you.".to_owned(),
                owner: PlaylistOwner {
                    id: "qqmusic".to_owned(),
                    display_name: "QQ Music".to_owned(),
                },
                artwork,
                updated_label: "Updated for you".to_owned(),
                tracks: guess_tracks,
            }
        });
        // 服务端标题里常带账号昵称(问候语), 清洗掉昵称后才适合当栏目标题.
        let account_nickname = self.auth.current_account_nickname().await;
        let radar_title = radar_title_raw
            .as_deref()
            .and_then(|title| home_radar_heading(title, account_nickname.as_deref()));
        let radar_based_on_song: Option<String> = None;
        let (new_song_disstid, new_song_tracks) = new_song_result;
        let new_song_songlist = (!new_song_tracks.is_empty()).then(|| {
            let artwork = new_song_tracks
                .first()
                .map(|song| song.artwork.clone())
                .unwrap_or_else(|| {
                    artwork_from_provider_url("", "New songs", color_for("newsong"))
                });
            let id = new_song_disstid
                .map(|disstid| playlist_id(&disstid.to_string()))
                .unwrap_or_else(|| playlist_id("new-song-recommend"));
            Playlist {
                id,
                title: "New songs".to_owned(),
                description: "Fresh releases selected for you.".to_owned(),
                owner: PlaylistOwner {
                    id: "qqmusic".to_owned(),
                    display_name: "QQ Music".to_owned(),
                },
                artwork,
                updated_label: "Updated for you".to_owned(),
                tracks: new_song_tracks,
            }
        });

        // 第一排的入口卡: 官方 feed 会在这一排混装“猜你喜欢/每日30首/新歌推荐/百万收藏/
        // 歌手漫游”和一堆游戏活动位. 我们只收能打开的官方歌单, 并去掉已经单独成卡的
        // 每日30首与新歌推荐, 剩下的作为同排的补充卡片.
        let mut already_shown: Vec<String> = Vec::new();
        if let Some(daily) = daily_songlist.as_ref() {
            already_shown.push(daily.id.clone());
        }
        if let Some(new_song) = new_song_songlist.as_ref() {
            already_shown.push(new_song.id.clone());
        }
        let mut home_shortcuts = discovery::shortcut_cards(entry_cards, &already_shown);
        let shortcut_credential = session_ref.map(session_credential).transpose()?;
        self.fill_shortcut_previews(&mut home_shortcuts, shortcut_credential)
            .await;

        tracing::info!(
            target: "qqmusic",
            guess = guess_songlist.as_ref().map(|p| p.tracks.len()).unwrap_or(0),
            shortcuts = home_shortcuts.len(),
            songlists = recommended_songlists.len(),
            daily = daily_songlist.as_ref().map(|p| p.tracks.len()).unwrap_or(0),
            new_songs = new_song_songlist.as_ref().map(|p| p.tracks.len()).unwrap_or(0),
            radar = radar_songs.len(),
            radar_title = ?radar_title,
            radar_based_on = ?radar_based_on_song,
            "home feed built with personalized sections"
        );
        Ok(HomeFeed {
            featured: FeaturedRelease {
                eyebrow: "LIVE FROM QQ MUSIC".to_owned(),
                album: featured_album,
            },
            recently_played: vec![MediaCollection::Playlist(rising.clone())],
            made_for_you: vec![rising, preview_mix],
            new_releases,
            guess_songlist,
            recommended_songlists,
            daily_songlist,
            new_song_songlist,
            home_shortcuts,
            radar_based_on_song,
            radar_title,
            radar_songs,
        })
    }

    /// 给首页入口卡补一首首曲预览 (惰性: 只取第一首用于底部歌名, 播放仍会拉整张歌单).
    ///
    /// 预览必须和歌单详情用同一份凭证, 否则卡上的歌名会和点进去的曲目对不上 (官方 AI
    /// 歌单的曲目按账号下发).
    async fn fill_shortcut_previews(
        &self,
        shortcuts: &mut [Playlist],
        credential: Option<qqmusic_api::Credential>,
    ) {
        // 入口卡最多 4 张, 两张一组并发补预览, 控制瞬时请求数.
        for chunk in shortcuts.chunks_mut(2) {
            match chunk {
                [first, second] => {
                    let (first_tracks, second_tracks) = tokio::join!(
                        self.shortcut_preview(first, credential.as_ref()),
                        self.shortcut_preview(second, credential.as_ref()),
                    );
                    if let Some(tracks) = first_tracks {
                        first.tracks = tracks;
                    }
                    if let Some(tracks) = second_tracks {
                        second.tracks = tracks;
                    }
                }
                [single] => {
                    if let Some(tracks) = self.shortcut_preview(single, credential.as_ref()).await {
                        single.tracks = tracks;
                    }
                }
                _ => {}
            }
        }
    }

    async fn shortcut_preview(
        &self,
        playlist: &Playlist,
        credential: Option<&qqmusic_api::Credential>,
    ) -> Option<Vec<Song>> {
        let diss_id = playlist.id.strip_prefix("qqmusic:playlist:")?;
        self.client
            .playlist_preview(diss_id, 1, credential.cloned())
            .await
            .ok()
    }

    async fn build_discover(&self) -> Result<DiscoverFeed, QQMusicError> {
        let mut charts = Vec::with_capacity(DISCOVER_TOPLIST_IDS.len());
        for top_id in DISCOVER_TOPLIST_IDS {
            match self.client.toplist(top_id, 10).await {
                Ok(chart) => charts.push(chart),
                Err(error) => {
                    tracing::warn!(target: "qqmusic", %error, top_id, "discover toplist failed; skipping chart");
                }
            }
        }

        let new_song_tracks = match self.client.general_newsongs().await {
            Ok(tracks) => tracks,
            Err(error) => {
                tracing::warn!(target: "qqmusic", %error, "discover new songs failed; leaving the section empty");
                Vec::new()
            }
        };
        let new_songs = (!new_song_tracks.is_empty()).then(|| {
            let artwork = new_song_tracks
                .first()
                .map(|song| song.artwork.clone())
                .unwrap_or_else(|| {
                    artwork_from_provider_url("", "New songs", color_for("newsong"))
                });
            Playlist {
                id: playlist_id("new-song-recommend"),
                title: "New songs".to_owned(),
                description: "Fresh releases from across QQ Music.".to_owned(),
                owner: PlaylistOwner {
                    id: "qqmusic".to_owned(),
                    display_name: "QQ Music".to_owned(),
                },
                artwork,
                updated_label: "Updated for you".to_owned(),
                tracks: new_song_tracks,
            }
        });

        let mut new_albums = Vec::new();
        if let Some(new_song_chart) = charts.iter().find(|chart| chart.id == "qqmusic:toplist:27") {
            let mut grouped: BTreeMap<String, (AlbumSummary, Vec<ArtistSummary>, Vec<Song>)> =
                BTreeMap::new();
            for song in &new_song_chart.tracks {
                let entry = grouped
                    .entry(song.album.id.clone())
                    .or_insert_with(|| (song.album.clone(), song.artists.clone(), Vec::new()));
                entry.2.push(song.clone());
            }
            new_albums = grouped
                .into_values()
                .take(8)
                .map(|(summary, artists, songs)| album_from_songs(&summary, &artists, songs))
                .collect();
        }

        let popular_songlists = match self.client.general_songlists(12).await {
            Ok(songlists) => songlists,
            Err(error) => {
                tracing::warn!(target: "qqmusic", %error, "discover popular songlists failed; leaving the section empty");
                Vec::new()
            }
        };

        let categories = match self.client.categories().await {
            Ok(categories) => categories,
            Err(error) => {
                tracing::warn!(target: "qqmusic", %error, "discover categories failed; leaving the section empty");
                Vec::new()
            }
        };
        let podcasts = match self.client.podcasts().await {
            Ok(podcasts) => podcasts,
            Err(error) => {
                tracing::warn!(target: "qqmusic", %error, "discover podcasts failed; leaving the section empty");
                Vec::new()
            }
        };
        let new_mvs = match self.client.new_mvs().await {
            Ok(mvs) => mvs,
            Err(error) => {
                tracing::warn!(target: "qqmusic", %error, "discover new MVs failed; leaving the section empty");
                Vec::new()
            }
        };
        let featured = match self.client.featured_cards().await {
            Ok(cards) => cards,
            Err(error) => {
                tracing::warn!(target: "qqmusic", %error, "discover featured cards failed; leaving the section empty");
                Vec::new()
            }
        };

        tracing::info!(
            target: "qqmusic",
            charts = charts.len(),
            new_songs = new_songs.as_ref().map(|p| p.tracks.len()).unwrap_or(0),
            new_albums = new_albums.len(),
            songlists = popular_songlists.len(),
            categories = categories.len(),
            podcasts = podcasts.len(),
            new_mvs = new_mvs.len(),
            featured = featured.len(),
            "discover feed built"
        );
        Ok(DiscoverFeed {
            charts,
            new_songs,
            new_albums,
            popular_songlists,
            categories,
            podcasts,
            new_mvs,
            featured,
        })
    }

    pub async fn area(&self, enc_area: String) -> Result<AreaFeed, QQMusicError> {
        self.client.area_home(&enc_area).await
    }

    pub fn library(&self) -> LibrarySnapshot {
        LibrarySnapshot::default()
    }

    pub(crate) async fn song_comments(
        &self,
        request: yaqmc_provider_api::SongCommentsRequest,
    ) -> Result<yaqmc_provider_api::SongCommentsPage, QQMusicError> {
        self.song_comments_with_cancellation(request, tokio_util::sync::CancellationToken::new())
            .await
    }

    pub(crate) async fn song_comments_with_cancellation(
        &self,
        request: yaqmc_provider_api::SongCommentsRequest,
        cancellation: tokio_util::sync::CancellationToken,
    ) -> Result<yaqmc_provider_api::SongCommentsPage, QQMusicError> {
        request
            .validate()
            .map_err(|_| QQMusicError::InvalidRequest)?;
        let generation = self.account_generation();
        let song = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            song = self.song(request.song_id.clone()) => song?,
        };
        let song_id = song
            .provider
            .as_ref()
            .and_then(|reference| reference.numeric_id)
            .and_then(|id| i64::try_from(id).ok())
            .filter(|id| *id > 0)
            .ok_or(QQMusicError::NotFound)?;
        let session = self.auth.current_session().await;
        let credential = session
            .as_ref()
            .and_then(|session| crate::qmapi::credential::credential_from_session(session).ok());
        let result = crate::qmapi::comments::song_comments_with_cancellation(
            &self.client.catalog,
            song_id,
            &request,
            credential.as_ref(),
            cancellation,
        )
        .await?;
        if generation != self.account_generation() {
            return Err(QQMusicError::Cancelled);
        }
        Ok(result)
    }

    pub(crate) async fn create_song_comment(
        &self,
        request: yaqmc_provider_api::CreateSongCommentRequest,
    ) -> Result<yaqmc_provider_api::CreatedSongComment, QQMusicError> {
        request
            .validate()
            .map_err(|_| QQMusicError::InvalidRequest)?;
        let generation = self.account_generation();
        let context = self.auth.capture_account_context().await?;
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let song = self.song(request.song_id.clone()).await?;
        let song_id = song
            .provider
            .as_ref()
            .and_then(|reference| reference.numeric_id)
            .and_then(|id| i64::try_from(id).ok())
            .filter(|id| *id > 0)
            .ok_or(QQMusicError::NotFound)?;
        let response = crate::qmapi::comments::create_song_comment(
            &self.client.catalog,
            song_id,
            &request,
            &credential,
        )
        .await?;
        self.auth.ensure_current(&context.epoch).await?;
        if generation != self.account_generation() {
            return Err(QQMusicError::Cancelled);
        }
        if !response.succeeded() {
            let detail = if response.msg.trim().is_empty() {
                format!("comment rejected (code {})", response.sub_code)
            } else {
                response.msg.clone()
            };
            return Err(QQMusicError::CommentRejected(detail));
        }
        Ok(yaqmc_provider_api::CreatedSongComment {
            id: response.comment_id,
        })
    }

    pub(crate) async fn set_song_comment_liked(
        &self,
        request: yaqmc_provider_api::SetSongCommentLikedRequest,
    ) -> Result<yaqmc_provider_api::SongCommentLikeState, QQMusicError> {
        request
            .validate()
            .map_err(|_| QQMusicError::InvalidRequest)?;
        let context = self.auth.capture_account_context().await?;
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let response = crate::qmapi::comments::set_song_comment_liked(
            &self.client.catalog,
            &request,
            &credential,
        )
        .await?;
        self.auth.ensure_current(&context.epoch).await?;
        if !response.succeeded() {
            let detail = if response.msg.trim().is_empty() {
                format!("like request rejected (code {})", response.sub_code)
            } else {
                response.msg.clone()
            };
            return Err(QQMusicError::CommentRejected(detail));
        }
        Ok(yaqmc_provider_api::SongCommentLikeState {
            comment_id: request.comment_id,
            liked: request.liked,
        })
    }

    pub(crate) async fn song_danmaku(
        &self,
        request: yaqmc_provider_api::SongDanmakuRequest,
    ) -> Result<yaqmc_provider_api::SongDanmakuWindow, QQMusicError> {
        self.song_danmaku_with_cancellation(request, tokio_util::sync::CancellationToken::new())
            .await
    }

    pub(crate) async fn song_danmaku_with_cancellation(
        &self,
        mut request: yaqmc_provider_api::SongDanmakuRequest,
        cancellation: tokio_util::sync::CancellationToken,
    ) -> Result<yaqmc_provider_api::SongDanmakuWindow, QQMusicError> {
        request
            .validate()
            .map_err(|_| QQMusicError::InvalidRequest)?;
        let mid = catalog_entity_mid(&request.song_id, "qqmusic:track:")?;
        request.song_id = mid.to_owned();
        let generation = self.account_generation();
        let result = crate::qmapi::danmaku::song_danmaku_with_cancellation(
            &self.client.catalog,
            &request,
            cancellation,
        )
        .await?;
        if generation != self.account_generation() {
            return Err(QQMusicError::Cancelled);
        }
        Ok(result)
    }

    pub async fn lyrics(&self, song_id: String) -> Result<Option<LyricDocument>, QQMusicError> {
        let mid = strip_entity_prefix(&song_id, "qqmusic:track:");
        // Include the normalized-document schema/parser revision so fixes do not
        // leave already-cached lyric documents permanently malformed.
        let key = format!("qqmusic:lyrics:v7:{mid}");
        if let Some(document) = self
            .storage
            .get_json(&key, false)
            .map_err(|_| QQMusicError::Storage)?
        {
            return Ok(document);
        }
        match self.client.lyrics(mid).await {
            Ok(document) => {
                self.storage
                    .put_json(&key, "lyrics", &document, LYRIC_TTL_MS)
                    .map_err(|_| QQMusicError::Storage)?;
                Ok(document)
            }
            Err(error) => self
                .storage
                .get_json(&key, true)
                .map_err(|_| QQMusicError::Storage)?
                .ok_or(error),
        }
    }

    pub(crate) async fn guess_recommendation_page(
        &self,
        limit: u32,
        offset: u32,
        seed_song_ids: &[u64],
    ) -> Result<Vec<Song>, QQMusicError> {
        let session = self.auth.current_session().await.map(QQSession::from);
        self.client
            .guess_recommend_page(session.as_ref(), limit.clamp(1, 30), offset, seed_song_ids)
            .await
    }

    pub(crate) async fn radar_next_with_context(
        &self,
        page: u32,
        limit: u32,
        entrance_ids: &[u64],
    ) -> Result<Vec<Song>, QQMusicError> {
        let session = self
            .auth
            .current_session()
            .await
            .map(QQSession::from)
            .ok_or(QQMusicError::AuthenticationExpired)?;
        let mut songs = self
            .client
            .radar_recommend_page(&session, page.max(1), entrance_ids)
            .await?;
        songs.truncate(limit.clamp(1, 30) as usize);
        Ok(songs)
    }

    pub async fn artwork_data_uri(&self, url: String) -> Result<String, QQMusicError> {
        if !is_allowed_artwork_url(&url) {
            return Err(QQMusicError::MalformedResponse);
        }
        self.storage
            .artwork_data_uri(
                &crate::qmapi::artwork::QmapiArtworkFetcher(&self.client.catalog),
                &url,
            )
            .await
            .map_err(|_| QQMusicError::Storage)
    }

    pub fn cache_stats(&self) -> Result<CacheStats, QQMusicError> {
        self.storage.stats().map_err(|_| QQMusicError::Storage)
    }

    pub fn clear_cache(&self) -> Result<CacheStats, QQMusicError> {
        self.storage.clear().map_err(|_| QQMusicError::Storage)
    }

    async fn playback_context(
        &self,
    ) -> Result<(Option<QQSession>, AccountEntitlement, PlaybackEpochGuard), QQMusicError> {
        if self.auth.current_session().await.is_none() {
            return Ok((
                None,
                AccountEntitlement {
                    tier: EntitlementTier::Free,
                    membership: MembershipState::Inactive,
                    expires_at_ms: None,
                    secondary_entitlements: Vec::new(),
                    permitted_qualities: vec![AudioQuality::Standard],
                    observed_maximum_quality: Some(AudioQuality::Standard),
                    restrictions: Vec::new(),
                },
                PlaybackEpochGuard::unrestricted(),
            ));
        }
        let context = self.auth.capture_account_context().await?;
        let guard = PlaybackEpochGuard::account_bound(
            context.epoch.playback_epoch(),
            context.cancellation,
            self.auth.playback_epoch_clock(),
        );
        guard.validate().map_err(|_| QQMusicError::Cancelled)?;
        Ok((
            Some(QQSession::from(context.session)),
            context.entitlement,
            guard,
        ))
    }
}

#[async_trait]
impl PlaybackSourceResolver for QQMusicService {
    async fn resolve(&self, song: &Song) -> Result<ResolvedPlaybackSource, PlaybackSourceError> {
        if song
            .provider
            .as_ref()
            .map(|provider| provider.provider_id.as_str())
            == Some("qqmusic")
        {
            let provider = song
                .provider
                .as_ref()
                .ok_or(PlaybackSourceError::TrackUnavailable)?;
            let quality = self.playback_quality_for(&provider.track_id).await;
            let (session, entitlement, epoch_guard) = self
                .playback_context()
                .await
                .map_err(map_provider_source_error)?;
            let source = self
                .client
                .resolve_source(
                    song,
                    quality,
                    session.as_ref(),
                    &entitlement,
                    epoch_guard,
                    None,
                )
                .await;
            if matches!(&source, Err(QQMusicError::AuthenticationExpired)) {
                self.session_invalid.store(true, Ordering::Release);
            }
            let source = source.map_err(map_provider_source_error)?;
            if let Some(provider) = &song.provider {
                let _ = self.storage.record_playback_snapshot_for_profile(
                    &self.profile,
                    &provider.track_id,
                    song,
                );
            }
            return Ok(source);
        }

        let _guard = self.fixture_guard.lock().await;
        tokio::fs::create_dir_all(&self.fixture_root)
            .await
            .map_err(|_| PlaybackSourceError::CacheFailure)?;
        let duration_ms = song.duration_ms.max(1_000);
        let path = self
            .fixture_root
            .join(format!("{}-{duration_ms}.wav", stable_component(&song.id)));
        if !path.is_file() {
            let output = path.clone();
            let seed = song.id.bytes().fold(0_u32, |value, byte| {
                value.wrapping_mul(31).wrapping_add(u32::from(byte))
            });
            tokio::task::spawn_blocking(move || {
                write_fixture_wav(&output, Duration::from_millis(duration_ms), seed)
            })
            .await
            .map_err(|_| PlaybackSourceError::CacheFailure)?
            .map_err(|_| PlaybackSourceError::CacheFailure)?;
        }
        Ok(ResolvedPlaybackSource {
            cache_key: format!("fixture:{}:{duration_ms}", song.id),
            location: PlaybackLocation::Local(path),
            format: AudioFormat::Wav,
            mime_type: Some("audio/wav".to_owned()),
            quality_label: "fixture-pcm".to_owned(),
            bitrate_kbps: Some(256),
            sample_rate_hz: Some(16_000),
            bit_depth: Some(16),
            content_length: None,
            supports_range: true,
            expires_at_ms: None,
            timeline_offset_ms: 0,
            timeline_end_ms: Some(duration_ms),
            is_preview: false,
            selection: PlaybackSourceSelection {
                requested_quality: AudioQualityPreference::Automatic,
                resolved_quality: song.quality,
                fallback_reason: None,
                preview: false,
                quality_capabilities: Vec::new(),
            },
            epoch_guard: PlaybackEpochGuard::unrestricted(),
        })
    }

    async fn resolve_unavailable_fallback(
        &self,
        song: &Song,
        failed: &PlaybackSourceSelection,
    ) -> Result<ResolvedPlaybackSource, PlaybackSourceError> {
        let preferred =
            unavailable_fallback_preference(failed).ok_or(PlaybackSourceError::UrlExpired)?;
        let provider = song
            .provider
            .as_ref()
            .filter(|provider| provider.provider_id == "qqmusic")
            .ok_or(PlaybackSourceError::TrackUnavailable)?;
        let (session, entitlement, epoch_guard) = self
            .playback_context()
            .await
            .map_err(map_provider_source_error)?;
        let source = self
            .client
            .resolve_source(
                song,
                preferred,
                session.as_ref(),
                &entitlement,
                epoch_guard,
                Some(failed),
            )
            .await;
        if matches!(&source, Err(QQMusicError::AuthenticationExpired)) {
            self.session_invalid.store(true, Ordering::Release);
        }
        let mut source = source.map_err(map_provider_source_error)?;
        source.selection.requested_quality = AudioQualityPreference::Automatic;
        if !source.selection.preview {
            source.selection.fallback_reason = Some(PlaybackFallbackReason::SourceUnavailable);
        }
        for capability in &mut source.selection.quality_capabilities {
            if capability.quality == failed.resolved_quality {
                capability.resource = yaqmc_provider_api::ResourceCapabilityState::Unavailable;
                capability.playable = false;
            }
        }
        let _ = self.storage.record_playback_snapshot_for_profile(
            &self.profile,
            &provider.track_id,
            song,
        );
        Ok(source)
    }

    async fn resolve_client_fallback(
        &self,
        song: &Song,
        failed: &PlaybackSourceSelection,
    ) -> Result<ResolvedPlaybackSource, PlaybackSourceError> {
        if failed.requested_quality != AudioQualityPreference::Automatic
            || !matches!(
                failed.resolved_quality,
                AudioQuality::Lossless | AudioQuality::HiRes | AudioQuality::Master
            )
            || song
                .provider
                .as_ref()
                .map(|provider| provider.provider_id.as_str())
                != Some("qqmusic")
        {
            return Err(PlaybackSourceError::DecoderUnsupported);
        }

        let provider = song
            .provider
            .as_ref()
            .ok_or(PlaybackSourceError::TrackUnavailable)?;
        let (session, entitlement, epoch_guard) = self
            .playback_context()
            .await
            .map_err(map_provider_source_error)?;
        let source = self
            .client
            .resolve_source(
                song,
                AudioQualityPreference::High,
                session.as_ref(),
                &entitlement,
                epoch_guard,
                Some(failed),
            )
            .await;
        if matches!(&source, Err(QQMusicError::AuthenticationExpired)) {
            self.session_invalid.store(true, Ordering::Release);
        }
        let mut source = source.map_err(map_provider_source_error)?;
        source.selection.requested_quality = AudioQualityPreference::Automatic;
        source.selection.fallback_reason = Some(PlaybackFallbackReason::ClientUnsupported);
        if let Some(capability) = source
            .selection
            .quality_capabilities
            .iter_mut()
            .find(|capability| capability.quality == failed.resolved_quality)
        {
            capability.client = ClientCapabilityState::Unsupported;
            capability.playable = false;
        }
        let _ = self.storage.record_playback_snapshot_for_profile(
            &self.profile,
            &provider.track_id,
            song,
        );
        Ok(source)
    }
}

fn unavailable_fallback_preference(
    failed: &PlaybackSourceSelection,
) -> Option<AudioQualityPreference> {
    if failed.requested_quality != AudioQualityPreference::Automatic || failed.preview {
        return None;
    }
    match failed.resolved_quality {
        AudioQuality::Master => Some(AudioQualityPreference::HiRes),
        AudioQuality::HiRes => Some(AudioQualityPreference::Lossless),
        AudioQuality::Lossless => Some(AudioQualityPreference::High),
        AudioQuality::High => Some(AudioQualityPreference::Standard),
        AudioQuality::Standard => None,
    }
}

fn map_provider_source_error(error: QQMusicError) -> PlaybackSourceError {
    match error {
        QQMusicError::Offline | QQMusicError::Timeout | QQMusicError::RateLimited => {
            PlaybackSourceError::Network
        }
        QQMusicError::AuthenticationExpired
        | QQMusicError::AuthorizationRejected
        | QQMusicError::VerificationCodeInvalid
        | QQMusicError::DeviceLimit => PlaybackSourceError::AuthenticationExpired,
        QQMusicError::EntitlementUnavailable => PlaybackSourceError::EntitlementInsufficient,
        QQMusicError::EntitlementUnknown => PlaybackSourceError::EntitlementUnknown,
        QQMusicError::ClientUnsupported => PlaybackSourceError::DecoderUnsupported,
        QQMusicError::NotFound => PlaybackSourceError::TrackUnavailable,
        QQMusicError::Unavailable => PlaybackSourceError::TrackUnavailable,
        QQMusicError::SchemaChanged
        | QQMusicError::MalformedResponse
        | QQMusicError::CommentRejected(_)
        | QQMusicError::InvalidRequest
        | QQMusicError::InvalidPlaylistIdentifier
        | QQMusicError::UnsupportedAccountCollection
        | QQMusicError::UnsupportedOperation
        | QQMusicError::Protocol
        | QQMusicError::OutcomeUnknown
        | QQMusicError::MutationInProgress
        | QQMusicError::Storage => PlaybackSourceError::UrlUnavailable,
        QQMusicError::Cancelled => PlaybackSourceError::Cancelled,
    }
}

#[derive(Clone)]
struct QQMusicClient {
    http: Client,
    catalog: qqmusic_api::Client,
    /// 未登录时的歌单详情客户端 (Android 档案 `ct=11`).
    ///
    /// 官方 AI 歌单 (首页入口卡 `211111` 百万收藏、`211192` 歌手漫游, 以及 `211207`
    /// 新歌推荐) 的曲目由服务端**按账号**即时编排: 不带凭证的 Web 档案请求会被
    /// `code=80120` 拒绝, 不带凭证的 Android 档案请求虽然能拿到曲目, 但那是一套与账号
    /// 无关的替身清单 —— 「百万收藏」点进去看到的歌和客户端里的完全不同. 所以登录后
    /// 必须带凭证请求 (见 `songlist_client`), 这个匿名客户端只用于未登录会话.
    songlist_catalog: qqmusic_api::Client,
    /// 登录态歌单请求 (Web 档案 + 会话凭证) 复用的 transport, 便于测试注入.
    songlist_transport: Arc<dyn qqmusic_api::ApiTransport>,
    /// Short-lived playback vkeys for opt-in listening reports, keyed by track id.
    play_report_vkeys: Arc<std::sync::Mutex<HashMap<String, (String, u64)>>>,
}

impl QQMusicClient {
    fn new() -> Result<Self, QQMusicError> {
        #[cfg(test)]
        let _proxy_environment_lock = transport::proxy_environment_lock();
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            // This client also streams MV responses. A total-request timeout
            // would cancel a healthy video after the first bytes, so time out
            // stalled reads while allowing a long-lived media body.
            .read_timeout(Duration::from_secs(30))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .build()
            .map_err(|_| QQMusicError::Offline)?;
        let catalog = crate::qmapi::qmapi_client().map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let songlist_catalog =
            crate::qmapi::qmapi_client_with(None, Some(qqmusic_api::Platform::Android))
                .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let songlist_transport =
            crate::qmapi::transport::qmapi_transport(qqmusic_api::TransportConfig::default())
                .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        Ok(Self {
            http,
            catalog,
            songlist_catalog,
            songlist_transport,
            play_report_vkeys: Arc::new(std::sync::Mutex::new(HashMap::new())),
        })
    }

    #[cfg(test)]
    async fn search(
        &self,
        query: &str,
        kind: CatalogSearchKind,
        page: u32,
        limit: u32,
    ) -> Result<SearchResult, QQMusicError> {
        Self::search_with_catalog(
            &self.catalog,
            query,
            kind,
            page,
            limit,
            CancellationToken::new(),
        )
        .await
    }

    async fn search_with_credential(
        &self,
        query: &str,
        kind: CatalogSearchKind,
        page: u32,
        limit: u32,
        credential: Option<qqmusic_api::Credential>,
        cancellation: CancellationToken,
    ) -> Result<SearchResult, QQMusicError> {
        let authenticated_catalog = credential
            .map(|credential| {
                crate::qmapi::qmapi_client_with(Some(credential), Some(qqmusic_api::Platform::Web))
                    .map_err(crate::qmapi::cgi::map_qmapi_error)
            })
            .transpose()?;
        Self::search_with_catalog(
            authenticated_catalog.as_ref().unwrap_or(&self.catalog),
            query,
            kind,
            page,
            limit,
            cancellation,
        )
        .await
    }

    async fn search_with_catalog(
        catalog: &qqmusic_api::Client,
        query: &str,
        kind: CatalogSearchKind,
        page: u32,
        limit: u32,
        cancellation: CancellationToken,
    ) -> Result<SearchResult, QQMusicError> {
        let mut rate_limit_retried = false;
        loop {
            let request = async {
                if kind == CatalogSearchKind::Playlist {
                    let response =
                        crate::qmapi::catalog::playlist_search(catalog, query, page, limit).await?;
                    return Ok(SearchResult::Playlist {
                        query: query.to_owned(),
                        page,
                        has_more: search_has_more(response.total, page, limit),
                        items: response
                            .items
                            .into_iter()
                            .filter_map(normalize_qm_playlist_preview)
                            .collect(),
                    });
                }

                let search_type = match kind {
                    CatalogSearchKind::Song => qqmusic_api::SearchType::Song,
                    CatalogSearchKind::Artist => qqmusic_api::SearchType::Singer,
                    CatalogSearchKind::Album => qqmusic_api::SearchType::Album,
                    CatalogSearchKind::Mv => qqmusic_api::SearchType::Mv,
                    CatalogSearchKind::Playlist => unreachable!("playlist search returns above"),
                };
                let response = catalog
                    .search
                    .search_by_type(
                        query,
                        search_type,
                        i64::from(limit),
                        i64::from(page),
                        &[],
                        None,
                        true,
                    )
                    .await
                    .map_err(crate::qmapi::cgi::map_qmapi_error)?;
                let has_more = search_has_more(response.total_num, page, limit);
                match kind {
                    CatalogSearchKind::Song => Ok(SearchResult::Song {
                        query: query.to_owned(),
                        page,
                        has_more,
                        items: response
                            .song
                            .into_iter()
                            .filter_map(|item| {
                                let is_original = item.tag == SEARCH_SONG_TAG_ORIGINAL;
                                normalize_qm_song(item.base, 1).map(|mut song| {
                                    song.is_original = is_original;
                                    song
                                })
                            })
                            .collect(),
                    }),
                    CatalogSearchKind::Artist => Ok(SearchResult::Artist {
                        query: query.to_owned(),
                        page,
                        has_more,
                        items: response
                            .singer
                            .into_iter()
                            .filter_map(normalize_qm_artist_preview)
                            .collect(),
                    }),
                    CatalogSearchKind::Album => Ok(SearchResult::Album {
                        query: query.to_owned(),
                        page,
                        has_more,
                        items: response
                            .album
                            .into_iter()
                            .filter_map(normalize_qm_album_preview)
                            .collect(),
                    }),
                    CatalogSearchKind::Mv => Ok(SearchResult::Mv {
                        query: query.to_owned(),
                        page,
                        has_more,
                        items: response
                            .mv
                            .into_iter()
                            .filter_map(normalize_qm_mv_preview)
                            .collect(),
                    }),
                    CatalogSearchKind::Playlist => {
                        unreachable!("playlist search returns above")
                    }
                }
            };
            let result = tokio::select! {
                biased;
                _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
                result = request => result,
            };
            match result {
                Err(QQMusicError::RateLimited) if !rate_limit_retried => {
                    rate_limit_retried = true;
                    tracing::debug!(
                        target: "qqmusic.search",
                        kind = kind.as_str(),
                        page,
                        "QQ Music rate-limited search; retrying once after backoff"
                    );
                    tokio::select! {
                        biased;
                        _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
                        _ = tokio::time::sleep(SEARCH_RATE_LIMIT_RETRY_DELAY) => {}
                    }
                }
                result => return result,
            }
        }
    }

    /// 歌单详情用的目录客户端.
    ///
    /// 登录后走带凭证的 Web 档案请求 (与 `daily_songlist`/`new_song_recommend` 一致):
    /// 官方 AI 歌单的曲目按账号编排, 匿名请求只能拿到一套替身清单, Web 档案甚至直接回
    /// `80120`. 未登录时退回匿名的 Android 档案客户端 (`songlist_catalog`), 让公开歌单
    /// 至少能打开.
    fn songlist_client(
        &self,
        credential: Option<qqmusic_api::Credential>,
    ) -> Result<qqmusic_api::Client, QQMusicError> {
        match credential {
            Some(credential) => Ok(qqmusic_api::Client::new_with_transport(
                Some(credential),
                Some(qqmusic_api::Platform::Web),
                self.songlist_transport.clone(),
            )),
            None => Ok(self.songlist_catalog.clone()),
        }
    }

    async fn playlist(
        &self,
        diss_id: &str,
        credential: Option<qqmusic_api::Credential>,
    ) -> Result<Playlist, QQMusicError> {
        let songlist_id = diss_id
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or(QQMusicError::InvalidRequest)?;
        let client = self.songlist_client(credential)?;
        let response = crate::qmapi::catalog::songlist(&client, songlist_id).await?;
        normalize_qm_songlist(response, songlist_id)
    }

    /// 只取首页入口卡的首曲做预览 (只请求第一页, 不翻页), 用于卡片底部的歌名展示.
    /// 真正播放时会重新拉整张歌单, 所以这里只取一首.
    async fn playlist_preview(
        &self,
        diss_id: &str,
        limit: i64,
        credential: Option<qqmusic_api::Credential>,
    ) -> Result<Vec<Song>, QQMusicError> {
        let songlist_id = diss_id
            .parse::<i64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or(QQMusicError::InvalidRequest)?;
        let client = self.songlist_client(credential)?;
        let response = client
            .songlist
            .get_detail(songlist_id, 0, limit.max(1), 1, false, true, true)
            .await
            .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let playlist = normalize_qm_songlist(response, songlist_id)?;
        Ok(playlist
            .tracks
            .into_iter()
            .take(usize::try_from(limit.max(0)).unwrap_or(0))
            .collect())
    }

    async fn recommend_songlists(
        &self,
        session: Option<&QQSession>,
        limit: u32,
    ) -> Result<Vec<Playlist>, QQMusicError> {
        match session {
            Some(session) => {
                let personalized = self.personalized_songlists(session, limit).await?;
                if !personalized.is_empty() {
                    return Ok(personalized);
                }
                tracing::debug!(
                    target: "qqmusic",
                    "personalized recommend feed yielded no songlists; falling back to general songlists"
                );
                self.general_songlists(limit).await
            }
            None => self.general_songlists(limit).await,
        }
    }

    async fn personalized_songlists(
        &self,
        session: &QQSession,
        limit: u32,
    ) -> Result<Vec<Playlist>, QQMusicError> {
        let credential = crate::qmapi::credential::credential_from_uin_and_cookie(
            &session.uin,
            &session.cookie_header,
            None,
            unix_timestamp_ms().saturating_add(FALLBACK_SESSION_LIFETIME_MS),
        )?;
        let mut playlists: Vec<Playlist> = Vec::new();
        let mut seen_playlist_ids: HashSet<String> = HashSet::new();
        let mut v_cache: Vec<String> = Vec::new();
        let mut seen_shelves = 0_u32;
        for page in 1..=5 {
            let shelves = match crate::qmapi::recommend::web_home_feed(
                &self.catalog,
                &credential,
                page,
                seen_shelves,
                &v_cache,
            )
            .await
            {
                Ok(shelves) => shelves,
                Err(error) => {
                    tracing::warn!(
                        target: "qqmusic",
                        %error,
                        page,
                        "home personalized feed failed; breaking early to allow fallback"
                    );
                    break;
                }
            };
            if shelves.is_empty() {
                break;
            }
            let before_playlists = playlists.len();
            for shelf in &shelves {
                if let Some(shelf_id) = shelf.id.map(|id| id.to_string()) {
                    if !v_cache.contains(&shelf_id) {
                        v_cache.push(shelf_id);
                    }
                }
                // 账号自有的 shelf (最近常听) 与功能入口 shelf 都不是推荐位, 必须跳过,
                // 否则用户自己的歌单会被当成“推荐歌单”排在前面.
                if !shelf
                    .id
                    .is_some_and(|id| RECOMMENDED_SONGLIST_SHELF_IDS.contains(&id))
                {
                    continue;
                }
                for card in &shelf.cards {
                    if !matches!(
                        card.kind,
                        qqmusic_api::models::discovery::FeedCardKind::Playlist
                    ) {
                        continue;
                    }
                    if card.title.contains("每日30首") || card.title.contains("每日精选") {
                        continue;
                    }
                    if let Some(playlist) = discovery::playlist_card(card.clone()) {
                        // 跨页去重: 服务端会在后续页重复下发同一批 shelf.
                        if !seen_playlist_ids.insert(playlist.id.clone()) {
                            continue;
                        }
                        playlists.push(playlist);
                        if playlists.len() as u32 >= limit {
                            return Ok(playlists);
                        }
                    }
                }
            }
            tracing::debug!(
                target: "qqmusic",
                page,
                shelves = shelves.len(),
                added = playlists.len().saturating_sub(before_playlists),
                collected = playlists.len(),
                "recommend.songlists feed page scanned"
            );
            let before = seen_shelves;
            seen_shelves = seen_shelves.saturating_add(shelves.len() as u32);
            if seen_shelves == before {
                break;
            }
            // 服务端偶尔会在中间页只返回 201/202 等账号楼层而漏掉 203 推荐歌单;
            // 单页没有新歌单并不表示后续页也是空的, 继续翻到页数上限或拿满为止.
        }
        if playlists.is_empty() {
            tracing::info!(
                target: "qqmusic",
                limit,
                "personalized songlists empty; falling back to general recommendations"
            );
            return self.general_songlists(limit).await;
        }
        if playlists.len() < limit as usize {
            tracing::info!(
                target: "qqmusic",
                personalized = playlists.len(),
                limit,
                "personalized songlist feed incomplete; filling from general recommendations"
            );
            match self.general_songlists(limit).await {
                Ok(rows) => {
                    for playlist in rows {
                        if playlists.len() >= limit as usize {
                            break;
                        }
                        if seen_playlist_ids.insert(playlist.id.clone()) {
                            playlists.push(playlist);
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        target: "qqmusic",
                        %error,
                        collected = playlists.len(),
                        "general songlist fallback failed; keeping partial personalized songlists"
                    );
                }
            }
        }
        Ok(playlists)
    }

    async fn general_songlists(&self, limit: u32) -> Result<Vec<Playlist>, QQMusicError> {
        let rows = crate::qmapi::recommend::web_songlists(&self.catalog, 0, limit).await?;
        Ok(rows
            .into_iter()
            .filter(|row| !row.title.contains("每日30首") && !row.title.contains("每日精选"))
            .map(|row| Playlist {
                id: playlist_id(&row.id.to_string()),
                title: clean_text(&row.title),
                description: clean_text(&row.description),
                owner: PlaylistOwner {
                    id: "qqmusic".to_owned(),
                    display_name: if row.creator.is_empty() {
                        "QQ Music".to_owned()
                    } else {
                        clean_text(&row.creator)
                    },
                },
                artwork: artwork_from_provider_url(
                    &row.cover_url,
                    &row.title,
                    color_for(&row.id.to_string()),
                ),
                updated_label: String::new(),
                tracks: Vec::new(),
            })
            .collect())
    }

    async fn daily_songlist(&self, session: &QQSession) -> Result<Playlist, QQMusicError> {
        let credential = crate::qmapi::credential::credential_from_uin_and_cookie(
            &session.uin,
            &session.cookie_header,
            None,
            unix_timestamp_ms().saturating_add(FALLBACK_SESSION_LIFETIME_MS),
        )?;
        let authenticated_client = crate::qmapi::qmapi_client_with(
            Some(credential.clone()),
            Some(qqmusic_api::Platform::Web),
        )
        .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let songlist_id =
            crate::qmapi::recommend::daily_songlist_id(&authenticated_client, &credential).await?;
        let response = crate::qmapi::catalog::songlist(&authenticated_client, songlist_id).await?;
        normalize_qm_songlist(response, songlist_id)
    }

    async fn new_song_recommend(
        &self,
        session: Option<&QQSession>,
        limit: u32,
    ) -> Result<(Option<u64>, Vec<Song>), QQMusicError> {
        let Some(session) = session else {
            return Ok((None, self.general_newsongs().await?));
        };
        let credential = crate::qmapi::credential::credential_from_uin_and_cookie(
            &session.uin,
            &session.cookie_header,
            None,
            unix_timestamp_ms().saturating_add(FALLBACK_SESSION_LIFETIME_MS),
        )?;
        let shelves =
            match crate::qmapi::recommend::web_home_feed(&self.catalog, &credential, 1, 0, &[])
                .await
            {
                Ok(shelves) => shelves,
                Err(error) => {
                    tracing::warn!(
                        target: "qqmusic",
                        %error,
                        "home personalized new-songs feed failed; falling back to general new songs"
                    );
                    return Ok((None, self.general_newsongs().await?));
                }
            };
        let disstid = shelves
            .into_iter()
            .flat_map(|shelf| shelf.cards)
            .find(|card| {
                matches!(
                    card.kind,
                    qqmusic_api::models::discovery::FeedCardKind::NewSongs
                )
            })
            .and_then(|card| {
                card.id
                    .parse::<u64>()
                    .ok()
                    .filter(|id| *id <= i64::MAX as u64)
            });
        let Some(disstid) = disstid else {
            return Ok((None, self.general_newsongs().await?));
        };
        let authenticated_client =
            crate::qmapi::qmapi_client_with(Some(credential), Some(qqmusic_api::Platform::Web))
                .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let response =
            crate::qmapi::catalog::songlist(&authenticated_client, disstid as i64).await?;
        let songs = response
            .songs
            .into_iter()
            .enumerate()
            .take(limit as usize)
            .filter_map(|(index, song)| normalize_qm_song(song, index as u32 + 1))
            .collect();
        Ok((Some(disstid), songs))
    }

    async fn general_newsongs(&self) -> Result<Vec<Song>, QQMusicError> {
        let songs = crate::qmapi::recommend::web_newsongs(&self.catalog, 5).await?;
        Ok(songs
            .into_iter()
            .enumerate()
            .filter_map(|(index, song)| normalize_qm_song(song, index as u32 + 1))
            .collect())
    }

    async fn guess_recommend(
        &self,
        session: Option<&QQSession>,
        limit: u32,
    ) -> Result<Vec<Song>, QQMusicError> {
        self.guess_recommend_page(session, limit, 0, &[]).await
    }

    async fn guess_recommend_page(
        &self,
        session: Option<&QQSession>,
        limit: u32,
        offset: u32,
        seed_song_ids: &[u64],
    ) -> Result<Vec<Song>, QQMusicError> {
        let Some(session) = session else {
            return Ok(self
                .general_newsongs()
                .await?
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .collect());
        };
        let credential = crate::qmapi::credential::credential_from_uin_and_cookie(
            &session.uin,
            &session.cookie_header,
            None,
            unix_timestamp_ms().saturating_add(FALLBACK_SESSION_LIFETIME_MS),
        )?;
        let tracks = crate::qmapi::recommend::guess(
            &self.catalog,
            &credential,
            limit,
            offset,
            seed_song_ids,
        )
        .await?;
        Ok(tracks
            .into_iter()
            .enumerate()
            .filter_map(|(index, raw)| normalize_qm_song(raw, index as u32 + 1))
            .collect())
    }

    // 首页已改用 minister 推荐, 此处保留供在线集成测试与后续调用.
    #[allow(dead_code)]
    async fn radar_recommend(
        &self,
        session: &QQSession,
        entrance_ids: &[u64],
    ) -> Result<Vec<Song>, QQMusicError> {
        self.radar_recommend_page(session, 1, entrance_ids).await
    }

    async fn radar_recommend_page(
        &self,
        session: &QQSession,
        page: u32,
        entrance_ids: &[u64],
    ) -> Result<Vec<Song>, QQMusicError> {
        let credential = crate::qmapi::credential::credential_from_uin_and_cookie(
            &session.uin,
            &session.cookie_header,
            None,
            unix_timestamp_ms().saturating_add(FALLBACK_SESSION_LIFETIME_MS),
        )?;
        let songs = crate::qmapi::recommend::radar(&self.catalog, &credential, page, entrance_ids)
            .await?
            .into_iter()
            .enumerate()
            .filter_map(|(index, raw)| normalize_qm_song(raw, index as u32 + 1))
            .filter(|song| {
                let Some(numeric_id) = song.provider.as_ref().and_then(|p| p.numeric_id) else {
                    return true;
                };
                !entrance_ids.contains(&numeric_id)
            })
            .collect();
        Ok(songs)
    }

    /// 手机端首页“大家都在听”推荐 (shelf 207, 36 首) 与第一排入口卡 (shelf 301). `seen_ids` 用于换一批.
    ///
    /// 返回 (服务端下发的模块标题 (为空时为 `None`), 36 首推荐, 第一排入口卡).
    async fn minister_recommend(
        &self,
        session: Option<&QQSession>,
        seen_ids: &[i64],
    ) -> Result<
        (
            Option<String>,
            Vec<Song>,
            Vec<qqmusic_api::models::recommend::HomeModuleCard>,
        ),
        QQMusicError,
    > {
        let credential = session
            .map(|session| {
                crate::qmapi::credential::credential_from_uin_and_cookie(
                    &session.uin,
                    &session.cookie_header,
                    None,
                    unix_timestamp_ms().saturating_add(FALLBACK_SESSION_LIFETIME_MS),
                )
            })
            .transpose()?;
        let recommendations =
            crate::qmapi::recommend::home_minister(&self.catalog, credential.as_ref(), seen_ids)
                .await?;
        let title = recommendations.title.trim().to_owned();
        let songs = recommendations
            .songs
            .into_iter()
            .enumerate()
            .filter_map(|(index, raw)| normalize_qm_song(raw, index as u32 + 1))
            .collect();
        Ok((
            (!title.is_empty()).then_some(title),
            songs,
            recommendations.shortcuts,
        ))
    }

    async fn lyrics(&self, mid: &str) -> Result<Option<LyricDocument>, QQMusicError> {
        crate::qmapi::lyric::fetch_lyric_document(&self.catalog, mid).await
    }

    async fn resolve_source(
        &self,
        song: &Song,
        preferred: AudioQualityPreference,
        session: Option<&QQSession>,
        entitlement: &AccountEntitlement,
        epoch_guard: PlaybackEpochGuard,
        previous: Option<&PlaybackSourceSelection>,
    ) -> Result<ResolvedPlaybackSource, QQMusicError> {
        epoch_guard
            .validate()
            .map_err(|_| QQMusicError::Cancelled)?;
        let provider = song.provider.as_ref().ok_or(QQMusicError::NotFound)?;
        let media_mid = provider
            .media_id
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or(&provider.track_id);
        let mut candidates = source_candidates(&provider.track_id, media_mid);
        let preview = match &song.playback_capability {
            Some(PlaybackCapability::Preview { start_ms, end_ms }) => Some(PreviewRange {
                start_ms: *start_ms,
                end_ms: *end_ms,
            }),
            _ => None,
        };
        candidates.retain(|candidate| !candidate.preview || preview.is_some());
        candidates.sort_by_key(|candidate| {
            !song.audio_formats.iter().any(|format| {
                format.quality == candidate.quality && format.codec == candidate.codec
            })
        });
        let mut unavailable = song.unavailable_qualities.clone();
        if let Some(previous) = previous {
            unavailable.extend(
                previous
                    .quality_capabilities
                    .iter()
                    .filter_map(|capability| {
                        (capability.resource
                            == yaqmc_provider_api::ResourceCapabilityState::Unavailable)
                            .then_some(capability.quality)
                    }),
            );
        }
        let requested_candidates = candidates_for_lookup(
            preferred,
            entitlement,
            &candidates,
            &unavailable,
            previous.is_none(),
        );
        let mut encrypted_results = HashMap::new();
        let mut encrypted_lookup_known = true;
        if let Some(session) = session {
            let encrypted_candidates = requested_candidates
                .iter()
                .filter(|candidate| candidate.encrypted)
                .cloned()
                .collect::<Vec<_>>();
            if !encrypted_candidates.is_empty() {
                encrypted_results = match self
                    .resolve_encrypted_sources(
                        &provider.track_id,
                        media_mid,
                        session,
                        &encrypted_candidates,
                        &epoch_guard,
                    )
                    .await
                {
                    Ok(results) => results,
                    Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
                    Err(QQMusicError::AuthenticationExpired) => {
                        return Err(QQMusicError::AuthenticationExpired)
                    }
                    Err(error) => {
                        encrypted_lookup_known = false;
                        tracing::warn!(
                            target: "qqmusic",
                            error = %error,
                            "encrypted source lookup failed; continuing with clear-source fallback"
                        );
                        encrypted_candidates
                            .iter()
                            .map(|candidate| (candidate.filename.clone(), None))
                            .collect()
                    }
                };
            }
        }
        let clear_candidates = requested_candidates
            .iter()
            .filter(|candidate| !candidate.encrypted)
            .cloned()
            .collect::<Vec<_>>();
        let filenames = clear_candidates
            .iter()
            .map(|candidate| candidate.filename.clone())
            .collect::<Vec<_>>();
        tracing::debug!(
            target: "qqmusic.playback",
            requested_candidates = requested_candidates.len(),
            clear_candidates = clear_candidates.len(),
            encrypted_candidates = requested_candidates.len().saturating_sub(clear_candidates.len()),
            authenticated = session.is_some(),
            "prepared QQ Music playback candidates"
        );
        #[cfg(not(test))]
        let qmapi_clear_urls = if filenames.is_empty() {
            Some(HashMap::new())
        } else {
            Some(
                crate::qmapi::vkey::clear_playable_urls(
                    &provider.track_id,
                    media_mid,
                    &filenames,
                    session.map(|session| session.uin.as_str()),
                    session.map(|session| session.cookie_header.as_str()),
                )
                .await?,
            )
        };
        #[cfg(test)]
        let qmapi_clear_urls: Option<HashMap<String, String>> = None;
        let response: VkeyEnvelope = self
            .legacy_vkey_envelope(&provider.track_id, &filenames, session)
            .await?;
        epoch_guard
            .validate()
            .map_err(|_| QQMusicError::Cancelled)?;
        if qmapi_clear_urls.is_none()
            && !filenames.is_empty()
            && (response.code != 0 || response.request.code != 0)
        {
            return Err(QQMusicError::SchemaChanged);
        }
        let mut available_paths = HashMap::new();
        let mut availability = if let Some(urls) = &qmapi_clear_urls {
            clear_candidates
                .iter()
                .map(|candidate| {
                    let available = urls.contains_key(&candidate.filename);
                    VkeyAvailability {
                        filename: candidate.filename.clone(),
                        available,
                        known: true,
                    }
                })
                .collect::<Vec<_>>()
        } else {
            clear_candidates
                .iter()
                .zip(response.request.data.items)
                .map(|(candidate, item)| {
                    let available = item.result == 0 && !item.path.is_empty();
                    if available {
                        available_paths.insert(candidate.filename.clone(), item.path);
                    }
                    VkeyAvailability {
                        filename: candidate.filename.clone(),
                        available,
                        known: true,
                    }
                })
                .collect::<Vec<_>>()
        };
        if let Some(urls) = qmapi_clear_urls {
            available_paths = urls;
        }
        availability.extend(
            encrypted_results
                .iter()
                .map(|(filename, source)| VkeyAvailability {
                    filename: filename.clone(),
                    available: source.is_some(),
                    known: encrypted_lookup_known,
                }),
        );
        let decision = choose_source(
            preferred,
            entitlement,
            &unavailable,
            if preferred == AudioQualityPreference::Automatic || previous.is_some() {
                &song.audio_formats
            } else {
                &[]
            },
            &candidates,
            &availability,
            preview,
        )
        .map_err(|error| match error {
            PlaybackSourceError::EntitlementInsufficient => QQMusicError::EntitlementUnavailable,
            PlaybackSourceError::EntitlementUnknown => QQMusicError::EntitlementUnknown,
            PlaybackSourceError::DecoderUnsupported => QQMusicError::ClientUnsupported,
            PlaybackSourceError::Cancelled => QQMusicError::Cancelled,
            _ => QQMusicError::NotFound,
        })?;
        let (url, encrypted_key) = if decision.candidate.encrypted {
            encrypted_results
                .remove(&decision.candidate.filename)
                .flatten()
                .map(|source| (source.url, Some(source.ekey)))
                .ok_or(QQMusicError::MalformedResponse)?
        } else {
            let path = available_paths
                .remove(&decision.candidate.filename)
                .ok_or(QQMusicError::MalformedResponse)?;
            (
                join_clear_playback_url(&response.request.data.sip, &path)?,
                None,
            )
        };
        tracing::info!(
            target: "qqmusic.playback",
            requested_quality = preferred.as_setting(),
            resolved_quality = ?decision.candidate.quality,
            provider_quality_code = decision.candidate.cache_label,
            provider_file_type = decision.candidate.format.as_str(),
            extension = decision.candidate.format.extension(),
            encrypted = decision.candidate.encrypted,
            resolution_path = if decision.candidate.encrypted { "evkey" } else { "vkey" },
            ekey_present = encrypted_key.is_some(),
            client_supported = decision.candidate.client_supported,
            preview = decision.candidate.preview,
            "resolved sanitized QQ Music playback source"
        );
        let is_preview = decision.candidate.preview;
        // `decision.preview` is catalog metadata (try_begin/try_end). The
        // official preview resource is a standalone file; do not map that
        // window onto the playback clock.
        let (timeline_offset_ms, timeline_end_ms) =
            resolved_playback_timeline(is_preview, song.duration_ms);
        epoch_guard
            .validate()
            .map_err(|_| QQMusicError::Cancelled)?;
        self.remember_play_report_vkey(&provider.track_id, &url);
        Ok(ResolvedPlaybackSource {
            cache_key: format!(
                "qqmusic:{}:{}:{}",
                provider.track_id, decision.candidate.cache_label, media_mid
            ),
            location: if let Some(ekey) = encrypted_key {
                PlaybackLocation::EncryptedHttp {
                    url,
                    headers: playback_headers(),
                    encryption: Arc::new(ekey),
                }
            } else {
                PlaybackLocation::Http {
                    url,
                    headers: playback_headers(),
                }
            },
            format: decision.candidate.format,
            mime_type: Some(decision.candidate.mime_type.to_owned()),
            quality_label: decision.candidate.cache_label.to_owned(),
            bitrate_kbps: decision.candidate.bitrate_kbps,
            sample_rate_hz: None,
            bit_depth: None,
            content_length: decision.candidate.content_length(),
            supports_range: true,
            expires_at_ms: Some(unix_timestamp_ms().saturating_add(15 * 60 * 1_000)),
            timeline_offset_ms,
            timeline_end_ms,
            is_preview,
            selection: decision.selection,
            epoch_guard,
        })
    }

    async fn resolve_encrypted_sources(
        &self,
        song_mid: &str,
        media_mid: &str,
        session: &QQSession,
        candidates: &[SourceCandidate],
        epoch_guard: &PlaybackEpochGuard,
    ) -> Result<HashMap<String, Option<EncryptedPlaybackSource>>, QQMusicError> {
        epoch_guard
            .validate()
            .map_err(|_| QQMusicError::Cancelled)?;
        let filenames = candidates
            .iter()
            .map(|candidate| candidate.filename.clone())
            .collect::<Vec<_>>();
        let results = crate::qmapi::vkey::encrypted_playable_sources(
            song_mid,
            media_mid,
            &filenames,
            &session.uin,
            &session.cookie_header,
        )
        .await?;
        epoch_guard
            .validate()
            .map_err(|_| QQMusicError::Cancelled)?;
        results
            .into_iter()
            .map(|(filename, source)| {
                let source = source
                    .map(|(url, ekey)| {
                        Ok(EncryptedPlaybackSource {
                            url,
                            ekey: EncryptedMediaKey::new(ekey)
                                .map_err(|_| QQMusicError::MalformedResponse)?,
                        })
                    })
                    .transpose()?;
                Ok((filename, source))
            })
            .collect()
    }

    /// Legacy clear-key vkey request kept as migration regression coverage.
    ///
    /// Production resolves clear playback URLs through the typed `qm-api-rs`
    /// playback module, so the raw business CGI payload is compiled in tests only.
    #[cfg(test)]
    async fn legacy_vkey_envelope(
        &self,
        song_mid: &str,
        filenames: &[String],
        session: Option<&QQSession>,
    ) -> Result<VkeyEnvelope, QQMusicError> {
        if filenames.is_empty() {
            return Ok(VkeyEnvelope::default());
        }
        let song_mids = vec![song_mid.to_owned(); filenames.len()];
        let song_types = vec![0_u8; filenames.len()];
        let uin = session.map_or("0", |session| session.uin.as_str());
        let payload = json!({
            "comm": { "uin": uin, "format": "json", "ct": 24, "cv": 0 },
            "req_0": {
                "module": "vkey.GetVkeyServer",
                "method": "CgiGetVkey",
                "param": {
                    "guid": stable_guid(),
                    "songmid": song_mids,
                    "songtype": song_types,
                    "uin": uin,
                    "loginflag": 1,
                    "platform": "20",
                    "filename": filenames
                }
            }
        });
        self.send_json("playback.resolve", || {
            self.musicu_request(&payload, session)
        })
        .await
    }

    /// Production build: clear playback URLs are always library resolved.
    #[cfg(not(test))]
    async fn legacy_vkey_envelope(
        &self,
        _song_mid: &str,
        _filenames: &[String],
        _session: Option<&QQSession>,
    ) -> Result<VkeyEnvelope, QQMusicError> {
        Ok(VkeyEnvelope::default())
    }

    #[cfg(test)]
    fn musicu_request(&self, payload: &Value, session: Option<&QQSession>) -> RequestBuilder {
        let request = self
            .http
            .post(QQ_MUSICU_URL)
            .header(header::REFERER, "https://y.qq.com/")
            .header(header::ORIGIN, "https://y.qq.com")
            .json(payload);
        if let Some(session) = session {
            request.header(header::COOKIE, &session.cookie_header)
        } else {
            request
        }
    }

    #[cfg(test)]
    async fn send_json<T, F>(&self, operation: &str, build: F) -> Result<T, QQMusicError>
    where
        T: DeserializeOwned,
        F: Fn() -> RequestBuilder,
    {
        for attempt in 0..2 {
            tracing::debug!(target: "qqmusic", operation, attempt, "provider request");
            let response = match build().send().await {
                Ok(response) => response,
                Err(error) if error.is_timeout() && attempt == 0 => {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
                Err(error) if error.is_timeout() => return Err(QQMusicError::Timeout),
                Err(_) if attempt == 0 => {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
                Err(_) => return Err(QQMusicError::Offline),
            };
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                if attempt == 0 {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                return Err(QQMusicError::RateLimited);
            }
            if response.status().is_server_error() && attempt == 0 {
                tokio::time::sleep(Duration::from_millis(250)).await;
                continue;
            }
            if matches!(
                response.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
            ) {
                return Err(QQMusicError::AuthenticationExpired);
            }
            if response.status() == StatusCode::NOT_FOUND {
                return Err(QQMusicError::NotFound);
            }
            if !response.status().is_success() {
                return Err(QQMusicError::Offline);
            }
            return response
                .json::<T>()
                .await
                .map_err(|_| QQMusicError::MalformedResponse);
        }
        Err(QQMusicError::Offline)
    }
}

#[cfg(test)]
fn encrypted_source_payload(
    music_key: &str,
    uin: &str,
    login_type: &str,
    song_mid: &str,
    filenames: Vec<String>,
    musicfiles: Vec<String>,
    guid: String,
) -> Value {
    let candidate_count = filenames.len();
    debug_assert_eq!(candidate_count, musicfiles.len());
    json!({
            "comm": {
                "ct": "11",
                "tmeAppID": "qqmusic",
                "format": "json",
                "inCharset": "utf-8",
                "outCharset": "utf-8",
                "uid": "3931641530",
                "cv": 13020508,
                "v": 13020508,
                "authst": music_key,
                "qq": uin,
                "tmeLoginType": login_type,
            },
            (QQ_EVKEY_MODULE_KEY): {
                "module": "music.vkey.GetEVkey",
                "method": "CgiGetEVkey",
                "param": {
                    "checklimit": 0,
                    "ctx": 1,
                    "downloadfrom": 0,
                    "filename": filenames,
                    "guid": guid,
                    "musicfile": musicfiles,
                    "nettype": "",
                    "referer": "y.qq.com",
                    "scene": 0,
                    "songmid": vec![song_mid; candidate_count],
                    "songtype": vec![1_u8; candidate_count],
                    "uin": uin,
                }
            }
    })
}

#[cfg(test)]
fn encrypted_musicfile(filename: &str, song_mid: &str) -> Result<String, QQMusicError> {
    let extension_index = filename
        .rfind('.')
        .filter(|index| *index > 4)
        .ok_or(QQMusicError::Protocol)?;
    let prefix = filename.get(..4).ok_or(QQMusicError::Protocol)?;
    let extension = filename
        .get(extension_index..)
        .ok_or(QQMusicError::Protocol)?;
    if song_mid.is_empty()
        || !song_mid
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'_' | b'-'))
    {
        return Err(QQMusicError::Protocol);
    }
    Ok(format!("{prefix}{song_mid}{extension}"))
}

#[derive(Clone, Debug, Default, Deserialize)]
struct NewSongDto {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    mid: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    singer: Vec<NewSingerDto>,
    #[serde(default)]
    album: NewAlbumDto,
    #[serde(default)]
    interval: u64,
    #[serde(default, rename = "index_album")]
    track_number: i64,
    #[serde(default)]
    file: NewFileDto,
    #[serde(default)]
    pay: NewPayDto,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct NewSingerDto {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct NewAlbumDto {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct NewFileDto {
    #[serde(default)]
    media_mid: String,
    #[serde(flatten)]
    sizes: CatalogFileSizes,
    #[serde(default)]
    size_try: u64,
    #[serde(default)]
    try_begin: u64,
    #[serde(default)]
    try_end: u64,
    #[serde(default)]
    b_30s: u64,
    #[serde(default)]
    e_30s: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct NewPayDto {
    #[serde(default)]
    pay_play: u8,
    #[serde(default)]
    pay_month: u8,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct OldSongDto {
    #[serde(default, rename = "songid")]
    song_id: u64,
    #[serde(default, rename = "songmid")]
    song_mid: String,
    #[serde(default, rename = "songname")]
    song_name: String,
    #[serde(default, rename = "albummid")]
    album_mid: String,
    #[serde(default, rename = "albumname")]
    album_name: String,
    #[serde(default)]
    singer: Vec<OldSingerDto>,
    #[serde(default)]
    interval: u64,
    #[serde(default, rename = "cdIdx")]
    cd_index: i64,
    #[serde(default, rename = "strMediaMid")]
    media_mid: String,
    #[serde(flatten)]
    sizes: CatalogFileSizes,
    #[serde(default)]
    pay: OldPayDto,
    #[serde(default)]
    preview: OldPreviewDto,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct OldSingerDto {
    #[serde(default)]
    mid: String,
    #[serde(default)]
    name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct OldPayDto {
    #[serde(default, rename = "payplay")]
    pay_play: u8,
    #[serde(default, rename = "paytrackmouth")]
    pay_month: u8,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct OldPreviewDto {
    #[serde(default, rename = "trybegin")]
    try_begin: u64,
    #[serde(default, rename = "tryend")]
    try_end: u64,
    #[serde(default, rename = "trysize")]
    try_size: u64,
}

#[derive(Debug, Default, Deserialize)]
struct VkeyEnvelope {
    code: i32,
    #[serde(rename = "req_0")]
    request: VkeyRequest,
}

#[derive(Debug, Default, Deserialize)]
struct VkeyRequest {
    code: i32,
    data: VkeyData,
}

#[derive(Debug, Default, Deserialize)]
struct VkeyData {
    #[serde(default)]
    sip: Vec<String>,
    #[serde(default, rename = "midurlinfo")]
    items: Vec<VkeyItem>,
}

#[derive(Debug, Default, Deserialize)]
struct VkeyItem {
    #[serde(default, rename = "purl")]
    path: String,
    #[serde(default)]
    result: i32,
}

struct EncryptedPlaybackSource {
    url: String,
    ekey: EncryptedMediaKey,
}

pub(crate) use crate::qmapi::transport::playback_headers;

pub(crate) fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key == name && !value.is_empty()).then_some(value)
    })
}

fn normalize_new_song(raw: NewSongDto) -> Option<Song> {
    let song_mid = valid_mid(&raw.mid)?;
    let album_mid = valid_mid(&raw.album.mid).unwrap_or_default();
    let title = clean_text(&non_empty(raw.title).unwrap_or(raw.name));
    if title.is_empty() {
        return None;
    }
    let artists = raw
        .singer
        .into_iter()
        .filter_map(|singer| {
            let name = clean_text(&singer.name);
            if name.is_empty() {
                return None;
            }
            let mid = valid_mid(&singer.mid).unwrap_or_default();
            Some(ArtistSummary {
                id: entity_id("qqmusic:artist:", &mid),
                name,
            })
        })
        .collect::<Vec<_>>();
    let album_title = clean_text(&non_empty(raw.album.title).unwrap_or(raw.album.name));
    let formats = raw.file.sizes.formats();
    let quality = highest_quality(&formats);
    let (availability, playback_capability) = new_playability(&raw.file, &raw.pay);
    let media_id = non_empty(raw.file.media_mid).unwrap_or_else(|| song_mid.clone());
    Some(Song {
        id: track_id(&song_mid),
        title: title.clone(),
        subtitle: None,
        is_original: false,
        artists,
        album: AlbumSummary {
            id: entity_id("qqmusic:album:", &album_mid),
            title: album_title,
        },
        artwork: artwork_for_album(&album_mid, &title),
        duration_ms: raw.interval.saturating_mul(1_000),
        track_number: u32::try_from(raw.track_number)
            .ok()
            .filter(|number| *number > 0)
            .unwrap_or(1),
        is_favorite: false,
        quality,
        availability,
        audio_formats: formats,
        unavailable_qualities: raw.file.sizes.unavailable(),
        playback_capability: Some(playback_capability),
        provider: Some(ProviderTrackReference {
            provider_id: "qqmusic".to_owned(),
            origin_provider_id: None,
            profile_id: DEFAULT_PROFILE_ID.to_owned(),
            track_id: song_mid,
            numeric_id: (raw.id > 0).then_some(raw.id),
            album_id: (!album_mid.is_empty()).then_some(album_mid),
            media_id: Some(media_id),
        }),
    })
}

fn normalize_qm_songlist(
    raw: qqmusic_api::models::songlist::GetSonglistDetailResponse,
    requested_id: i64,
) -> Result<Playlist, QQMusicError> {
    if raw.code != 0
        || raw.subcode != 0
        || requested_id <= 0
        || (raw.info.base.id > 0 && raw.info.base.id != requested_id)
    {
        return Err(QQMusicError::SchemaChanged);
    }

    let base = raw.info.base;
    let creator = raw.info.creator;
    let id = if base.id > 0 { base.id } else { requested_id };
    let title = clean_text(&base.title);
    if id <= 0 || title.is_empty() {
        return Err(QQMusicError::SchemaChanged);
    }

    let creator_identity = non_empty(creator.encrypt_uin)
        .or_else(|| (creator.musicid > 0).then(|| creator.musicid.to_string()));
    let owner_id = creator_identity
        .map(|identity| format!("qqmusic:user:{}", stable_component(&identity)))
        .unwrap_or_else(|| "qqmusic".to_owned());
    let id_text = id.to_string();
    Ok(Playlist {
        id: playlist_id(&id_text),
        title: title.clone(),
        description: clean_text(&base.desc),
        owner: PlaylistOwner {
            id: owner_id,
            display_name: clean_text(&creator.nick),
        },
        artwork: artwork_from_provider_url(&base.picurl, &title, color_for(&id_text)),
        updated_label: String::new(),
        tracks: raw
            .songs
            .into_iter()
            .enumerate()
            .filter_map(|(index, song)| normalize_qm_song(song, index as u32 + 1))
            .collect(),
    })
}

pub(super) fn normalize_qm_song(
    raw: qqmusic_api::Song,
    fallback_track_number: u32,
) -> Option<Song> {
    let song_mid = valid_mid(&raw.mid)?;
    let album_mid = valid_mid(&raw.album.mid).unwrap_or_default();
    let title = clean_text(if raw.title.trim().is_empty() {
        &raw.name
    } else {
        &raw.title
    });
    if title.is_empty() {
        return None;
    }
    let artists = raw
        .singer
        .into_iter()
        .filter_map(|singer| {
            let name = clean_text(&singer.name);
            if name.is_empty() {
                return None;
            }
            let mid = valid_mid(&singer.mid).unwrap_or_default();
            Some(ArtistSummary {
                id: entity_id("qqmusic:artist:", &mid),
                name,
            })
        })
        .collect::<Vec<_>>();
    let album_title = clean_text(if raw.album.title.trim().is_empty() {
        &raw.album.name
    } else {
        &raw.album.title
    });
    let sizes = CatalogFileSizes::from(&raw.file);
    let formats = sizes.formats();
    let quality = highest_quality(&formats);
    let (availability, playback_capability) = qm_playability(&raw.file, &raw.pay);
    let media_id = non_empty(raw.file.media_mid).unwrap_or_else(|| song_mid.clone());
    Some(Song {
        id: track_id(&song_mid),
        title: title.clone(),
        subtitle: non_empty(clean_text(&raw.subtitle)),
        is_original: false,
        artists,
        album: AlbumSummary {
            id: entity_id("qqmusic:album:", &album_mid),
            title: album_title,
        },
        artwork: artwork_for_album(&album_mid, &title),
        duration_ms: u64::try_from(raw.interval)
            .unwrap_or_default()
            .saturating_mul(1_000),
        track_number: u32::try_from(raw.index_album)
            .ok()
            .filter(|number| *number > 0)
            .unwrap_or(fallback_track_number),
        is_favorite: false,
        quality,
        availability,
        audio_formats: formats,
        unavailable_qualities: sizes.unavailable(),
        playback_capability: Some(playback_capability),
        provider: Some(ProviderTrackReference {
            provider_id: "qqmusic".to_owned(),
            origin_provider_id: None,
            profile_id: DEFAULT_PROFILE_ID.to_owned(),
            track_id: song_mid,
            numeric_id: (raw.id > 0).then_some(raw.id as u64),
            album_id: (!album_mid.is_empty()).then_some(album_mid),
            media_id: Some(media_id),
        }),
    })
}

fn normalize_qm_artist_preview(
    raw: qqmusic_api::models::search::SingerSearch,
) -> Option<ArtistPreview> {
    let name = clean_text(&raw.base.name);
    if name.is_empty() {
        return None;
    }
    let mid = valid_mid(&raw.base.mid).unwrap_or_default();
    let source = non_empty(raw.pic).unwrap_or_else(|| raw.base.cover_url(500));
    Some(ArtistPreview {
        id: entity_id("qqmusic:artist:", &mid),
        name: name.clone(),
        artwork: artwork_from_provider_url(&source, &name, color_for(&mid)),
    })
}

fn normalize_qm_album_preview(
    raw: qqmusic_api::models::search::AlbumSearch,
) -> Option<AlbumPreview> {
    let mid = valid_mid(&raw.base.mid).unwrap_or_default();
    let title = clean_text(if raw.base.name.trim().is_empty() {
        &raw.base.title
    } else {
        &raw.base.name
    });
    if title.is_empty() {
        return None;
    }
    let singer = raw
        .singer_list
        .into_iter()
        .find(|singer| !singer.name.trim().is_empty())?;
    let singer_mid = valid_mid(&singer.mid).unwrap_or_default();
    let singer_name = clean_text(&singer.name);
    let artist = ArtistPreview {
        id: entity_id("qqmusic:artist:", &singer_mid),
        name: singer_name.clone(),
        artwork: artwork_from_provider_url(
            &singer.cover_url(500),
            &singer_name,
            color_for(&singer_mid),
        ),
    };
    let artwork = non_empty(raw.pic)
        .map(|pic| artwork_from_provider_url(&pic, &title, color_for(&mid)))
        .unwrap_or_else(|| artwork_for_album(&mid, &title));
    Some(AlbumPreview {
        id: entity_id("qqmusic:album:", &mid),
        title,
        artist,
        artwork,
        release_year: parse_year(&raw.base.time_public),
    })
}

fn normalize_qm_mv_preview(raw: qqmusic_api::models::search::MvSearch) -> Option<MvPreview> {
    let title = clean_text(if raw.base.name.trim().is_empty() {
        &raw.base.title
    } else {
        &raw.base.name
    });
    if title.is_empty() {
        return None;
    }
    let media_id = non_empty(raw.base.vid.clone()).or_else(|| {
        (raw.base.id > 0)
            .then(|| raw.base.id.to_string())
            .and_then(non_empty)
    })?;
    let artist = clean_text(&raw.singer_name);
    Some(MvPreview {
        id: music_video_id(&media_id),
        title: title.clone(),
        artist: artist.clone(),
        artwork: artwork_from_provider_url(
            &raw.pic,
            &title,
            color_for(&format!("{media_id}:{artist}")),
        ),
        duration_ms: u64::try_from(raw.duration)
            .unwrap_or_default()
            .saturating_mul(1_000),
    })
}

fn normalize_qm_playlist_preview(
    raw: crate::qmapi::catalog::PlaylistSearchItem,
) -> Option<PlaylistPreview> {
    let id = raw.id.trim().parse::<u64>().ok().filter(|id| *id > 0)?;
    let title = clean_text(&raw.title);
    if title.is_empty() {
        return None;
    }
    let id_text = id.to_string();
    Some(PlaylistPreview {
        id: format!("qqmusic:playlist:{id}"),
        title: title.clone(),
        creator: clean_text(&raw.creator),
        artwork: artwork_from_provider_url(&raw.artwork_url, &title, color_for(&id_text)),
        track_count: raw.track_count,
    })
}

fn normalize_qm_album(
    mid: &str,
    catalog: crate::qmapi::catalog::AlbumCatalog,
) -> Result<Album, QQMusicError> {
    let album_mid = valid_mid(&catalog.detail.base.mid).unwrap_or_else(|| mid.to_owned());
    let title = clean_text(if catalog.detail.base.name.trim().is_empty() {
        &catalog.detail.base.title
    } else {
        &catalog.detail.base.name
    });
    if title.is_empty() {
        return Err(QQMusicError::NotFound);
    }
    let singer = catalog
        .singers
        .into_iter()
        .find(|singer| !singer.name.trim().is_empty());
    let Some(singer) = singer else {
        return Err(QQMusicError::NotFound);
    };
    let artist_mid = valid_mid(&singer.mid).unwrap_or_default();
    let tracks = catalog
        .tracks
        .into_iter()
        .enumerate()
        .filter_map(|(index, song)| normalize_qm_song(song, index as u32 + 1))
        .collect::<Vec<_>>();
    Ok(Album {
        id: album_id(&album_mid),
        title: title.clone(),
        artist: ArtistSummary {
            id: entity_id("qqmusic:artist:", &artist_mid),
            name: clean_text(&singer.name),
        },
        artwork: artwork_for_album(&album_mid, &title),
        release_year: parse_year(&catalog.detail.time_public),
        genre: non_empty(clean_text(&catalog.detail.genre)).unwrap_or_else(|| "Music".to_owned()),
        description: clean_text(&catalog.detail.desc),
        tracks,
    })
}

fn normalize_qm_artist_album_preview(
    raw: qqmusic_api::models::singer::AlbumBrief,
    artist: ArtistPreview,
) -> Option<AlbumPreview> {
    let album_mid = valid_mid(&raw.base.mid).unwrap_or_default();
    let title = clean_text(if raw.base.name.trim().is_empty() {
        &raw.base.title
    } else {
        &raw.base.name
    });
    (!title.is_empty()).then(|| AlbumPreview {
        id: entity_id("qqmusic:album:", &album_mid),
        title: title.clone(),
        artist,
        artwork: artwork_for_album(&album_mid, &title),
        release_year: parse_year(&raw.base.time_public),
    })
}

fn normalize_qm_artist_mv_preview(
    raw: qqmusic_api::models::singer::VideoBrief,
) -> Option<MvPreview> {
    let title = clean_text(if raw.base.name.trim().is_empty() {
        &raw.base.title
    } else {
        &raw.base.name
    });
    if title.is_empty() {
        return None;
    }
    let media_id = non_empty(raw.base.vid).or_else(|| {
        (raw.base.id > 0)
            .then(|| raw.base.id.to_string())
            .and_then(non_empty)
    })?;
    Some(MvPreview {
        id: music_video_id(&media_id),
        title: title.clone(),
        artist: String::new(),
        artwork: artwork_from_provider_url(
            &raw.picurl,
            &title,
            color_for(&format!("{media_id}:artist-mv")),
        ),
        duration_ms: u64::try_from(raw.duration)
            .unwrap_or_default()
            .saturating_mul(1_000),
    })
}

fn normalize_qm_artist_catalog_page(
    mid: &str,
    page: u32,
    limit: u32,
    raw: crate::qmapi::catalog::ArtistCatalogPage,
) -> ArtistCatalogPage {
    let artist_id = entity_id("qqmusic:artist:", mid);
    match raw {
        crate::qmapi::catalog::ArtistCatalogPage::Songs { total, items } => {
            let offset = page.saturating_sub(1).saturating_mul(limit);
            ArtistCatalogPage::Song {
                artist_id,
                page,
                has_more: search_has_more(total, page, limit),
                items: items
                    .into_iter()
                    .enumerate()
                    .filter_map(|(index, song)| {
                        normalize_qm_song(
                            song,
                            offset.saturating_add(index as u32).saturating_add(1),
                        )
                    })
                    .collect(),
            }
        }
        crate::qmapi::catalog::ArtistCatalogPage::Albums { total, items } => {
            ArtistCatalogPage::Album {
                artist_id: artist_id.clone(),
                page,
                has_more: search_has_more(total, page, limit),
                items: items
                    .into_iter()
                    .take(limit as usize)
                    .filter_map(|album| {
                        let name = clean_text(&album.singer_name);
                        let singer = qqmusic_api::models::base::Singer {
                            mid: mid.to_owned(),
                            name: name.clone(),
                            ..Default::default()
                        };
                        normalize_qm_artist_album_preview(
                            album,
                            ArtistPreview {
                                id: artist_id.clone(),
                                name: name.clone(),
                                artwork: artwork_from_provider_url(
                                    &singer.cover_url(500),
                                    &name,
                                    color_for(mid),
                                ),
                            },
                        )
                    })
                    .collect(),
            }
        }
        crate::qmapi::catalog::ArtistCatalogPage::Mvs { total, items } => ArtistCatalogPage::Mv {
            artist_id,
            page,
            has_more: search_has_more(total, page, limit),
            items: items
                .into_iter()
                .take(limit as usize)
                .filter_map(normalize_qm_artist_mv_preview)
                .collect(),
        },
    }
}

fn normalize_qm_artist(
    mid: &str,
    catalog: crate::qmapi::catalog::ArtistCatalog,
) -> Result<Artist, QQMusicError> {
    let singer = catalog.info.singer;
    let base_info = catalog.info.base_info;
    let name = clean_text(&singer.name);
    if name.is_empty() {
        return Err(QQMusicError::NotFound);
    }
    let singer_mid = valid_mid(&singer.mid)
        .or_else(|| valid_mid(mid))
        .unwrap_or_default();
    let artist_id = entity_id("qqmusic:artist:", &singer_mid);
    let artwork_source = non_empty(singer.singer_pic)
        .or_else(|| non_empty(base_info.avatar))
        .unwrap_or_else(|| {
            qqmusic_api::models::base::Singer {
                mid: singer_mid.clone(),
                pmid: singer.singer_pmid,
                ..Default::default()
            }
            .cover_url(500)
        });
    let artwork = artwork_from_provider_url(&artwork_source, &name, color_for(&singer_mid));
    let artist_preview = ArtistPreview {
        id: artist_id.clone(),
        name: name.clone(),
        artwork: artwork.clone(),
    };
    let top_songs = catalog
        .top_songs
        .into_iter()
        .take(20)
        .enumerate()
        .filter_map(|(index, song)| normalize_qm_song(song, index as u32 + 1))
        .collect::<Vec<_>>();
    let albums = catalog
        .albums
        .into_iter()
        .take(20)
        .filter_map(|album| normalize_qm_artist_album_preview(album, artist_preview.clone()))
        .collect::<Vec<_>>();
    let description = catalog
        .description
        .singer_list
        .into_iter()
        .next()
        .map(|detail| clean_text(&detail.ex_info.desc))
        .unwrap_or_default();
    Ok(Artist {
        id: artist_id,
        name,
        artwork,
        description,
        top_songs,
        albums,
    })
}

fn qm_playability(
    file: &qqmusic_api::File,
    pay: &qqmusic_api::Pay,
) -> (SongAvailability, PlaybackCapability) {
    if pay.pay_play == 0 {
        return (SongAvailability::Available, PlaybackCapability::Full);
    }
    let start = u64::try_from(file.try_begin).unwrap_or_default();
    let end_candidate = u64::try_from(file.try_end).unwrap_or_default();
    let end = if end_candidate > start {
        end_candidate
    } else {
        start.saturating_add(60_000)
    };
    if file.size_try > 0 || end_candidate > start {
        return (
            SongAvailability::Available,
            PlaybackCapability::Preview {
                start_ms: start,
                end_ms: end,
            },
        );
    }
    (
        SongAvailability::EntitlementRequired {
            required_tier: if pay.pay_month > 0 {
                "QQ Music VIP"
            } else {
                "Account access"
            }
            .to_owned(),
        },
        PlaybackCapability::Unavailable {
            reason: "entitlement".to_owned(),
        },
    )
}

fn normalize_old_song(raw: OldSongDto, fallback_track_number: u32) -> Option<Song> {
    let formats = raw.sizes.formats();
    let quality = highest_quality(&formats);
    let (availability, playback_capability) = old_playability(&raw.pay, &raw.preview);
    let song_mid = valid_mid(&raw.song_mid)?;
    let album_mid = valid_mid(&raw.album_mid).unwrap_or_default();
    let title = clean_text(&raw.song_name);
    if title.is_empty() {
        return None;
    }
    let artists = raw
        .singer
        .into_iter()
        .filter_map(|singer| {
            let name = clean_text(&singer.name);
            if name.is_empty() {
                return None;
            }
            let mid = valid_mid(&singer.mid).unwrap_or_default();
            Some(ArtistSummary {
                id: entity_id("qqmusic:artist:", &mid),
                name,
            })
        })
        .collect::<Vec<_>>();
    let media_id = non_empty(raw.media_mid).unwrap_or_else(|| song_mid.clone());
    Some(Song {
        id: track_id(&song_mid),
        title: title.clone(),
        subtitle: None,
        is_original: false,
        artists,
        album: AlbumSummary {
            id: entity_id("qqmusic:album:", &album_mid),
            title: clean_text(&raw.album_name),
        },
        artwork: artwork_for_album(&album_mid, &title),
        duration_ms: raw.interval.saturating_mul(1_000),
        track_number: u32::try_from(raw.cd_index)
            .ok()
            .filter(|number| *number > 0)
            .unwrap_or(fallback_track_number),
        is_favorite: false,
        quality,
        availability,
        audio_formats: formats,
        unavailable_qualities: raw.sizes.unavailable(),
        playback_capability: Some(playback_capability),
        provider: Some(ProviderTrackReference {
            provider_id: "qqmusic".to_owned(),
            origin_provider_id: None,
            profile_id: DEFAULT_PROFILE_ID.to_owned(),
            track_id: song_mid,
            numeric_id: (raw.song_id > 0).then_some(raw.song_id),
            album_id: (!album_mid.is_empty()).then_some(album_mid),
            media_id: Some(media_id),
        }),
    })
}

fn highest_quality(formats: &[AudioFormatInfo]) -> AudioQuality {
    if formats
        .iter()
        .any(|format| format.quality == AudioQuality::Master)
    {
        AudioQuality::Master
    } else if formats
        .iter()
        .any(|format| format.quality == AudioQuality::HiRes)
    {
        AudioQuality::HiRes
    } else if formats
        .iter()
        .any(|format| format.quality == AudioQuality::Lossless)
    {
        AudioQuality::Lossless
    } else if formats
        .iter()
        .any(|format| format.quality == AudioQuality::High)
    {
        AudioQuality::High
    } else {
        AudioQuality::Standard
    }
}

fn new_playability(file: &NewFileDto, pay: &NewPayDto) -> (SongAvailability, PlaybackCapability) {
    if pay.pay_play == 0 {
        return (SongAvailability::Available, PlaybackCapability::Full);
    }
    let start = file.try_begin;
    let has_preview = file.size_try > 0 || file.try_end > start || file.e_30s > file.b_30s;
    let end = if file.try_end > start {
        file.try_end
    } else if file.e_30s > file.b_30s {
        file.e_30s
    } else {
        start.saturating_add(60_000)
    };
    if has_preview {
        return (
            SongAvailability::Available,
            PlaybackCapability::Preview {
                start_ms: start,
                end_ms: end,
            },
        );
    }
    (
        SongAvailability::EntitlementRequired {
            required_tier: if pay.pay_month > 0 {
                "QQ Music VIP"
            } else {
                "Account access"
            }
            .to_owned(),
        },
        PlaybackCapability::Unavailable {
            reason: "entitlement".to_owned(),
        },
    )
}

/// Official preview MP3 is a self-contained file: t=0 is the first sample.
/// Catalog `try_begin`/`try_end` stays on `PlaybackCapability` and is not a second clock.
fn resolved_playback_timeline(is_preview: bool, song_duration_ms: u64) -> (u64, Option<u64>) {
    if is_preview {
        (0, None)
    } else {
        (0, Some(song_duration_ms))
    }
}

fn old_playability(
    pay: &OldPayDto,
    preview: &OldPreviewDto,
) -> (SongAvailability, PlaybackCapability) {
    if pay.pay_play == 0 {
        return (SongAvailability::Available, PlaybackCapability::Full);
    }
    let start = preview.try_begin;
    let end = if preview.try_end > start {
        preview.try_end
    } else {
        start.saturating_add(60_000)
    };
    if preview.try_size > 0 {
        return (
            SongAvailability::Available,
            PlaybackCapability::Preview {
                start_ms: start,
                end_ms: end,
            },
        );
    }
    (
        SongAvailability::EntitlementRequired {
            required_tier: if pay.pay_month > 0 {
                "QQ Music VIP"
            } else {
                "Account access"
            }
            .to_owned(),
        },
        PlaybackCapability::Unavailable {
            reason: "entitlement".to_owned(),
        },
    )
}

fn source_candidates(_track_mid: &str, media_mid: &str) -> Vec<SourceCandidate> {
    let master = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::Master.filename(media_mid),
        cache_label: "master-mflac",
        format: AudioFormat::Flac,
        codec: AudioCodec::Flac,
        mime_type: "audio/flac",
        bitrate_kbps: None,
        quality: AudioQuality::Master,
        preview: false,
        encrypted: true,
        client_supported: true,
    };
    let hi_res = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::HiRes.filename(media_mid),
        cache_label: "hi-res-flac",
        format: AudioFormat::Flac,
        codec: AudioCodec::Flac,
        mime_type: "audio/flac",
        bitrate_kbps: None,
        quality: AudioQuality::HiRes,
        preview: false,
        encrypted: false,
        client_supported: true,
    };
    let encrypted_lossless = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::EncryptedLossless.filename(media_mid),
        cache_label: "lossless-mflac",
        format: AudioFormat::Flac,
        codec: AudioCodec::Flac,
        mime_type: "audio/flac",
        bitrate_kbps: None,
        quality: AudioQuality::Lossless,
        preview: false,
        encrypted: true,
        client_supported: true,
    };
    let lossless = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::Lossless.filename(media_mid),
        cache_label: "lossless-flac",
        format: AudioFormat::Flac,
        codec: AudioCodec::Flac,
        mime_type: "audio/flac",
        bitrate_kbps: None,
        quality: AudioQuality::Lossless,
        preview: false,
        encrypted: false,
        client_supported: true,
    };
    let high = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::High.filename(media_mid),
        cache_label: "high-mp3",
        format: AudioFormat::Mp3,
        codec: AudioCodec::Mp3,
        mime_type: "audio/mpeg",
        bitrate_kbps: Some(320),
        quality: AudioQuality::High,
        preview: false,
        encrypted: false,
        client_supported: true,
    };
    let standard = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::Standard.filename(media_mid),
        cache_label: "standard-mp3",
        format: AudioFormat::Mp3,
        codec: AudioCodec::Mp3,
        mime_type: "audio/mpeg",
        bitrate_kbps: Some(128),
        quality: AudioQuality::Standard,
        preview: false,
        encrypted: false,
        client_supported: true,
    };
    let aac = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::Aac.filename(media_mid),
        cache_label: "efficient-aac",
        format: AudioFormat::Aac,
        codec: AudioCodec::Aac,
        mime_type: "audio/mp4",
        bitrate_kbps: Some(96),
        quality: AudioQuality::Standard,
        preview: false,
        encrypted: false,
        client_supported: true,
    };
    let preview = SourceCandidate {
        filename: qqmusic_api::playback::PlaybackFile::Preview.filename(media_mid),
        cache_label: "official-preview-mp3",
        format: AudioFormat::Mp3,
        codec: AudioCodec::Mp3,
        mime_type: "audio/mpeg",
        bitrate_kbps: Some(128),
        quality: AudioQuality::Standard,
        preview: true,
        encrypted: false,
        client_supported: true,
    };
    vec![
        master,
        hi_res,
        encrypted_lossless,
        lossless,
        high,
        standard,
        aac,
        preview,
    ]
}

pub(crate) fn parse_qrc_document(song_mid: &str, raw: &str) -> Option<LyricDocument> {
    qqmusic_api::lyric_parser::parse_playback_qrc(raw)
        .map(|lyric| map_parsed_lyric(song_mid, lyric))
}

pub(crate) fn parse_lrc_document(song_mid: &str, raw: &str) -> Option<LyricDocument> {
    qqmusic_api::lyric_parser::parse_playback_lrc(raw)
        .map(|lyric| map_parsed_lyric(song_mid, lyric))
}

fn map_parsed_lyric(
    song_mid: &str,
    lyric: qqmusic_api::lyric_parser::ParsedLyric,
) -> LyricDocument {
    use qqmusic_api::lyric_parser::LyricFormat;
    let (id_format, source_label) = match lyric.format {
        LyricFormat::Qrc => ("qrc", "QQ Music QRC"),
        LyricFormat::Lrc => ("lrc", "QQ Music LRC"),
        LyricFormat::Plain => ("plain", "QQ Music lyrics"),
    };
    let sync_mode = if lyric.format == LyricFormat::Plain {
        LyricSyncMode::Unsynchronized
    } else if lyric.lines.iter().any(|line| !line.words.is_empty()) {
        LyricSyncMode::Word
    } else {
        LyricSyncMode::Line
    };
    LyricDocument {
        comments: Vec::new(),
        song_id: track_id(song_mid),
        sync_mode,
        metadata: LyricMetadata {
            source_label: source_label.to_owned(),
            language: None,
            translated_language: None,
            offset_ms: lyric.offset_ms,
        },
        vocalists: Vec::new(),
        lines: lyric
            .lines
            .into_iter()
            .map(|line| LyricLine {
                id: format!("qqmusic:{song_mid}:{id_format}:{}", line.index),
                start_ms: line.start_ms,
                end_ms: line.end_ms,
                text: line.text,
                translation: None,
                romanization: None,
                vocalist_id: None,
                words: line
                    .words
                    .into_iter()
                    .map(|word| LyricWord {
                        start_ms: word.start_ms,
                        end_ms: word.end_ms,
                        text: word.text,
                    })
                    .collect(),
            })
            .collect(),
    }
}

pub(crate) fn attach_companion_lyrics(
    document: &mut LyricDocument,
    translation: Option<&str>,
    romanization: Option<&str>,
) {
    let translation = translation.map(parse_companion).unwrap_or_default();
    let romanization = romanization.map(parse_companion).unwrap_or_default();
    let starts: Vec<u64> = document
        .lines
        .iter()
        .filter_map(|line| line.start_ms)
        .collect();
    for line in &mut document.lines {
        let Some(start) = line.start_ms else {
            continue;
        };
        line.translation = companion_at(&translation, &starts, start);
        line.romanization = companion_at(&romanization, &starts, start);
    }
    if document.lines.iter().any(|line| line.translation.is_some()) {
        document.metadata.translated_language = Some("provider-supplied".to_owned());
    }
}

/// QQ Music returns `roma` as word-timed QRC (usually XML-wrapped) whenever `qrc=1` is requested,
/// while `trans` stays LRC. QRC credit fillers such as `[0,529](496,33)` carry no words and are dropped.
fn parse_companion(raw: &str) -> Vec<(u64, String)> {
    let Some(qrc) = qqmusic_api::lyric_parser::parse_playback_qrc(raw) else {
        return qqmusic_api::lyric_parser::parse_timed_lrc(raw);
    };
    qrc.lines
        .into_iter()
        .filter(|line| !line.words.is_empty())
        .filter_map(|line| Some((line.start_ms?, line.text.trim().to_owned())))
        .collect()
}

/// Nearest companion within 500 ms, accepted only when no other lyric line is closer to it: a
/// dropped credit filler must not hand the next sung line's companion to the credit line.
/// QQ Music marks an intentionally empty translation as `//`.
fn companion_at(companion: &[(u64, String)], starts: &[u64], start: u64) -> Option<String> {
    let (at, text) = companion
        .iter()
        .min_by_key(|(candidate, _)| candidate.abs_diff(start))
        .filter(|(candidate, _)| candidate.abs_diff(start) <= 500)?;
    let distance = at.abs_diff(start);
    if starts.iter().any(|other| other.abs_diff(*at) < distance) {
        return None;
    }
    let text = text.trim();
    (!text.is_empty() && text != "//").then(|| text.to_owned())
}

fn album_from_songs(summary: &AlbumSummary, artists: &[ArtistSummary], songs: Vec<Song>) -> Album {
    let mid = summary
        .id
        .strip_prefix("qqmusic:album:")
        .unwrap_or(&summary.id);
    let mid = valid_mid(mid).unwrap_or_default();
    Album {
        id: entity_id("qqmusic:album:", &mid),
        title: summary.title.clone(),
        artist: artists.first().cloned().unwrap_or_else(|| ArtistSummary {
            id: String::new(),
            name: "Various artists".to_owned(),
        }),
        artwork: artwork_for_album(&mid, &summary.title),
        release_year: 0,
        genre: "QQ Music".to_owned(),
        description: "Live QQ Music catalog metadata.".to_owned(),
        tracks: songs,
    }
}

fn join_clear_playback_url(sip_bases: &[String], path: &str) -> Result<String, QQMusicError> {
    if path.starts_with("https://") || path.starts_with("http://") {
        let url = reqwest::Url::parse(path).map_err(|_| QQMusicError::MalformedResponse)?;
        let host = url.host_str().ok_or(QQMusicError::MalformedResponse)?;
        let origin = format!("{}://{}/", url.scheme(), host);
        let mut relative = url.path().trim_start_matches('/').to_owned();
        if let Some(query) = url.query() {
            relative.push('?');
            relative.push_str(query);
        }
        return normalize_cdn_url(&origin, &relative);
    }
    let sip = sip_bases
        .iter()
        .find_map(|value| normalize_cdn_base(value))
        .ok_or(QQMusicError::MalformedResponse)?;
    normalize_cdn_url(&sip, path)
}

fn normalize_cdn_base(value: &str) -> Option<String> {
    let upgraded = upgrade_https(value);
    let url = reqwest::Url::parse(&upgraded).ok()?;
    let host = url.host_str()?;
    if url.scheme() != "https"
        || !(host.ends_with(".qqmusic.qq.com") || host.ends_with(".tc.qq.com"))
    {
        return None;
    }
    Some(format!("{}://{}/", url.scheme(), host))
}

pub(crate) fn normalize_cdn_url(base: &str, path: &str) -> Result<String, QQMusicError> {
    qqmusic_api::playback::normalize_cdn_url(base, path)
        .map_err(|_| QQMusicError::MalformedResponse)
}

fn clean_text(value: &str) -> String {
    let stripped = value
        .replace("<em>", "")
        .replace("</em>", "")
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n");
    unescape(stripped.trim())
        .map(|value| value.into_owned())
        .unwrap_or_else(|_| stripped.trim().to_owned())
}

fn non_empty(value: String) -> Option<String> {
    (!value.trim().is_empty()).then(|| value.trim().to_owned())
}

fn parse_year(value: &str) -> u32 {
    value
        .get(..4)
        .and_then(|year| year.parse().ok())
        .unwrap_or(0)
}

fn color_for(value: &str) -> String {
    const PALETTE: [&str; 8] = [
        "#6b4f46", "#53606f", "#4c6259", "#705f48", "#5a526f", "#44636d", "#6d4e5d", "#59624a",
    ];
    let index = value.bytes().fold(0_usize, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(byte as usize)
    }) % PALETTE.len();
    PALETTE[index].to_owned()
}

fn track_id(mid: &str) -> String {
    entity_id("qqmusic:track:", mid)
}

fn album_id(mid: &str) -> String {
    entity_id("qqmusic:album:", mid)
}

fn music_video_id(id: &str) -> String {
    entity_id("qqmusic:mv:", strip_entity_prefix(id, "qqmusic:mv:"))
}

fn entity_id(prefix: &str, mid: &str) -> String {
    if mid.is_empty() {
        String::new()
    } else {
        format!("{prefix}{mid}")
    }
}

fn playlist_id(id: &str) -> String {
    format!("qqmusic:playlist:{id}")
}

fn strip_entity_prefix<'a>(value: &'a str, prefix: &str) -> &'a str {
    value.strip_prefix(prefix).unwrap_or(value)
}

fn catalog_entity_mid<'a>(value: &'a str, prefix: &str) -> Result<&'a str, QQMusicError> {
    let value = value.trim();
    let mid = if let Some(mid) = value.strip_prefix(prefix) {
        mid
    } else if value.starts_with("qqmusic:") {
        return Err(QQMusicError::InvalidRequest);
    } else {
        value
    };
    valid_mid_ref(mid).ok_or(QQMusicError::InvalidRequest)
}

fn valid_mid(value: &str) -> Option<String> {
    valid_mid_ref(value).map(str::to_owned)
}

fn valid_mid_ref(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')))
    .then_some(value)
}

fn stable_component(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(80)
        .collect()
}

fn empty_search_result(query: String, kind: CatalogSearchKind) -> SearchResult {
    match kind {
        CatalogSearchKind::Song => SearchResult::Song {
            query,
            page: 1,
            has_more: false,
            items: Vec::new(),
        },
        CatalogSearchKind::Artist => SearchResult::Artist {
            query,
            page: 1,
            has_more: false,
            items: Vec::new(),
        },
        CatalogSearchKind::Album => SearchResult::Album {
            query,
            page: 1,
            has_more: false,
            items: Vec::new(),
        },
        CatalogSearchKind::Playlist => SearchResult::Playlist {
            query,
            page: 1,
            has_more: false,
            items: Vec::new(),
        },
        CatalogSearchKind::Mv => SearchResult::Mv {
            query,
            page: 1,
            has_more: false,
            items: Vec::new(),
        },
    }
}

fn search_cache_key(query: &str, kind: CatalogSearchKind, page: u32, limit: u32) -> String {
    let digest = <Sha256 as sha2::Digest>::digest(query.as_bytes());
    // v4 invalidates cached search songs that predate the `subtitle`/`is_original` fields.
    let version = "v4";
    format!(
        "qqmusic:search:{version}:{}:{digest:x}:{page}:{limit}",
        kind.as_str(),
    )
}

fn artist_catalog_cache_key(mid: &str, kind: ArtistCatalogKind, page: u32, limit: u32) -> String {
    format!(
        "qqmusic:artist-catalog:v3:{}:{mid}:{page}:{limit}",
        kind.as_str()
    )
}

fn artist_cache_key(mid: &str) -> String {
    format!("qqmusic:artist:v2:{mid}")
}

fn album_cache_key(mid: &str) -> String {
    // v2 invalidates numeric-ID entries whose artwork was built from the album ID instead of its MID.
    format!("qqmusic:album:v2:{mid}")
}

fn artist_catalog_result_matches(
    result: &ArtistCatalogPage,
    artist_id: &str,
    kind: ArtistCatalogKind,
    page: u32,
) -> bool {
    match (result, kind) {
        (
            ArtistCatalogPage::Song {
                artist_id: cached_id,
                page: cached_page,
                ..
            },
            ArtistCatalogKind::Song,
        )
        | (
            ArtistCatalogPage::Album {
                artist_id: cached_id,
                page: cached_page,
                ..
            },
            ArtistCatalogKind::Album,
        )
        | (
            ArtistCatalogPage::Mv {
                artist_id: cached_id,
                page: cached_page,
                ..
            },
            ArtistCatalogKind::Mv,
        ) => cached_id == artist_id && *cached_page == page,
        _ => false,
    }
}

fn artist_catalog_result_songs(result: &ArtistCatalogPage) -> &[Song] {
    match result {
        ArtistCatalogPage::Song { items, .. } => items,
        ArtistCatalogPage::Album { .. } | ArtistCatalogPage::Mv { .. } => &[],
    }
}

fn search_has_more(total_num: i64, page: u32, limit: u32) -> bool {
    i64::from(page).saturating_mul(i64::from(limit)) < total_num.max(0)
}

fn search_result_matches(
    result: &SearchResult,
    query: &str,
    kind: CatalogSearchKind,
    page: u32,
) -> bool {
    match (result, kind) {
        (
            SearchResult::Song {
                query: cached,
                page: cached_page,
                ..
            },
            CatalogSearchKind::Song,
        )
        | (
            SearchResult::Artist {
                query: cached,
                page: cached_page,
                ..
            },
            CatalogSearchKind::Artist,
        )
        | (
            SearchResult::Album {
                query: cached,
                page: cached_page,
                ..
            },
            CatalogSearchKind::Album,
        )
        | (
            SearchResult::Mv {
                query: cached,
                page: cached_page,
                ..
            },
            CatalogSearchKind::Mv,
        )
        | (
            SearchResult::Playlist {
                query: cached,
                page: cached_page,
                ..
            },
            CatalogSearchKind::Playlist,
        ) => cached == query && *cached_page == page,
        _ => false,
    }
}

fn search_result_songs(result: &SearchResult) -> Vec<&Song> {
    match result {
        SearchResult::Song { items, .. } => items.iter().collect(),
        SearchResult::Artist { .. }
        | SearchResult::Album { .. }
        | SearchResult::Playlist { .. }
        | SearchResult::Mv { .. } => Vec::new(),
    }
}

fn recent_history_fallback_eligible(error: &QQMusicError) -> bool {
    matches!(
        error,
        QQMusicError::Offline
            | QQMusicError::Timeout
            | QQMusicError::RateLimited
            | QQMusicError::SchemaChanged
            | QQMusicError::MalformedResponse
            | QQMusicError::Protocol
            | QQMusicError::UnsupportedOperation
    )
}

fn merge_recent_history(
    mut remote: Page<RemotePlayHistoryItem>,
    local: Vec<RemotePlayHistoryItem>,
    limit: u32,
) -> Page<RemotePlayHistoryItem> {
    let mut by_song = HashMap::<String, RemotePlayHistoryItem>::new();
    for item in remote.items.drain(..).chain(local) {
        let song_id = item.song.id.clone();
        let replace = by_song.get(&song_id).is_none_or(|existing| {
            item.played_at_ms.unwrap_or_default() > existing.played_at_ms.unwrap_or_default()
        });
        if replace {
            by_song.insert(song_id, item);
        }
    }
    let mut items = by_song.into_values().collect::<Vec<_>>();
    items.sort_by_key(|item| std::cmp::Reverse(item.played_at_ms.unwrap_or_default()));
    items.truncate(limit as usize);
    remote.total = remote.total.map(|total| total.max(items.len() as u64));
    remote.items = items;
    remote
}

#[cfg(test)]
fn stable_guid() -> String {
    let value = unix_timestamp_ms() % 9_000_000_000 + 1_000_000_000;
    value.to_string()
}

#[cfg(test)]
pub(crate) fn qq_request_signature(body: &[u8]) -> String {
    const HEAD: [usize; 8] = [21, 4, 9, 26, 16, 20, 27, 30];
    const TAIL: [usize; 8] = [18, 11, 3, 2, 1, 7, 6, 25];
    const XOR: [u8; 16] = [
        212, 45, 80, 68, 195, 163, 163, 203, 157, 220, 254, 91, 204, 79, 104, 6,
    ];
    let digest = Md5::digest(body);
    let hexadecimal = format!("{digest:X}");
    let bytes = hexadecimal.as_bytes();
    let head = HEAD
        .map(|index| bytes[index] as char)
        .iter()
        .collect::<String>();
    let tail = TAIL
        .map(|index| bytes[index] as char)
        .iter()
        .collect::<String>();
    let middle = digest
        .iter()
        .zip(XOR)
        .map(|(byte, mask)| byte ^ mask)
        .collect::<Vec<_>>();
    let middle = base64::engine::general_purpose::STANDARD.encode(middle);
    format!("zzb{head}{middle}{tail}")
        .to_ascii_lowercase()
        .replace(['/', '+', '='], "")
}

#[cfg(test)]
fn map_encrypted_source_code(code: i64) -> QQMusicError {
    match code {
        1_000 | 4_000 => QQMusicError::AuthenticationExpired,
        2_000 => QQMusicError::Protocol,
        _ => QQMusicError::NotFound,
    }
}

fn upgrade_https(value: &str) -> String {
    value.trim().replacen("http://", "https://", 1)
}

fn write_fixture_wav(path: &std::path::Path, duration: Duration, seed: u32) -> std::io::Result<()> {
    use std::io::Write as _;

    const SAMPLE_RATE: u32 = 16_000;
    const CHANNELS: u16 = 1;
    const BITS_PER_SAMPLE: u16 = 16;
    let sample_count = (duration.as_secs_f64() * f64::from(SAMPLE_RATE)).round() as u32;
    let data_size = sample_count * u32::from(CHANNELS) * u32::from(BITS_PER_SAMPLE / 8);
    let mut writer = std::io::BufWriter::new(std::fs::File::create(path)?);

    writer.write_all(b"RIFF")?;
    writer.write_all(&(36_u32.saturating_add(data_size)).to_le_bytes())?;
    writer.write_all(b"WAVEfmt ")?;
    writer.write_all(&16_u32.to_le_bytes())?;
    writer.write_all(&1_u16.to_le_bytes())?;
    writer.write_all(&CHANNELS.to_le_bytes())?;
    writer.write_all(&SAMPLE_RATE.to_le_bytes())?;
    let byte_rate = SAMPLE_RATE * u32::from(CHANNELS) * u32::from(BITS_PER_SAMPLE / 8);
    writer.write_all(&byte_rate.to_le_bytes())?;
    let block_align = CHANNELS * (BITS_PER_SAMPLE / 8);
    writer.write_all(&block_align.to_le_bytes())?;
    writer.write_all(&BITS_PER_SAMPLE.to_le_bytes())?;
    writer.write_all(b"data")?;
    writer.write_all(&data_size.to_le_bytes())?;

    let root = 174.0 + f64::from(seed % 9) * 11.0;
    for sample_index in 0..sample_count {
        let time = f64::from(sample_index) / f64::from(SAMPLE_RATE);
        let phase = (time % 8.0) / 8.0;
        let envelope = (phase * std::f64::consts::PI).sin().powi(2);
        let chord = (time * root * std::f64::consts::TAU).sin()
            + 0.45 * (time * root * 1.5 * std::f64::consts::TAU).sin()
            + 0.25 * (time * root * 2.0 * std::f64::consts::TAU).sin();
        let sample = (chord * envelope * 1_600.0).clamp(f64::from(i16::MIN), f64::from(i16::MAX));
        writer.write_all(&(sample as i16).to_le_bytes())?;
    }
    writer.flush()
}

fn unix_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

#[cfg(test)]
mod catalog_tests;

#[cfg(test)]
mod recommend_tests;

#[cfg(test)]
mod tests {
    use super::account::AccountState;
    use super::transport::{TransportRequest, TransportResponse};
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use yaqmc_core::{
        audio::{AudioEngine, RodioAudioEngine},
        credentials::{MemoryCredentialStore, PlatformCredentialStore},
        media::{CachedMediaPreparer, MediaPreparer, PlaybackSourceResolver},
        storage::StorageService,
    };
    use yaqmc_provider_api::Artwork;

    #[test]
    fn shelf_heading_keeps_the_nickname_greeting_like_the_official_client() {
        // 官方会把昵称当问候语展示, 我们保持一致.
        assert_eq!(
            home_radar_heading("「𝙊𝙤𝙞𝙡𝙫𝙚」，这是你的惊喜好歌✨", Some("𝙊𝙤𝙞𝙡𝙫𝙚")),
            Some("「𝙊𝙤𝙞𝙡𝙫𝙚」，这是你的惊喜好歌✨".to_owned())
        );
        // 种子型/歌手型/固定文案照常保留.
        assert_eq!(
            home_radar_heading("听「周杰伦」的也在听", Some("𝙊𝙤𝙞𝙡𝙫𝙚")),
            Some("听「周杰伦」的也在听".to_owned())
        );
        assert_eq!(
            home_radar_heading("从你的红心歌曲开始探索", None),
            Some("从你的红心歌曲开始探索".to_owned())
        );
        // 只有整条标题就是一个昵称时才回退.
        assert_eq!(home_radar_heading("𝙊𝙤𝙞𝙡𝙫𝙚", Some("𝙊𝙤𝙞𝙡𝙫𝙚")), None);
        assert_eq!(home_radar_heading("   ", Some("𝙊𝙤𝙞𝙡𝙫𝙚")), None);
        assert_eq!(
            home_radar_heading("大家都在听", None),
            Some("大家都在听".to_owned())
        );
    }

    #[test]
    fn mv_playback_prefers_signed_freeflow_url_over_download_entry() {
        let url_set = qqmusic_api::models::mv::MvUrlSet {
            mp4: vec![
                qqmusic_api::models::mv::MvUrlItem {
                    url: vec!["https://cdn.invalid/direct".to_owned()],
                    freeflow_url: vec!["https://cdn.invalid/play.mp4?fname=signed".to_owned()],
                    code: 0,
                    file_size: 10,
                    ..Default::default()
                },
                qqmusic_api::models::mv::MvUrlItem {
                    url: vec!["https://cdn.invalid/larger-direct".to_owned()],
                    freeflow_url: Vec::new(),
                    code: 0,
                    file_size: 20,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let (source, url) = QQMusicService::select_mv_mp4_source(&url_set).expect("MV source");
        assert_eq!(source.file_size, 10);
        assert_eq!(url, "https://cdn.invalid/play.mp4?fname=signed");
    }

    #[test]
    fn home_cache_is_isolated_by_opaque_account_scope() {
        let session = |uin: &str, scope: &str| SessionRecord {
            version: 1,
            uin: uin.to_owned(),
            encrypted_uin: None,
            cookie_header: "qm_keyst=synthetic".to_owned(),
            expires_at_ms: 9_999,
            account_cache_scope: OpaqueAccountScope::parse(scope).expect("opaque scope"),
            login_credential: None,
        };
        let first = session("10001", "11111111111111111111111111111111");
        let second = session("20002", "22222222222222222222222222222222");

        let (first_key, first_kind) = home_cache_location(Some(&first));
        let (second_key, second_kind) = home_cache_location(Some(&second));
        let (guest_key, guest_kind) = home_cache_location(None);

        assert_ne!(first_key, second_key);
        assert!(!first_key.contains(&first.uin));
        assert!(!second_key.contains(&second.uin));
        assert_eq!(first_kind, cache::ACCOUNT_CACHE_KIND);
        assert_eq!(second_kind, cache::ACCOUNT_CACHE_KIND);
        assert_eq!(guest_key, GUEST_HOME_CACHE_KEY);
        assert_eq!(guest_kind, "metadata");
    }

    struct RecordingAccountTransport {
        calls: Arc<AtomicUsize>,
    }

    struct TypedSearchTransport {
        requests: std::sync::Mutex<Vec<serde_json::Value>>,
        headers: std::sync::Mutex<Vec<Vec<(String, String)>>>,
        rate_limit_once: AtomicBool,
        pending_search: AtomicBool,
    }

    impl TypedSearchTransport {
        fn new() -> Self {
            Self {
                requests: std::sync::Mutex::new(Vec::new()),
                headers: std::sync::Mutex::new(Vec::new()),
                rate_limit_once: AtomicBool::new(false),
                pending_search: AtomicBool::new(false),
            }
        }

        fn requests(&self) -> Vec<serde_json::Value> {
            self.requests
                .lock()
                .expect("typed search request lock")
                .clone()
        }

        fn headers(&self) -> Vec<Vec<(String, String)>> {
            self.headers
                .lock()
                .expect("typed search header lock")
                .clone()
        }
    }

    fn typed_search_response(search_type: i64) -> Vec<u8> {
        let body = match search_type {
            0 => serde_json::json!({
                "item_song": [{
                    "id": 101,
                    "mid": "SEARCH_SONG_MID",
                    "name": "Search Song",
                    "title": "Search Song",
                    "tag": 11,
                    "interval": 180,
                    "album": {"mid": "SEARCH_ALBUM_MID", "name": "Search Album"},
                    "singer": [{"mid": "SEARCH_ARTIST_MID", "name": "Search Artist"}],
                    "file": {},
                    "pay": {"pay_play": 0}
                }]
            }),
            1 => serde_json::json!({
                "singer": [{
                    "mid": "SEARCH_ARTIST_MID",
                    "name": "Search Artist",
                    "singer_pic": "https://y.gtimg.cn/music/photo_new/T001R500x500M000SEARCH_ARTIST_MID.jpg"
                }]
            }),
            2 => serde_json::json!({
                "item_album": [{
                    "mid": "SEARCH_ALBUM_MID",
                    "name": "Search Album",
                    "title": "Search Album",
                    "time_public": "2024-01-01",
                    "pic": "https://y.gtimg.cn/music/photo_new/T002R500x500M000SEARCH_ALBUM_MID.jpg",
                    "singer_list": [{"mid": "SEARCH_ARTIST_MID", "name": "Search Artist"}]
                }]
            }),
            3 => serde_json::json!({
                "item_songlist": [{
                    "dissid": "987654",
                    "dissname": "Search <em>Playlist</em>",
                    "logo": "https://y.gtimg.cn/music/photo_new/T002R500x500M000SEARCH_PLAYLIST.jpg",
                    "songnum": 42,
                    "nickname": "Search Creator"
                }]
            }),
            other => panic!("unexpected typed search type {other}"),
        };
        serde_json::to_vec(&serde_json::json!({
            "code": 0,
            "req_0": {
                "code": 0,
                "data": {
                    "meta": {"sum": 17, "perpage": 8},
                    "body": body
                }
            }
        }))
        .expect("typed search response JSON")
    }

    #[async_trait::async_trait]
    impl qqmusic_api::ApiTransport for TypedSearchTransport {
        async fn execute(
            &self,
            request: qqmusic_api::TransportRequest,
        ) -> qqmusic_api::Result<qqmusic_api::TransportResponse> {
            let qqmusic_api::HttpBody::Json(payload) = request.body else {
                panic!("typed search request must use JSON body");
            };
            self.requests
                .lock()
                .expect("typed search request lock")
                .push(payload.clone());
            self.headers
                .lock()
                .expect("typed search header lock")
                .push(request.headers.clone());
            if payload.get("qimeiParams").is_some() {
                return Ok(qqmusic_api::TransportResponse {
                    status: 200,
                    final_url: request.url,
                    headers: Vec::new(),
                    body: include_bytes!("../tests/fixtures/qqmusic/catalog/artist-qimei.json")
                        .to_vec(),
                });
            }
            let request_value = &payload["req_0"];
            let module = request_value["module"].as_str().unwrap_or_default();
            let method = request_value["method"].as_str().unwrap_or_default();
            let search_type = request_value["param"]["search_type"].as_i64().unwrap_or(-1);
            let body = if module == "music.search.SearchCgiService"
                && method == "DoSearchForQQMusicMobile"
            {
                assert_eq!(request.url, "https://u.y.qq.com/cgi-bin/musicu.fcg");
                if self.pending_search.load(Ordering::Acquire) {
                    std::future::pending::<()>().await;
                }
                if self.rate_limit_once.swap(false, Ordering::AcqRel) {
                    serde_json::to_vec(&serde_json::json!({
                        "code": 0,
                        "req_0": { "code": 2001, "data": {} }
                    }))
                    .expect("rate limit response JSON")
                } else {
                    typed_search_response(search_type)
                }
            } else if module == "music.getSession.session" && method == "GetSession" {
                assert_eq!(request.url, "https://u.y.qq.com/cgi-bin/musicu.fcg");
                include_bytes!("../tests/fixtures/qqmusic/catalog/artist-session.json").to_vec()
            } else {
                panic!("unexpected typed search request {module}/{method}");
            };
            Ok(qqmusic_api::TransportResponse {
                status: 200,
                final_url: request.url,
                headers: Vec::new(),
                body,
            })
        }
    }

    fn cookie_header(headers: &[(String, String)]) -> Option<&str> {
        headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("cookie"))
            .map(|(_, value)| value.as_str())
    }

    #[async_trait::async_trait]
    impl QqTransport for RecordingAccountTransport {
        async fn execute(
            &self,
            _request: TransportRequest,
        ) -> Result<TransportResponse, QQMusicError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            Err(QQMusicError::Protocol)
        }
    }

    #[tokio::test]
    async fn typed_search_uses_pinned_transport_params_and_maps_each_kind() {
        let transport = Arc::new(TypedSearchTransport::new());
        let catalog = qqmusic_api::Client::new_with_transport(
            None,
            Some(qqmusic_api::Platform::Web),
            transport.clone(),
        );
        let client = QQMusicClient {
            http: Client::new(),
            songlist_catalog: catalog.clone(),
            songlist_transport: transport.clone(),
            catalog,
            play_report_vkeys: Default::default(),
        };

        let song = client
            .search("MIRA", CatalogSearchKind::Song, 2, 8)
            .await
            .expect("song search");
        let artist = client
            .search("MIRA", CatalogSearchKind::Artist, 3, 7)
            .await
            .expect("artist search");
        let album = client
            .search("MIRA", CatalogSearchKind::Album, 1, 5)
            .await
            .expect("album search");
        let playlist = client
            .search("MIRA", CatalogSearchKind::Playlist, 4, 6)
            .await
            .expect("playlist search");

        assert!(
            matches!(song, SearchResult::Song { ref query, page: 2, has_more: true, items } if query == "MIRA" && items.len() == 1 && items[0].id == "qqmusic:track:SEARCH_SONG_MID" && items[0].is_original)
        );
        assert!(
            matches!(artist, SearchResult::Artist { ref query, page: 3, has_more: false, items } if query == "MIRA" && items.len() == 1 && items[0].id == "qqmusic:artist:SEARCH_ARTIST_MID")
        );
        assert!(
            matches!(album, SearchResult::Album { ref query, page: 1, has_more: true, items } if query == "MIRA" && items.len() == 1 && items[0].id == "qqmusic:album:SEARCH_ALBUM_MID")
        );
        assert!(
            matches!(playlist, SearchResult::Playlist { ref query, page: 4, has_more: false, items } if query == "MIRA" && items.len() == 1 && items[0].id == "qqmusic:playlist:987654" && items[0].title == "Search Playlist" && items[0].track_count == 42)
        );

        let search_requests = transport
            .requests()
            .into_iter()
            .filter(|request| request["req_0"]["module"] == "music.search.SearchCgiService")
            .collect::<Vec<_>>();
        assert_eq!(search_requests.len(), 4);
        for (request, (expected_type, expected_page, expected_limit)) in search_requests
            .iter()
            .zip([(0, 2, 8), (1, 3, 7), (2, 1, 5), (3, 4, 6)])
        {
            let param = &request["req_0"]["param"];
            assert_eq!(request["req_0"]["method"], "DoSearchForQQMusicMobile");
            assert_eq!(param["query"], "MIRA");
            assert_eq!(param["search_type"], expected_type);
            assert_eq!(param["num_per_page"], expected_limit);
            assert_eq!(param["page_num"], expected_page);
            assert_eq!(param["highlight"], 1);
            assert_eq!(param["grp"], 1);
            assert_eq!(param["selectors"], serde_json::json!({}));
            assert_eq!(param["vec_selectors"], serde_json::json!([]));
        }
    }

    #[tokio::test]
    async fn authenticated_search_sends_session_cookie_and_retries_rate_limit_once() {
        let transport = Arc::new(TypedSearchTransport::new());
        transport.rate_limit_once.store(true, Ordering::Release);
        let catalog = qqmusic_api::Client::new_with_transport(
            Some(qqmusic_api::Credential {
                musicid: 10001,
                str_musicid: "10001".to_owned(),
                musickey: "SYNTHETIC_SESSION_KEY".to_owned(),
                ..Default::default()
            }),
            Some(qqmusic_api::Platform::Web),
            transport.clone(),
        );

        let result = QQMusicClient::search_with_catalog(
            &catalog,
            "MIRA",
            CatalogSearchKind::Song,
            1,
            8,
            CancellationToken::new(),
        )
        .await
        .expect("search succeeds after one rate-limit retry");
        assert!(matches!(result, SearchResult::Song { items, .. } if items.len() == 1));

        let requests = transport.requests();
        let headers = transport.headers();
        let search_indices = requests
            .iter()
            .enumerate()
            .filter_map(|(index, request)| {
                (request["req_0"]["module"] == "music.search.SearchCgiService").then_some(index)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            search_indices.len(),
            2,
            "one limited attempt plus one retry"
        );
        for index in search_indices {
            let cookie =
                cookie_header(&headers[index]).expect("authenticated search Cookie header");
            assert!(cookie.contains("uin=10001"), "{cookie}");
            assert!(
                cookie.contains("qm_keyst=SYNTHETIC_SESSION_KEY"),
                "{cookie}"
            );
        }
    }

    #[tokio::test]
    async fn search_cancellation_interrupts_pending_network_work() {
        let transport = Arc::new(TypedSearchTransport::new());
        transport.pending_search.store(true, Ordering::Release);
        let catalog = qqmusic_api::Client::new_with_transport(
            None,
            Some(qqmusic_api::Platform::Web),
            transport.clone(),
        );
        let cancellation = CancellationToken::new();
        let task = tokio::spawn({
            let cancellation = cancellation.clone();
            async move {
                QQMusicClient::search_with_catalog(
                    &catalog,
                    "MIRA",
                    CatalogSearchKind::Song,
                    1,
                    8,
                    cancellation,
                )
                .await
            }
        });
        tokio::time::timeout(Duration::from_secs(1), async {
            while transport
                .requests()
                .iter()
                .all(|request| request["req_0"]["module"] != "music.search.SearchCgiService")
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("search request reaches transport");
        cancellation.cancel();
        let result = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("cancelled search terminates")
            .expect("search task joins");
        assert!(matches!(result, Err(QQMusicError::Cancelled)));
    }

    #[test]
    fn official_preview_mp3_uses_the_file_clock() {
        assert_eq!(resolved_playback_timeline(true, 193_000), (0, None));
        assert_eq!(
            resolved_playback_timeline(false, 193_000),
            (0, Some(193_000))
        );
    }

    #[test]
    fn signed_endpoint_signature_matches_published_vector() {
        let body = br#"{"module":"music.search.SearchCgiService","method":"DoSearchForQQMusicMobile","param":{"searchid":"xxx","query":"asdfsadf","search_type":0,"num_per_page":10,"page_num":1,"highlight":1,"grp":1}}"#;
        assert_eq!(
            qq_request_signature(body),
            "zzb226c4cd6u6x73owgk9ltzzy8yktygb3187a9d"
        );
    }

    #[test]
    fn owner_loss_from_sync_host_context_uses_the_supplied_runtime_handle() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("current-thread runtime");
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = Arc::new(
            QQMusicService::new(
                storage,
                Arc::new(MemoryCredentialStore::default()),
                root.path().join("fixtures"),
            )
            .expect("service"),
        );
        let launch = runtime
            .block_on(service.start_oauth_login(OAuthLoginProvider::Qq))
            .expect("OAuth launch");

        assert!(service.cancel_login_owner_on_runtime("sync-host-test", runtime.handle()));

        let snapshot = runtime.block_on(async {
            for _ in 0..8 {
                let snapshot = service.account_snapshot().await;
                if snapshot.state_name() == "cancelled" {
                    return snapshot;
                }
                tokio::task::yield_now().await;
            }
            panic!("owner-loss cleanup was not scheduled on the supplied runtime");
        });
        assert_eq!(snapshot.state_name(), "cancelled");
        assert!(!runtime.block_on(service.is_oauth_login(&launch.attempt_id)));
    }

    #[test]
    fn encrypted_source_payload_uses_the_exact_dynamic_module_key() {
        let payload = encrypted_source_payload(
            "fixture-auth",
            "10001",
            "2",
            "TRACKMID",
            vec!["AIM0INTERNALMID.mflac".to_owned()],
            vec!["AIM0TRACKMID.mflac".to_owned()],
            "1234567890".to_owned(),
        );

        assert!(payload.get(QQ_EVKEY_MODULE_KEY).is_some());
        assert!(payload.get("module_key").is_none());
        assert_eq!(
            payload.pointer(&format!("/{QQ_EVKEY_MODULE_KEY}/method")),
            Some(&Value::String("CgiGetEVkey".to_owned()))
        );
        assert_eq!(
            payload
                .pointer(&format!("/{QQ_EVKEY_MODULE_KEY}/param/filename/0"))
                .and_then(Value::as_str),
            Some("AIM0INTERNALMID.mflac")
        );
        assert_eq!(
            payload
                .pointer(&format!("/{QQ_EVKEY_MODULE_KEY}/param/musicfile/0"))
                .and_then(Value::as_str),
            Some("AIM0TRACKMID.mflac")
        );
        assert_eq!(
            payload
                .pointer(&format!("/{QQ_EVKEY_MODULE_KEY}/param/songmid/0"))
                .and_then(Value::as_str),
            Some("TRACKMID")
        );
        assert_eq!(
            payload
                .pointer(&format!("/{QQ_EVKEY_MODULE_KEY}/param/songtype/0"))
                .and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(
            payload
                .pointer(&format!("/{QQ_EVKEY_MODULE_KEY}/param/uin"))
                .and_then(Value::as_str),
            Some("10001")
        );
    }

    #[test]
    fn encrypted_source_codes_only_expire_explicitly_invalid_sessions() {
        assert!(matches!(
            map_encrypted_source_code(1_000),
            QQMusicError::AuthenticationExpired
        ));
        assert!(matches!(
            map_encrypted_source_code(4_000),
            QQMusicError::AuthenticationExpired
        ));
        assert!(matches!(
            map_encrypted_source_code(2_000),
            QQMusicError::Protocol
        ));
        assert!(matches!(
            map_encrypted_source_code(104_003),
            QQMusicError::NotFound
        ));
    }

    #[tokio::test]
    async fn current_track_quality_override_is_scoped_and_does_not_replace_the_default() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = QQMusicService::new(
            storage,
            Arc::new(MemoryCredentialStore::default()),
            root.path().join("fixtures"),
        )
        .expect("service");
        *service.preferred_quality.write().await = AudioQualityPreference::High;

        service
            .set_current_quality("TRACK_A".to_owned(), AudioQualityPreference::Master)
            .await
            .expect("set current quality");

        assert_eq!(
            service.playback_quality_for("TRACK_A").await,
            AudioQualityPreference::Master
        );
        assert_eq!(
            service.playback_quality_for("TRACK_B").await,
            AudioQualityPreference::High
        );
        assert_eq!(
            service.playback_quality_for("TRACK_A").await,
            AudioQualityPreference::High
        );
    }

    #[test]
    fn preferred_quality_is_profile_scoped_and_default_legacy_migrates_once() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = StorageService::open(root.path().join("data"), root.path().join("cache"))
            .expect("storage");
        let default_profile =
            ProviderProfileKey::default_profile("qqmusic").expect("default profile");
        let work_profile = ProviderProfileKey::new("qqmusic", "work").expect("work profile");

        storage
            .set_setting("preferred-quality", "high")
            .expect("legacy quality");
        assert_eq!(
            QQMusicService::load_preferred_quality(&storage, &default_profile)
                .expect("default quality"),
            AudioQualityPreference::High
        );
        assert_eq!(
            storage
                .get_setting("preferred-quality:qqmusic:default")
                .expect("scoped quality"),
            Some("high".to_owned())
        );

        // Once migrated, the scoped slot remains authoritative even if an old
        // caller changes the compatibility key.
        storage
            .set_setting("preferred-quality", "lossless")
            .expect("updated legacy quality");
        assert_eq!(
            QQMusicService::load_preferred_quality(&storage, &default_profile)
                .expect("migrated default quality"),
            AudioQualityPreference::High
        );

        // Alternate profiles neither read nor create the legacy slot.
        assert_eq!(
            QQMusicService::load_preferred_quality(&storage, &work_profile).expect("work quality"),
            AudioQualityPreference::Automatic
        );
        assert_eq!(
            storage
                .get_setting("preferred-quality:qqmusic:work")
                .expect("work scoped quality"),
            None
        );
        assert_eq!(
            storage
                .get_setting("preferred-quality")
                .expect("legacy quality"),
            Some("lossless".to_owned())
        );
    }

    #[test]
    fn encrypted_lossless_and_master_candidates_use_internal_media_mid_filenames() {
        let candidates = source_candidates("TRACK_MID", "MEDIA_MID");
        let encrypted = candidates
            .iter()
            .filter(|candidate| candidate.encrypted)
            .map(|candidate| (candidate.quality, candidate.filename.as_str()))
            .collect::<Vec<_>>();

        assert_eq!(
            encrypted,
            vec![
                (AudioQuality::Master, "AIM0MEDIA_MID.mflac"),
                (AudioQuality::Lossless, "F0M0MEDIA_MID.mflac"),
            ]
        );
    }

    #[test]
    fn hi_res_candidate_uses_the_clear_rs01_flac_filename() {
        let candidate = source_candidates("TRACK_MID", "MEDIA_MID")
            .into_iter()
            .find(|candidate| candidate.quality == AudioQuality::HiRes)
            .expect("Hi-Res candidate");

        assert_eq!(candidate.filename, "RS01MEDIA_MID.flac");
        assert_eq!(candidate.format, AudioFormat::Flac);
        assert!(!candidate.encrypted);
    }

    #[test]
    fn catalog_distinguishes_explicitly_missing_qualities_from_omitted_sizes() {
        let raw: NewSongDto = serde_json::from_value(json!({
            "mid": "TRACK", "name": "Track", "file": {
                "size_128mp3": 128, "size_flac": 0, "size_hires": 0, "size_new": [0]
            }
        }))
        .unwrap();
        let song = serde_json::to_value(normalize_new_song(raw).unwrap()).unwrap();
        assert_eq!(
            song["unavailableQualities"],
            json!(["lossless", "hi-res", "master"])
        );
        let raw: OldSongDto = serde_json::from_value(json!({
            "songmid": "TRACK", "songname": "Track", "size128": 128
        }))
        .unwrap();
        let partial = serde_json::to_value(normalize_old_song(raw, 1).unwrap()).unwrap();
        assert!(partial.get("unavailableQualities").is_none());
    }

    #[test]
    fn typed_catalog_preserves_aac_and_does_not_treat_defaulted_sizes_as_evidence() {
        let file: qqmusic_api::File = serde_json::from_value(json!({
            "size_96aac": 256, "size_new": [0]
        }))
        .unwrap();
        let inventory = CatalogFileSizes::from(&file);
        assert_eq!(inventory.unavailable(), vec![AudioQuality::Master]);
        let formats = inventory.formats();
        assert_eq!(formats.len(), 1);
        assert_eq!(
            (formats[0].quality, formats[0].codec),
            (AudioQuality::Standard, AudioCodec::Aac)
        );
        assert!(CatalogFileSizes::from(&qqmusic_api::File::default())
            .unavailable()
            .is_empty());
    }

    #[test]
    fn native_catalog_hires_fields_preserve_sample_rate_and_bit_depth() {
        let file: NewFileDto = serde_json::from_value(json!({
            "size_hires": 42,
            "hires_sample": 96_000,
            "hires_bitdepth": 24
        }))
        .expect("Hi-Res file metadata");

        assert_eq!(
            file.sizes.formats(),
            vec![AudioFormatInfo {
                quality: AudioQuality::HiRes,
                codec: AudioCodec::Flac,
                bitrate_kbps: None,
                sample_rate_hz: Some(96_000),
                bit_depth: Some(24),
                lossless: true,
            }]
        );
    }

    #[test]
    fn encrypted_musicfile_uses_song_mid_and_preserves_format() {
        assert_eq!(
            encrypted_musicfile("AIM0INTERNAL_MID.mflac", "TRACK_MID").expect("valid filename"),
            "AIM0TRACK_MID.mflac"
        );
        assert!(encrypted_musicfile("invalid", "TRACK_MID").is_err());
        assert!(encrypted_musicfile("AIM0INTERNAL.mflac", "../secret").is_err());
    }

    #[test]
    fn catalog_status_serialization_contains_no_account_projection() {
        let value = serde_json::to_value(ProviderStatus {
            provider_id: "qqmusic".to_owned(),
            display_name: "QQ Music".to_owned(),
            connection: "online".to_owned(),
            message: "Public catalog access is available.".to_owned(),
            preferred_quality: AudioQualityPreference::Automatic,
            capabilities: CatalogProviderCapabilities {
                search: true,
                album: true,
                artist: true,
                playlist: true,
                lyrics: true,
                word_timed_lyrics: true,
                streaming: true,
                quality_selection: true,
            },
        })
        .expect("catalog status serializes");

        assert!(value.get("account").is_none());
        let capabilities = value["capabilities"]
            .as_object()
            .expect("capabilities object");
        assert_eq!(capabilities.len(), 8);
        for forbidden in [
            "account",
            "favoriteRead",
            "favoriteWrite",
            "playlistRead",
            "playlistWrite",
            "qrLogin",
        ] {
            assert!(capabilities.get(forbidden).is_none());
        }
    }

    #[test]
    fn local_recent_history_replaces_older_remote_duplicates_and_keeps_time_order() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/qqmusic/search-song.json"))
                .expect("search fixture");
        let raw: NewSongDto = serde_json::from_value(
            fixture
                .pointer("/data/song/list/0")
                .cloned()
                .expect("song fixture"),
        )
        .expect("song DTO");
        let mut remote_song = normalize_new_song(raw).expect("song normalizes");
        let mut local_song = remote_song.clone();
        local_song.title = "Locally remembered title".to_owned();
        let second_song = Song {
            id: "qqmusic:track:SECOND".to_owned(),
            title: "Second".to_owned(),
            ..remote_song.clone()
        };
        remote_song.title = "Older remote title".to_owned();
        let remote = Page {
            items: vec![RemotePlayHistoryItem {
                song: remote_song,
                played_at_ms: Some(100),
                source: RemotePlayHistorySource::QqmusicAccount,
            }],
            next_cursor: None,
            total: Some(1),
            fetched_at_ms: 1,
            stale: false,
            auth_revision: 3,
        };
        let merged = merge_recent_history(
            remote,
            vec![
                RemotePlayHistoryItem {
                    song: local_song,
                    played_at_ms: Some(300),
                    source: RemotePlayHistorySource::LocalPlayback,
                },
                RemotePlayHistoryItem {
                    song: second_song,
                    played_at_ms: Some(200),
                    source: RemotePlayHistorySource::LocalPlayback,
                },
            ],
            100,
        );

        assert_eq!(merged.items.len(), 2);
        assert_eq!(merged.items[0].song.title, "Locally remembered title");
        assert_eq!(
            merged.items[0].source,
            RemotePlayHistorySource::LocalPlayback
        );
        assert_eq!(merged.items[1].song.id, "qqmusic:track:SECOND");
    }

    #[test]
    fn queue_history_scope_requires_provider_and_profile_for_same_and_different_tracks() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/qqmusic/search-song.json"))
                .expect("search fixture");
        let raw: NewSongDto = serde_json::from_value(
            fixture
                .pointer("/data/song/list/0")
                .cloned()
                .expect("song fixture"),
        )
        .expect("song DTO");
        let base = normalize_new_song(raw).expect("song normalizes");
        let default_profile =
            ProviderProfileKey::default_profile("qqmusic").expect("default profile");
        let work_profile = ProviderProfileKey::new("qqmusic", "work").expect("work profile");

        let mut default_same = base.clone();
        default_same.id = "qqmusic:track:SAME".to_owned();
        let mut work_same = default_same.clone();
        work_same
            .provider
            .as_mut()
            .expect("same track scope")
            .profile_id = work_profile.profile_id.clone();
        let mut default_other = base.clone();
        default_other.id = "qqmusic:track:DEFAULT_ONLY".to_owned();
        let mut work_other = base;
        work_other.id = "qqmusic:track:WORK_ONLY".to_owned();
        work_other
            .provider
            .as_mut()
            .expect("work track scope")
            .profile_id = work_profile.profile_id.clone();

        let queue = [default_same, work_same, default_other, work_other];
        let default_ids = queue
            .iter()
            .filter(|song| song_matches_profile(song, &default_profile))
            .map(|song| song.id.as_str())
            .collect::<Vec<_>>();
        let work_ids = queue
            .iter()
            .filter(|song| song_matches_profile(song, &work_profile))
            .map(|song| song.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(
            default_ids,
            ["qqmusic:track:SAME", "qqmusic:track:DEFAULT_ONLY"]
        );
        assert_eq!(work_ids, ["qqmusic:track:SAME", "qqmusic:track:WORK_ONLY"]);
    }

    #[test]
    fn recent_history_falls_back_only_for_provider_availability_and_shape_failures() {
        for error in [
            QQMusicError::Offline,
            QQMusicError::Timeout,
            QQMusicError::RateLimited,
            QQMusicError::SchemaChanged,
            QQMusicError::MalformedResponse,
            QQMusicError::Protocol,
            QQMusicError::UnsupportedOperation,
        ] {
            assert!(recent_history_fallback_eligible(&error));
        }
        assert!(!recent_history_fallback_eligible(
            &QQMusicError::AuthenticationExpired
        ));
        assert!(!recent_history_fallback_eligible(&QQMusicError::Storage));
    }

    #[tokio::test]
    async fn public_catalog_does_not_use_the_account_transport() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let album = Album {
            id: "qqmusic:album:fixture".to_owned(),
            title: "Fixture album".to_owned(),
            artist: ArtistSummary {
                id: "qqmusic:artist:fixture".to_owned(),
                name: "Fixture artist".to_owned(),
            },
            artwork: Artwork {
                src: "/cover.svg".to_owned(),
                alt: "Fixture cover".to_owned(),
                dominant_color: "#000000".to_owned(),
                variants: Vec::new(),
            },
            release_year: 2026,
            genre: "Fixture".to_owned(),
            description: "Cached public catalog fixture".to_owned(),
            tracks: Vec::new(),
        };
        storage
            .put_json(
                GUEST_HOME_CACHE_KEY,
                "metadata",
                &HomeFeed {
                    featured: FeaturedRelease {
                        eyebrow: "FIXTURE".to_owned(),
                        album,
                    },
                    recently_played: Vec::new(),
                    made_for_you: Vec::new(),
                    new_releases: Vec::new(),
                    guess_songlist: None,
                    recommended_songlists: Vec::new(),
                    daily_songlist: None,
                    new_song_songlist: None,
                    home_shortcuts: Vec::new(),
                    radar_based_on_song: None,
                    radar_title: None,
                    radar_songs: Vec::new(),
                },
                METADATA_TTL_MS,
            )
            .expect("cache fixture");
        let calls = Arc::new(AtomicUsize::new(0));
        let account_transport: Arc<dyn QqTransport> = Arc::new(RecordingAccountTransport {
            calls: Arc::clone(&calls),
        });
        let clock: Arc<dyn Clock> = Arc::new(clock::ManualClock::new(4_200));
        let service = QQMusicService::new_with_runtime(
            Arc::clone(&storage),
            Arc::new(MemoryCredentialStore::default()),
            root.path().join("fixtures"),
            account_transport,
            clock,
        )
        .expect("service");

        let home = service.home(false).await.expect("cached public home");

        assert_eq!(home.featured.album.id, "qqmusic:album:fixture");
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert_eq!(service.clock.now_ms(), 4_200);
    }

    #[tokio::test]
    async fn home_restores_the_session_once_and_reuses_a_concurrent_refresh() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let album = Album {
            id: "qqmusic:album:fixture".to_owned(),
            title: "Fixture album".to_owned(),
            artist: ArtistSummary {
                id: "qqmusic:artist:fixture".to_owned(),
                name: "Fixture artist".to_owned(),
            },
            artwork: Artwork {
                src: "/cover.svg".to_owned(),
                alt: "Fixture cover".to_owned(),
                dominant_color: "#000000".to_owned(),
                variants: Vec::new(),
            },
            release_year: 2026,
            genre: "Fixture".to_owned(),
            description: "Cached public catalog fixture".to_owned(),
            tracks: Vec::new(),
        };
        storage
            .put_json(
                GUEST_HOME_CACHE_KEY,
                "metadata",
                &HomeFeed {
                    featured: FeaturedRelease {
                        eyebrow: "FIXTURE".to_owned(),
                        album,
                    },
                    recently_played: Vec::new(),
                    made_for_you: Vec::new(),
                    new_releases: Vec::new(),
                    guess_songlist: None,
                    recommended_songlists: Vec::new(),
                    daily_songlist: None,
                    new_song_songlist: None,
                    home_shortcuts: Vec::new(),
                    radar_based_on_song: None,
                    radar_title: None,
                    radar_songs: Vec::new(),
                },
                METADATA_TTL_MS,
            )
            .expect("cache fixture");
        let calls = Arc::new(AtomicUsize::new(0));
        let account_transport: Arc<dyn QqTransport> = Arc::new(RecordingAccountTransport {
            calls: Arc::clone(&calls),
        });
        let clock: Arc<dyn Clock> = Arc::new(clock::ManualClock::new(4_200));
        let service = QQMusicService::new_with_runtime(
            Arc::clone(&storage),
            Arc::new(MemoryCredentialStore::default()),
            root.path().join("fixtures"),
            account_transport,
            clock,
        )
        .expect("service");

        // 首页请求自己补齐启动恢复; Core 之后的 restore_session 不应重复恢复/发布状态.
        let home = service.home(false).await.expect("cached public home");
        assert_eq!(home.featured.album.id, "qqmusic:album:fixture");
        assert_eq!(service.account_snapshot().await.revision, 2);
        service.restore_session().await;
        assert_eq!(service.account_snapshot().await.revision, 2);

        // 一次刷新等待构建锁期间另一份构建已经完成: 应直接复用刚写好的缓存.
        *service
            .home_last_build
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(HomeBuildStamp {
            cache_key: GUEST_HOME_CACHE_KEY.to_owned(),
            completed_at: Instant::now() + Duration::from_secs(5),
        });
        let refreshed = service
            .home(true)
            .await
            .expect("concurrent refresh reuses the completed build");
        assert_eq!(refreshed.featured.album.id, "qqmusic:album:fixture");
        assert_eq!(calls.load(Ordering::Acquire), 0);
    }

    #[test]
    fn sanitized_search_fixture_normalizes_provider_identity_and_formats() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/fixtures/qqmusic/search-song.json"))
                .expect("sanitized fixture parses");
        let raw: NewSongDto = serde_json::from_value(
            fixture
                .pointer("/data/song/list/0")
                .cloned()
                .expect("song fixture"),
        )
        .expect("song DTO");
        let song = normalize_new_song(raw).expect("song normalizes");
        assert_eq!(song.id, "qqmusic:track:SANITIZED_TRACK_MID");
        assert_eq!(song.title, "Fixture & Song");
        assert_eq!(
            song.provider
                .as_ref()
                .expect("provider")
                .media_id
                .as_deref(),
            Some("SANITIZED_MEDIA_MID")
        );
        assert!(song
            .audio_formats
            .iter()
            .any(|format| format.codec == AudioCodec::Flac));
        assert_eq!(song.playback_capability, Some(PlaybackCapability::Full));
    }

    #[test]
    fn typed_daily_songlist_preserves_provider_metadata_and_actual_tracks() {
        const DAILY_SONGLIST_ID: i64 = 7_654_321;
        let mut response = qqmusic_api::models::songlist::GetSonglistDetailResponse::default();
        response.info.base.id = DAILY_SONGLIST_ID;
        response.info.base.title = "Synthetic listener's private daily mix".to_owned();
        response.info.base.desc = "Provider supplied description".to_owned();
        response.info.base.picurl = "https://y.qq.com/m/resource/calendar/0901_300.jpg".to_owned();
        response.info.creator.musicid = 10_001;
        response.info.creator.encrypt_uin = "PUBLIC_CREATOR_ID".to_owned();
        response.info.creator.nick = "Provider curator".to_owned();
        response.songs.push(
            serde_json::from_value(json!({
                "id": 1001,
                "mid": "DAILY_TRACK_MID",
                "name": "Provider track",
                "title": "Provider track",
                "interval": 180,
                "singer": [{ "mid": "ARTIST_MID", "name": "Provider artist" }],
                "album": { "mid": "ALBUM_MID", "name": "Provider album" },
                "file": { "media_mid": "MEDIA_MID", "size_128mp3": 4096 }
            }))
            .expect("typed song fixture"),
        );

        let playlist =
            normalize_qm_songlist(response, DAILY_SONGLIST_ID).expect("songlist normalizes");

        assert_eq!(playlist.title, "Synthetic listener's private daily mix");
        assert_eq!(playlist.description, "Provider supplied description");
        assert_eq!(playlist.owner.display_name, "Provider curator");
        assert_eq!(
            playlist.artwork.src,
            "https://y.qq.com/m/resource/calendar/0901_300.jpg"
        );
        assert_eq!(playlist.tracks.len(), 1);
        assert_eq!(playlist.tracks[0].title, "Provider track");
    }

    #[test]
    fn typed_search_previews_use_only_real_mids_for_entity_ids() {
        let artist: qqmusic_api::models::search::SingerSearch = serde_json::from_value(json!({
            "mid": "ARTIST_MID",
            "name": "Fixture Artist",
            "pic": "https://y.gtimg.cn/music/photo_new/T001R500x500M000ARTIST_MID.jpg"
        }))
        .expect("singer search fixture");
        assert_eq!(
            normalize_qm_artist_preview(artist)
                .expect("artist preview")
                .id,
            "qqmusic:artist:ARTIST_MID"
        );

        let missing_artist: qqmusic_api::models::search::SingerSearch =
            serde_json::from_value(json!({ "name": "No Mid" }))
                .expect("missing singer mid fixture");
        assert!(normalize_qm_artist_preview(missing_artist)
            .expect("artist preview")
            .id
            .is_empty());

        let album: qqmusic_api::models::search::AlbumSearch = serde_json::from_value(json!({
            "albumMID": "ALBUM_MID",
            "albumName": "Fixture Album",
            "singer_list": [{ "mid": "ARTIST_MID", "name": "Fixture Artist" }]
        }))
        .expect("album search fixture");
        let preview = normalize_qm_album_preview(album).expect("album preview");
        assert_eq!(preview.id, "qqmusic:album:ALBUM_MID");
        assert_eq!(preview.artist.id, "qqmusic:artist:ARTIST_MID");
    }

    #[test]
    fn numeric_album_ids_use_detail_mid_for_identity_and_artwork() {
        let mut detail = qqmusic_api::models::album::AlbumDetail::default();
        detail.base.id = 67_421_058;
        detail.base.mid = "003ryYZm47hg1r".to_owned();
        detail.base.name = "LIVE Album".to_owned();
        let singer = qqmusic_api::models::base::Singer {
            mid: "ARTIST_MID".to_owned(),
            name: "Fixture Artist".to_owned(),
            ..Default::default()
        };

        let album = normalize_qm_album(
            "67421058",
            crate::qmapi::catalog::AlbumCatalog {
                detail,
                singers: vec![singer],
                tracks: Vec::new(),
            },
        )
        .expect("album normalizes");

        assert_eq!(album.id, "qqmusic:album:003ryYZm47hg1r");
        assert!(album
            .artwork
            .src
            .contains("T002R300x300M000003ryYZm47hg1r.jpg"));
        assert!(!album.artwork.src.contains("67421058"));
    }

    #[test]
    fn artist_normalization_uses_the_homepage_avatar_when_singer_pic_is_empty() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/qqmusic/catalog/artist-info.json"
        ))
        .expect("artist info fixture parses");
        let info = serde_json::from_value(
            fixture
                .pointer("/req_0/data")
                .cloned()
                .expect("artist info payload"),
        )
        .expect("homepage header model");
        let description = serde_json::from_value(json!({
            "singer_list": [{
                "basic_info": { "singer_mid": "ARTIST_MID", "name": "Typed Artist" },
                "ex_info": { "desc": "Typed biography" }
            }]
        }))
        .expect("artist description model");
        let album = serde_json::from_value(json!({
            "albumMid": "ALBUM_MID",
            "albumName": "Typed Album",
            "publishDate": "2026-01-01",
            "tags": []
        }))
        .expect("artist album model");

        let artist = normalize_qm_artist(
            "ARTIST_MID",
            crate::qmapi::catalog::ArtistCatalog {
                info,
                description,
                top_songs: Vec::new(),
                albums: vec![album],
            },
        )
        .expect("artist normalizes");

        assert_eq!(
            artist.artwork.src,
            "https://y.gtimg.cn/music/common/upload/t_celebrity_certification/2077625.jpg"
        );
        assert_eq!(artist.albums.len(), 1);
        assert_eq!(artist.description, "Typed biography");
    }

    #[test]
    fn typed_search_cache_key_is_versioned_and_category_scoped() {
        let song = search_cache_key("MIRA", CatalogSearchKind::Song, 2, 8);
        let artist = search_cache_key("MIRA", CatalogSearchKind::Artist, 2, 8);
        let playlist = search_cache_key("MIRA", CatalogSearchKind::Playlist, 2, 8);
        assert!(song.starts_with("qqmusic:search:v4:song:"));
        assert!(artist.starts_with("qqmusic:search:v4:artist:"));
        assert!(playlist.starts_with("qqmusic:search:v4:playlist:"));
        assert_ne!(
            search_cache_key("中文。", CatalogSearchKind::Song, 1, 8),
            search_cache_key("中文?", CatalogSearchKind::Song, 1, 8)
        );
        assert_ne!(
            search_cache_key(&"a".repeat(81), CatalogSearchKind::Song, 1, 8),
            search_cache_key(
                &format!("{}b", "a".repeat(80)),
                CatalogSearchKind::Song,
                1,
                8
            )
        );
        assert_ne!(song, artist);
        assert_ne!(song, playlist);
    }

    #[test]
    fn album_cache_key_invalidates_numeric_id_artwork_entries() {
        assert_eq!(album_cache_key("67421058"), "qqmusic:album:v2:67421058");
        assert_ne!(album_cache_key("67421058"), "qqmusic:album:67421058");
    }

    #[test]
    fn artist_catalog_cache_and_validation_are_scoped_to_the_exact_page() {
        let song_key = artist_catalog_cache_key("ARTIST_MID", ArtistCatalogKind::Song, 2, 8);
        assert_eq!(song_key, "qqmusic:artist-catalog:v3:song:ARTIST_MID:2:8");
        assert_eq!(
            artist_cache_key("ARTIST_MID"),
            "qqmusic:artist:v2:ARTIST_MID"
        );
        assert_ne!(
            song_key,
            artist_catalog_cache_key("ARTIST_MID", ArtistCatalogKind::Album, 2, 8)
        );
        assert_ne!(
            song_key,
            artist_catalog_cache_key("ARTIST_MID", ArtistCatalogKind::Mv, 2, 8)
        );
        assert_ne!(
            song_key,
            artist_catalog_cache_key("ARTIST_MID", ArtistCatalogKind::Song, 3, 8)
        );

        let page = ArtistCatalogPage::Song {
            artist_id: "qqmusic:artist:ARTIST_MID".to_owned(),
            page: 2,
            has_more: true,
            items: Vec::new(),
        };
        assert!(artist_catalog_result_matches(
            &page,
            "qqmusic:artist:ARTIST_MID",
            ArtistCatalogKind::Song,
            2
        ));
        assert!(!artist_catalog_result_matches(
            &page,
            "qqmusic:artist:OTHER",
            ArtistCatalogKind::Song,
            2
        ));
        assert!(!artist_catalog_result_matches(
            &page,
            "qqmusic:artist:ARTIST_MID",
            ArtistCatalogKind::Album,
            2
        ));

        let mv_page = ArtistCatalogPage::Mv {
            artist_id: "qqmusic:artist:ARTIST_MID".to_owned(),
            page: 2,
            has_more: false,
            items: Vec::new(),
        };
        assert!(artist_catalog_result_matches(
            &mv_page,
            "qqmusic:artist:ARTIST_MID",
            ArtistCatalogKind::Mv,
            2
        ));
        assert!(!artist_catalog_result_matches(
            &mv_page,
            "qqmusic:artist:ARTIST_MID",
            ArtistCatalogKind::Album,
            2
        ));
    }

    #[test]
    fn artist_mv_preview_uses_the_playable_identifier_and_second_duration() {
        let preview = normalize_qm_artist_mv_preview(qqmusic_api::models::singer::VideoBrief {
            base: qqmusic_api::models::base::MV {
                id: 9,
                vid: "ARTIST_MV_VID".to_owned(),
                name: "Artist live video".to_owned(),
                ..Default::default()
            },
            picurl: "https://y.gtimg.cn/artist-mv.jpg".to_owned(),
            duration: 245,
            ..Default::default()
        })
        .expect("artist MV normalizes");

        assert_eq!(preview.id, "qqmusic:mv:ARTIST_MV_VID");
        assert_eq!(preview.title, "Artist live video");
        assert_eq!(preview.duration_ms, 245_000);
        assert!(preview.artwork.src.contains("artist-mv.jpg"));
    }

    #[test]
    fn typed_search_has_more_uses_only_nonnegative_total_and_page_limit() {
        assert!(!search_has_more(1, 1, 5));
        assert!(search_has_more(6, 1, 5));
        assert!(!search_has_more(-1, 1, 5));
    }

    #[test]
    fn typed_search_cache_entries_require_exact_query_kind_and_page() {
        let result = SearchResult::Song {
            query: "中文。".to_owned(),
            page: 3,
            has_more: false,
            items: Vec::new(),
        };
        assert!(search_result_matches(
            &result,
            "中文。",
            CatalogSearchKind::Song,
            3
        ));
        assert!(!search_result_matches(
            &result,
            "中文?",
            CatalogSearchKind::Song,
            3
        ));
        assert!(!search_result_matches(
            &result,
            "中文。",
            CatalogSearchKind::Artist,
            3
        ));
        assert!(!search_result_matches(
            &result,
            "中文。",
            CatalogSearchKind::Song,
            2
        ));
    }

    #[test]
    fn search_song_subtitle_is_cleaned_and_optional() {
        let raw: qqmusic_api::Song = serde_json::from_value(json!({
            "mid": "SONG_MID",
            "name": "起风了 (旧版)",
            "subtitle": "原曲：《<em>ヤキモチ</em>》—高桥优",
            "album": { "mid": "ALBUM_MID", "name": "Album" },
            "singer": [{ "mid": "ARTIST_MID", "name": "Artist" }]
        }))
        .expect("song fixture");
        let song = normalize_qm_song(raw, 1).expect("song normalizes");
        assert_eq!(song.subtitle.as_deref(), Some("原曲：《ヤキモチ》—高桥优"));

        let raw: qqmusic_api::Song = serde_json::from_value(json!({
            "mid": "SONG_MID",
            "name": "Song",
            "subtitle": "   ",
            "album": { "mid": "ALBUM_MID", "name": "Album" },
            "singer": [{ "mid": "ARTIST_MID", "name": "Artist" }]
        }))
        .expect("song fixture");
        let song = normalize_qm_song(raw, 1).expect("song normalizes");
        assert_eq!(song.subtitle, None);
    }

    #[test]
    fn invalid_nested_mids_are_non_clickable_and_not_provider_album_refs() {
        let raw: qqmusic_api::Song = serde_json::from_value(json!({
            "mid": "SONG_MID",
            "name": "Song",
            "album": { "mid": "ALBUM.MID", "name": "Album" },
            "singer": [{ "mid": "ARTIST.MID", "name": "Artist" }]
        }))
        .expect("song fixture");
        let song = normalize_qm_song(raw, 1).expect("song normalizes");
        assert!(song.album.id.is_empty());
        assert!(song.artists[0].id.is_empty());
        assert!(song.provider.expect("provider").album_id.is_none());

        let raw: NewSongDto = serde_json::from_value(json!({
            "mid": "SONG_MID",
            "name": "Song",
            "album": { "mid": "ALBUM.MID", "name": "Album" },
            "singer": [{ "mid": "ARTIST.MID", "name": "Artist" }]
        }))
        .expect("new song fixture");
        let song = normalize_new_song(raw).expect("new song normalizes");
        assert!(song.album.id.is_empty());
        assert!(song.artists[0].id.is_empty());
        assert!(song.provider.expect("provider").album_id.is_none());

        let raw: OldSongDto = serde_json::from_value(json!({
            "songmid": "SONG_MID",
            "songname": "Song",
            "albummid": "ALBUM.MID",
            "singer": [{ "mid": "ARTIST.MID", "name": "Artist" }]
        }))
        .expect("old song fixture");
        let song = normalize_old_song(raw, 1).expect("old song normalizes");
        assert!(song.album.id.is_empty());
        assert!(song.artists[0].id.is_empty());
        assert!(song.provider.expect("provider").album_id.is_none());
    }

    #[test]
    fn partial_album_fixture_preserves_official_preview_entitlement() {
        let response: Value =
            serde_json::from_str(include_str!("../tests/fixtures/qqmusic/album-partial.json"))
                .expect("partial fixture parses");
        let raw: OldSongDto = serde_json::from_value(
            response
                .pointer("/data/list/0")
                .cloned()
                .expect("album song"),
        )
        .expect("song dto");
        let song = normalize_old_song(raw, 1).expect("partial song normalizes");
        assert_eq!(
            song.playback_capability,
            Some(PlaybackCapability::Preview {
                start_ms: 30_000,
                end_ms: 90_000,
            })
        );
        assert!(matches!(song.availability, SongAvailability::Available));
    }

    #[test]
    fn catalog_entity_ids_reject_empty_and_wrong_type_values() {
        for value in ["", "   ", "qqmusic:album:ALBUM", "qqmusic:artist:ARTIST"] {
            assert!(matches!(
                catalog_entity_mid(value, "qqmusic:track:"),
                Err(QQMusicError::InvalidRequest)
            ));
        }
        assert_eq!(
            catalog_entity_mid("qqmusic:track:TRACK", "qqmusic:track:").expect("track id"),
            "TRACK"
        );
    }

    #[test]
    fn paid_track_without_preview_is_not_marked_playable() {
        let file = NewFileDto::default();
        let pay = NewPayDto {
            pay_play: 1,
            pay_month: 1,
        };
        let (availability, capability) = new_playability(&file, &pay);
        assert!(matches!(
            availability,
            SongAvailability::EntitlementRequired { .. }
        ));
        assert!(matches!(capability, PlaybackCapability::Unavailable { .. }));
    }

    #[test]
    fn malformed_negative_track_number_does_not_reject_a_search_page() {
        let raw: NewSongDto = serde_json::from_str(
            r#"{
                "mid":"TRACK",
                "title":"Fixture",
                "index_album":-31073,
                "singer":[{"mid":"ARTIST","name":"Artist"}],
                "album":{"mid":"ALBUM","name":"Album"},
                "file":{"media_mid":"MEDIA","size_128mp3":1024},
                "pay":{"pay_play":0}
            }"#,
        )
        .expect("negative provider value remains parseable");
        let song = normalize_new_song(raw).expect("song normalizes");

        assert_eq!(song.track_number, 1);
    }

    #[test]
    fn qrc_and_companion_lyrics_normalize_to_word_timing() {
        let raw = r#"<QrcInfos><LyricInfo LyricContent="[0,2000]Fixture(0,900) lyric(900,1100)&#10;[2500,1500]Second(2500,1500)" /></QrcInfos>"#;
        let mut document = parse_qrc_document("TRACK", raw).expect("QRC parses");
        attach_companion_lyrics(
            &mut document,
            Some("[00:00.00]Translation\n[00:02.50]Second translation"),
            Some("[00:00.00]Romanization"),
        );
        assert_eq!(document.sync_mode, LyricSyncMode::Word);
        assert_eq!(document.lines.len(), 2);
        assert_eq!(document.lines[0].words[1].start_ms, 900);
        assert_eq!(
            document.lines[0].translation.as_deref(),
            Some("Translation")
        );
        assert_eq!(
            document.lines[0].romanization.as_deref(),
            Some("Romanization")
        );
    }

    #[tokio::test]
    async fn lyrics_romanization_uses_qmapi_and_caches_only_provider_data() {
        struct LyricTransport {
            calls: AtomicUsize,
            lyric: &'static str,
            roma: &'static str,
        }
        #[async_trait::async_trait]
        impl qqmusic_api::ApiTransport for LyricTransport {
            async fn execute(
                &self,
                request: qqmusic_api::TransportRequest,
            ) -> qqmusic_api::Result<qqmusic_api::TransportResponse> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(request.url, "https://u.y.qq.com/cgi-bin/musicu.fcg");
                let qqmusic_api::HttpBody::Json(payload) = request.body else {
                    panic!("library lyric request must use JSON");
                };
                let request_data = &payload["req_0"];
                assert_eq!(request_data["module"], "music.musichallSong.PlayLyricInfo");
                assert_eq!(request_data["method"], "GetPlayLyricInfo");
                assert_eq!(request_data["param"]["songMID"], "TRACK");
                for field in ["qrc", "trans", "roma"] {
                    assert_eq!(request_data["param"][field], 1);
                }
                Ok(qqmusic_api::TransportResponse {
                    status: 200,
                    final_url: request.url,
                    headers: Vec::new(),
                    body: serde_json::to_vec(&json!({
                        "code": 0,
                        "req_0": { "code": 0, "data": {
                            "lyric": self.lyric,
                            "roma": self.roma,
                            "trans": "[00:01.00]Translation"
                        }}
                    }))?,
                })
            }
        }

        for (lyric, roma, expected) in [
            ("[1000,1000]十年(1000,1000)", "", None),
            (
                "[1000,1000]十年(1000,1000)",
                "[00:01.00]shi nian",
                Some("shi nian"),
            ),
            (
                "[1000,1000]夢ならば(1000,1000)",
                r#"<QrcInfos><LyricInfo LyricContent="[1000,1000]yu me na ra ba(1000,1000)" /></QrcInfos>"#,
                Some("yu me na ra ba"),
            ),
            (
                "[1000,1000]拦路雨(1000,1000)",
                "[1000,1000]laan lou jyu(1000,1000)",
                Some("laan lou jyu"),
            ),
        ] {
            let root = tempfile::tempdir().unwrap();
            let storage = Arc::new(
                StorageService::open(root.path().join("data"), root.path().join("cache")).unwrap(),
            );
            let mut service = QQMusicService::new(
                storage.clone(),
                Arc::new(MemoryCredentialStore::default()),
                root.path().join("fixtures"),
            )
            .unwrap();
            let transport = Arc::new(LyricTransport {
                calls: AtomicUsize::new(0),
                lyric,
                roma,
            });
            service.client.catalog = qqmusic_api::Client::new_with_transport(
                None,
                Some(qqmusic_api::Platform::Web),
                transport.clone(),
            );
            // An older normalization result must not bypass the library request.
            let stale = parse_lrc_document("TRACK", "[00:01.00]Stale");
            storage
                .put_json("qqmusic:lyrics:v6:TRACK", "lyrics", &stale, LYRIC_TTL_MS)
                .unwrap();
            let document = service
                .lyrics("qqmusic:track:TRACK".to_owned())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(document.lines[0].romanization.as_deref(), expected);
            assert_eq!(
                document.lines[0].translation.as_deref(),
                Some("Translation")
            );
            assert_eq!(document.lines[0].words[0].start_ms, 1000);
            assert_eq!(document.metadata.language, None);
            let cached = service
                .lyrics("qqmusic:track:TRACK".to_owned())
                .await
                .unwrap();
            assert_eq!(cached, Some(document));
            assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn qrc_romanization_companion_is_attached_and_fillers_are_dropped() {
        // Shape of a live GetPlayLyricInfo `roma` payload (Lemon, 000akynZ2Rbro5) after decryption.
        let main = "[0,529]Lemon(0,529)\n[1060,480]Credit(1060,480)\n[1547,1300]\u{5922}(1547,377)\u{306a}(1924,223)\u{3089}(2147,165)\u{3070}(2312,400)";
        let roma = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<QrcInfos>\n<LyricInfo LyricCount=\"1\">\n<Lyric_1 LyricType=\"1\" LyricContent=\"[ti:Lemon]\n[offset:0]\n[0,529](496,33)\n[1547,1300]yu (1547,224)me (1771,153)na (1924,223)ra (2147,165)ba (2312,400)\n\"/>\n</LyricInfo>\n</QrcInfos>";
        let mut document = parse_qrc_document("TRACK", main).expect("QRC parses");
        attach_companion_lyrics(
            &mut document,
            Some("[00:01.06]//\n[00:01.54]If it were a dream"),
            Some(roma),
        );
        assert_eq!(document.lines[0].romanization, None);
        // The credit filler at 1060 is dropped; its nearest remaining neighbour belongs to 1547.
        assert_eq!(document.lines[1].romanization, None);
        assert_eq!(document.lines[1].translation, None);
        assert_eq!(
            document.lines[2].romanization.as_deref(),
            Some("yu me na ra ba")
        );
        assert_eq!(
            document.lines[2].translation.as_deref(),
            Some("If it were a dream")
        );
    }

    #[test]
    fn qrc_parser_preserves_literal_parentheses_around_timed_words() {
        let raw = r#"[0,1000]Title ((100,400)Live)(500,500)"#;
        let document = parse_qrc_document("TRACK", raw).expect("QRC parses");

        assert_eq!(document.lines[0].text, "Title (Live)");
        assert_eq!(document.lines[0].words.len(), 2);
        assert_eq!(document.lines[0].words[1].text, "Live)");
    }

    #[test]
    fn lrc_parser_handles_offsets_multiple_timestamps_and_gaps() {
        let document = parse_lrc_document(
            "TRACK",
            "[offset:-120]\n[00:01.00][00:02.00]Repeated\n[00:04.50]Final",
        )
        .expect("LRC parses");
        assert_eq!(document.metadata.offset_ms, -120);
        assert_eq!(document.lines.len(), 3);
        assert_eq!(document.lines[1].start_ms, Some(2_000));
        assert_eq!(document.lines[2].start_ms, Some(4_500));
    }

    #[test]
    fn lrc_parser_supports_hour_minute_second_timestamps() {
        let document =
            parse_lrc_document("TRACK", "[00:00:00]Instrumental\n[01:02:03.25]Final cue")
                .expect("three-part LRC timestamps parse");

        assert_eq!(document.sync_mode, LyricSyncMode::Line);
        assert_eq!(document.lines[0].start_ms, Some(0));
        assert_eq!(document.lines[1].start_ms, Some(3_723_250));
    }

    #[test]
    fn playback_urls_accept_only_known_https_cdn_hosts() {
        assert!(normalize_cdn_url(
            "https://aqqmusic.tc.qq.com/amobile.music.tc.qq.com/",
            "C400fixture.m4a?vkey=redacted"
        )
        .is_ok());
        assert!(
            normalize_cdn_url("https://example.invalid/", "C400fixture.m4a?vkey=redacted").is_err()
        );
    }

    #[test]
    fn artwork_urls_accept_only_exact_https_origins_without_credentials() {
        for value in [
            "https://y.gtimg.cn/a.jpg",
            "https://y.gtimg.cn:443/a.jpg",
            "https://qpic.y.qq.com/a.jpg",
            "https://music-file.y.qq.com/songlist/cover.jpg",
        ] {
            assert!(is_allowed_artwork_url(value), "expected allowed: {value}");
        }
        for value in [
            "http://y.gtimg.cn/a.jpg",
            "https://sub.y.gtimg.cn/a.jpg",
            "https://user:password@y.gtimg.cn/a.jpg",
            "https://y.gtimg.cn:444/a.jpg",
            "https://aqqmusic.tc.qq.com/a.jpg",
            "https://music.tc.qq.com/a.jpg",
            "https://example.com/a.jpg",
            "http://music-file.y.qq.com/songlist/cover.jpg",
            "https://cdn.music-file.y.qq.com/songlist/cover.jpg",
            "https://user:password@music-file.y.qq.com/songlist/cover.jpg",
        ] {
            assert!(!is_allowed_artwork_url(value), "expected rejected: {value}");
        }
    }

    #[tokio::test]
    async fn artwork_uses_anonymous_library_downloads_and_reuses_the_core_cache() {
        struct ImageTransport {
            calls: AtomicUsize,
            status: u16,
        }
        #[async_trait::async_trait]
        impl qqmusic_api::ApiTransport for ImageTransport {
            async fn execute(
                &self,
                request: qqmusic_api::TransportRequest,
            ) -> qqmusic_api::Result<qqmusic_api::TransportResponse> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(request.method, qqmusic_api::HttpMethod::Get);
                assert_eq!(request.redirects, qqmusic_api::RedirectMode::None);
                assert_eq!(request.max_response_bytes, Some(5 * 1024 * 1024));
                assert!(request
                    .headers
                    .iter()
                    .any(|(name, value)| name.eq_ignore_ascii_case("cookie") && value.is_empty()));
                assert!(!request
                    .headers
                    .iter()
                    .any(|(name, value)| name.eq_ignore_ascii_case("authorization")
                        || value.contains("SYNTHETIC_SESSION_KEY")));
                Ok(qqmusic_api::TransportResponse {
                    status: self.status,
                    final_url: request.url,
                    headers: vec![
                        ("Content-Type".into(), "image/png".into()),
                        ("Location".into(), "https://qpic.y.qq.com/redirected".into()),
                    ],
                    body: vec![0, 1, 2, 3],
                })
            }
        }
        for status in [200, 307] {
            let root = tempfile::tempdir().unwrap();
            let storage = Arc::new(
                StorageService::open(root.path().join("data"), root.path().join("cache")).unwrap(),
            );
            let mut service = QQMusicService::new(
                storage.clone(),
                Arc::new(MemoryCredentialStore::default()),
                root.path().join("fixtures"),
            )
            .unwrap();
            let transport = Arc::new(ImageTransport {
                calls: AtomicUsize::new(0),
                status,
            });
            service.client.catalog = qqmusic_api::Client::new_with_transport(
                Some(qqmusic_api::Credential {
                    musicid: 10001,
                    musickey: "SYNTHETIC_SESSION_KEY".into(),
                    ..Default::default()
                }),
                None,
                transport.clone(),
            );
            let source = "https://qpic.y.qq.com/image.png";
            let result = service.artwork_data_uri(source.into()).await;
            if status == 200 {
                assert_eq!(result.unwrap(), "data:image/png;base64,AAECAw==");
                assert_eq!(
                    service.artwork_data_uri(source.into()).await.unwrap(),
                    "data:image/png;base64,AAECAw=="
                );
                assert_eq!(storage.stats().unwrap().artwork_entries, 1);
            } else {
                assert!(result.is_err());
                assert_eq!(storage.stats().unwrap().artwork_entries, 0);
            }
            assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
            assert!(service
                .artwork_data_uri("https://example.invalid/unsafe.png".into())
                .await
                .is_err());
            assert_eq!(transport.calls.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check"]
    async fn live_search_second_page_contract() {
        let client = QQMusicClient::new().expect("client");
        let result = client
            .search("花田错", CatalogSearchKind::Song, 2, 20)
            .await
            .expect("second search page");

        assert!(matches!(result, SearchResult::Song { page: 2, items, .. } if !items.is_empty()));
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check"]
    async fn live_playlist_search_contract() {
        let client = QQMusicClient::new().expect("client");
        let result = client
            .search("周杰伦", CatalogSearchKind::Playlist, 1, 20)
            .await
            .expect("playlist search");

        assert!(
            matches!(result, SearchResult::Playlist { page: 1, items, .. }
            if !items.is_empty()
                && items.iter().all(|item| item.id.starts_with("qqmusic:playlist:"))
                && items.iter().all(|item| !item.title.contains("<em>")))
        );
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check"]
    async fn live_music_video_search_and_source_contract() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = QQMusicService::new(
            storage,
            Arc::new(MemoryCredentialStore::default()),
            root.path().join("fixtures"),
        )
        .expect("service");
        let result = service
            .search("稻香".to_owned(), CatalogSearchKind::Mv, 1, 5)
            .await
            .expect("live MV search");
        let search_mv = match result {
            SearchResult::Mv { items, .. } => items.into_iter().next().expect("at least one MV"),
            _ => panic!("MV search returned another kind"),
        };
        assert!(!search_mv.title.is_empty());
        assert!(!search_mv.title.contains("<em>"));
        assert!(!search_mv.artist.is_empty());
        assert!(search_mv.duration_ms > 0);

        let playback = service
            .music_video(search_mv.id.clone())
            .await
            .expect("live MV source");
        assert_eq!(playback.video.id, search_mv.id);
        assert!(!playback.video.title.is_empty());
        assert!(playback.video.stream_url.is_empty());
        assert!(!playback.upstream_url.is_empty());
        assert!(playback.content_length > 0);
        assert!(playback
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("referer")
                && value == "https://y.qq.com/"));
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check; requires the real signed-in session in the platform keyring"]
    async fn live_authenticated_music_video_proxy_range_contract() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = QQMusicService::new(
            storage,
            Arc::new(PlatformCredentialStore::new()),
            root.path().join("fixtures"),
        )
        .expect("service");
        service.restore_session().await;
        assert_eq!(
            service.account_snapshot().await.state_name(),
            "authenticated"
        );
        let result = service
            .search("稻香".to_owned(), CatalogSearchKind::Mv, 1, 5)
            .await
            .expect("live authenticated MV search");
        let search_mv = match result {
            SearchResult::Mv { items, .. } => items.into_iter().next().expect("at least one MV"),
            _ => panic!("MV search returned another kind"),
        };
        let playback = service
            .music_video(search_mv.id)
            .await
            .expect("live authenticated MV source");
        assert!(playback
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("cookie")));

        let proxy = yaqmc_core::mv_proxy::MvStreamProxy::new();
        let published = proxy
            .publish(playback, service.http_client())
            .await
            .expect("publish live MV");
        assert!(published.stream_url.starts_with("http://127.0.0.1:"));
        let response = service
            .http_client()
            .get(published.stream_url)
            .header(reqwest::header::RANGE, "bytes=0-1023")
            .send()
            .await
            .expect("request proxied MV");
        assert_eq!(response.status(), reqwest::StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("video/mp4")
        );
        assert_eq!(
            response.bytes().await.expect("proxied MV range").len(),
            1024
        );
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check"]
    async fn live_public_catalog_search_and_lyrics() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = QQMusicService::new(
            storage,
            Arc::new(MemoryCredentialStore::default()),
            root.path().join("fixtures"),
        )
        .expect("service");
        let result = service
            .search("晴天".to_owned(), CatalogSearchKind::Song, 1, 5)
            .await
            .expect("live search");
        let song = match result {
            SearchResult::Song { items, .. } => {
                items.into_iter().next().expect("at least one song")
            }
            _ => panic!("song search returned another kind"),
        };
        let album = service
            .album(song.album.id.clone())
            .await
            .expect("live album metadata");
        assert!(!album.tracks.is_empty());
        let chart = service
            .playlist("qqmusic:toplist:62".to_owned())
            .await
            .expect("live playlist metadata");
        assert!(!chart.tracks.is_empty());
        let lyrics = service
            .lyrics(song.id.clone())
            .await
            .expect("live lyrics")
            .expect("lyrics present");
        assert!(!lyrics.lines.is_empty());
        let artwork = service
            .artwork_data_uri(song.artwork.src.clone())
            .await
            .expect("artwork cache");
        assert!(artwork.starts_with("data:image/"));
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check"]
    async fn live_recommendation_contracts() {
        let client = QQMusicClient::new().expect("client");
        let songlists = client
            .recommend_songlists(None, 6)
            .await
            .expect("songlists");
        assert!(!songlists.is_empty(), "expected recommended songlists");
        assert!(
            songlists.iter().all(|playlist| !playlist.title.is_empty()),
            "recommended songlists carry titles"
        );
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check; requires the real signed-in session in the platform keyring"]
    async fn live_authenticated_personalized_recommendations() {
        let _guard = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_test_writer()
            .try_init();
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = Arc::new(
            QQMusicService::new(
                Arc::clone(&storage),
                Arc::new(PlatformCredentialStore::new()),
                root.path().join("fixtures"),
            )
            .expect("service"),
        );
        service.restore_session().await;
        let snapshot = service.account_snapshot().await;
        assert_eq!(snapshot.state_name(), "authenticated");
        let session = service
            .auth
            .current_session()
            .await
            .expect("restored session");
        let client = QQMusicClient::new().expect("client");
        let qq_session = QQSession::from(session);

        let home = service.home(false).await.expect("authenticated home feed");
        eprintln!(
            "auth home: guess={} songlists={} daily={} new={} radar={} based={:?}",
            home.guess_songlist
                .as_ref()
                .map(|p| p.tracks.len())
                .unwrap_or(0),
            home.recommended_songlists.len(),
            home.daily_songlist
                .as_ref()
                .map(|p| p.tracks.len())
                .unwrap_or(0),
            home.new_song_songlist
                .as_ref()
                .map(|p| p.tracks.len())
                .unwrap_or(0),
            home.radar_songs.len(),
            home.radar_based_on_song,
        );

        let songlists = client
            .recommend_songlists(Some(&qq_session), 6)
            .await
            .expect("personalized songlists");
        let daily = client
            .daily_songlist(&qq_session)
            .await
            .expect("personalized daily songlist");
        let guess = client
            .guess_recommend(Some(&qq_session), 10)
            .await
            .expect("guess songs");
        let first_song = guess.first().expect("song");
        let first_id = first_song
            .provider
            .as_ref()
            .and_then(|p| p.numeric_id)
            .expect("numeric id");
        let radar = client
            .radar_recommend(&qq_session, &[first_id])
            .await
            .expect("radar");
        eprintln!("radar_recommend(ids): songs={}", radar.len());
        eprintln!(
            "auth direct: songlists={} daily={} radar={} guess={}",
            songlists.len(),
            daily.tracks.len(),
            radar.len(),
            guess.len()
        );
        assert!(
            songlists.iter().all(|playlist| !playlist.title.is_empty()),
            "personalized songlists carry titles"
        );
        assert!(
            songlists
                .iter()
                .all(|playlist| !playlist.title.contains("每日30首")
                    && !playlist.title.contains("每日精选")),
            "personalized songlists exclude daily 30 mix"
        );
        assert!(
            home.recommended_songlists
                .iter()
                .all(|playlist| !playlist.title.contains("每日30首")
                    && !playlist.title.contains("每日精选")),
            "home recommended songlists exclude daily 30 mix"
        );
        assert!(!daily.title.is_empty(), "daily songlist title resolves");
        assert!(
            !daily.tracks.is_empty(),
            "daily recommendation songs resolve"
        );
        assert!(
            daily.tracks.iter().all(|song| !song.title.is_empty()),
            "daily songs carry titles"
        );
        assert!(!radar.is_empty(), "radar songs resolve");
        assert!(
            radar.iter().all(|song| !song.title.is_empty()),
            "radar songs carry titles"
        );
        assert!(
            radar
                .iter()
                .all(|song| song.provider.as_ref().and_then(|p| p.numeric_id) != Some(first_id)),
            "radar songs exclude the entrance reference song"
        );
        assert!(!guess.is_empty(), "guess songs resolve");
        assert!(
            guess.iter().all(|song| !song.title.is_empty()),
            "guess songs carry titles"
        );
    }

    #[tokio::test]
    #[ignore = "opt-in current QQ Music network contract check"]
    async fn live_discover_sections_resolve() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = Arc::new(
            QQMusicService::new(
                Arc::clone(&storage),
                Arc::new(MemoryCredentialStore::default()),
                root.path().join("fixtures"),
            )
            .expect("service"),
        );
        let feed = service.discover(true).await.expect("live discover feed");
        eprintln!(
            "discover: charts={} new_songs={} new_albums={} songlists={} categories={} podcasts={} mvs={} featured={}",
            feed.charts.len(),
            feed.new_songs
                .as_ref()
                .map(|p| p.tracks.len())
                .unwrap_or(0),
            feed.new_albums.len(),
            feed.popular_songlists.len(),
            feed.categories.len(),
            feed.podcasts.len(),
            feed.new_mvs.len(),
            feed.featured.len()
        );
        assert!(
            feed.charts.len() >= 6,
            "most toplists resolve (got {})",
            feed.charts.len()
        );
        assert!(
            feed.charts.iter().all(|chart| !chart.title.is_empty()),
            "charts carry titles"
        );
        assert!(
            feed.charts
                .iter()
                .all(|chart| chart.tracks.iter().all(|song| !song.title.is_empty())),
            "chart songs carry titles"
        );
        assert!(
            !feed.popular_songlists.is_empty(),
            "popular songlists resolve"
        );
        assert!(
            feed.popular_songlists
                .iter()
                .all(|playlist| !playlist.title.is_empty()),
            "popular songlists carry titles"
        );
        assert!(
            feed.categories.len() >= 8,
            "category cards resolve (got {})",
            feed.categories.len()
        );
        assert!(
            feed.categories
                .iter()
                .all(|category| !category.title.is_empty() && !category.enc_area.is_empty()),
            "categories carry titles and area codes"
        );
        assert!(
            feed.podcasts.len() >= 3,
            "podcast cards resolve (got {})",
            feed.podcasts.len()
        );
        assert!(
            feed.new_mvs.len() >= 3,
            "new MV cards resolve (got {})",
            feed.new_mvs.len()
        );
        assert!(
            feed.featured.len() >= 3,
            "featured cards resolve (got {})",
            feed.featured.len()
        );

        if let Some(category) = feed.categories.first() {
            let area = service
                .area(category.enc_area.clone())
                .await
                .expect("area feed");
            eprintln!(
                "area: title={:?} songlists={} playlists={} artists={}",
                area.title,
                area.songlists.len(),
                area.playlists.len(),
                area.artists.len()
            );
            assert!(
                !area.songlists.is_empty() || !area.playlists.is_empty(),
                "area resolves some playlist cards"
            );
        }
    }

    #[tokio::test]
    #[ignore = "opt-in audible QQ Music playback acceptance"]
    async fn live_guest_source_downloads_decodes_and_uses_real_audio_clock() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = Arc::new(
            QQMusicService::new(
                Arc::clone(&storage),
                Arc::new(MemoryCredentialStore::default()),
                root.path().join("fixtures"),
            )
            .expect("service"),
        );
        let home = service.home(false).await.expect("live home feed");
        eprintln!(
            "guest home: guess={} songlists={} daily={}",
            home.guess_songlist
                .as_ref()
                .map(|p| p.tracks.len())
                .unwrap_or(0),
            home.recommended_songlists.len(),
            home.daily_songlist
                .as_ref()
                .map(|p| p.tracks.len())
                .unwrap_or(0),
        );
        let tracks = home
            .made_for_you
            .into_iter()
            .flat_map(|playlist| playlist.tracks)
            .collect::<Vec<_>>();
        let mut resolved = None;
        for song in tracks {
            if !matches!(song.availability, SongAvailability::Available) {
                continue;
            }
            if let Ok(source) = service.resolve(&song).await {
                resolved = Some((song, source));
                break;
            }
        }
        let (song, source) = resolved.expect("at least one legitimately playable guest track");
        eprintln!(
            "guest acceptance: title={:?}, quality={}, format={:?}, preview={}",
            song.title, source.quality_label, source.format, source.is_preview
        );
        let preparer = CachedMediaPreparer::new(service.http_client(), storage);
        let prepared = preparer.prepare(source).await.expect("media downloads");
        let engine = RodioAudioEngine::open_default().expect("default audio output opens");
        engine.set_volume(0.08).expect("volume");
        let metadata = engine.load(&prepared).expect("provider media decodes");
        engine.play().expect("play starts");
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        let playing = engine.snapshot();
        assert!(playing.playing, "native engine should be outputting audio");
        assert!(
            playing.position_ms >= 1_000,
            "real player position should advance"
        );

        engine.pause().expect("pause");
        let paused_at = engine.snapshot().position_ms;
        tokio::time::sleep(Duration::from_millis(350)).await;
        assert!(engine.snapshot().position_ms.abs_diff(paused_at) < 100);

        let seek_target = metadata.duration_ms.unwrap_or(song.duration_ms).min(8_000) / 2;
        engine
            .seek(Duration::from_millis(seek_target))
            .expect("provider media seeks");
        assert!(engine.snapshot().position_ms.abs_diff(seek_target) < 250);
        engine.stop().expect("stop");
    }

    #[tokio::test]
    #[ignore = "opt-in authenticated source acceptance; reads but never mutates the secure session"]
    async fn live_authenticated_source_resolves_without_secret_output() {
        let root = tempfile::tempdir().expect("temp root");
        let storage = Arc::new(
            StorageService::open(root.path().join("data"), root.path().join("cache"))
                .expect("storage"),
        );
        let service = Arc::new(
            QQMusicService::new(
                Arc::clone(&storage),
                Arc::new(PlatformCredentialStore::new()),
                root.path().join("fixtures"),
            )
            .expect("service"),
        );
        service.restore_session().await;
        let snapshot = service.account_snapshot().await;
        assert_eq!(snapshot.state_name(), "authenticated");
        let page = service
            .favorite_songs(None, 20)
            .await
            .expect("authenticated favorites page");
        let mut songs = page.items;
        let search_result = service
            .search("喜欢你".to_owned(), CatalogSearchKind::Song, 1, 20)
            .await
            .expect("authenticated catalog search");
        if let SearchResult::Song { items, .. } = search_result {
            songs.extend(items);
        }
        let preferred = match &snapshot.account {
            AccountState::Authenticated { entitlement, .. }
                if entitlement
                    .permitted_qualities
                    .contains(&AudioQuality::Master) =>
            {
                AudioQualityPreference::Master
            }
            AccountState::Authenticated { entitlement, .. }
                if entitlement
                    .permitted_qualities
                    .contains(&AudioQuality::HiRes) =>
            {
                AudioQualityPreference::HiRes
            }
            AccountState::Authenticated { entitlement, .. }
                if entitlement
                    .permitted_qualities
                    .contains(&AudioQuality::Lossless) =>
            {
                AudioQualityPreference::Lossless
            }
            _ => AudioQualityPreference::High,
        };
        let requested_quality = match preferred {
            AudioQualityPreference::Master => AudioQuality::Master,
            AudioQualityPreference::HiRes => AudioQuality::HiRes,
            AudioQualityPreference::Lossless => AudioQuality::Lossless,
            AudioQualityPreference::High => AudioQuality::High,
            AudioQualityPreference::Standard => AudioQuality::Standard,
            AudioQualityPreference::Automatic => unreachable!("explicit acceptance quality"),
        };
        let song = songs
            .iter()
            .find(|song| {
                song.audio_formats
                    .iter()
                    .any(|format| format.quality == requested_quality)
            })
            .or_else(|| songs.first())
            .cloned()
            .expect("at least one authenticated catalog song");
        service
            .set_current_quality(
                song.provider
                    .as_ref()
                    .expect("QQ Music provider reference")
                    .track_id
                    .clone(),
                preferred,
            )
            .await
            .expect("current quality override");
        let source = service.resolve(&song).await.expect("authorized source");
        eprintln!(
            "authenticated source acceptance: quality={}, encrypted={}, preview={}",
            source.quality_label,
            matches!(&source.location, PlaybackLocation::EncryptedHttp { .. }),
            source.is_preview
        );
        let expected_encrypted = matches!(&source.location, PlaybackLocation::EncryptedHttp { .. });
        if matches!(
            preferred,
            AudioQualityPreference::Master | AudioQualityPreference::Lossless
        ) && song
            .audio_formats
            .iter()
            .any(|format| format.quality == requested_quality)
        {
            assert!(
                expected_encrypted,
                "an entitled encrypted candidate must not silently pass via a clear fallback"
            );
        }
        let preparer = CachedMediaPreparer::new(service.http_client(), storage);
        let prepared = preparer.prepare(source).await.expect("media preparation");
        assert_eq!(
            matches!(
                &prepared.location,
                yaqmc_core::audio::PreparedPlaybackLocation::EncryptedLocal { .. }
                    | yaqmc_core::audio::PreparedPlaybackLocation::EncryptedProgressive { .. }
            ),
            expected_encrypted
        );
        let engine = RodioAudioEngine::open_default().expect("default audio output opens");
        let metadata = engine.load(&prepared).expect("resolved media decodes");
        assert!(metadata.duration_ms.unwrap_or_default() > 1_000);
    }
}
