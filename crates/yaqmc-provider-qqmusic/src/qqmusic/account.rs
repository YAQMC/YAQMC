#![expect(
    dead_code,
    reason = "account services consume these shared contracts in later tasks"
)]

use qqmusic_api::account::{
    AccountPlaylistMetadata as RawAccountPlaylist,
    OwnedPlaylistEditFields as RawOwnedPlaylistEditFields,
};
use qqmusic_api::models::listen_report::{
    ListenReportHomeResponse as RawListenReportHome,
    ListenReportOverviewResponse as RawListenReportOverview,
};
use qqmusic_api::models::sound_power::{
    FriendRankResponse as RawFriendRankResponse,
    SoundPowerDetailResponse as RawSoundPowerDetailResponse,
};
use qqmusic_api::models::user::UserMusicProfileListResponse;

use super::{
    artwork::{artwork_from_provider_url, is_allowed_artwork_url, merge_playlist_artwork},
    auth::{AuthenticatedAccountContext, QQMusicAuthService},
    cache::{
        AccountCache, AccountEpoch, AccountLibraryProjection, CachedAccountPage,
        CompletedResultCache, OpaqueCursorRegistry, ProviderTrackRegistry, ACCOUNT_CACHE_KIND,
    },
    clean_text,
    clock::Clock,
    color_for, normalize_new_song, normalize_old_song, playlist_id,
    redaction::{redact_json, sanitize_field},
    stable_component,
    transport::{QqTransport, RetryClass},
    upgrade_https, NewSongDto, OldSongDto, PlaylistOwner, QQMusicError,
};
#[cfg(test)]
use super::{
    auth::SessionRecord,
    transport::{TransportRequest, TransportResponse},
    QQ_MUSICU_URL,
};
use qqmusic_api::account::AccountWrite;
#[cfg(test)]
use reqwest::{header::HeaderMap, StatusCode, Url};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
#[cfg(test)]
use std::sync::Mutex as StdMutex;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use tokio::sync::Mutex;
#[cfg(test)]
use tokio::sync::Notify;
pub use yaqmc_provider_api::{
    AccountCapabilities, AccountListeningPower, AccountListeningPowerEquity,
    AccountListeningPowerFriend, AccountListeningPowerFriendRank, AccountListeningPowerLevel,
    AccountListeningReport, AccountListeningReportCard, AccountListeningReportChartPoint,
    AccountListeningReportHearingHealth, AccountListeningReportListenProfile,
    AccountListeningReportListenTime, AccountListeningReportLyricKeyword,
    AccountListeningReportMetric, AccountListeningReportModule, AccountListeningReportMomentScene,
    AccountListeningReportMonthArtist, AccountListeningReportMonthCount,
    AccountListeningReportMonthSong, AccountListeningReportMusicAge,
    AccountListeningReportMusicMood, AccountListeningReportOverview,
    AccountListeningReportOverviewListenTime, AccountListeningReportPassport,
    AccountListeningReportRecentPlay, AccountListeningReportStarCloud,
    AccountListeningReportStarNode, AccountListeningReportTasteDiversity,
    AccountListeningReportTasteSimilarity, AccountListeningReportTodayMoment,
    AccountListeningReportUser, AccountListeningReportValuePoint, AccountListeningStatistics,
    AccountListeningStatisticsCard, AccountListeningStatisticsDetail,
    AccountListeningStatisticsDetailRequest, AccountListeningStatisticsProfile,
    AccountListeningStatisticsRow, AccountListeningStatisticsStat, AccountPlaylistReference,
    AccountProfile, CollectPlaylistRequest, CreatePlaylistRequest, DeletePlaylistRequest,
    EntitlementFeature, EntitlementRestriction, EntitlementRestrictionReason,
    FavoriteMutationRequest, FavoriteMutationResult, MembershipState, MutationStatus, Page,
    PhoneLoginCodeResult, PhoneLoginCodeStatus, PlaylistCapabilities, PlaylistOwnership,
    PlaylistTrackMutationRequest, ProviderErrorCode, RenamePlaylistRequest, SecondaryEntitlement,
};
use yaqmc_provider_api::{
    Artwork, AudioQuality, ProviderCacheMutation, ProviderStorage, ProviderStorageExt, Song,
};

const FAVORITES_TTL_MS: u64 = 2 * 60 * 1_000;
const ACCOUNT_COLLECTION_TTL_MS: u64 = 5 * 60 * 1_000;
const LISTENING_POWER_FRIEND_RANK_LIMIT: i64 = 20;

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadBoundary {
    Response,
    BeforeRetry,
    BeforeCacheCommit,
}

#[cfg(test)]
struct ReadBarrier {
    boundary: ReadBoundary,
    entered: Notify,
    release: Notify,
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum WriteBoundary {
    WriteClassified,
    ReconciliationRead,
    BeforeCacheCommit,
    AfterCacheCommit,
}

#[cfg(test)]
struct WriteBarrier {
    boundary: WriteBoundary,
    entered: Notify,
    release: Notify,
}

trait QqPlaylistReference {
    fn stable_id(&self) -> Result<String, QQMusicError>;
    fn generic_tid(&self) -> Result<&str, QQMusicError>;
}

impl QqPlaylistReference for AccountPlaylistReference {
    fn stable_id(&self) -> Result<String, QQMusicError> {
        match self {
            Self::Owned { tid, .. } | Self::Collected { tid } => {
                provider_playlist_id(tid).map(playlist_id)
            }
            Self::FavoriteSongs { dir_id: 201 } => {
                Ok("qqmusic:account-collection:favorites".to_owned())
            }
            Self::FavoriteSongs { .. } => Err(QQMusicError::InvalidPlaylistIdentifier),
            Self::SystemCollection { dir_id, .. } if *dir_id > 0 => {
                Ok(format!("qqmusic:account-collection:system:{dir_id}"))
            }
            Self::SystemCollection { tid: Some(tid), .. } => provider_playlist_id(tid).map(|tid| {
                format!(
                    "qqmusic:account-collection:system:{}",
                    stable_component(tid)
                )
            }),
            Self::SystemCollection { .. } => Err(QQMusicError::InvalidPlaylistIdentifier),
        }
    }

    fn generic_tid(&self) -> Result<&str, QQMusicError> {
        match self {
            Self::Owned { tid, .. } | Self::Collected { tid } => provider_playlist_id(tid),
            Self::SystemCollection { tid: Some(tid), .. } => provider_playlist_id(tid),
            Self::FavoriteSongs { .. } => Err(QQMusicError::InvalidPlaylistIdentifier),
            Self::SystemCollection { tid: None, .. } => {
                Err(QQMusicError::UnsupportedAccountCollection)
            }
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPlaylistSummary {
    pub id: String,
    pub reference: AccountPlaylistReference,
    pub title: String,
    pub description: String,
    pub owner: PlaylistOwner,
    pub artwork: Artwork,
    pub ownership: PlaylistOwnership,
    pub capabilities: PlaylistCapabilities,
    pub track_count: u64,
    pub updated_at_ms: Option<u64>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPlaylistDetail {
    pub summary: AccountPlaylistSummary,
    pub tracks: Page<Song>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RemotePlayHistorySource {
    QqmusicAccount,
    LocalPlayback,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePlayHistoryItem {
    pub song: Song,
    pub played_at_ms: Option<u64>,
    pub source: RemotePlayHistorySource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntitlementTier {
    Free,
    #[serde(alias = "music-vip")]
    GreenDiamond,
    SuperVip,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountEntitlement {
    pub tier: EntitlementTier,
    pub membership: MembershipState,
    pub expires_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary_entitlements: Vec<SecondaryEntitlement>,
    pub permitted_qualities: Vec<AudioQuality>,
    pub observed_maximum_quality: Option<AudioQuality>,
    pub restrictions: Vec<EntitlementRestriction>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum AccountState {
    Guest {
        profile: (),
        entitlement: (),
    },
    RestoringSession {
        profile: (),
        entitlement: (),
    },
    StartingLogin {
        #[serde(rename = "attemptId")]
        attempt_id: String,
        #[serde(rename = "ownerLeaseId")]
        owner_lease_id: String,
        #[serde(rename = "pollAfterMs")]
        poll_after_ms: u64,
        profile: (),
        entitlement: (),
    },
    WaitingForScan {
        #[serde(rename = "attemptId")]
        attempt_id: String,
        #[serde(rename = "ownerLeaseId")]
        owner_lease_id: String,
        #[serde(rename = "qrImageDataUri")]
        qr_image_data_uri: String,
        #[serde(rename = "expiresAtMs")]
        expires_at_ms: u64,
        #[serde(rename = "pollAfterMs")]
        poll_after_ms: u64,
        #[serde(rename = "launchUrl", default, skip_serializing_if = "Option::is_none")]
        launch_url: Option<String>,
        profile: (),
        entitlement: (),
    },
    WaitingForConfirmation {
        #[serde(rename = "attemptId")]
        attempt_id: String,
        #[serde(rename = "ownerLeaseId")]
        owner_lease_id: String,
        #[serde(rename = "expiresAtMs")]
        expires_at_ms: u64,
        #[serde(rename = "pollAfterMs")]
        poll_after_ms: u64,
        profile: (),
        entitlement: (),
    },
    Authenticated {
        profile: AccountProfile,
        entitlement: AccountEntitlement,
    },
    SessionExpired {
        profile: Option<AccountProfile>,
        entitlement: Option<AccountEntitlement>,
    },
    ReauthenticationRequired {
        profile: Option<AccountProfile>,
        entitlement: Option<AccountEntitlement>,
    },
    SecureStoreUnavailable {
        profile: Option<AccountProfile>,
        entitlement: Option<AccountEntitlement>,
    },
    Cancelled {
        #[serde(rename = "attemptId")]
        attempt_id: Option<String>,
        profile: (),
        entitlement: (),
    },
    Expired {
        #[serde(rename = "attemptId")]
        attempt_id: Option<String>,
        profile: (),
        entitlement: (),
    },
    Rejected {
        #[serde(rename = "attemptId")]
        attempt_id: Option<String>,
        profile: (),
        entitlement: (),
    },
    NetworkError {
        #[serde(rename = "attemptId")]
        attempt_id: Option<String>,
        profile: (),
        entitlement: (),
    },
    ProtocolError {
        #[serde(rename = "attemptId")]
        attempt_id: Option<String>,
        profile: (),
        entitlement: (),
    },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSnapshot {
    #[serde(flatten)]
    pub account: AccountState,
    pub revision: u64,
    pub capabilities: AccountCapabilities,
}

impl AccountSnapshot {
    pub(crate) fn state_name(&self) -> &'static str {
        match &self.account {
            AccountState::Guest { .. } => "guest",
            AccountState::RestoringSession { .. } => "restoring-session",
            AccountState::StartingLogin { .. } => "starting-login",
            AccountState::WaitingForScan { .. } => "waiting-for-scan",
            AccountState::WaitingForConfirmation { .. } => "waiting-for-confirmation",
            AccountState::Authenticated { .. } => "authenticated",
            AccountState::SessionExpired { .. } => "session-expired",
            AccountState::ReauthenticationRequired { .. } => "reauthentication-required",
            AccountState::SecureStoreUnavailable { .. } => "secure-store-unavailable",
            AccountState::Cancelled { .. } => "cancelled",
            AccountState::Expired { .. } => "expired",
            AccountState::Rejected { .. } => "rejected",
            AccountState::NetworkError { .. } => "network-error",
            AccountState::ProtocolError { .. } => "protocol-error",
        }
    }

    pub(crate) fn attempt_id(&self) -> Option<&str> {
        match &self.account {
            AccountState::StartingLogin { attempt_id, .. }
            | AccountState::WaitingForScan { attempt_id, .. }
            | AccountState::WaitingForConfirmation { attempt_id, .. } => Some(attempt_id),
            AccountState::Cancelled { attempt_id, .. }
            | AccountState::Expired { attempt_id, .. }
            | AccountState::Rejected { attempt_id, .. }
            | AccountState::NetworkError { attempt_id, .. }
            | AccountState::ProtocolError { attempt_id, .. } => attempt_id.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn owner_lease_id(&self) -> Option<&str> {
        match &self.account {
            AccountState::StartingLogin { owner_lease_id, .. }
            | AccountState::WaitingForScan { owner_lease_id, .. }
            | AccountState::WaitingForConfirmation { owner_lease_id, .. } => Some(owner_lease_id),
            _ => None,
        }
    }

    pub(crate) fn qr_image_data_uri(&self) -> Option<&str> {
        match &self.account {
            AccountState::WaitingForScan {
                qr_image_data_uri, ..
            } => Some(qr_image_data_uri),
            _ => None,
        }
    }
}

fn read_only_capabilities() -> PlaylistCapabilities {
    PlaylistCapabilities {
        can_add_tracks: false,
        can_remove_tracks: false,
        can_rename: false,
        can_delete: false,
        can_reorder: false,
    }
}

#[derive(Default)]
struct MutationState {
    epoch: Option<AccountEpoch>,
    favorite_in_flight: HashMap<String, String>,
    favorite_completed: CompletedResultCache<CompletedFavoriteMutation>,
    playlist_in_flight: HashMap<String, String>,
    playlist_completed: CompletedResultCache<CompletedPlaylistMutation>,
}

#[derive(Clone)]
struct CompletedFavoriteMutation {
    requested_track_id: String,
    requested_favorite: bool,
    result: FavoriteMutationResult,
}

#[derive(Clone, PartialEq)]
enum PlaylistMutationFingerprint {
    Create {
        title: String,
    },
    Rename {
        playlist_id: String,
        title: String,
    },
    AddTrack {
        playlist_id: String,
        track_id: String,
    },
    RemoveTrack {
        playlist_id: String,
        track_id: String,
    },
    Delete {
        playlist_id: String,
    },
    Collect {
        playlist_id: String,
        collected: bool,
    },
}

#[derive(Clone)]
struct CompletedPlaylistMutation {
    fingerprint: PlaylistMutationFingerprint,
    result: PlaylistMutationResult,
}

impl MutationState {
    fn ensure_epoch(&mut self, epoch: &AccountEpoch) {
        if self.epoch.as_ref() != Some(epoch) {
            self.clear();
            self.epoch = Some(epoch.clone());
        }
    }

    fn clear(&mut self) {
        self.epoch = None;
        self.favorite_in_flight.clear();
        self.favorite_completed.clear();
        self.playlist_in_flight.clear();
        self.playlist_completed.clear();
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistMutationResult {
    pub client_operation_id: String,
    pub status: MutationStatus,
    pub playlist: Option<AccountPlaylistSummary>,
    pub error_code: Option<ProviderErrorCode>,
    pub auth_revision: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlaylistWriteCertainty {
    Accepted,
    OutcomeUnknown,
}

enum PlaylistProjectionUpdate {
    Upsert(Box<AccountPlaylistSummary>),
    Delete(String),
}

struct FreshPlaylistPage {
    summary: AccountPlaylistSummary,
    provider_dir_id: Option<u64>,
    edit_value: Value,
    songs: Vec<Song>,
    next_offset: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedPlaylistDetailPage {
    summary: AccountPlaylistSummary,
    items: Vec<Song>,
    total: Option<u64>,
    fetched_at_ms: u64,
    expires_at_ms: u64,
    terminal: bool,
}

struct FavoriteRefresh {
    epoch: AccountEpoch,
    expected_cursor: Option<String>,
    items: Vec<Song>,
    seen: HashSet<String>,
    page_writes: Vec<ProviderCacheMutation>,
}

struct PlaylistRefresh {
    epoch: AccountEpoch,
    expected_cursor: Option<String>,
    items: Vec<AccountPlaylistSummary>,
    seen: HashSet<String>,
    page_writes: Vec<ProviderCacheMutation>,
}

#[derive(Default)]
struct RefreshState {
    epoch: Option<AccountEpoch>,
    favorites: Option<FavoriteRefresh>,
    playlists: Option<PlaylistRefresh>,
}

impl RefreshState {
    fn ensure_epoch(&mut self, epoch: &AccountEpoch) {
        if self.epoch.as_ref() != Some(epoch) {
            self.epoch = Some(epoch.clone());
            self.favorites = None;
            self.playlists = None;
        }
    }

    fn clear(&mut self) {
        self.epoch = None;
        self.favorites = None;
        self.playlists = None;
    }
}

pub(crate) struct QQMusicAccountService {
    transport: Arc<dyn QqTransport>,
    clock: Arc<dyn Clock>,
    storage: Arc<dyn ProviderStorage>,
    auth: Arc<QQMusicAuthService>,
    listening_client: qqmusic_api::Client,
    cursors: Mutex<OpaqueCursorRegistry>,
    refreshes: Mutex<RefreshState>,
    mutations: Mutex<MutationState>,
    projection_commit: Mutex<()>,
    track_references: Mutex<ProviderTrackRegistry>,
    #[cfg(test)]
    read_barrier: StdMutex<Option<Arc<ReadBarrier>>>,
    #[cfg(test)]
    write_barrier: StdMutex<Option<Arc<WriteBarrier>>>,
}

impl QQMusicAccountService {
    pub(crate) fn new(
        transport: Arc<dyn QqTransport>,
        clock: Arc<dyn Clock>,
        storage: Arc<dyn ProviderStorage>,
        auth: Arc<QQMusicAuthService>,
    ) -> Self {
        let listening_transport = Arc::new(super::transport::qmapi_bridge::AccountTransport {
            inner: Arc::clone(&transport),
            operation: "account.listening-statistics",
            response_shape: "music-profile",
            retry: RetryClass::SafeRead,
        });
        let listening_client = qqmusic_api::Client::new_with_transport(
            None,
            Some(qqmusic_api::Platform::Web),
            listening_transport,
        );
        Self {
            transport,
            clock,
            storage,
            auth,
            listening_client,
            cursors: Mutex::new(OpaqueCursorRegistry::default()),
            refreshes: Mutex::new(RefreshState::default()),
            mutations: Mutex::new(MutationState::default()),
            projection_commit: Mutex::new(()),
            track_references: Mutex::new(ProviderTrackRegistry::default()),
            #[cfg(test)]
            read_barrier: StdMutex::new(None),
            #[cfg(test)]
            write_barrier: StdMutex::new(None),
        }
    }

    pub(crate) async fn clear_runtime_state(&self) {
        self.cursors.lock().await.clear();
        self.refreshes.lock().await.clear();
        self.mutations.lock().await.clear();
    }

    pub(crate) async fn remember_songs<'a>(&self, songs: impl IntoIterator<Item = &'a Song>) {
        let references = songs
            .into_iter()
            .filter_map(|song| {
                song.provider.as_ref().and_then(|provider| {
                    provider
                        .numeric_id
                        .map(|numeric_id| (song.id.clone(), numeric_id))
                })
            })
            .collect::<Vec<_>>();
        if references.is_empty() {
            return;
        }
        let mut registry = self.track_references.lock().await;
        for (stable_id, numeric_id) in references {
            registry.remember(stable_id, numeric_id);
        }
    }

    pub(crate) async fn listening_statistics(
        &self,
    ) -> Result<AccountListeningStatistics, QQMusicError> {
        let context = self.auth.capture_account_context().await?;
        self.auth.ensure_current(&context.epoch).await?;
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let profile = self
            .listening_client
            .user
            .get_music_profile_list(Some(&credential))
            .await
            .map_err(map_listening_statistics_error)?;
        let power = self.listening_power(&credential).await;
        let report = self.listening_report(&credential).await;
        self.auth.ensure_current(&context.epoch).await?;
        Ok(AccountListeningStatistics {
            profile: normalize_listening_profile(profile),
            power,
            report,
        })
    }

    /// 新版听歌报告 (`ListenReportSvr`). 任一接口失败时降级为 `None`, 不影响听歌档案.
    async fn listening_report(
        &self,
        credential: &qqmusic_api::Credential,
    ) -> Option<AccountListeningReport> {
        let home = match self
            .listening_client
            .listen_report
            .get_home(None, Some(credential))
            .await
        {
            Ok(home) => home,
            Err(error) => {
                tracing::warn!(
                    target: "qqmusic",
                    %error,
                    "listen report home failed; omitting listening report"
                );
                return None;
            }
        };
        let overview = match self
            .listening_client
            .listen_report
            .get_overview(Some(credential))
            .await
        {
            Ok(overview) => Some(normalize_listening_report_overview(overview)),
            Err(error) => {
                tracing::warn!(
                    target: "qqmusic",
                    %error,
                    "listen report overview failed; omitting listening report overview"
                );
                None
            }
        };
        Some(normalize_listening_report(home, overview))
    }

    async fn listening_power(
        &self,
        credential: &qqmusic_api::Credential,
    ) -> Option<AccountListeningPower> {
        let detail = match self
            .listening_client
            .sound_power
            .get_detail(Some(credential))
            .await
        {
            Ok(detail) => detail,
            Err(error) => {
                tracing::warn!(
                    target: "qqmusic",
                    %error,
                    "listening power detail failed; omitting listening power"
                );
                return None;
            }
        };
        let friend_rank = match self
            .listening_client
            .sound_power
            .get_friend_rank(
                0,
                LISTENING_POWER_FRIEND_RANK_LIMIT,
                "",
                0,
                Some(credential),
            )
            .await
        {
            Ok(rank) => normalize_listening_power_friend_rank(rank),
            Err(error) => {
                tracing::warn!(
                    target: "qqmusic",
                    %error,
                    "friend listening rank failed; omitting friend rank"
                );
                AccountListeningPowerFriendRank::default()
            }
        };
        Some(normalize_listening_power(detail, friend_rank))
    }

    pub(crate) async fn listening_statistics_detail(
        &self,
        request: AccountListeningStatisticsDetailRequest,
    ) -> Result<AccountListeningStatisticsDetail, QQMusicError> {
        if request.cmd <= 0 {
            return Err(QQMusicError::InvalidRequest);
        }
        let context = self.auth.capture_account_context().await?;
        self.auth.ensure_current(&context.epoch).await?;
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let ext = request
            .ext
            .filter(|value| !value.is_null())
            .unwrap_or_else(|| Value::Object(Default::default()));
        let raw = self
            .listening_client
            .user
            .get_music_profile_detail_with_ext(
                request.cmd,
                &request.tj_report,
                ext,
                Some(&credential),
            )
            .await
            .map_err(map_listening_statistics_error)?;
        self.auth.ensure_current(&context.epoch).await?;
        Ok(normalize_listening_detail(request.cmd, raw))
    }

    #[cfg(test)]
    fn set_read_barrier(&self, boundary: ReadBoundary) -> Arc<ReadBarrier> {
        let barrier = Arc::new(ReadBarrier {
            boundary,
            entered: Notify::new(),
            release: Notify::new(),
        });
        *self
            .read_barrier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::clone(&barrier));
        barrier
    }

    #[cfg(test)]
    fn set_write_barrier(&self, boundary: WriteBoundary) -> Arc<WriteBarrier> {
        let barrier = Arc::new(WriteBarrier {
            boundary,
            entered: Notify::new(),
            release: Notify::new(),
        });
        *self
            .write_barrier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::clone(&barrier));
        barrier
    }

    pub(crate) async fn set_favorite(
        &self,
        request: FavoriteMutationRequest,
    ) -> Result<FavoriteMutationResult, QQMusicError> {
        validate_favorite_request(&request)?;
        let context = self.auth.capture_account_context().await?;
        let mutation_key = format!("favorite:{}", request.track_id);
        let cached = {
            let mut state = self.mutations.lock().await;
            state.ensure_epoch(&context.epoch);
            if let Some(completed) = state
                .favorite_completed
                .get(&context.epoch, &request.client_operation_id)
            {
                if completed.requested_track_id != request.track_id
                    || completed.requested_favorite != request.favorite
                {
                    return Err(QQMusicError::InvalidRequest);
                }
                Some(completed.result)
            } else {
                if state.favorite_in_flight.contains_key(&mutation_key) {
                    return Err(QQMusicError::MutationInProgress);
                }
                state
                    .favorite_in_flight
                    .insert(mutation_key.clone(), request.client_operation_id.clone());
                None
            }
        };
        if let Some(cached) = cached {
            self.auth.ensure_current(&context.epoch).await?;
            return Ok(cached);
        }

        let result = match self.set_favorite_owned(&context, &request).await {
            Ok(result) => result,
            Err(error) => {
                self.release_favorite_mutation(
                    &context.epoch,
                    &mutation_key,
                    &request.client_operation_id,
                )
                .await;
                return Err(error);
            }
        };
        if let Err(error) = self.auth.ensure_current(&context.epoch).await {
            self.release_favorite_mutation(
                &context.epoch,
                &mutation_key,
                &request.client_operation_id,
            )
            .await;
            return Err(error);
        }
        let mut state = self.mutations.lock().await;
        if state.epoch.as_ref() != Some(&context.epoch)
            || state.favorite_in_flight.get(&mutation_key) != Some(&request.client_operation_id)
        {
            return Err(QQMusicError::Cancelled);
        }
        state.favorite_completed.insert_if_current(
            &context.epoch,
            request.client_operation_id.clone(),
            CompletedFavoriteMutation {
                requested_track_id: request.track_id.clone(),
                requested_favorite: request.favorite,
                result: result.clone(),
            },
        );
        state.favorite_in_flight.remove(&mutation_key);
        drop(state);
        self.auth.ensure_current(&context.epoch).await?;
        Ok(result)
    }

    async fn set_favorite_owned(
        &self,
        context: &AuthenticatedAccountContext,
        request: &FavoriteMutationRequest,
    ) -> Result<FavoriteMutationResult, QQMusicError> {
        let write = self.execute_favorite_write(context, request).await;
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::WriteClassified)
            .await;
        self.auth.ensure_current(&context.epoch).await?;

        let (status, favorite, error_code) = match write {
            Ok(true) => (MutationStatus::Applied, request.favorite, None),
            // QQ Music can report an idempotent add/remove as a rejected write.
            // A single safe read distinguishes that case from a real rejection
            // without retrying the non-idempotent write or waiting arbitrarily.
            Ok(false) => self.reconcile_favorite(context, request).await?,
            Err(QQMusicError::OutcomeUnknown) => self.reconcile_favorite(context, request).await?,
            Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                return self.expire_mutation_session(context).await;
            }
            Err(error) => return Err(error),
        };

        if matches!(status, MutationStatus::Applied | MutationStatus::Reconciled) {
            self.commit_favorite_projection(context, &request.track_id, favorite)
                .await?;
        }
        tracing::info!(
            target: "account.favorite",
            track_id = %request.track_id,
            desired = request.favorite,
            status = ?status,
            "favorite mutation reconciled"
        );
        Ok(FavoriteMutationResult {
            client_operation_id: request.client_operation_id.clone(),
            status,
            track_id: request.track_id.clone(),
            favorite,
            error_code,
            auth_revision: context.auth_revision,
        })
    }

    async fn execute_favorite_write(
        &self,
        context: &AuthenticatedAccountContext,
        request: &FavoriteMutationRequest,
    ) -> Result<bool, QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        provider_track_id(&request.track_id)?;
        let numeric_track_id = self
            .track_references
            .lock()
            .await
            .numeric_id(&request.track_id)
            .ok_or(QQMusicError::InvalidRequest)?;
        self.execute_playlist_write(
            context,
            "account.favorite.write",
            "favorite-mutation",
            AccountWrite::FavoriteSong {
                add: request.favorite,
                song_id: i64::try_from(numeric_track_id)
                    .map_err(|_| QQMusicError::InvalidRequest)?,
                song_type: 0,
            },
        )
        .await
    }

    async fn reconcile_favorite(
        &self,
        context: &AuthenticatedAccountContext,
        request: &FavoriteMutationRequest,
    ) -> Result<(MutationStatus, bool, Option<ProviderErrorCode>), QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        let observed = match self.read_favorite_state(context, &request.track_id).await {
            Ok(observed) => observed,
            Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                return self.expire_mutation_session(context).await;
            }
            Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
            Err(_) => None,
        };
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::ReconciliationRead)
            .await;
        self.auth.ensure_current(&context.epoch).await?;
        match observed {
            Some(observed) if observed == request.favorite => {
                Ok((MutationStatus::Reconciled, observed, None))
            }
            Some(observed) => Ok((
                MutationStatus::Rejected,
                observed,
                Some(ProviderErrorCode::ProviderFailure),
            )),
            None => Ok((
                MutationStatus::OutcomeUnknown,
                request.favorite,
                Some(ProviderErrorCode::ProviderFailure),
            )),
        }
    }

    async fn read_favorite_state(
        &self,
        context: &AuthenticatedAccountContext,
        track_id: &str,
    ) -> Result<Option<bool>, QQMusicError> {
        let response = self
            .read_account_page(
                context,
                "account.favorite.reconcile",
                "favorite-reconciliation-page",
                qqmusic_api::account::AccountRead::FavoriteSongs,
                0,
                100,
                RetryClass::ReconciliationRead,
            )
            .await?;
        let page = normalize_favorite_response(
            &response
                .compatibility_json()
                .map_err(crate::qmapi::cgi::map_qmapi_error)?,
            0,
        )?;
        if page.items.iter().any(|song| song.id == track_id) {
            Ok(Some(true))
        } else if response.next_offset.is_none() {
            Ok(Some(false))
        } else {
            Ok(None)
        }
    }

    async fn commit_favorite_projection(
        &self,
        context: &AuthenticatedAccountContext,
        track_id: &str,
        favorite: bool,
    ) -> Result<(), QQMusicError> {
        let _commit = self.projection_commit.lock().await;
        self.auth.ensure_current(&context.epoch).await?;
        let mut projection = self.projection_for(context)?;
        if favorite {
            if !projection.favorite_ids.iter().any(|id| id == track_id) {
                projection.favorite_ids.push(track_id.to_owned());
            }
        } else {
            projection.favorite_ids.retain(|id| id != track_id);
        }
        projection.fetched_at_ms = self.clock.now_ms();
        let operations = [
            ProviderCacheMutation::DeleteKindPrefix {
                kind: ACCOUNT_CACHE_KIND.to_owned(),
                prefix: AccountCache::scope_prefix(&context.epoch.scope),
            },
            cache_put(
                &AccountCache::projection_key(&context.epoch.scope),
                &projection,
                u64::MAX,
            )?,
        ];
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::BeforeCacheCommit)
            .await;
        self.commit_cache(context, &operations).await?;
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::AfterCacheCommit)
            .await;
        self.auth.ensure_current(&context.epoch).await?;
        self.cursors.lock().await.clear();
        self.refreshes.lock().await.clear();
        Ok(())
    }

    async fn expire_mutation_session<T>(
        &self,
        context: &AuthenticatedAccountContext,
    ) -> Result<T, QQMusicError> {
        match self
            .auth
            .require_reauthentication_if_current(&context.epoch)
            .await
        {
            Ok(()) => Err(QQMusicError::AuthenticationExpired),
            Err(QQMusicError::Cancelled) => Err(QQMusicError::Cancelled),
            Err(error) => Err(error),
        }
    }

    async fn release_favorite_mutation(
        &self,
        epoch: &AccountEpoch,
        mutation_key: &str,
        operation_id: &str,
    ) {
        let mut state = self.mutations.lock().await;
        if state.epoch.as_ref() == Some(epoch)
            && state
                .favorite_in_flight
                .get(mutation_key)
                .is_some_and(|owner| owner == operation_id)
        {
            state.favorite_in_flight.remove(mutation_key);
        }
    }

    pub(crate) async fn create_playlist(
        &self,
        mut request: CreatePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        request.title = validate_playlist_title(&request.title)?;
        validate_operation_id(&request.client_operation_id)?;
        let context = self.auth.capture_account_context().await?;
        let fingerprint = PlaylistMutationFingerprint::Create {
            title: request.title.clone(),
        };
        let mutation_key = format!("playlist-create:{}", request.client_operation_id);
        if let Some(cached) = self
            .acquire_playlist_mutation(
                &context,
                &mutation_key,
                &request.client_operation_id,
                &fingerprint,
            )
            .await?
        {
            return Ok(cached);
        }
        let result = self.create_playlist_owned(&context, &request).await;
        self.finish_playlist_mutation(
            &context,
            &mutation_key,
            &request.client_operation_id,
            fingerprint,
            result,
        )
        .await
    }

    pub(crate) async fn rename_playlist(
        &self,
        mut request: RenamePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        provider_playlist_id(&request.playlist_id)?;
        request.title = validate_playlist_title(&request.title)?;
        validate_operation_id(&request.client_operation_id)?;
        let context = self.auth.capture_account_context().await?;
        let fingerprint = PlaylistMutationFingerprint::Rename {
            playlist_id: request.playlist_id.clone(),
            title: request.title.clone(),
        };
        let mutation_key = format!("playlist:{}", request.playlist_id);
        if let Some(cached) = self
            .acquire_playlist_mutation(
                &context,
                &mutation_key,
                &request.client_operation_id,
                &fingerprint,
            )
            .await?
        {
            return Ok(cached);
        }
        let result = self.rename_playlist_owned(&context, &request).await;
        self.finish_playlist_mutation(
            &context,
            &mutation_key,
            &request.client_operation_id,
            fingerprint,
            result,
        )
        .await
    }

    pub(crate) async fn add_playlist_track(
        &self,
        request: PlaylistTrackMutationRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.playlist_track_mutation(request, true).await
    }

    pub(crate) async fn remove_playlist_track(
        &self,
        request: PlaylistTrackMutationRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        self.playlist_track_mutation(request, false).await
    }

    async fn playlist_track_mutation(
        &self,
        request: PlaylistTrackMutationRequest,
        add: bool,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        provider_playlist_id(&request.playlist_id)?;
        provider_track_id(&request.track_id)?;
        validate_operation_id(&request.client_operation_id)?;
        let context = self.auth.capture_account_context().await?;
        let fingerprint = if add {
            PlaylistMutationFingerprint::AddTrack {
                playlist_id: request.playlist_id.clone(),
                track_id: request.track_id.clone(),
            }
        } else {
            PlaylistMutationFingerprint::RemoveTrack {
                playlist_id: request.playlist_id.clone(),
                track_id: request.track_id.clone(),
            }
        };
        let mutation_key = format!("playlist:{}", request.playlist_id);
        if let Some(cached) = self
            .acquire_playlist_mutation(
                &context,
                &mutation_key,
                &request.client_operation_id,
                &fingerprint,
            )
            .await?
        {
            return Ok(cached);
        }
        let result = self
            .playlist_track_mutation_owned(&context, &request, add)
            .await;
        self.finish_playlist_mutation(
            &context,
            &mutation_key,
            &request.client_operation_id,
            fingerprint,
            result,
        )
        .await
    }

    pub(crate) async fn delete_playlist(
        &self,
        request: DeletePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        provider_playlist_id(&request.playlist_id)?;
        validate_operation_id(&request.client_operation_id)?;
        let context = self.auth.capture_account_context().await?;
        let fingerprint = PlaylistMutationFingerprint::Delete {
            playlist_id: request.playlist_id.clone(),
        };
        let mutation_key = format!("playlist:{}", request.playlist_id);
        if let Some(cached) = self
            .acquire_playlist_mutation(
                &context,
                &mutation_key,
                &request.client_operation_id,
                &fingerprint,
            )
            .await?
        {
            return Ok(cached);
        }
        let result = self.delete_playlist_owned(&context, &request).await;
        self.finish_playlist_mutation(
            &context,
            &mutation_key,
            &request.client_operation_id,
            fingerprint,
            result,
        )
        .await
    }

    pub(crate) async fn set_playlist_collected(
        &self,
        request: CollectPlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        let provider_id = provider_playlist_id(&request.playlist_id)?;
        provider_id
            .parse::<u64>()
            .ok()
            .filter(|id| *id > 0)
            .ok_or(QQMusicError::InvalidRequest)?;
        validate_operation_id(&request.client_operation_id)?;
        let context = self.auth.capture_account_context().await?;
        let fingerprint = PlaylistMutationFingerprint::Collect {
            playlist_id: request.playlist_id.clone(),
            collected: request.collected,
        };
        let mutation_key = format!("playlist-collection:{}", request.playlist_id);
        if let Some(cached) = self
            .acquire_playlist_mutation(
                &context,
                &mutation_key,
                &request.client_operation_id,
                &fingerprint,
            )
            .await?
        {
            return Ok(cached);
        }
        let result = self
            .set_playlist_collected_inner(&context, &request, provider_id)
            .await;
        self.finish_playlist_mutation(
            &context,
            &mutation_key,
            &request.client_operation_id,
            fingerprint,
            result,
        )
        .await
    }

    async fn set_playlist_collected_inner(
        &self,
        context: &AuthenticatedAccountContext,
        request: &CollectPlaylistRequest,
        provider_id: &str,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        if context
            .session
            .encrypted_uin
            .as_deref()
            .is_none_or(str::is_empty)
        {
            return Err(QQMusicError::UnsupportedOperation);
        }
        let write = self
            .execute_playlist_write(
                context,
                "account.playlist.collection.write",
                "playlist-collection-result",
                AccountWrite::CollectPlaylist {
                    collect: request.collected,
                    playlist_id: provider_id
                        .parse::<i64>()
                        .map_err(|_| QQMusicError::InvalidRequest)?,
                },
            )
            .await;
        let (accepted, definitively_rejected) = match write {
            Ok(accepted) => (accepted, true),
            Err(QQMusicError::OutcomeUnknown | QQMusicError::Timeout | QQMusicError::Offline) => {
                (false, false)
            }
            Err(error) => return Err(error),
        };
        if !accepted && definitively_rejected {
            return Ok(playlist_mutation_result(
                request.client_operation_id.clone(),
                MutationStatus::Rejected,
                None,
                Some(ProviderErrorCode::ProviderFailure),
                context.auth_revision,
            ));
        }

        let summaries = match self
            .fetch_all_collected_playlist_summaries(
                context,
                RetryClass::ReconciliationRead,
                "account.playlist.collection.reconcile",
            )
            .await
        {
            Ok(summaries) => summaries,
            Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                return Err(QQMusicError::AuthenticationExpired);
            }
            Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
            Err(_) => {
                return Ok(playlist_mutation_result(
                    request.client_operation_id.clone(),
                    MutationStatus::OutcomeUnknown,
                    None,
                    Some(ProviderErrorCode::ProviderFailure),
                    context.auth_revision,
                ));
            }
        };
        let matching = summaries
            .iter()
            .find(|item| item.id == request.playlist_id)
            .cloned();
        let confirmed = matching.is_some() == request.collected;
        if !confirmed {
            return Ok(playlist_mutation_result(
                request.client_operation_id.clone(),
                MutationStatus::OutcomeUnknown,
                matching,
                Some(ProviderErrorCode::ProviderFailure),
                context.auth_revision,
            ));
        }

        let projection_update = match matching.clone() {
            Some(summary) => PlaylistProjectionUpdate::Upsert(Box::new(summary)),
            None => PlaylistProjectionUpdate::Delete(request.playlist_id.clone()),
        };
        self.commit_playlist_projection(context, projection_update)
            .await?;
        Ok(playlist_mutation_result(
            request.client_operation_id.clone(),
            if accepted {
                MutationStatus::Applied
            } else {
                MutationStatus::Reconciled
            },
            matching,
            None,
            context.auth_revision,
        ))
    }

    async fn acquire_playlist_mutation(
        &self,
        context: &AuthenticatedAccountContext,
        mutation_key: &str,
        operation_id: &str,
        fingerprint: &PlaylistMutationFingerprint,
    ) -> Result<Option<PlaylistMutationResult>, QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        let mut state = self.mutations.lock().await;
        state.ensure_epoch(&context.epoch);
        if let Some(completed) = state.playlist_completed.get(&context.epoch, operation_id) {
            if &completed.fingerprint != fingerprint {
                return Err(QQMusicError::InvalidRequest);
            }
            return Ok(Some(completed.result));
        }
        if state.playlist_in_flight.contains_key(mutation_key) {
            return Err(QQMusicError::MutationInProgress);
        }
        state
            .playlist_in_flight
            .insert(mutation_key.to_owned(), operation_id.to_owned());
        drop(state);
        self.auth.ensure_current(&context.epoch).await?;
        Ok(None)
    }

    async fn finish_playlist_mutation(
        &self,
        context: &AuthenticatedAccountContext,
        mutation_key: &str,
        operation_id: &str,
        fingerprint: PlaylistMutationFingerprint,
        result: Result<PlaylistMutationResult, QQMusicError>,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        let result = match result {
            Ok(result) => result,
            Err(QQMusicError::AuthenticationExpired) => {
                self.release_playlist_mutation(&context.epoch, mutation_key, operation_id)
                    .await;
                return self.expire_mutation_session(context).await;
            }
            Err(error) => {
                self.release_playlist_mutation(&context.epoch, mutation_key, operation_id)
                    .await;
                return Err(error);
            }
        };
        if let Err(error) = self.auth.ensure_current(&context.epoch).await {
            self.release_playlist_mutation(&context.epoch, mutation_key, operation_id)
                .await;
            return Err(error);
        }
        let mut state = self.mutations.lock().await;
        if state.epoch.as_ref() != Some(&context.epoch)
            || state
                .playlist_in_flight
                .get(mutation_key)
                .is_none_or(|owner| owner != operation_id)
        {
            return Err(QQMusicError::Cancelled);
        }
        state.playlist_completed.insert_if_current(
            &context.epoch,
            operation_id.to_owned(),
            CompletedPlaylistMutation {
                fingerprint,
                result: result.clone(),
            },
        );
        state.playlist_in_flight.remove(mutation_key);
        drop(state);
        self.auth.ensure_current(&context.epoch).await?;
        Ok(result)
    }

    async fn release_playlist_mutation(
        &self,
        epoch: &AccountEpoch,
        mutation_key: &str,
        operation_id: &str,
    ) {
        let mut state = self.mutations.lock().await;
        if state.epoch.as_ref() == Some(epoch)
            && state
                .playlist_in_flight
                .get(mutation_key)
                .is_some_and(|owner| owner == operation_id)
        {
            state.playlist_in_flight.remove(mutation_key);
        }
    }

    async fn create_playlist_owned(
        &self,
        context: &AuthenticatedAccountContext,
        request: &CreatePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        let before = self
            .fetch_all_playlist_summaries(
                context,
                RetryClass::SafeRead,
                "account.playlist.create.before",
            )
            .await?;
        let before_ids = before
            .iter()
            .filter(|playlist| playlist.ownership == PlaylistOwnership::Owned)
            .map(|playlist| playlist.id.clone())
            .collect::<HashSet<_>>();
        let write = self
            .execute_playlist_write(
                context,
                "account.playlist.create.write",
                "playlist-create-mutation",
                AccountWrite::CreatePlaylist {
                    name: request.title.clone(),
                },
            )
            .await;
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::WriteClassified)
            .await;
        self.auth.ensure_current(&context.epoch).await?;
        let certainty = match write {
            Ok(true) => PlaylistWriteCertainty::Accepted,
            Ok(false) => {
                return Ok(playlist_mutation_result(
                    request.client_operation_id.clone(),
                    MutationStatus::Rejected,
                    None,
                    Some(ProviderErrorCode::ProviderFailure),
                    context.auth_revision,
                ));
            }
            Err(QQMusicError::OutcomeUnknown) => PlaylistWriteCertainty::OutcomeUnknown,
            Err(error) => return Err(error),
        };

        for delay_ms in reconciliation_delays(certainty) {
            self.wait_for_reconciliation(context, *delay_ms).await?;
            let observed = self
                .fetch_all_playlist_summaries(
                    context,
                    RetryClass::ReconciliationRead,
                    "account.playlist.create.reconcile",
                )
                .await;
            #[cfg(test)]
            self.hit_write_boundary(WriteBoundary::ReconciliationRead)
                .await;
            let playlists = match observed {
                Ok(playlists) => playlists,
                Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                    return Err(QQMusicError::AuthenticationExpired);
                }
                Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
                Err(_) => continue,
            };
            let mut candidates = playlists.into_iter().filter(|playlist| {
                playlist.ownership == PlaylistOwnership::Owned
                    && !before_ids.contains(&playlist.id)
                    && playlist.title == request.title
            });
            let Some(created) = candidates.next() else {
                continue;
            };
            if candidates.next().is_some() {
                continue;
            }
            self.commit_playlist_projection(
                context,
                PlaylistProjectionUpdate::Upsert(Box::new(created.clone())),
            )
            .await?;
            return Ok(playlist_mutation_result(
                request.client_operation_id.clone(),
                if certainty == PlaylistWriteCertainty::Accepted {
                    MutationStatus::Applied
                } else {
                    MutationStatus::Reconciled
                },
                Some(created),
                None,
                context.auth_revision,
            ));
        }
        Ok(playlist_mutation_result(
            request.client_operation_id.clone(),
            MutationStatus::OutcomeUnknown,
            None,
            Some(ProviderErrorCode::ProviderFailure),
            context.auth_revision,
        ))
    }

    async fn rename_playlist_owned(
        &self,
        context: &AuthenticatedAccountContext,
        request: &RenamePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        let before = self
            .fetch_playlist_page(
                context,
                &request.playlist_id,
                0,
                RetryClass::SafeRead,
                "account.playlist.rename.before",
            )
            .await?;
        require_owned_playlist(&before.summary)?;
        let edit =
            parse_owned_playlist_edit_value(&before.edit_value).map_err(|error| match error {
                PlaylistEditSafetyError::SchemaChanged => QQMusicError::SchemaChanged,
                PlaylistEditSafetyError::TaggedRenameUnverified => {
                    QQMusicError::UnsupportedOperation
                }
            })?;
        if !before.summary.capabilities.can_rename {
            return Err(QQMusicError::AuthorizationRejected);
        }
        let write = self
            .execute_playlist_write(
                context,
                "account.playlist.rename.write",
                "playlist-rename-mutation",
                AccountWrite::EditPlaylist {
                    dir_id: i64::try_from(edit.provider_dir_id)
                        .map_err(|_| QQMusicError::InvalidRequest)?,
                    mask: 15,
                    name: request.title.clone(),
                    description: edit.description.clone(),
                    picture_url: edit.picture_url.clone(),
                    tag_list: String::new(),
                },
            )
            .await;
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::WriteClassified)
            .await;
        self.auth.ensure_current(&context.epoch).await?;
        let certainty = match write {
            Ok(true) => PlaylistWriteCertainty::Accepted,
            Ok(false) => {
                return Ok(playlist_mutation_result(
                    request.client_operation_id.clone(),
                    MutationStatus::Rejected,
                    Some(before.summary),
                    Some(ProviderErrorCode::ProviderFailure),
                    context.auth_revision,
                ));
            }
            Err(QQMusicError::OutcomeUnknown) => PlaylistWriteCertainty::OutcomeUnknown,
            Err(error) => return Err(error),
        };

        for delay_ms in reconciliation_delays(certainty) {
            self.wait_for_reconciliation(context, *delay_ms).await?;
            let observed = self
                .fetch_playlist_page(
                    context,
                    &request.playlist_id,
                    0,
                    RetryClass::ReconciliationRead,
                    "account.playlist.rename.reconcile",
                )
                .await;
            #[cfg(test)]
            self.hit_write_boundary(WriteBoundary::ReconciliationRead)
                .await;
            let after = match observed {
                Ok(after) => after,
                Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                    return Err(QQMusicError::AuthenticationExpired);
                }
                Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
                Err(_) => continue,
            };
            let Ok(readback) = parse_owned_playlist_edit_value(&after.edit_value) else {
                continue;
            };
            if readback.provider_dir_id != edit.provider_dir_id
                || readback.original_title != request.title
                || readback.description != edit.description
                || readback.picture_url != edit.picture_url
                || !readback.tag_names.is_empty()
            {
                continue;
            }
            self.commit_playlist_projection(
                context,
                PlaylistProjectionUpdate::Upsert(Box::new(after.summary.clone())),
            )
            .await?;
            return Ok(playlist_mutation_result(
                request.client_operation_id.clone(),
                if certainty == PlaylistWriteCertainty::Accepted {
                    MutationStatus::Applied
                } else {
                    MutationStatus::Reconciled
                },
                Some(after.summary),
                None,
                context.auth_revision,
            ));
        }
        Ok(playlist_mutation_result(
            request.client_operation_id.clone(),
            MutationStatus::OutcomeUnknown,
            Some(before.summary),
            Some(ProviderErrorCode::ProviderFailure),
            context.auth_revision,
        ))
    }

    async fn playlist_track_mutation_owned(
        &self,
        context: &AuthenticatedAccountContext,
        request: &PlaylistTrackMutationRequest,
        add: bool,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        let before = self
            .fetch_playlist_page(
                context,
                &request.playlist_id,
                0,
                RetryClass::SafeRead,
                if add {
                    "account.playlist.add.before"
                } else {
                    "account.playlist.remove.before"
                },
            )
            .await?;
        require_owned_playlist(&before.summary)?;
        let capability = if add {
            before.summary.capabilities.can_add_tracks
        } else {
            before.summary.capabilities.can_remove_tracks
        };
        if !capability {
            return Err(QQMusicError::AuthorizationRejected);
        }
        let numeric_track_id = self
            .track_references
            .lock()
            .await
            .numeric_id(&request.track_id);
        let Some(numeric_track_id) = numeric_track_id else {
            tracing::warn!(
                target: "qqmusic.playlist",
                playlist_id = %request.playlist_id,
                track_id = %request.track_id,
                add,
                "playlist track mutation is missing a remembered numeric songId"
            );
            return Err(QQMusicError::InvalidRequest);
        };
        let Some(provider_dir_id) = before.provider_dir_id else {
            tracing::warn!(
                target: "qqmusic.playlist",
                playlist_id = %request.playlist_id,
                ownership = ?before.summary.ownership,
                "playlist track mutation is missing provider dirId"
            );
            return Err(QQMusicError::SchemaChanged);
        };
        let operation = if add {
            "account.playlist.add.write"
        } else {
            "account.playlist.remove.write"
        };
        let write = self
            .execute_playlist_write(
                context,
                operation,
                "playlist-track-mutation",
                AccountWrite::PlaylistTracks {
                    add,
                    dir_id: i64::try_from(provider_dir_id)
                        .map_err(|_| QQMusicError::InvalidRequest)?,
                    tid: 0,
                    songs: vec![(
                        i64::try_from(numeric_track_id)
                            .map_err(|_| QQMusicError::InvalidRequest)?,
                        0,
                    )],
                },
            )
            .await;
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::WriteClassified)
            .await;
        self.auth.ensure_current(&context.epoch).await?;
        let certainty = match write {
            Ok(true) => PlaylistWriteCertainty::Accepted,
            // PlaylistDetailWrite uses false for the known no-change code. A
            // readback distinguishes an idempotent success from rejection.
            Ok(false) => PlaylistWriteCertainty::OutcomeUnknown,
            Err(QQMusicError::OutcomeUnknown) => PlaylistWriteCertainty::OutcomeUnknown,
            Err(error) => return Err(error),
        };

        for delay_ms in reconciliation_delays(certainty) {
            self.wait_for_reconciliation(context, *delay_ms).await?;
            let observed = self
                .playlist_contains_track(
                    context,
                    &request.playlist_id,
                    &request.track_id,
                    if add {
                        "account.playlist.add.reconcile"
                    } else {
                        "account.playlist.remove.reconcile"
                    },
                )
                .await;
            #[cfg(test)]
            self.hit_write_boundary(WriteBoundary::ReconciliationRead)
                .await;
            let (contains, summary) = match observed {
                Ok(observed) => observed,
                Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                    return Err(QQMusicError::AuthenticationExpired);
                }
                Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
                Err(_) => continue,
            };
            if contains != add {
                continue;
            }
            self.commit_playlist_projection(
                context,
                PlaylistProjectionUpdate::Upsert(Box::new(summary.clone())),
            )
            .await?;
            return Ok(playlist_mutation_result(
                request.client_operation_id.clone(),
                if certainty == PlaylistWriteCertainty::Accepted {
                    MutationStatus::Applied
                } else {
                    MutationStatus::Reconciled
                },
                Some(summary),
                None,
                context.auth_revision,
            ));
        }
        Ok(playlist_mutation_result(
            request.client_operation_id.clone(),
            MutationStatus::OutcomeUnknown,
            Some(before.summary),
            Some(ProviderErrorCode::ProviderFailure),
            context.auth_revision,
        ))
    }

    async fn delete_playlist_owned(
        &self,
        context: &AuthenticatedAccountContext,
        request: &DeletePlaylistRequest,
    ) -> Result<PlaylistMutationResult, QQMusicError> {
        let before = self
            .fetch_playlist_page(
                context,
                &request.playlist_id,
                0,
                RetryClass::SafeRead,
                "account.playlist.delete.before",
            )
            .await?;
        require_owned_playlist(&before.summary)?;
        if !before.summary.capabilities.can_delete {
            return Err(QQMusicError::AuthorizationRejected);
        }
        let provider_dir_id = before.provider_dir_id.ok_or(QQMusicError::SchemaChanged)?;
        let write = self
            .execute_playlist_write(
                context,
                "account.playlist.delete.write",
                "playlist-delete-mutation",
                AccountWrite::DeletePlaylist {
                    dir_id: i64::try_from(provider_dir_id)
                        .map_err(|_| QQMusicError::InvalidRequest)?,
                },
            )
            .await;
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::WriteClassified)
            .await;
        self.auth.ensure_current(&context.epoch).await?;
        let certainty = match write {
            Ok(true) => PlaylistWriteCertainty::Accepted,
            Ok(false) => {
                return Ok(playlist_mutation_result(
                    request.client_operation_id.clone(),
                    MutationStatus::Rejected,
                    Some(before.summary),
                    Some(ProviderErrorCode::ProviderFailure),
                    context.auth_revision,
                ));
            }
            Err(QQMusicError::OutcomeUnknown) => PlaylistWriteCertainty::OutcomeUnknown,
            Err(error) => return Err(error),
        };

        for delay_ms in reconciliation_delays(certainty) {
            self.wait_for_reconciliation(context, *delay_ms).await?;
            let observed = self
                .fetch_all_playlist_summaries(
                    context,
                    RetryClass::ReconciliationRead,
                    "account.playlist.delete.reconcile",
                )
                .await;
            #[cfg(test)]
            self.hit_write_boundary(WriteBoundary::ReconciliationRead)
                .await;
            let playlists = match observed {
                Ok(playlists) => playlists,
                Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                    return Err(QQMusicError::AuthenticationExpired);
                }
                Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
                Err(_) => continue,
            };
            if playlists
                .iter()
                .any(|playlist| playlist.id == request.playlist_id)
            {
                continue;
            }
            self.commit_playlist_projection(
                context,
                PlaylistProjectionUpdate::Delete(request.playlist_id.clone()),
            )
            .await?;
            return Ok(playlist_mutation_result(
                request.client_operation_id.clone(),
                if certainty == PlaylistWriteCertainty::Accepted {
                    MutationStatus::Applied
                } else {
                    MutationStatus::Reconciled
                },
                None,
                None,
                context.auth_revision,
            ));
        }
        Ok(playlist_mutation_result(
            request.client_operation_id.clone(),
            MutationStatus::OutcomeUnknown,
            Some(before.summary),
            Some(ProviderErrorCode::ProviderFailure),
            context.auth_revision,
        ))
    }

    async fn execute_playlist_write(
        &self,
        context: &AuthenticatedAccountContext,
        operation: &'static str,
        response_shape: &'static str,
        write: AccountWrite,
    ) -> Result<bool, QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        // Only the transport is injected. Production and tests share the same
        // typed operation, library envelope and outcome classification.
        let transport = super::transport::qmapi_bridge::AccountTransport {
            inner: Arc::clone(&self.transport),
            operation,
            response_shape,
            retry: RetryClass::Write,
        };
        let client = qqmusic_api::Client::new_with_transport(None, None, Arc::new(transport));
        let result = crate::qmapi::account::execute_account_write(
            &client,
            &credential,
            write,
            context.cancellation.clone(),
        )
        .await;
        self.auth.ensure_current(&context.epoch).await?;
        result
    }

    async fn fetch_all_playlist_summaries(
        &self,
        context: &AuthenticatedAccountContext,
        retry: RetryClass,
        operation: &'static str,
    ) -> Result<Vec<AccountPlaylistSummary>, QQMusicError> {
        self.fetch_all_playlist_list(context, retry, operation, false)
            .await
    }

    async fn fetch_all_collected_playlist_summaries(
        &self,
        context: &AuthenticatedAccountContext,
        retry: RetryClass,
        operation: &'static str,
    ) -> Result<Vec<AccountPlaylistSummary>, QQMusicError> {
        self.fetch_all_playlist_list(context, retry, operation, true)
            .await
    }

    async fn fetch_all_playlist_list(
        &self,
        context: &AuthenticatedAccountContext,
        retry: RetryClass,
        operation: &'static str,
        collected: bool,
    ) -> Result<Vec<AccountPlaylistSummary>, QQMusicError> {
        if collected
            && context
                .session
                .encrypted_uin
                .as_deref()
                .is_none_or(str::is_empty)
        {
            return Err(QQMusicError::UnsupportedOperation);
        }
        let mut offset = 0;
        let mut playlists = Vec::new();
        for _ in 0..100 {
            let response = self
                .read_account_page(
                    context,
                    operation,
                    "playlist-summary-reconciliation",
                    if collected {
                        qqmusic_api::account::AccountRead::CollectedPlaylists
                    } else {
                        qqmusic_api::account::AccountRead::OwnedPlaylists
                    },
                    offset,
                    100,
                    retry,
                )
                .await?;
            let page = normalize_playlist_page_response_with_ownership(
                &response
                    .compatibility_json()
                    .map_err(crate::qmapi::cgi::map_qmapi_error)?,
                offset,
                if collected {
                    PlaylistOwnership::Collected
                } else {
                    PlaylistOwnership::Owned
                },
                if collected {
                    &["v_list", "v_playlist", "playlist"]
                } else {
                    &["v_playlist", "playlist"]
                },
            )?;
            playlists.extend(page.items);
            let Some(next) = response.next_offset else {
                return Ok(playlists);
            };
            if next <= offset {
                return Err(QQMusicError::SchemaChanged);
            }
            offset = next;
        }
        Err(QQMusicError::SchemaChanged)
    }

    async fn fetch_playlist_page(
        &self,
        context: &AuthenticatedAccountContext,
        playlist_id: &str,
        offset: u64,
        retry: RetryClass,
        operation: &'static str,
    ) -> Result<FreshPlaylistPage, QQMusicError> {
        let provider_id = provider_playlist_id(playlist_id)?;
        // Capture the account-scoped identity before the request. A directory
        // alias is trusted only when it came from this account's owned listing,
        // never from the response whose identity we are about to validate.
        let projected = self
            .projection_for(context)?
            .playlists
            .into_iter()
            .find(|item| item.id == playlist_id);
        let endpoint = match projected.as_ref() {
            Some(AccountPlaylistSummary {
                ownership: PlaylistOwnership::Owned,
                reference:
                    AccountPlaylistReference::Owned {
                        dir_id: Some(dir_id),
                        ..
                    },
                ..
            }) => qqmusic_api::account::AccountRead::OwnedPlaylistTracks {
                tid: provider_id.to_owned(),
                dir_id: *dir_id,
            },
            _ => qqmusic_api::account::AccountRead::PlaylistTracks {
                tid: provider_id.to_owned(),
            },
        };
        let response = self
            .read_account_page(
                context,
                operation,
                "playlist-detail-reconciliation",
                endpoint,
                offset,
                100,
                retry,
            )
            .await?
            .compatibility_json()
            .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let value: Value =
            serde_json::from_slice(&response).map_err(|_| QQMusicError::MalformedResponse)?;
        let data = response_data(&value)?;
        let edit_value = data
            .get("dirinfo")
            .or_else(|| data.pointer("/cdlist/0"))
            .cloned()
            .ok_or(QQMusicError::SchemaChanged)?;
        let (mut summary, page) =
            normalize_playlist_detail_response(&response, offset).map_err(|error| {
                tracing::warn!(
                    target: "qqmusic.playlist",
                    playlist_id = %playlist_id,
                    operation,
                    error = %error,
                    shape = %response_shape(&response),
                    "playlist mutation detail failed to normalize"
                );
                error
            })?;
        let dirinfo_dir_id = playlist_dir_id_from_value(&edit_value);
        if let Some(projected) = projected {
            if let (Ok(requested_tid), Ok(resolved_tid)) = (
                projected.reference.generic_tid(),
                summary.reference.generic_tid(),
            ) {
                let resolved_is_dir_id =
                    dirinfo_dir_id.is_some_and(|dir_id| resolved_tid == dir_id.to_string());
                if resolved_tid != requested_tid && !resolved_is_dir_id {
                    tracing::warn!(
                        target: "qqmusic.playlist",
                        playlist_id = %playlist_id,
                        operation,
                        requested_tid,
                        resolved_tid,
                        shape = %response_shape(&response),
                        "playlist mutation detail resolved a different playlist than requested"
                    );
                    return Err(QQMusicError::SchemaChanged);
                }
            }
            summary.id = projected.id;
            summary.reference = projected.reference;
            summary.ownership = projected.ownership;
            summary.capabilities = projected.capabilities;
            if summary.title.trim().is_empty() {
                summary.title = projected.title;
            }
            merge_playlist_artwork(&mut summary.artwork, &projected.artwork, &summary.title);
        } else if summary.id != playlist_id {
            tracing::warn!(
                target: "qqmusic.playlist",
                playlist_id = %playlist_id,
                operation,
                resolved_id = %summary.id,
                ownership = ?summary.ownership,
                shape = %response_shape(&response),
                "playlist mutation detail identity did not match the requested playlist"
            );
            return Err(QQMusicError::SchemaChanged);
        }
        let provider_dir_id = dirinfo_dir_id.or_else(|| match &summary.reference {
            AccountPlaylistReference::Owned { dir_id, .. } => dir_id.filter(|id| *id > 0),
            _ => None,
        });
        let next_offset = page
            .next_provider_cursor
            .as_deref()
            .map(provider_offset)
            .transpose()
            .map_err(|_| QQMusicError::SchemaChanged)?;
        Ok(FreshPlaylistPage {
            summary,
            provider_dir_id,
            edit_value,
            songs: page.items,
            next_offset,
        })
    }

    async fn playlist_contains_track(
        &self,
        context: &AuthenticatedAccountContext,
        playlist_id: &str,
        track_id: &str,
        operation: &'static str,
    ) -> Result<(bool, AccountPlaylistSummary), QQMusicError> {
        let mut offset = 0;
        for _ in 0..100 {
            let page = self
                .fetch_playlist_page(
                    context,
                    playlist_id,
                    offset,
                    RetryClass::ReconciliationRead,
                    operation,
                )
                .await?;
            if page.songs.iter().any(|song| song.id == track_id) {
                return Ok((true, page.summary));
            }
            let Some(next) = page.next_offset else {
                return Ok((false, page.summary));
            };
            if next <= offset {
                return Err(QQMusicError::SchemaChanged);
            }
            offset = next;
        }
        Err(QQMusicError::SchemaChanged)
    }

    async fn wait_for_reconciliation(
        &self,
        context: &AuthenticatedAccountContext,
        delay_ms: u64,
    ) -> Result<(), QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        if delay_ms > 0 {
            tokio::select! {
                biased;
                _ = context.cancellation.cancelled() => return Err(QQMusicError::Cancelled),
                _ = tokio::time::sleep(std::time::Duration::from_millis(delay_ms)) => {}
            }
        }
        self.auth.ensure_current(&context.epoch).await
    }

    async fn commit_playlist_projection(
        &self,
        context: &AuthenticatedAccountContext,
        update: PlaylistProjectionUpdate,
    ) -> Result<(), QQMusicError> {
        let _commit = self.projection_commit.lock().await;
        self.auth.ensure_current(&context.epoch).await?;
        let mut projection = self.projection_for(context)?;
        let affected_id = match update {
            PlaylistProjectionUpdate::Upsert(summary) => {
                let id = summary.id.clone();
                if let Some(existing) = projection
                    .playlists
                    .iter_mut()
                    .find(|playlist| playlist.id == summary.id)
                {
                    *existing = *summary;
                } else {
                    projection.playlists.push(*summary);
                }
                id
            }
            PlaylistProjectionUpdate::Delete(id) => {
                projection.playlists.retain(|playlist| playlist.id != id);
                id
            }
        };
        projection.profile = context.profile.clone();
        projection.entitlement = context.entitlement.clone();
        projection.fetched_at_ms = self.clock.now_ms();
        let operations = [
            ProviderCacheMutation::DeleteKindPrefix {
                kind: ACCOUNT_CACHE_KIND.to_owned(),
                prefix: AccountCache::playlists_prefix(&context.epoch.scope),
            },
            ProviderCacheMutation::DeleteKindPrefix {
                kind: ACCOUNT_CACHE_KIND.to_owned(),
                prefix: AccountCache::playlist_tracks_prefix(&context.epoch.scope, &affected_id),
            },
            cache_put(
                &AccountCache::projection_key(&context.epoch.scope),
                &projection,
                u64::MAX,
            )?,
        ];
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::BeforeCacheCommit)
            .await;
        self.commit_cache(context, &operations).await?;
        #[cfg(test)]
        self.hit_write_boundary(WriteBoundary::AfterCacheCommit)
            .await;
        self.auth.ensure_current(&context.epoch).await?;
        self.cursors.lock().await.clear();
        self.refreshes.lock().await.clear();
        Ok(())
    }

    pub(crate) async fn favorite_songs(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<Page<Song>, QQMusicError> {
        let context = self.auth.capture_account_context().await?;
        let resource = "favorites";
        let provider_cursor = self
            .resolve_provider_cursor(&context, resource, cursor.as_deref())
            .await?;
        let offset = provider_offset(&provider_cursor)?;
        let key = AccountCache::favorites_key(&context.epoch.scope, cursor.as_deref());
        let cached = self.cached_page::<Song>(&key)?;
        if let Some(cached) = cached
            .as_ref()
            .filter(|page| page.terminal && page.expires_at_ms > self.clock.now_ms())
        {
            self.auth.ensure_current(&context.epoch).await?;
            return Ok(page_from_cached(
                cached.clone(),
                context.auth_revision,
                false,
            ));
        }

        let limit = limit.clamp(1, 100);
        let response = match self
            .read_account_page(
                &context,
                "account.favorites",
                "favorite-page",
                qqmusic_api::account::AccountRead::FavoriteSongs,
                offset,
                limit,
                RetryClass::SafeRead,
            )
            .await
        {
            Ok(response) => response,
            Err(error) => return self.stale_page_or_error(&context, cached, error).await,
        };
        let mut normalized = normalize_favorite_response(
            &response
                .compatibility_json()
                .map_err(crate::qmapi::cgi::map_qmapi_error)?,
            offset,
        )?;
        normalized.next_provider_cursor = response.next_offset.map(|offset| offset.to_string());
        normalized.total = response.total;
        validate_next_provider_cursor(offset, normalized.next_provider_cursor.as_deref())?;
        self.auth.ensure_current(&context.epoch).await?;
        let now = self.clock.now_ms();
        let next_cursor = self
            .issue_next_cursor(&context, resource, normalized.next_provider_cursor.clone())
            .await?;
        let page = Page {
            items: normalized.items,
            next_cursor,
            total: normalized.total,
            fetched_at_ms: now,
            stale: false,
            auth_revision: context.auth_revision,
        };
        let cached_page = CachedAccountPage {
            items: page.items.clone(),
            total: page.total,
            fetched_at_ms: now,
            expires_at_ms: now.saturating_add(FAVORITES_TTL_MS),
            terminal: page.next_cursor.is_none(),
        };
        let write = cache_put(&key, &cached_page, cached_page.expires_at_ms)?;
        let terminal = page.next_cursor.is_none();
        let completed = {
            let mut state = self.refreshes.lock().await;
            state.ensure_epoch(&context.epoch);
            if cursor.is_none() {
                state.favorites = Some(FavoriteRefresh {
                    epoch: context.epoch.clone(),
                    expected_cursor: None,
                    items: Vec::new(),
                    seen: HashSet::new(),
                    page_writes: Vec::new(),
                });
            }
            let refresh = state
                .favorites
                .as_mut()
                .filter(|refresh| refresh.epoch == context.epoch)
                .ok_or(QQMusicError::InvalidRequest)?;
            if cursor.is_some() && refresh.expected_cursor.as_deref() != cursor.as_deref() {
                return Err(QQMusicError::InvalidRequest);
            }
            for song in &page.items {
                if refresh.seen.insert(song.id.clone()) {
                    refresh.items.push(song.clone());
                }
            }
            refresh.expected_cursor = page.next_cursor.clone();
            refresh.page_writes.push(write);
            terminal.then(|| state.favorites.take().expect("favorite refresh exists"))
        };
        if let Some(refresh) = completed {
            let mut projection = self.projection_for(&context)?;
            projection.favorite_ids = refresh.items.iter().map(|song| song.id.clone()).collect();
            projection.profile = context.profile.clone();
            projection.entitlement = context.entitlement.clone();
            projection.fetched_at_ms = now;
            let mut operations = vec![ProviderCacheMutation::DeleteKindPrefix {
                kind: ACCOUNT_CACHE_KIND.to_owned(),
                prefix: AccountCache::favorites_prefix(&context.epoch.scope),
            }];
            operations.extend(refresh.page_writes);
            operations.push(cache_put(
                &AccountCache::projection_key(&context.epoch.scope),
                &projection,
                u64::MAX,
            )?);
            self.commit_cache(&context, &operations).await?;
        } else {
            self.auth.ensure_current(&context.epoch).await?;
        }
        Ok(page)
    }

    pub(crate) async fn playlists(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<Page<AccountPlaylistSummary>, QQMusicError> {
        let context = self.auth.capture_account_context().await?;
        let resource = "playlists";
        let provider_cursor = self
            .resolve_provider_cursor(&context, resource, cursor.as_deref())
            .await?;
        let (collected_phase, offset) = provider_cursor
            .strip_prefix("saved:")
            .map(|cursor| provider_offset(cursor).map(|offset| (true, offset)))
            .unwrap_or_else(|| provider_offset(&provider_cursor).map(|offset| (false, offset)))?;
        let key = AccountCache::playlists_key(&context.epoch.scope, cursor.as_deref());
        let cached = self.cached_page::<AccountPlaylistSummary>(&key)?;
        if let Some(cached) = cached
            .as_ref()
            .filter(|page| page.terminal && page.expires_at_ms > self.clock.now_ms())
        {
            self.auth.ensure_current(&context.epoch).await?;
            return Ok(page_from_cached(
                cached.clone(),
                context.auth_revision,
                false,
            ));
        }

        let limit = limit.clamp(1, 100);
        if collected_phase
            && context
                .session
                .encrypted_uin
                .as_deref()
                .is_none_or(str::is_empty)
        {
            return Err(QQMusicError::InvalidRequest);
        }
        let response = match self
            .read_account_page(
                &context,
                if collected_phase {
                    "account.playlists.saved"
                } else {
                    "account.playlists"
                },
                if collected_phase {
                    "collected-playlist-page"
                } else {
                    "playlist-page"
                },
                if collected_phase {
                    qqmusic_api::account::AccountRead::CollectedPlaylists
                } else {
                    qqmusic_api::account::AccountRead::OwnedPlaylists
                },
                offset,
                limit,
                RetryClass::SafeRead,
            )
            .await
        {
            Ok(response) => response,
            Err(error) => return self.stale_page_or_error(&context, cached, error).await,
        };
        let response_body = response
            .compatibility_json()
            .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let mut normalized = normalize_playlist_page_response_with_ownership(
            &response_body,
            offset,
            if collected_phase {
                PlaylistOwnership::Collected
            } else {
                PlaylistOwnership::Owned
            },
            if collected_phase {
                &["v_list", "v_playlist", "playlist"]
            } else {
                &["v_playlist", "playlist"]
            },
        )
        .map_err(|error| {
            let (top, req, subcode) = response_codes(&response_body);
            tracing::warn!(
                target: "qqmusic.playlist",
                cursor = ?cursor,
                offset,
                collected_phase,
                error = %error,
                code = ?top,
                req_code = ?req,
                subcode = ?subcode,
                response = %response_preview(&response_body),
                "account playlist list response failed to normalize"
            );
            error
        })?;
        normalized.next_provider_cursor = response.next_offset.map(|offset| offset.to_string());
        normalized.total = response.total;
        if collected_phase {
            normalized.next_provider_cursor = normalized
                .next_provider_cursor
                .map(|cursor| format!("saved:{cursor}"));
        } else if normalized.next_provider_cursor.is_none()
            && context.session.encrypted_uin.is_some()
        {
            normalized.next_provider_cursor = Some("saved:0".to_owned());
        }
        tracing::info!(
            target: "qqmusic.playlist",
            cursor = ?cursor,
            offset,
            collected_phase,
            provider_items = normalized.items.len(),
            total = ?normalized.total,
            next_provider_cursor = ?normalized.next_provider_cursor,
            ids = ?normalized.items.iter().map(|item| (item.id.as_str(), &item.ownership)).collect::<Vec<_>>(),
            "account playlist list page normalized"
        );
        validate_playlist_next_provider_cursor(
            collected_phase,
            offset,
            normalized.next_provider_cursor.as_deref(),
        )?;
        if !collected_phase {
            let account_nickname = context.profile.nickname.trim();
            if !account_nickname.is_empty() {
                for item in &mut normalized.items {
                    let owned_by_account = matches!(
                        item.reference,
                        AccountPlaylistReference::Owned { .. }
                            | AccountPlaylistReference::FavoriteSongs { .. }
                    );
                    if owned_by_account
                        && (item.owner.display_name.is_empty()
                            || item.owner.display_name == "QQ Music")
                    {
                        item.owner.display_name = account_nickname.to_owned();
                    }
                }
            }
        }
        self.auth.ensure_current(&context.epoch).await?;
        let now = self.clock.now_ms();
        let next_cursor = self
            .issue_next_cursor(&context, resource, normalized.next_provider_cursor.clone())
            .await?;
        let page = Page {
            items: normalized.items,
            next_cursor,
            total: normalized.total,
            fetched_at_ms: now,
            stale: false,
            auth_revision: context.auth_revision,
        };
        let cached_page = CachedAccountPage {
            items: page.items.clone(),
            total: page.total,
            fetched_at_ms: now,
            expires_at_ms: now.saturating_add(ACCOUNT_COLLECTION_TTL_MS),
            terminal: page.next_cursor.is_none(),
        };
        let write = cache_put(&key, &cached_page, cached_page.expires_at_ms)?;
        let terminal = page.next_cursor.is_none();
        let completed = {
            let mut state = self.refreshes.lock().await;
            state.ensure_epoch(&context.epoch);
            if cursor.is_none() {
                state.playlists = Some(PlaylistRefresh {
                    epoch: context.epoch.clone(),
                    expected_cursor: None,
                    items: Vec::new(),
                    seen: HashSet::new(),
                    page_writes: Vec::new(),
                });
            }
            let refresh = state
                .playlists
                .as_mut()
                .filter(|refresh| refresh.epoch == context.epoch)
                .ok_or(QQMusicError::InvalidRequest)?;
            if cursor.is_some() && refresh.expected_cursor.as_deref() != cursor.as_deref() {
                return Err(QQMusicError::InvalidRequest);
            }
            for playlist in &page.items {
                if refresh.seen.insert(playlist.id.clone()) {
                    refresh.items.push(playlist.clone());
                }
            }
            refresh.expected_cursor = page.next_cursor.clone();
            refresh.page_writes.push(write);
            terminal.then(|| state.playlists.take().expect("playlist refresh exists"))
        };
        if let Some(refresh) = completed {
            let mut projection = self.projection_for(&context)?;
            projection.playlists = refresh.items;
            projection.profile = context.profile.clone();
            projection.entitlement = context.entitlement.clone();
            projection.fetched_at_ms = now;
            let mut operations = vec![ProviderCacheMutation::DeleteKindPrefix {
                kind: ACCOUNT_CACHE_KIND.to_owned(),
                prefix: AccountCache::playlists_prefix(&context.epoch.scope),
            }];
            operations.extend(refresh.page_writes);
            operations.push(cache_put(
                &AccountCache::projection_key(&context.epoch.scope),
                &projection,
                u64::MAX,
            )?);
            self.commit_cache(&context, &operations).await?;
        } else {
            self.auth.ensure_current(&context.epoch).await?;
        }
        Ok(page)
    }

    pub(crate) async fn playlist_tracks(
        &self,
        requested_summary: AccountPlaylistSummary,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<AccountPlaylistDetail, QQMusicError> {
        let reference = requested_summary.reference.clone();
        let playlist_id = reference.stable_id()?;
        if requested_summary.id != playlist_id {
            return Err(QQMusicError::InvalidPlaylistIdentifier);
        }
        let context = self.auth.capture_account_context().await?;
        let resource = format!("playlist-tracks:{playlist_id}");
        let provider_cursor = self
            .resolve_provider_cursor(&context, &resource, cursor.as_deref())
            .await?;
        let offset = provider_offset(&provider_cursor)?;
        let key = AccountCache::playlist_tracks_key(
            &context.epoch.scope,
            &playlist_id,
            cursor.as_deref(),
        );
        let mut cached = self.cached_detail_page(&key)?;
        // Repair old cached tracks-only summaries using the current list metadata. This also
        // applies when an offline read returns stale data, without an extra network request.
        if let Some(page) = cached.as_mut() {
            merge_playlist_artwork(
                &mut page.summary.artwork,
                &requested_summary.artwork,
                &page.summary.title,
            );
        }
        if let Some(cached) = cached
            .as_ref()
            .filter(|page| page.terminal && page.expires_at_ms > self.clock.now_ms())
        {
            self.auth.ensure_current(&context.epoch).await?;
            return Ok(detail_from_cached(
                cached.clone(),
                context.auth_revision,
                false,
            ));
        }

        let limit = limit.clamp(1, 100);
        let operation = match &reference {
            AccountPlaylistReference::FavoriteSongs { dir_id: 201 } => {
                qqmusic_api::account::AccountRead::FavoriteSongs
            }
            AccountPlaylistReference::FavoriteSongs { .. }
            | AccountPlaylistReference::SystemCollection { tid: None, .. } => {
                return Err(QQMusicError::UnsupportedAccountCollection)
            }
            _ => qqmusic_api::account::AccountRead::PlaylistTracks {
                tid: reference.generic_tid()?.to_owned(),
            },
        };
        let response = match self
            .read_account_page(
                &context,
                "account.playlist-tracks",
                "playlist-detail-page",
                operation,
                offset,
                limit,
                RetryClass::SafeRead,
            )
            .await
        {
            Ok(response) => response,
            Err(error) => {
                self.auth.ensure_current(&context.epoch).await?;
                if stale_eligible(&error) {
                    if let Some(cached) = cached {
                        return Ok(detail_from_cached(cached, context.auth_revision, true));
                    }
                }
                return Err(error);
            }
        };
        let response_body = response
            .compatibility_json()
            .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let (summary, mut normalized) = match &reference {
            AccountPlaylistReference::FavoriteSongs { .. } => (
                requested_summary.clone(),
                normalize_favorite_response(&response_body, offset).map_err(|error| {
                    let (top, req, subcode) = response_codes(&response_body);
                    tracing::warn!(
                        target: "qqmusic.playlist",
                        playlist_id = %playlist_id,
                        reference = ?reference,
                        cursor = ?cursor,
                        offset,
                        error = %error,
                        code = ?top,
                        req_code = ?req,
                        subcode = ?subcode,
                        response = %response_preview(&response_body),
                        "account favorites response failed to normalize"
                    );
                    error
                })?,
            ),
            _ => {
                let (mut summary, page) =
                    normalize_playlist_detail_response(&response_body, offset).map_err(
                        |error| {
                            let (top, req, subcode) = response_codes(&response_body);
                            tracing::warn!(
                                target: "qqmusic.playlist",
                                playlist_id = %playlist_id,
                                reference = ?reference,
                                cursor = ?cursor,
                                offset,
                                error = %error,
                                code = ?top,
                                req_code = ?req,
                                subcode = ?subcode,
                                shape = %response_shape(&response_body),
                                response = %response_preview(&response_body),
                                "account playlist detail response failed to normalize"
                            );
                            error
                        },
                    )?;
                if summary.reference.generic_tid()? != reference.generic_tid()? {
                    let (top, req, subcode) = response_codes(&response_body);
                    tracing::warn!(
                        target: "qqmusic.playlist",
                        playlist_id = %playlist_id,
                        reference = ?reference,
                        cursor = ?cursor,
                        offset,
                        code = ?top,
                        req_code = ?req,
                        subcode = ?subcode,
                        response = %response_preview(&response_body),
                        "account playlist detail resolved a different playlist than requested"
                    );
                    return Err(QQMusicError::SchemaChanged);
                }
                summary.id = playlist_id.clone();
                summary.reference = reference.clone();
                summary.ownership = requested_summary.ownership;
                summary.capabilities = requested_summary.capabilities.clone();
                if summary.title.trim().is_empty() {
                    summary.title = requested_summary.title.clone();
                }
                merge_playlist_artwork(
                    &mut summary.artwork,
                    &requested_summary.artwork,
                    &summary.title,
                );
                if summary.description.trim().is_empty() {
                    summary.description = requested_summary.description.clone();
                }
                if summary.owner.display_name.is_empty() || summary.owner.display_name == "QQ Music"
                {
                    let account_nickname = context.profile.nickname.trim();
                    if matches!(reference, AccountPlaylistReference::Owned { .. })
                        && !account_nickname.is_empty()
                    {
                        summary.owner.display_name = account_nickname.to_owned();
                    } else if !requested_summary.owner.display_name.is_empty()
                        && requested_summary.owner.display_name != "QQ Music"
                    {
                        summary.owner = requested_summary.owner.clone();
                    }
                }
                if summary.updated_at_ms.is_none() || summary.updated_at_ms == Some(0) {
                    summary.updated_at_ms = requested_summary.updated_at_ms;
                }
                (summary, page)
            }
        };
        normalized.next_provider_cursor = response.next_offset.map(|offset| offset.to_string());
        normalized.total = response.total;
        validate_next_provider_cursor(offset, normalized.next_provider_cursor.as_deref())?;
        self.overlay_favorites(&context, &mut normalized.items)?;
        self.auth.ensure_current(&context.epoch).await?;
        let now = self.clock.now_ms();
        let next_cursor = self
            .issue_next_cursor(&context, &resource, normalized.next_provider_cursor.clone())
            .await?;
        let detail = AccountPlaylistDetail {
            summary: summary.clone(),
            tracks: Page {
                items: normalized.items,
                next_cursor,
                total: normalized.total,
                fetched_at_ms: now,
                stale: false,
                auth_revision: context.auth_revision,
            },
        };
        let cached = CachedPlaylistDetailPage {
            summary,
            items: detail.tracks.items.clone(),
            total: detail.tracks.total,
            fetched_at_ms: now,
            expires_at_ms: now.saturating_add(ACCOUNT_COLLECTION_TTL_MS),
            terminal: detail.tracks.next_cursor.is_none(),
        };
        self.commit_cache(&context, &[cache_put(&key, &cached, cached.expires_at_ms)?])
            .await?;
        Ok(detail)
    }

    pub(crate) async fn recently_played(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> Result<Page<RemotePlayHistoryItem>, QQMusicError> {
        let context = self.auth.capture_account_context().await?;
        let resource = "recent";
        let provider_cursor = self
            .resolve_provider_cursor(&context, resource, cursor.as_deref())
            .await?;
        let offset = provider_offset(&provider_cursor)?;
        let key = AccountCache::recent_key(&context.epoch.scope, cursor.as_deref());
        let cached = self.cached_page::<RemotePlayHistoryItem>(&key)?;
        if let Some(cached) = cached
            .as_ref()
            .filter(|page| page.terminal && page.expires_at_ms > self.clock.now_ms())
        {
            self.auth.ensure_current(&context.epoch).await?;
            return Ok(page_from_cached(
                cached.clone(),
                context.auth_revision,
                false,
            ));
        }

        let limit = limit.clamp(1, 100);
        let response = match self
            .read_account_page(
                &context,
                "account.recent",
                "recent-history-page",
                qqmusic_api::account::AccountRead::RecentlyPlayed,
                offset,
                limit,
                RetryClass::SafeRead,
            )
            .await
        {
            Ok(response) => response,
            Err(error) => return self.stale_page_or_error(&context, cached, error).await,
        };
        let mut normalized = normalize_recent_response(
            &response
                .compatibility_json()
                .map_err(crate::qmapi::cgi::map_qmapi_error)?,
            offset,
        )?;
        normalized.next_provider_cursor = response.next_offset.map(|offset| offset.to_string());
        normalized.total = response.total;
        validate_next_provider_cursor(offset, normalized.next_provider_cursor.as_deref())?;
        let mut songs = normalized
            .items
            .iter()
            .map(|item| item.song.clone())
            .collect::<Vec<_>>();
        self.overlay_favorites(&context, &mut songs)?;
        for (item, song) in normalized.items.iter_mut().zip(songs) {
            item.song = song;
        }
        self.auth.ensure_current(&context.epoch).await?;
        let now = self.clock.now_ms();
        let next_cursor = self
            .issue_next_cursor(&context, resource, normalized.next_provider_cursor.clone())
            .await?;
        let page = Page {
            items: normalized.items,
            next_cursor,
            total: normalized.total,
            fetched_at_ms: now,
            stale: false,
            auth_revision: context.auth_revision,
        };
        let cached = CachedAccountPage {
            items: page.items.clone(),
            total: page.total,
            fetched_at_ms: now,
            expires_at_ms: now.saturating_add(ACCOUNT_COLLECTION_TTL_MS),
            terminal: page.next_cursor.is_none(),
        };
        self.commit_cache(&context, &[cache_put(&key, &cached, cached.expires_at_ms)?])
            .await?;
        Ok(page)
    }

    fn cached_page<T: for<'de> Deserialize<'de>>(
        &self,
        key: &str,
    ) -> Result<Option<CachedAccountPage<T>>, QQMusicError> {
        self.storage
            .get_json(key, true)
            .map_err(|_| QQMusicError::Storage)
    }

    fn cached_detail_page(
        &self,
        key: &str,
    ) -> Result<Option<CachedPlaylistDetailPage>, QQMusicError> {
        self.storage
            .get_json(key, true)
            .map_err(|_| QQMusicError::Storage)
    }

    fn projection_for(
        &self,
        context: &AuthenticatedAccountContext,
    ) -> Result<AccountLibraryProjection, QQMusicError> {
        Ok(self
            .storage
            .get_json(&AccountCache::projection_key(&context.epoch.scope), true)
            .map_err(|_| QQMusicError::Storage)?
            .unwrap_or_else(|| AccountLibraryProjection {
                favorite_ids: Vec::new(),
                playlists: Vec::new(),
                profile: context.profile.clone(),
                entitlement: context.entitlement.clone(),
                fetched_at_ms: self.clock.now_ms(),
            }))
    }

    fn overlay_favorites(
        &self,
        context: &AuthenticatedAccountContext,
        songs: &mut [Song],
    ) -> Result<(), QQMusicError> {
        let projection = self.projection_for(context)?;
        let favorite_ids = projection.favorite_ids.into_iter().collect::<HashSet<_>>();
        for song in songs {
            song.is_favorite = favorite_ids.contains(&song.id);
        }
        Ok(())
    }

    async fn resolve_provider_cursor(
        &self,
        context: &AuthenticatedAccountContext,
        resource: &str,
        outward_cursor: Option<&str>,
    ) -> Result<String, QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        match outward_cursor {
            None => Ok("0".to_owned()),
            Some(cursor) => self
                .cursors
                .lock()
                .await
                .resolve(&context.epoch, resource, cursor)
                .ok_or(QQMusicError::InvalidRequest),
        }
    }

    async fn issue_next_cursor(
        &self,
        context: &AuthenticatedAccountContext,
        resource: &str,
        provider_cursor: Option<String>,
    ) -> Result<Option<String>, QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        let Some(provider_cursor) = provider_cursor else {
            return Ok(None);
        };
        Ok(Some(self.cursors.lock().await.issue(
            &context.epoch,
            resource,
            provider_cursor,
        )))
    }

    // Tests inject transport responses; they use the production endpoint and
    // response validation, including the account epoch boundaries.
    #[allow(clippy::too_many_arguments)]
    async fn read_account_page(
        &self,
        context: &AuthenticatedAccountContext,
        operation: &'static str,
        response_shape: &'static str,
        endpoint: qqmusic_api::account::AccountRead,
        offset: u64,
        limit: u32,
        retry: RetryClass,
    ) -> Result<qqmusic_api::account::AccountPage, QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let transport = super::transport::qmapi_bridge::AccountTransport {
            inner: Arc::clone(&self.transport),
            operation,
            response_shape,
            retry,
        };
        let client = qqmusic_api::Client::new_with_transport(None, None, Arc::new(transport));
        let result = qqmusic_api::account::read_page(
            &client,
            &credential,
            endpoint,
            offset,
            limit,
            context.cancellation.clone(),
        )
        .await
        .map_err(|error| match error {
            qqmusic_api::QmError::ApiData(_) => QQMusicError::SchemaChanged,
            other => crate::qmapi::cgi::map_qmapi_error(other),
        });
        #[cfg(test)]
        if result.is_ok() {
            self.hit_read_boundary(ReadBoundary::Response).await;
        } else if result.as_ref().err().is_some_and(stale_eligible) {
            self.hit_read_boundary(ReadBoundary::BeforeRetry).await;
        }
        self.auth.ensure_current(&context.epoch).await?;
        result
    }

    async fn stale_page_or_error<T: for<'de> Deserialize<'de>>(
        &self,
        context: &AuthenticatedAccountContext,
        cached: Option<CachedAccountPage<T>>,
        error: QQMusicError,
    ) -> Result<Page<T>, QQMusicError> {
        self.auth.ensure_current(&context.epoch).await?;
        if stale_eligible(&error) {
            if let Some(cached) = cached {
                return Ok(page_from_cached(cached, context.auth_revision, true));
            }
        }
        Err(error)
    }

    async fn commit_cache(
        &self,
        context: &AuthenticatedAccountContext,
        operations: &[ProviderCacheMutation],
    ) -> Result<(), QQMusicError> {
        #[cfg(test)]
        self.hit_read_boundary(ReadBoundary::BeforeCacheCommit)
            .await;
        self.auth
            .commit_account_cache_if_current(&context.epoch, || {
                self.storage.apply_provider_cache_batch(operations)
            })
            .await
    }

    #[cfg(test)]
    async fn hit_read_boundary(&self, boundary: ReadBoundary) {
        let barrier = self
            .read_barrier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .filter(|barrier| barrier.boundary == boundary)
            .cloned();
        if let Some(barrier) = barrier {
            barrier.entered.notify_one();
            barrier.release.notified().await;
        }
    }

    #[cfg(test)]
    async fn hit_write_boundary(&self, boundary: WriteBoundary) {
        let barrier = self
            .write_barrier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .filter(|barrier| barrier.boundary == boundary)
            .cloned();
        if let Some(barrier) = barrier {
            barrier.entered.notify_one();
            barrier.release.notified().await;
        }
    }
}

fn provider_offset(cursor: &str) -> Result<u64, QQMusicError> {
    cursor
        .parse::<u64>()
        .map_err(|_| QQMusicError::InvalidRequest)
}

fn validate_next_provider_cursor(
    current_offset: u64,
    next_cursor: Option<&str>,
) -> Result<(), QQMusicError> {
    if let Some(next) = next_cursor {
        let next = provider_offset(next).map_err(|_| QQMusicError::SchemaChanged)?;
        if next <= current_offset {
            return Err(QQMusicError::SchemaChanged);
        }
    }
    Ok(())
}

fn validate_playlist_next_provider_cursor(
    collected_phase: bool,
    current_offset: u64,
    next_cursor: Option<&str>,
) -> Result<(), QQMusicError> {
    let Some(next_cursor) = next_cursor else {
        return Ok(());
    };
    if !collected_phase && next_cursor == "saved:0" {
        return Ok(());
    }
    let raw = if collected_phase {
        next_cursor
            .strip_prefix("saved:")
            .ok_or(QQMusicError::SchemaChanged)?
    } else {
        next_cursor
    };
    let next = provider_offset(raw).map_err(|_| QQMusicError::SchemaChanged)?;
    (next > current_offset)
        .then_some(())
        .ok_or(QQMusicError::SchemaChanged)
}

fn provider_playlist_id(value: &str) -> Result<&str, QQMusicError> {
    let value = value.strip_prefix("qqmusic:playlist:").unwrap_or(value);
    if value.is_empty()
        || value.len() > 160
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(QQMusicError::InvalidRequest);
    }
    Ok(value)
}

fn provider_track_id(value: &str) -> Result<&str, QQMusicError> {
    let value = value.strip_prefix("qqmusic:track:").unwrap_or(value);
    if value.is_empty()
        || value.len() > 160
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(QQMusicError::InvalidRequest);
    }
    Ok(value)
}

fn validate_favorite_request(request: &FavoriteMutationRequest) -> Result<(), QQMusicError> {
    provider_track_id(&request.track_id)?;
    validate_operation_id(&request.client_operation_id)
}

fn validate_operation_id(value: &str) -> Result<(), QQMusicError> {
    if !(8..=128).contains(&value.len()) || !value.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(QQMusicError::InvalidRequest);
    }
    Ok(())
}

fn validate_playlist_title(value: &str) -> Result<String, QQMusicError> {
    let value = value.trim();
    if !(1..=80).contains(&value.chars().count()) || value.chars().any(char::is_control) {
        return Err(QQMusicError::InvalidRequest);
    }
    Ok(value.to_owned())
}

fn require_owned_playlist(summary: &AccountPlaylistSummary) -> Result<(), QQMusicError> {
    if summary.ownership != PlaylistOwnership::Owned {
        return Err(QQMusicError::AuthorizationRejected);
    }
    Ok(())
}

fn reconciliation_delays(certainty: PlaylistWriteCertainty) -> &'static [u64] {
    match certainty {
        PlaylistWriteCertainty::Accepted => &[0],
        PlaylistWriteCertainty::OutcomeUnknown => &[300, 700, 1_500],
    }
}

fn playlist_mutation_result(
    client_operation_id: String,
    status: MutationStatus,
    playlist: Option<AccountPlaylistSummary>,
    error_code: Option<ProviderErrorCode>,
    auth_revision: u64,
) -> PlaylistMutationResult {
    PlaylistMutationResult {
        client_operation_id,
        status,
        playlist,
        error_code,
        auth_revision,
    }
}

fn ensure_cgi_response_success(value: &Value) -> Result<(), QQMusicError> {
    for code in [
        value.get("code").and_then(Value::as_i64),
        value.pointer("/req/code").and_then(Value::as_i64),
        value.pointer("/req_0/code").and_then(Value::as_i64),
    ]
    .into_iter()
    .flatten()
    {
        match code {
            0 => {}
            1000 | 104_400 | 104_401 => return Err(QQMusicError::AuthenticationExpired),
            2001 => return Err(QQMusicError::RateLimited),
            10004 => return Err(QQMusicError::Unavailable),
            _ => return Err(QQMusicError::Protocol),
        }
    }
    Ok(())
}

fn cache_put<T: Serialize>(
    key: &str,
    value: &T,
    expires_at_ms: u64,
) -> Result<ProviderCacheMutation, QQMusicError> {
    let value_json = serde_json::to_string(value).map_err(|_| QQMusicError::Storage)?;
    Ok(ProviderCacheMutation::Put {
        key: key.to_owned(),
        kind: ACCOUNT_CACHE_KIND.to_owned(),
        value_json,
        expires_at_ms,
    })
}

fn page_from_cached<T>(cached: CachedAccountPage<T>, auth_revision: u64, stale: bool) -> Page<T> {
    Page {
        items: cached.items,
        next_cursor: None,
        total: cached.total,
        fetched_at_ms: cached.fetched_at_ms,
        stale,
        auth_revision,
    }
}

fn detail_from_cached(
    cached: CachedPlaylistDetailPage,
    auth_revision: u64,
    stale: bool,
) -> AccountPlaylistDetail {
    AccountPlaylistDetail {
        summary: cached.summary,
        tracks: Page {
            items: cached.items,
            next_cursor: None,
            total: cached.total,
            fetched_at_ms: cached.fetched_at_ms,
            stale,
            auth_revision,
        },
    }
}

fn stale_eligible(error: &QQMusicError) -> bool {
    matches!(
        error,
        QQMusicError::Offline | QQMusicError::Timeout | QQMusicError::RateLimited
    )
}

pub(crate) struct NormalizedProviderPage<T> {
    pub(crate) items: Vec<T>,
    pub(crate) next_provider_cursor: Option<String>,
    pub(crate) total: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaylistEditSafetyError {
    SchemaChanged,
    TaggedRenameUnverified,
}

pub(crate) struct ProviderOwnedPlaylistEditSnapshot {
    pub(crate) provider_dir_id: u64,
    pub(crate) original_title: String,
    pub(crate) description: String,
    pub(crate) picture_url: String,
    pub(crate) tag_names: Vec<String>,
}

pub(crate) fn parse_owned_playlist_edit_snapshot(
    raw: &str,
) -> Result<ProviderOwnedPlaylistEditSnapshot, PlaylistEditSafetyError> {
    let value: Value =
        serde_json::from_str(raw).map_err(|_| PlaylistEditSafetyError::SchemaChanged)?;
    let value = playlist_value(&value).ok_or(PlaylistEditSafetyError::SchemaChanged)?;
    parse_owned_playlist_edit_value(value)
}

fn parse_owned_playlist_edit_value(
    value: &Value,
) -> Result<ProviderOwnedPlaylistEditSnapshot, PlaylistEditSafetyError> {
    let fields: RawOwnedPlaylistEditFields = serde_json::from_value(value.clone())
        .map_err(|_| PlaylistEditSafetyError::SchemaChanged)?;
    let snapshot = ProviderOwnedPlaylistEditSnapshot {
        provider_dir_id: fields
            .provider_dir_id
            .ok_or(PlaylistEditSafetyError::SchemaChanged)?,
        original_title: fields
            .original_title
            .ok_or(PlaylistEditSafetyError::SchemaChanged)?,
        description: fields
            .description
            .ok_or(PlaylistEditSafetyError::SchemaChanged)?,
        picture_url: fields
            .picture_url
            .ok_or(PlaylistEditSafetyError::SchemaChanged)?,
        tag_names: fields
            .tag_names
            .ok_or(PlaylistEditSafetyError::SchemaChanged)?,
    };
    if snapshot.tag_names.is_empty() {
        Ok(snapshot)
    } else {
        Err(PlaylistEditSafetyError::TaggedRenameUnverified)
    }
}

fn normalize_playlist_value(value: &Value) -> Result<AccountPlaylistSummary, QQMusicError> {
    normalize_playlist_value_with_ownership(value, None)
}

fn normalize_playlist_value_with_ownership(
    value: &Value,
    ownership_hint: Option<PlaylistOwnership>,
) -> Result<AccountPlaylistSummary, QQMusicError> {
    let raw: RawAccountPlaylist =
        serde_json::from_value(value.clone()).map_err(|_| QQMusicError::SchemaChanged)?;
    let provider_id = raw
        .tid
        .as_ref()
        .and_then(value_string)
        .filter(|id| !id.trim().is_empty() && id != "0");
    let title = raw
        .title
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_default();
    let explicit_owned = raw
        .ownership
        .as_deref()
        .is_some_and(|ownership| ownership.eq_ignore_ascii_case("owned"))
        || raw.is_owner == Some(true);
    let reference = if matches!(raw.dir_id, Some(201)) {
        // Structural collection identity wins over the list that happened to
        // return it. QQ Music can include the Favorite folder in a collected
        // playlist response, but dirId 201 is the fixed Favorite Songs
        // directory (dirId 1 is a regular self-created playlist, not the
        // favorites folder).
        AccountPlaylistReference::FavoriteSongs { dir_id: 201 }
    } else if ownership_hint == Some(PlaylistOwnership::Collected) {
        AccountPlaylistReference::Collected {
            tid: provider_id
                .clone()
                .ok_or(QQMusicError::InvalidPlaylistIdentifier)?,
        }
    } else if let Some(tid) = provider_id.clone() {
        if explicit_owned || ownership_hint == Some(PlaylistOwnership::Owned) {
            AccountPlaylistReference::Owned {
                tid,
                dir_id: raw.dir_id,
            }
        } else {
            AccountPlaylistReference::Collected { tid }
        }
    } else if let Some(dir_id) = raw.dir_id.filter(|dir_id| *dir_id > 0) {
        AccountPlaylistReference::SystemCollection {
            dir_id,
            tid: None,
            collection_type: raw.collection_type.as_ref().and_then(value_string),
        }
    } else if let Some(mid) = raw.playlist_mid.filter(|mid| !mid.trim().is_empty()) {
        AccountPlaylistReference::SystemCollection {
            dir_id: 0,
            tid: Some(mid),
            collection_type: raw.collection_type.as_ref().and_then(value_string),
        }
    } else {
        return Err(QQMusicError::InvalidPlaylistIdentifier);
    };
    let ownership = match &reference {
        AccountPlaylistReference::Owned { .. } => PlaylistOwnership::Owned,
        AccountPlaylistReference::Collected { .. } => PlaylistOwnership::Collected,
        AccountPlaylistReference::FavoriteSongs { .. } => PlaylistOwnership::Favorite,
        AccountPlaylistReference::SystemCollection { .. } => PlaylistOwnership::System,
    };
    tracing::debug!(
        target: "qqmusic.playlist.identity",
        playlist_id = %reference.stable_id()?,
        kind = ?ownership,
        "normalized account playlist identity"
    );
    let capabilities = if ownership == PlaylistOwnership::Owned {
        PlaylistCapabilities {
            can_add_tracks: raw.capabilities.can_add
                || ownership_hint == Some(PlaylistOwnership::Owned),
            can_remove_tracks: raw.capabilities.can_remove
                || ownership_hint == Some(PlaylistOwnership::Owned),
            can_rename: raw.capabilities.can_rename
                && parse_owned_playlist_edit_value(value).is_ok(),
            can_delete: raw.capabilities.can_delete
                || ownership_hint == Some(PlaylistOwnership::Owned),
            can_reorder: false,
        }
    } else {
        read_only_capabilities()
    };
    let artwork_src = raw
        .picture_url
        .as_deref()
        .map(upgrade_https)
        .filter(|url| is_allowed_artwork_url(url))
        .unwrap_or_default();
    let stable_id = reference.stable_id()?;
    Ok(AccountPlaylistSummary {
        id: stable_id.clone(),
        reference,
        title: title.clone(),
        description: raw.description.unwrap_or_default(),
        owner: PlaylistOwner {
            id: format!("qqmusic:owner:{}", stable_component(&stable_id)),
            display_name: if !raw.creator.nick.trim().is_empty() {
                raw.creator.nick.trim().to_owned()
            } else if !raw.nick.trim().is_empty() {
                raw.nick.trim().to_owned()
            } else {
                "QQ Music".to_owned()
            },
        },
        artwork: artwork_from_provider_url(&artwork_src, &title, color_for(&stable_id)),
        ownership,
        capabilities,
        track_count: raw.track_count,
        updated_at_ms: raw.updated_at_ms.map(normalize_timestamp_ms),
    })
}

fn normalize_timestamp_ms(value: u64) -> u64 {
    if value > 0 && value < 1_000_000_000_000 {
        value.saturating_mul(1_000)
    } else {
        value
    }
}

fn value_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn response_data(value: &Value) -> Result<&Value, QQMusicError> {
    ensure_cgi_response_success(value)?;
    value
        .pointer("/req/data")
        .or_else(|| value.pointer("/req_0/data"))
        .or_else(|| value.get("data"))
        .ok_or(QQMusicError::SchemaChanged)
}

/// Redacted, truncated preview of a provider response body for diagnostics.
/// Secret-shaped fields are masked; the value is additionally sanitized and
/// bounded by the shared log-field cap before it can reach disk.
fn response_preview(body: &[u8]) -> String {
    let preview = match serde_json::from_slice::<Value>(body) {
        Ok(value) => redact_json(&value).to_string(),
        Err(_) => format!("<non-json {} bytes>", body.len()),
    };
    sanitize_field(&preview).into_owned()
}

/// Top-level and per-request CGI status codes from a provider response body.
/// These are status integers, not credentials, and are logged unredacted so a
/// non-zero code (which `ensure_cgi_response_success` collapses into a generic
/// protocol error) can be identified.
fn response_codes(body: &[u8]) -> (Option<i64>, Option<i64>, Option<i64>) {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return (None, None, None);
    };
    let top = value.get("code").and_then(Value::as_i64);
    let req = value
        .pointer("/req/code")
        .and_then(Value::as_i64)
        .or_else(|| value.pointer("/req_0/code").and_then(Value::as_i64));
    let subcode = value
        .pointer("/req/subcode")
        .and_then(Value::as_i64)
        .or_else(|| value.pointer("/req_0/subcode").and_then(Value::as_i64));
    (top, req, subcode)
}

/// Compact structural summary of a provider response body for diagnostics:
/// the `req.data` key set and which playlist-detail fields are present. This
/// reveals whether QQ Music returned a playlist payload at all versus some
/// other structure (e.g. a personal-center page) under the same envelope.
fn response_shape(body: &[u8]) -> String {
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return format!("<non-json {} bytes>", body.len());
    };
    let data = value
        .pointer("/req/data")
        .or_else(|| value.pointer("/req_0/data"))
        .or_else(|| value.get("data"));
    let Some(data) = data else {
        return "<no data>".to_owned();
    };
    let keys = data
        .as_object()
        .map(|object| {
            let mut keys = object.keys().cloned().collect::<Vec<_>>();
            keys.sort();
            keys.join(",")
        })
        .unwrap_or_else(|| data.to_string());
    let songlist_len = data
        .get("songlist")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let cdlist_len = data
        .pointer("/cdlist/0/songlist")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let has_cdlist = data.get("cdlist").is_some();
    let subcode = data
        .get("subcode")
        .or_else(|| data.get("code"))
        .and_then(Value::as_i64)
        .map(|value| value.to_string())
        .unwrap_or_else(|| "none".to_owned());
    let msg = data
        .get("msg")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| "".to_owned());
    let dirinfo = data
        .get("dirinfo")
        .and_then(Value::as_object)
        .map(|object| {
            let mut keys = object.keys().cloned().collect::<Vec<_>>();
            keys.sort();
            keys.join(",")
        })
        .unwrap_or_else(|| "none".to_owned());
    let dirinfo_fields = data
        .get("dirinfo")
        .and_then(Value::as_object)
        .map(|object| {
            [
                "title",
                "dirName",
                "dissname",
                "songnum",
                "trackCount",
                "dirid",
                "id",
                "disstid",
                "mtime",
                "updateTime",
                "picurl",
                "picUrl",
                "nick",
                "dirtype",
            ]
            .into_iter()
            .map(|key| {
                let value = object
                    .get(key)
                    .map(Value::to_string)
                    .unwrap_or_else(|| "<missing>".to_owned());
                format!("{key}={value}")
            })
            .collect::<Vec<_>>()
            .join(" ")
        })
        .unwrap_or_else(|| "none".to_owned());
    format!(
        "keys=[{keys}] songlist={songlist_len} cdlist0_songlist={cdlist_len} dirinfo=({dirinfo}) dirinfo_fields=[{dirinfo_fields}] cdlist={has_cdlist} subcode={subcode} msg={msg}"
    )
}

fn playlist_value(value: &Value) -> Option<&Value> {
    if value.get("dirId").is_some() || value.get("tid").is_some() {
        return Some(value);
    }
    let data = response_data(value).ok()?;
    data.get("dirinfo")
        .or_else(|| data.pointer("/v_playlist/0"))
        .or_else(|| data.pointer("/playlist/0"))
}

fn page_numbers(data: &Value, fallback_offset: u64) -> (u64, Option<u64>) {
    let offset = ["song_begin", "begin", "sin", "offset"]
        .into_iter()
        .find_map(|key| data.get(key).and_then(Value::as_u64))
        .unwrap_or(fallback_offset);
    let total = ["total_song_num", "total", "totalnum", "totalNum"]
        .into_iter()
        .find_map(|key| data.get(key).and_then(Value::as_u64));
    (offset, total)
}

fn next_provider_cursor(offset: u64, count: usize, total: Option<u64>) -> Option<String> {
    let next = offset.saturating_add(count as u64);
    match total {
        Some(total) if next < total => Some(next.to_string()),
        None if count > 0 => Some(next.to_string()),
        _ => None,
    }
}

pub(crate) fn normalize_favorite_response(
    body: &[u8],
    fallback_offset: u64,
) -> Result<NormalizedProviderPage<Song>, QQMusicError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| QQMusicError::MalformedResponse)?;
    let data = response_data(&value)?;
    let songs = data
        .get("songlist")
        .or_else(|| data.pointer("/cdlist/0/songlist"))
        .or_else(|| data.get("tracks"))
        .ok_or(QQMusicError::SchemaChanged)?;
    let songs = songs.as_array().ok_or(QQMusicError::SchemaChanged)?;
    let mut items = songs
        .iter()
        .enumerate()
        .filter_map(|(index, song)| normalize_song_value(song, index as u32 + 1))
        .collect::<Vec<_>>();
    for song in &mut items {
        song.is_favorite = true;
    }
    let (offset, total) = page_numbers(data, fallback_offset);
    Ok(NormalizedProviderPage {
        next_provider_cursor: next_provider_cursor(offset, items.len(), total),
        items,
        total,
    })
}

fn normalize_song_value(value: &Value, fallback_track_number: u32) -> Option<Song> {
    if value.get("mid").is_some() || value.get("name").is_some() || value.get("title").is_some() {
        serde_json::from_value::<NewSongDto>(value.clone())
            .ok()
            .and_then(normalize_new_song)
            .or_else(|| {
                serde_json::from_value::<OldSongDto>(value.clone())
                    .ok()
                    .and_then(|song| normalize_old_song(song, fallback_track_number))
            })
    } else {
        serde_json::from_value::<OldSongDto>(value.clone())
            .ok()
            .and_then(|song| normalize_old_song(song, fallback_track_number))
    }
}

pub(crate) fn normalize_playlist_page_response(
    body: &[u8],
    fallback_offset: u64,
) -> Result<NormalizedProviderPage<AccountPlaylistSummary>, QQMusicError> {
    normalize_playlist_page_response_inner(body, fallback_offset, None, &["v_playlist", "playlist"])
}

fn normalize_playlist_page_response_with_ownership(
    body: &[u8],
    fallback_offset: u64,
    ownership: PlaylistOwnership,
    list_keys: &[&str],
) -> Result<NormalizedProviderPage<AccountPlaylistSummary>, QQMusicError> {
    normalize_playlist_page_response_inner(body, fallback_offset, Some(ownership), list_keys)
}

fn normalize_playlist_page_response_inner(
    body: &[u8],
    fallback_offset: u64,
    ownership: Option<PlaylistOwnership>,
    list_keys: &[&str],
) -> Result<NormalizedProviderPage<AccountPlaylistSummary>, QQMusicError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| QQMusicError::MalformedResponse)?;
    let data = response_data(&value)?;
    let list = list_keys
        .iter()
        .find_map(|key| data.get(*key))
        .and_then(Value::as_array)
        .ok_or(QQMusicError::SchemaChanged)?;
    let provider_count = list.len();
    let mut items = Vec::with_capacity(list.len());
    for (index, value) in list.iter().enumerate() {
        match normalize_playlist_value_with_ownership(value, ownership) {
            Ok(summary) => items.push(summary),
            Err(error) => {
                let tid = value
                    .get("tid")
                    .or_else(|| value.get("disstid"))
                    .or_else(|| value.get("id"))
                    .map(|value| sanitize_field(&value.to_string()).into_owned())
                    .unwrap_or_else(|| "<missing>".to_owned());
                let dir_id = value
                    .get("dirId")
                    .or_else(|| value.get("dirid"))
                    .map(|value| sanitize_field(&value.to_string()).into_owned())
                    .unwrap_or_else(|| "<missing>".to_owned());
                let name = value
                    .get("dirName")
                    .or_else(|| value.get("dissname"))
                    .or_else(|| value.get("title"))
                    .map(|value| sanitize_field(&value.to_string()).into_owned())
                    .unwrap_or_else(|| "<missing>".to_owned());
                tracing::warn!(
                    target: "qqmusic.playlist",
                    offset = fallback_offset,
                    index,
                    tid = %tid,
                    dir_id = %dir_id,
                    name = %name,
                    error = %error,
                    "dropped an account playlist that failed to normalize"
                );
            }
        }
    }
    let (offset, total) = page_numbers(data, fallback_offset);
    Ok(NormalizedProviderPage {
        next_provider_cursor: next_provider_cursor(offset, provider_count, total),
        items,
        total,
    })
}

pub(crate) fn normalize_playlist_detail_response(
    body: &[u8],
    fallback_offset: u64,
) -> Result<(AccountPlaylistSummary, NormalizedProviderPage<Song>), QQMusicError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| QQMusicError::MalformedResponse)?;
    let data = response_data(&value)?;
    let summary = data
        .get("dirinfo")
        .or_else(|| data.pointer("/cdlist/0"))
        .map(normalize_playlist_value)
        .transpose()?
        .ok_or(QQMusicError::SchemaChanged)?;
    let songs = data
        .get("songlist")
        .or_else(|| data.pointer("/cdlist/0/songlist"))
        .ok_or(QQMusicError::SchemaChanged)?;
    let songs = songs.as_array().ok_or(QQMusicError::SchemaChanged)?;
    let items = songs
        .iter()
        .enumerate()
        .filter_map(|(index, song)| normalize_song_value(song, index as u32 + 1))
        .collect::<Vec<_>>();
    let (offset, total) = page_numbers(data, fallback_offset);
    Ok((
        summary,
        NormalizedProviderPage {
            next_provider_cursor: next_provider_cursor(offset, items.len(), total),
            items,
            total,
        },
    ))
}

pub(crate) fn normalize_recent_response(
    body: &[u8],
    fallback_offset: u64,
) -> Result<NormalizedProviderPage<RemotePlayHistoryItem>, QQMusicError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| QQMusicError::MalformedResponse)?;
    let data = response_data(&value)?;
    let list = data
        .get("songlist")
        .or_else(|| data.get("tracks"))
        .or_else(|| data.get("vecPlayRecord"))
        .and_then(Value::as_array)
        .ok_or(QQMusicError::SchemaChanged)?;
    let mut items = Vec::with_capacity(list.len());
    for (index, item) in list.iter().enumerate() {
        let song_value = item
            .get("song")
            .or_else(|| item.get("stSongInfo"))
            .unwrap_or(item);
        if let Some(song) = normalize_song_value(song_value, index as u32 + 1) {
            items.push(RemotePlayHistoryItem {
                song,
                played_at_ms: item
                    .get("playedAtMs")
                    .or_else(|| item.get("playtime"))
                    .or_else(|| item.get("unPlayTime"))
                    .and_then(value_u64)
                    .map(normalize_timestamp_ms),
                source: RemotePlayHistorySource::QqmusicAccount,
            });
        }
    }
    let (offset, total) = page_numbers(data, fallback_offset);
    Ok(NormalizedProviderPage {
        next_provider_cursor: next_provider_cursor(offset, items.len(), total),
        items,
        total,
    })
}

fn value_u64(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn playlist_dir_id_from_value(value: &Value) -> Option<u64> {
    value
        .get("dirId")
        .or_else(|| value.get("dirid"))
        .and_then(value_u64)
        .filter(|id| *id > 0)
}

#[cfg(test)]
fn normalize_favorite_fixture(raw: &str) -> Result<Page<Song>, QQMusicError> {
    let page = normalize_favorite_response(raw.as_bytes(), 0)?;
    Ok(Page {
        items: page.items,
        next_cursor: page
            .next_provider_cursor
            .map(|cursor| format!("cursor:{cursor}")),
        total: page.total,
        fetched_at_ms: 0,
        stale: false,
        auth_revision: 0,
    })
}

#[cfg(test)]
fn normalize_playlist_fixture(raw: &str) -> Result<AccountPlaylistSummary, QQMusicError> {
    let value: Value = serde_json::from_str(raw).map_err(|_| QQMusicError::MalformedResponse)?;
    normalize_playlist_value(playlist_value(&value).ok_or(QQMusicError::SchemaChanged)?)
}

#[cfg(test)]
fn normalize_recent_fixture(raw: &str) -> Result<Page<RemotePlayHistoryItem>, QQMusicError> {
    let page = normalize_recent_response(raw.as_bytes(), 0)?;
    Ok(Page {
        items: page.items,
        next_cursor: page
            .next_provider_cursor
            .map(|cursor| format!("cursor:{cursor}")),
        total: page.total,
        fetched_at_ms: 0,
        stale: false,
        auth_revision: 0,
    })
}

#[cfg(test)]
fn owned_playlist_fixture_missing_tag_field() -> String {
    serde_json::json!({
        "tid": "SANITIZED_PLAYLIST_MISSING_TAG",
        "dirId": 3101,
        "dirName": "Synthetic Missing Tag Metadata",
        "desc": "",
        "picUrl": "",
        "ownership": "owned",
        "creator": { "nick": "Synthetic Listener" },
        "capabilities": { "canAdd": true, "canRemove": true, "canRename": true, "canDelete": true }
    })
    .to_string()
}

#[cfg(test)]
fn owned_playlist_fixture_with_tags() -> String {
    serde_json::json!({
        "tid": "SANITIZED_PLAYLIST_TAGGED",
        "dirId": 3102,
        "dirName": "Synthetic Tagged Playlist",
        "desc": "",
        "picUrl": "",
        "tagNameList": ["Synthetic Tag"],
        "ownership": "owned",
        "creator": { "nick": "Synthetic Listener" },
        "capabilities": { "canAdd": true, "canRemove": true, "canRename": true, "canDelete": true }
    })
    .to_string()
}

#[cfg(test)]
fn owned_playlist_fixture_with_present_empty_tag_names() -> String {
    serde_json::json!({
        "tid": "SANITIZED_PLAYLIST_UNTAGGED",
        "dirId": 3103,
        "dirName": "Synthetic Untagged Playlist",
        "desc": "",
        "picUrl": "",
        "tagNameList": [],
        "ownership": "owned",
        "creator": { "nick": "Synthetic Listener" },
        "capabilities": { "canAdd": true, "canRemove": true, "canRename": true, "canDelete": true }
    })
    .to_string()
}

fn report_cover(url: &str, title: &str) -> Artwork {
    artwork_from_provider_url(&clean_text(url), title, color_for(title))
}

fn normalize_listening_report(
    raw: RawListenReportHome,
    overview: Option<AccountListeningReportOverview>,
) -> AccountListeningReport {
    let user = raw.user_info;
    AccountListeningReport {
        user: AccountListeningReportUser {
            nick: clean_text(&user.nick),
            avatar: upgrade_https(&clean_text(&user.avatar)),
            persona_code: clean_text(&user.persona_code),
            persona_name: clean_text(&user.persona_name),
            uin: clean_text(&user.uin),
        },
        consecutive_days: raw.consecutive_days.max(0),
        total_days: raw.total_days.max(0),
        report_date: clean_text(&raw.report_date),
        music_age: raw
            .music_age
            .enable
            .then(|| AccountListeningReportMusicAge {
                age: raw.music_age.age,
                diff: raw.music_age.diff,
                up_or_down: raw.music_age.up_or_down,
                title: clean_text(&raw.music_age.title),
            }),
        music_mood: raw
            .music_mood
            .enable
            .then(|| AccountListeningReportMusicMood {
                mood: clean_text(&raw.music_mood.mood),
                ratio: raw.music_mood.ratio,
                title: clean_text(&raw.music_mood.title),
            }),
        listen_time: raw
            .listen_time
            .enable
            .then(|| AccountListeningReportListenTime {
                listen_time_min: raw.listen_time.listen_time_min.max(0),
                diff_min: raw.listen_time.diff_min,
                up_or_down: raw.listen_time.up_or_down,
                title: clean_text(&raw.listen_time.title),
                duration_chart: raw
                    .listen_time
                    .duration_chart
                    .into_iter()
                    .map(|point| AccountListeningReportValuePoint {
                        date: clean_text(&point.date),
                        value: point.value,
                    })
                    .collect(),
            }),
        taste_diversity: raw.taste_diversitys.enable.then(|| {
            AccountListeningReportTasteDiversity {
                score: raw.taste_diversitys.score,
                genre: normalize_report_metric(&raw.taste_diversitys.genre),
                language: normalize_report_metric(&raw.taste_diversitys.language),
                title: clean_text(&raw.taste_diversitys.title),
            }
        }),
        star_cloud: raw.star_cloud.enable.then(|| {
            let title = clean_text(&raw.star_cloud.title);
            AccountListeningReportStarCloud {
                title: title.clone(),
                main_node: normalize_report_star_node(
                    &raw.star_cloud.main_node.name,
                    &raw.star_cloud.main_node.cover,
                ),
                nodes: raw
                    .star_cloud
                    .nodes
                    .iter()
                    .map(|node| normalize_report_star_node(&node.name, &node.cover))
                    .collect(),
                music_cnt: raw.star_cloud.music_cnt.max(0),
                new_cnt: raw.star_cloud.new_cnt.max(0),
            }
        }),
        month_song: raw.month_song.enable.then(|| {
            let title = clean_text(&raw.month_song.title);
            AccountListeningReportMonthSong {
                cover: report_cover(&raw.month_song.cover, &title),
                magic_color: clean_text(&raw.month_song.magic_color),
                play_cnt: raw.month_song.play_cnt.max(0),
                title,
            }
        }),
        month_artist: raw.month_artist.enable.then(|| {
            let title = clean_text(&raw.month_artist.title);
            AccountListeningReportMonthArtist {
                cover: report_cover(&raw.month_artist.cover, &title),
                listen_time_min: raw.month_artist.listen_time_min.max(0),
                title,
            }
        }),
        lyric_keyword: raw.lyric_keyword.enable.then(|| {
            let title = clean_text(&raw.lyric_keyword.title);
            AccountListeningReportLyricKeyword {
                cover: report_cover(&raw.lyric_keyword.cover, &title),
                cnt: raw.lyric_keyword.cnt.max(0),
                title,
            }
        }),
        passport: raw.passport.enable.then(|| {
            let title = clean_text(&raw.passport.title);
            AccountListeningReportPassport {
                cover: report_cover(&raw.passport.cover, &title),
                has_new_unlock: raw.passport.has_new_unlock,
                total_country_cnt: raw.passport.total_country_cnt.max(0),
                visited_country_cnt: raw.passport.visited_country_cnt.max(0),
                title,
            }
        }),
        hearing_health: raw
            .hearing_health
            .enable
            .then(|| AccountListeningReportHearingHealth {
                health_score: raw.hearing_health.health_score,
                health_severity: clean_text(&raw.hearing_health.health_severity),
                title: clean_text(&raw.hearing_health.title),
            }),
        recent_play: raw.recent_play.enable.then(|| {
            let title = clean_text(&raw.recent_play.title);
            AccountListeningReportRecentPlay {
                cover: report_cover(&raw.recent_play.cover, &title),
                subtitle: clean_text(&raw.recent_play.sub_title),
                title,
            }
        }),
        today_moment: raw
            .today_moment
            .enable
            .then(|| AccountListeningReportTodayMoment {
                scenes: raw
                    .today_moment
                    .scenes
                    .into_iter()
                    .filter(|scene| !scene.title.trim().is_empty())
                    .map(|scene| {
                        let title = clean_text(&scene.title);
                        AccountListeningReportMomentScene {
                            cover: report_cover(&scene.cover, &title),
                            subtitle: clean_text(&scene.subtitle),
                            desc: clean_text(&scene.desc),
                            date: clean_text(&scene.date),
                            tag: clean_text(&scene.tag),
                            time_range: clean_text(&scene.time_range),
                            has_detail: scene.has_detail,
                            scene_type: scene.scene_type,
                            title,
                        }
                    })
                    .collect(),
            }),
        listen_profile: raw.listen_profile.enable.then(|| {
            let title = clean_text(&raw.listen_profile.title);
            AccountListeningReportListenProfile {
                cover: report_cover(&raw.listen_profile.cover, &title),
                subtitle: clean_text(&raw.listen_profile.sub_title),
                sub_type: raw.listen_profile.sub_type,
                scheme: clean_text(&raw.listen_profile.scheme),
                title,
            }
        }),
        taste_similarity: raw.taste_similarity.enable.then(|| {
            let title = clean_text(&raw.taste_similarity.title);
            AccountListeningReportTasteSimilarity {
                main_cover: report_cover(&raw.taste_similarity.main_cover, &title),
                sub_cover: report_cover(&raw.taste_similarity.sub_cover, &title),
                similarity: raw.taste_similarity.similarity,
                title,
            }
        }),
        overview,
    }
}

fn normalize_report_metric(
    raw: &qqmusic_api::models::listen_report::ListenReportMetric,
) -> AccountListeningReportMetric {
    AccountListeningReportMetric {
        label: clean_text(&raw.label),
        total_count: raw.total_count.max(0),
        value: raw.value.max(0),
    }
}

fn normalize_report_star_node(name: &str, cover: &str) -> AccountListeningReportStarNode {
    let name = clean_text(name);
    AccountListeningReportStarNode {
        cover: report_cover(cover, &name),
        name,
    }
}

fn normalize_listening_report_overview(
    raw: RawListenReportOverview,
) -> AccountListeningReportOverview {
    let card = if raw.card.title.trim().is_empty() {
        None
    } else {
        let title = clean_text(&raw.card.title);
        let tracks = normalize_report_tracks(raw.card.tracks);
        Some(AccountListeningReportCard {
            cmd: raw.card.cmd,
            cover: report_cover(&raw.card.cover, &title),
            subtitle: clean_text(&raw.card.sub_title),
            title,
            tracks,
        })
    };
    let listen_time = (raw.listen_time.listen_time_sec > 0
        || raw.listen_time.listen_cnt > 0
        || raw.listen_time.active_hour > 0)
        .then(|| AccountListeningReportOverviewListenTime {
            active_hour: raw.listen_time.active_hour,
            listen_cnt: raw.listen_time.listen_cnt.max(0),
            listen_time_sec: raw.listen_time.listen_time_sec.max(0),
            percent: raw.listen_time.percent,
            up_or_down: raw.listen_time.up_or_down,
        });
    AccountListeningReportOverview {
        months: raw
            .bar
            .into_iter()
            .map(|(month, count)| AccountListeningReportMonthCount {
                month,
                count: count.max(0),
            })
            .collect(),
        card,
        modules: raw
            .modules
            .into_iter()
            .map(|module| AccountListeningReportModule {
                title: clean_text(&module.title),
                subtitle: clean_text(&module.sub_title),
                words: clean_text(&module.words),
                module_type: module.module_type,
                chart: module
                    .chart
                    .into_iter()
                    .map(|point| AccountListeningReportChartPoint {
                        label: clean_text(&point.label),
                        value: point.value,
                    })
                    .collect(),
            })
            .collect(),
        listen_time,
        day_tracks: normalize_report_tracks(raw.day_tracks),
        week_tracks: normalize_report_tracks(raw.week_tracks),
        month_tracks: normalize_report_tracks(raw.month_tracks),
        year_tracks: normalize_report_tracks(raw.year_tracks),
    }
}

fn normalize_report_tracks(raw: Vec<qqmusic_api::Song>) -> Vec<Song> {
    raw.into_iter()
        .enumerate()
        .filter_map(|(index, song)| {
            super::normalize_qm_song(song, u32::try_from(index + 1).unwrap_or(u32::MAX))
        })
        .collect()
}

fn map_listening_statistics_error(error: qqmusic_api::QmError) -> QQMusicError {
    match error {
        qqmusic_api::QmError::ApiData(_) => QQMusicError::SchemaChanged,
        other => crate::qmapi::cgi::map_qmapi_error(other),
    }
}

fn normalize_listening_power(
    raw: RawSoundPowerDetailResponse,
    friend_rank: AccountListeningPowerFriendRank,
) -> AccountListeningPower {
    let power_info = raw.power_info;
    AccountListeningPower {
        today_listen_time_seconds: raw.today_listen_time.max(0),
        level: AccountListeningPowerLevel {
            level: power_info.level,
            value: power_info.value,
            name: clean_text(&power_info.name),
            icon: clean_text(&power_info.icon),
            current_value: power_info.current_value,
            next_value: power_info.next_value,
            reach_max_level: power_info.reach_max_level != 0,
            is_huge_vip: power_info.is_huge_vip,
            next_level_nums: power_info.next_level_nums,
            next_level_icon: clean_text(&power_info.next_level_icon),
        },
        medal_num: raw.medal_num.max(0),
        nick: clean_text(&raw.nick),
        head_pic: upgrade_https(&clean_text(&raw.head_pic)),
        equity_text: clean_text(&raw.equity_text),
        equities: raw
            .equities
            .into_iter()
            .map(|equity| AccountListeningPowerEquity {
                e_type: equity.etype,
                name: clean_text(&equity.name),
                icon: clean_text(&equity.icon),
                scheme: clean_text(&equity.scheme),
            })
            .collect(),
        is_huge_vip: raw.is_hugevip != 0,
        friend_rank,
    }
}

fn normalize_listening_power_friend_rank(
    raw: RawFriendRankResponse,
) -> AccountListeningPowerFriendRank {
    AccountListeningPowerFriendRank {
        my_rank_no: raw.my_rank_no.max(0),
        my_play_time_seconds: raw.my_play_time.max(0),
        my_like_num: raw.my_like_num.max(0),
        has_more: raw.has_more != 0,
        rankno: raw.rankno,
        entries: raw
            .ranks
            .into_iter()
            .map(|item| AccountListeningPowerFriend {
                uin: clean_text(&item.uin),
                nick: clean_text(&item.nick),
                pic: upgrade_https(&clean_text(&item.pic)),
                play_time_seconds: item.play_time.max(0),
                rank_no: item.no,
                like_num: item.like_num,
                like_status: item.like_status,
                power_name: nested_text(&item.sp_info, "name"),
                power_icon: nested_text(&item.sp_info, "icon"),
            })
            .collect(),
    }
}

fn nested_text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(value_string)
        .map(|value| clean_text(&value))
        .unwrap_or_default()
}

fn normalize_listening_profile(
    raw: UserMusicProfileListResponse,
) -> AccountListeningStatisticsProfile {
    let rows = raw
        .rows
        .into_iter()
        .enumerate()
        .map(|(row_index, row)| {
            let row_title = clean_text(&row.title);
            let cards = row
                .cards
                .into_iter()
                .enumerate()
                .map(|(card_index, card)| {
                    let title = clean_text(&card.title);
                    let title = if title.is_empty() {
                        row_title.clone()
                    } else {
                        title
                    };
                    let subtitle = clean_text(&card.subtitle);
                    let cover_key = if card.title.trim().is_empty() {
                        row_title.as_str()
                    } else {
                        card.title.as_str()
                    };
                    let track_count = u64::try_from(card.song_ids.len()).unwrap_or(u64::MAX);
                    let expandable = card.cmd > 0 && card.cmd != 13 && track_count > 0;
                    AccountListeningStatisticsCard {
                        id: format!("{row_index}:{card_index}:{}", card.cmd),
                        cmd: card.cmd,
                        title: title.clone(),
                        subtitle,
                        cover: artwork_from_provider_url(&card.cover, &title, color_for(cover_key)),
                        year: card.year,
                        track_count,
                        expandable,
                        tj_report: card.tj_report,
                        r#type: card.r#type,
                        url: clean_text(&card.url),
                        singer_id: card.singer_id,
                        ext: card.ext,
                    }
                })
                .collect();
            AccountListeningStatisticsRow {
                title: row_title,
                cards,
            }
        })
        .collect();
    AccountListeningStatisticsProfile { rows }
}

fn normalize_listening_detail(
    cmd: i64,
    raw: qqmusic_api::models::user::UserMusicProfileDetailResponse,
) -> AccountListeningStatisticsDetail {
    let title = clean_text(&raw.title);
    let subtitle = clean_text(&raw.subtitle);
    let cover = artwork_from_provider_url(
        &raw.cover,
        &title,
        color_for(&format!("{cmd}:{}", raw.tj_report)),
    );
    let tj_report = clean_text(&raw.tj_report);
    let is_show_autoplay = raw.is_show_autoplay != 0;
    let autoplay_abt_id = clean_text(&raw.autoplay_abt_id);
    let stat = AccountListeningStatisticsStat {
        cache_status: raw.stat.cache_status,
        cache_update_time: raw.stat.cache_update_time,
        now: raw.stat.now,
        same_singer_id: raw.stat.same_singer_id,
    };
    let tracks = raw
        .tracks
        .into_iter()
        .enumerate()
        .filter_map(|(index, song)| {
            super::normalize_qm_song(song, u32::try_from(index + 1).unwrap_or(u32::MAX))
        })
        .collect();
    AccountListeningStatisticsDetail {
        title,
        subtitle,
        cover,
        tracks,
        tj_report,
        is_show_autoplay,
        autoplay_abt_id,
        stat,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        auth::{AuthChallenge, AuthPollResult, QQMusicAuthProtocol, ValidatedAccount},
        cache::OpaqueAccountScope,
        clock::ManualClock,
    };
    use super::*;
    use async_trait::async_trait;
    use std::{
        collections::VecDeque,
        sync::atomic::{AtomicUsize, Ordering},
    };
    use tokio_util::sync::CancellationToken;
    use yaqmc_core::{
        credentials::{CredentialStore, MemoryCredentialStore, SpawnBlockingCredentialStore},
        storage::StorageService,
    };

    struct StaticAuthProtocol;

    #[async_trait]
    impl QQMusicAuthProtocol for StaticAuthProtocol {
        async fn create_challenge(
            &self,
            _cancellation: CancellationToken,
        ) -> Result<AuthChallenge, QQMusicError> {
            Err(QQMusicError::Protocol)
        }

        async fn poll_challenge(
            &self,
            _challenge: &AuthChallenge,
            _cancellation: CancellationToken,
        ) -> Result<AuthPollResult, QQMusicError> {
            Err(QQMusicError::Protocol)
        }

        async fn exchange_oauth_code(
            &self,
            _provider: super::super::oauth::OAuthLoginProvider,
            _code: &str,
            _cancellation: CancellationToken,
        ) -> Result<SessionRecord, QQMusicError> {
            Err(QQMusicError::UnsupportedOperation)
        }

        async fn validate_session(
            &self,
            _session: &SessionRecord,
            _cancellation: CancellationToken,
        ) -> Result<ValidatedAccount, QQMusicError> {
            Ok(validated_account())
        }
    }

    enum TestReply {
        Body(Vec<u8>),
        Error(QQMusicError),
    }

    struct QueueTransport {
        replies: Mutex<VecDeque<TestReply>>,
        calls: AtomicUsize,
        operations: Mutex<Vec<&'static str>>,
        requests: Mutex<Vec<(&'static str, Vec<u8>)>>,
    }

    impl QueueTransport {
        fn new(replies: impl IntoIterator<Item = TestReply>) -> Self {
            Self {
                replies: Mutex::new(replies.into_iter().collect()),
                calls: AtomicUsize::new(0),
                operations: Mutex::new(Vec::new()),
                requests: Mutex::new(Vec::new()),
            }
        }

        async fn push(&self, reply: TestReply) {
            self.replies.lock().await.push_back(reply);
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::Acquire)
        }

        async fn operation_count(&self, operation: &str) -> usize {
            self.operations
                .lock()
                .await
                .iter()
                .filter(|candidate| **candidate == operation)
                .count()
        }

        async fn request_body(&self, operation: &str) -> Option<Vec<u8>> {
            self.requests
                .lock()
                .await
                .iter()
                .rev()
                .find(|(candidate, _)| *candidate == operation)
                .map(|(_, body)| body.clone())
        }
    }

    #[async_trait]
    impl QqTransport for QueueTransport {
        async fn execute(
            &self,
            request: TransportRequest,
        ) -> Result<TransportResponse, QQMusicError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.operations.lock().await.push(request.operation);
            if let Some(body) = request.body.as_ref() {
                self.requests
                    .lock()
                    .await
                    .push((request.operation, body.clone()));
            }
            match self
                .replies
                .lock()
                .await
                .pop_front()
                .unwrap_or(TestReply::Error(QQMusicError::Protocol))
            {
                TestReply::Body(body) => Ok(TransportResponse {
                    status: StatusCode::OK,
                    final_url: Url::parse(QQ_MUSICU_URL).expect("fixture URL"),
                    headers: HeaderMap::new(),
                    body,
                }),
                TestReply::Error(error) => Err(error),
            }
        }
    }

    struct AccountServiceFixture {
        service: Arc<QQMusicAccountService>,
        auth: Arc<QQMusicAuthService>,
        transport: Arc<QueueTransport>,
        storage: Arc<StorageService>,
        clock: Arc<ManualClock>,
        credentials: Arc<MemoryCredentialStore>,
        session: SessionRecord,
    }

    impl AccountServiceFixture {
        async fn authenticated(replies: impl IntoIterator<Item = TestReply>) -> Self {
            let storage = Arc::new(StorageService::temporary());
            let clock = Arc::new(ManualClock::new(10_000));
            let credentials = Arc::new(MemoryCredentialStore::default());
            let session = synthetic_session('a');
            let auth = build_auth(
                storage.clone(),
                Arc::clone(&clock),
                Arc::clone(&credentials),
            );
            auth.complete_confirmation(session.clone())
                .await
                .expect("authenticate fixture");
            let transport = Arc::new(QueueTransport::new(replies));
            let service = Arc::new(QQMusicAccountService::new(
                Arc::clone(&transport) as Arc<dyn QqTransport>,
                Arc::clone(&clock) as Arc<dyn Clock>,
                storage.clone(),
                Arc::clone(&auth),
            ));
            {
                let mut references = service.track_references.lock().await;
                references.remember("qqmusic:track:SANITIZED_TRACK_A".to_owned(), 1001);
                references.remember("qqmusic:track:SANITIZED_TRACK_B".to_owned(), 1002);
                references.remember("qqmusic:track:SANITIZED_TRACK_C".to_owned(), 1003);
            }
            Self {
                service,
                auth,
                transport,
                storage,
                clock,
                credentials,
                session,
            }
        }

        async fn restarted(&self, replies: impl IntoIterator<Item = TestReply>) -> Self {
            let auth = build_auth(
                self.storage.clone(),
                Arc::clone(&self.clock),
                Arc::clone(&self.credentials),
            );
            auth.restore().await.expect("restore fixture session");
            let transport = Arc::new(QueueTransport::new(replies));
            let service = Arc::new(QQMusicAccountService::new(
                Arc::clone(&transport) as Arc<dyn QqTransport>,
                Arc::clone(&self.clock) as Arc<dyn Clock>,
                self.storage.clone(),
                Arc::clone(&auth),
            ));
            {
                let mut references = service.track_references.lock().await;
                references.remember("qqmusic:track:SANITIZED_TRACK_A".to_owned(), 1001);
                references.remember("qqmusic:track:SANITIZED_TRACK_B".to_owned(), 1002);
                references.remember("qqmusic:track:SANITIZED_TRACK_C".to_owned(), 1003);
            }
            Self {
                service,
                auth,
                transport,
                storage: Arc::clone(&self.storage),
                clock: Arc::clone(&self.clock),
                credentials: Arc::clone(&self.credentials),
                session: self.session.clone(),
            }
        }
    }

    fn build_auth(
        storage: Arc<StorageService>,
        clock: Arc<ManualClock>,
        credentials: Arc<MemoryCredentialStore>,
    ) -> Arc<QQMusicAuthService> {
        Arc::new(QQMusicAuthService::new(
            Arc::new(StaticAuthProtocol),
            SpawnBlockingCredentialStore::new(credentials as Arc<dyn CredentialStore>),
            clock as Arc<dyn Clock>,
            storage,
        ))
    }

    fn synthetic_session(scope_character: char) -> SessionRecord {
        SessionRecord {
            version: 1,
            uin: "1000000001".to_owned(),
            encrypted_uin: None,
            cookie_header: "qm_keyst=SYNTHETIC_FIXTURE_KEY; synthetic_session=redacted".to_owned(),
            expires_at_ms: 1_800_000_000_000,
            account_cache_scope: OpaqueAccountScope::parse(scope_character.to_string().repeat(32))
                .expect("valid scope"),
            login_credential: None,
        }
    }

    fn validated_account() -> ValidatedAccount {
        ValidatedAccount {
            profile: AccountProfile {
                avatar_url: Some("https://qpic.y.qq.com/synthetic-avatar.png".to_owned()),
                nickname: "Synthetic Listener".to_owned(),
                masked_identity: "10******01".to_owned(),
            },
            entitlement: AccountEntitlement {
                tier: EntitlementTier::GreenDiamond,
                membership: MembershipState::Active,
                expires_at_ms: Some(1_800_000_000_000),
                secondary_entitlements: Vec::new(),
                permitted_qualities: vec![AudioQuality::Standard, AudioQuality::High],
                observed_maximum_quality: Some(AudioQuality::High),
                restrictions: Vec::new(),
            },
            encrypted_uin: None,
        }
    }

    fn body(raw: &str) -> TestReply {
        TestReply::Body(raw.as_bytes().to_vec())
    }

    fn terminal_favorites_body() -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
        ))
        .expect("terminal favorite fixture");
        value["req"]["data"]["song_begin"] = json!(0);
        value["req"]["data"]["total_song_num"] = json!(1);
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    fn authenticated_snapshot() -> AccountSnapshot {
        AccountSnapshot {
            account: AccountState::Authenticated {
                profile: AccountProfile {
                    avatar_url: Some("https://qpic.y.qq.com/sanitized-avatar".to_owned()),
                    nickname: "Synthetic Listener".to_owned(),
                    masked_identity: "10******01".to_owned(),
                },
                entitlement: AccountEntitlement {
                    tier: EntitlementTier::GreenDiamond,
                    membership: MembershipState::Active,
                    expires_at_ms: Some(1_800_000_000_000),
                    secondary_entitlements: Vec::new(),
                    permitted_qualities: vec![AudioQuality::Standard, AudioQuality::High],
                    observed_maximum_quality: Some(AudioQuality::High),
                    restrictions: Vec::new(),
                },
            },
            revision: 7,
            capabilities: AccountCapabilities {
                qr_login: true,
                favorite_read: true,
                favorite_write: true,
                playlist_read: true,
                playlist_write: true,
                recent_history_read: true,
            },
        }
    }

    #[test]
    fn account_snapshot_serialization_has_no_secret_fields() {
        let json = serde_json::to_string(&authenticated_snapshot()).expect("snapshot serializes");
        for forbidden in [
            "cookie",
            "qm_keyst",
            "qrsig",
            "ptqrtoken",
            "authorization",
            "callback",
        ] {
            assert!(!json.to_ascii_lowercase().contains(forbidden));
        }
        assert!(json.contains("maskedIdentity"));
        assert!(json.contains("observedMaximumQuality"));
    }

    #[test]
    fn null_only_account_states_cannot_carry_a_profile() {
        let value = serde_json::to_value(AccountSnapshot {
            account: AccountState::Guest {
                profile: (),
                entitlement: (),
            },
            revision: 1,
            capabilities: AccountCapabilities {
                qr_login: true,
                favorite_read: false,
                favorite_write: false,
                playlist_read: false,
                playlist_write: false,
                recent_history_read: false,
            },
        })
        .expect("guest snapshot serializes");

        assert_eq!(value["state"], "guest");
        assert!(value["profile"].is_null());
        assert!(value["entitlement"].is_null());
        assert_eq!(value["capabilities"]["qrLogin"], true);
    }

    #[test]
    fn provider_error_codes_serialize_to_the_exact_frontend_set() {
        let expected = [
            (ProviderErrorCode::Offline, "offline"),
            (ProviderErrorCode::Timeout, "timeout"),
            (
                ProviderErrorCode::AuthenticationExpired,
                "authentication-expired",
            ),
            (
                ProviderErrorCode::AuthorizationRejected,
                "authorization-rejected",
            ),
            (
                ProviderErrorCode::EntitlementUnavailable,
                "entitlement-unavailable",
            ),
            (ProviderErrorCode::EntitlementUnknown, "entitlement-unknown"),
            (ProviderErrorCode::ClientUnsupported, "client-unsupported"),
            (ProviderErrorCode::RateLimited, "rate-limited"),
            (ProviderErrorCode::SchemaChanged, "schema-changed"),
            (ProviderErrorCode::SongUnavailable, "song-unavailable"),
            (ProviderErrorCode::MalformedResponse, "malformed-response"),
            (ProviderErrorCode::Unavailable, "unavailable"),
            (ProviderErrorCode::ProviderFailure, "provider-failure"),
            (ProviderErrorCode::Cancelled, "cancelled"),
            (ProviderErrorCode::NotFound, "not-found"),
            (ProviderErrorCode::InvalidRequest, "invalid-request"),
            (
                ProviderErrorCode::InvalidPlaylistIdentifier,
                "invalid-playlist-identifier",
            ),
            (
                ProviderErrorCode::UnsupportedAccountCollection,
                "unsupported-account-collection",
            ),
            (
                ProviderErrorCode::UnsupportedOperation,
                "unsupported-operation",
            ),
            (
                ProviderErrorCode::MutationInProgress,
                "mutation-in-progress",
            ),
            (ProviderErrorCode::StorageFailure, "storage-failure"),
        ];
        for (code, spelling) in expected {
            assert_eq!(code.as_str(), spelling);
            assert_eq!(
                serde_json::to_string(&code).expect("code serializes"),
                format!("\"{spelling}\"")
            );
        }
    }

    fn cgi_body(data: Value) -> TestReply {
        body(
            &json!({
                "code": 0,
                "req_0": { "code": 0, "data": data }
            })
            .to_string(),
        )
    }

    fn android_handshake_replies() -> Vec<TestReply> {
        vec![
            body(r#"{"data":"{\"data\":{\"q16\":\"q16\",\"q36\":\"q36\"}}"}"#),
            body(r#"{"code":0,"req_0":{"code":0,"data":{"session":{"uid":"u1","sid":"s1"}}}}"#),
        ]
    }

    fn listening_profile_data() -> Value {
        json!({
            "rows": [
                {
                    "title": "  触动回忆的挚爱  ",
                    "cards": [
                        {
                            "cmd": 17,
                            "cover": "https://y.gtimg.cn/music/photo/2025.jpg",
                            "subTitle": "2025 年回忆",
                            "title": "2025 年曾经挚爱收藏",
                            "tj_report": "year-2025",
                            "idList": [1001, 1002],
                            "type": 3,
                            "url": "",
                            "singerID": 0,
                            "year": 2025,
                            "ext": { "userMusicProfileSvr_year": "2025" }
                        },
                        {
                            "cmd": 17,
                            "cover": "https://y.gtimg.cn/music/photo/2024.jpg",
                            "subTitle": "2024 年回忆",
                            "title": "2024 年曾经挚爱收藏",
                            "tj_report": "year-2024",
                            "idList": [1003],
                            "year": 2024,
                            "ext": { "userMusicProfileSvr_year": "2024" }
                        },
                        {
                            "cmd": 13,
                            "title": "好友排行",
                            "idList": null,
                            "type": 3,
                            "url": "https://y.qq.com/friend-rank",
                            "singerID": 0,
                            "year": 0,
                            "ext": null
                        }
                    ]
                },
                {
                    "title": "常听偏好",
                    "cards": [
                        {
                            "cmd": 19,
                            "title": "",
                            "idList": [],
                            "year": 0,
                            "ext": null
                        }
                    ]
                }
            ]
        })
    }

    fn sound_power_detail_data() -> Value {
        json!({
            "powerInfo": {
                "level": 7,
                "value": 30335,
                "name": " S7 ",
                "icon": "https://y.qq.com/power.png",
                "currentValue": 22000,
                "nextValue": 35779,
                "reachMaxLevel": 0,
                "isHugeVip": false,
                "nextLevelNums": 5,
                "nextLevelIcon": "https://y.qq.com/next.png"
            },
            "medalNum": 34,
            "nick": "  测试用户  ",
            "headPic": "http://thirdqq.qlogo.cn/head.png",
            "todayLT": 5400,
            "equityText": "已享",
            "equities": [{
                "eType": 12,
                "name": "专属头像",
                "icon": "https://y.gtimg.cn/equity.png",
                "scheme": "https://y.qq.com/equity"
            }],
            "isHugevip": 1
        })
    }

    fn friend_rank_data() -> Value {
        json!({
            "ranks": [
                {
                    "uin": "10002",
                    "nick": "  好友甲  ",
                    "pic": "http://thirdqq.qlogo.cn/friend.png",
                    "playTime": 4273,
                    "likeNum": 2,
                    "likeStatus": 1,
                    "no": 1,
                    "spInfo": {
                        "name": "S14",
                        "icon": "https://y.qq.com/s14.png"
                    },
                    "mInfo": {}
                },
                {
                    "uin": "10001",
                    "nick": "测试用户",
                    "pic": "",
                    "playTime": 3600,
                    "likeNum": 0,
                    "likeStatus": 0,
                    "no": 2,
                    "spInfo": null,
                    "mInfo": null
                }
            ],
            "myRankNo": 2,
            "myPlayTime": 5400,
            "myLikeNum": 0,
            "hasMore": 1,
            "rankno": 120261215
        })
    }

    fn listen_report_home_data() -> Value {
        json!({
            "userInfo": {
                "nick": "  测试用户  ",
                "avatar": "http://thirdqq.qlogo.cn/head.png",
                "personaCode": "p-1",
                "personaName": "  夜猫子  ",
                "uin": "abc**"
            },
            "consecutiveDays": 3,
            "totalDays": 12,
            "reportDate": "20261215",
            "musicAge": { "age": 21.6, "diff": 0.2, "enable": true, "title": "音乐年龄", "upOrDown": 1 },
            "musicMood": { "enable": true, "mood": "低落消沉", "ratio": 51, "title": "音乐心情" },
            "listenTime": {
                "diffMin": 10,
                "durationchart": [
                    { "date": "12/14", "value": 20 },
                    { "date": "12/15", "value": 30 }
                ],
                "enable": true,
                "listenTimeMin": 30,
                "title": "听歌时长",
                "upOrDown": 1
            },
            "tasteDiversitys": {
                "enable": true,
                "genre": { "label": "今日曲风", "totalCount": 17, "value": 6 },
                "language": { "label": "今日语种", "totalCount": 5, "value": 3 },
                "score": 88,
                "title": "口味多样性"
            },
            "starCloud": {
                "enable": true,
                "mainNode": { "cover": "https://y.gtimg.cn/star/main.jpg", "name": "周杰伦" },
                "musicCnt": 39,
                "newCnt": 12,
                "nodes": [{ "cover": "https://y.gtimg.cn/star/other.jpg", "name": "徐梦圆" }],
                "title": "歌手星图"
            },
            "monthSong": {
                "cover": "https://y.gtimg.cn/month/song.jpg",
                "enable": true,
                "magicColor": "#615319",
                "playCnt": 2,
                "title": "月度之歌"
            },
            "monthArtist": {
                "cover": "https://y.gtimg.cn/month/artist.jpg",
                "enable": true,
                "listenTimeMin": 14,
                "title": "月度艺人"
            },
            "lyricKeyword": {
                "cnt": 26,
                "cover": "https://y.gtimg.cn/lyric/keyword.jpg",
                "enable": true,
                "title": "歌词关键词"
            },
            "passport": {
                "cover": "https://y.gtimg.cn/passport.jpg",
                "enable": true,
                "hasNewUnlock": false,
                "title": "听歌护照",
                "totalCountryCnt": 195,
                "visitedCountryCnt": 25
            },
            "hearingHealth": {
                "enable": true,
                "healthScore": 94,
                "healthSeverity": "正常",
                "title": "听力报告"
            },
            "recentPlay": {
                "cover": "https://y.gtimg.cn/recent.jpg",
                "enable": true,
                "subTitle": "1分钟前播放了",
                "title": "我的轨迹"
            },
            "todayMoment": {
                "enable": true,
                "scenes": [{
                    "cover": "https://y.gtimg.cn/moment.jpg",
                    "date": "20261215",
                    "desc": "凌晨的歌",
                    "hasDetail": false,
                    "subtitle": "深夜",
                    "tag": "夜猫子",
                    "timeRange": "00:00-03:00",
                    "title": "凌晨听歌",
                    "ts": 1797300000,
                    "type": 2
                }]
            },
            "listenProfile": {
                "cover": "https://y.gtimg.cn/profile.jpg",
                "enable": true,
                "scheme": "qqmusic://qq.com/ui/open",
                "subTitle": "2025年12月的红心收藏",
                "subType": 17,
                "title": "2025年曾经挚爱收藏"
            },
            "tasteSimilarity": {
                "enable": true,
                "friendEncUin": "friend**",
                "mainCover": "https://y.gtimg.cn/similarity/main.jpg",
                "similarity": 22,
                "subCover": "https://y.gtimg.cn/similarity/sub.jpg",
                "title": "口味相似度"
            },
            "token": ""
        })
    }

    fn listen_report_overview_data() -> Value {
        json!({
            "bar": { "202611": 145, "202612": 66 },
            "card": {
                "cmd": 8,
                "cover": "https://y.gtimg.cn/overview/card.jpg",
                "subTitle": "#测试歌手的歌你最爱听",
                "title": "#12.7循环2次",
                "tracks": [{
                    "id": 222530517,
                    "mid": "002bUURG2lNn87",
                    "name": "Cage (NTv)",
                    "title": "Cage (NTv)",
                    "singer": [{
                        "id": 2716822,
                        "mid": "004femAh43yIZG",
                        "name": "SawanoHiroyuki[nZk]"
                    }],
                    "album": {
                        "id": 5274437,
                        "mid": "000aLFiU17t7gH",
                        "name": "narrative / NOISEofRAIN"
                    },
                    "interval": 282
                }]
            },
            "dayTracks": [{
                "id": 222530517,
                "mid": "002bUURG2lNn87",
                "name": "Cage (NTv)",
                "title": "Cage (NTv)",
                "singer": [{
                    "id": 2716822,
                    "mid": "004femAh43yIZG",
                    "name": "SawanoHiroyuki[nZk]"
                }],
                "album": {
                    "id": 5274437,
                    "mid": "000aLFiU17t7gH",
                    "name": "narrative / NOISEofRAIN"
                },
                "interval": 282
            }],
            "weekTracks": [],
            "monthTracks": [],
            "yearTracks": [],
            "friendRank": { "jumpTo": "", "rank": "3" },
            "listenTime": {
                "activeHour": 23,
                "listenCnt": 66,
                "listenTimeSec": 3600,
                "percent": 20,
                "upOrDown": 1
            },
            "modules": [{
                "data": { "age": "21.6", "biz": "music_age" },
                "jumpUrl": "https://i2.y.qq.com/age.html",
                "moduleType": 4,
                "subTitle": "21.6",
                "title": "音乐年龄",
                "words": "岁",
                "chart": [{ "label": "12/14", "value": 21.5 }]
            }],
            "modulesEnable": true
        })
    }

    fn listening_detail_data() -> Value {
        json!({
            "title": "  你的听歌周榜  ",
            "subTitle": "  每周更新  ",
            "cover": "https://y.gtimg.cn/music/photo/week.jpg",
            "tj_report": "week-track",
            "isShowAutoplay": 1,
            "autoplayAbtID": "32016_32016006",
            "stat": {
                "cacheStatus": 2,
                "cacheUpdateTime": 1797301266,
                "now": 1797301267,
                "sameSingerID": 9
            },
            "tracks": [{
                "id": 222530517,
                "mid": "002bUURG2lNn87",
                "name": "Cage (NTv)",
                "title": "Cage (NTv)",
                "singer": [{
                    "id": 2716822,
                    "mid": "004femAh43yIZG",
                    "name": "SawanoHiroyuki[nZk]"
                }],
                "album": {
                    "id": 5274437,
                    "mid": "000aLFiU17t7gH",
                    "name": "narrative / NOISEofRAIN"
                },
                "interval": 282
            }]
        })
    }

    #[test]
    fn listening_report_omits_sections_disabled_by_upstream() {
        let mut home = listen_report_home_data();
        home["musicAge"]["enable"] = json!(false);
        home["tasteDiversitys"]["enable"] = json!(false);
        let raw: RawListenReportHome = serde_json::from_value(home).expect("home fixture");
        let report = normalize_listening_report(raw, None);

        assert!(report.music_age.is_none());
        assert!(report.taste_diversity.is_none());
        assert!(report.music_mood.is_some());
        assert!(report.overview.is_none());
    }

    #[test]
    fn listening_profile_normalization_preserves_same_cmd_cards_and_readonly_cards() {
        let raw: UserMusicProfileListResponse =
            serde_json::from_value(listening_profile_data()).expect("profile fixture");
        let profile = normalize_listening_profile(raw);

        assert_eq!(profile.rows.len(), 2);
        assert_eq!(profile.rows[0].title, "触动回忆的挚爱");
        let cards = &profile.rows[0].cards;
        assert_eq!(
            cards
                .iter()
                .map(|card| card.id.as_str())
                .collect::<Vec<_>>(),
            vec!["0:0:17", "0:1:17", "0:2:13"]
        );
        assert_eq!(cards[0].track_count, 2);
        assert_eq!(cards[1].track_count, 1);
        assert!(cards[0].expandable);
        assert!(cards[1].expandable);
        assert_eq!(cards[0].tj_report, "year-2025");
        assert_eq!(cards[0].r#type, 3);
        assert_eq!(cards[0].url, "");
        assert_eq!(cards[0].singer_id, 0);
        assert_eq!(
            cards[0]
                .ext
                .as_ref()
                .and_then(|ext| ext["userMusicProfileSvr_year"].as_str()),
            Some("2025")
        );
        assert!(!cards[2].expandable, "friend ranking has no playable songs");
        assert_eq!(cards[2].url, "https://y.qq.com/friend-rank");

        let empty_card = &profile.rows[1].cards[0];
        assert_eq!(empty_card.title, "常听偏好");
        assert_eq!(empty_card.track_count, 0);
        assert!(!empty_card.expandable);
    }

    #[tokio::test]
    async fn listening_statistics_fetches_profile_and_sound_power() {
        let fixture = AccountServiceFixture::authenticated([
            cgi_body(listening_profile_data()),
            cgi_body(sound_power_detail_data()),
            cgi_body(friend_rank_data()),
            cgi_body(listen_report_home_data()),
            cgi_body(listen_report_overview_data()),
        ])
        .await;

        let overview = fixture
            .service
            .listening_statistics()
            .await
            .expect("official listening statistics");

        assert_eq!(overview.profile.rows[0].cards.len(), 3);
        assert_eq!(overview.profile.rows[0].cards[0].id, "0:0:17");

        let power = overview.power.expect("listening power");
        assert_eq!(power.today_listen_time_seconds, 5400);
        assert_eq!(power.level.level, 7);
        assert_eq!(power.level.name, "S7");
        assert_eq!((power.level.value, power.level.next_value), (30335, 35779));
        assert!(!power.level.reach_max_level);
        assert_eq!(power.medal_num, 34);
        assert_eq!(power.nick, "测试用户");
        assert_eq!(power.head_pic, "https://thirdqq.qlogo.cn/head.png");
        assert_eq!(power.equities.len(), 1);
        assert_eq!(power.equities[0].e_type, 12);
        assert_eq!(power.friend_rank.my_rank_no, 2);
        assert_eq!(power.friend_rank.my_play_time_seconds, 5400);
        assert!(power.friend_rank.has_more);
        assert_eq!(power.friend_rank.entries.len(), 2);
        assert_eq!(power.friend_rank.entries[0].nick, "好友甲");
        assert_eq!(power.friend_rank.entries[0].play_time_seconds, 4273);
        assert_eq!(power.friend_rank.entries[0].power_name, "S14");
        assert_eq!(
            power.friend_rank.entries[0].pic,
            "https://thirdqq.qlogo.cn/friend.png"
        );
        assert_eq!(power.friend_rank.entries[1].power_name, "");

        let report = overview.report.expect("listening report");
        assert_eq!(report.user.nick, "测试用户");
        assert_eq!(report.user.persona_name, "夜猫子");
        assert_eq!(report.user.avatar, "https://thirdqq.qlogo.cn/head.png");
        assert_eq!((report.consecutive_days, report.total_days), (3, 12));
        assert_eq!(report.report_date, "20261215");
        let music_age = report.music_age.expect("music age");
        assert_eq!((music_age.age, music_age.diff), (21.6, 0.2));
        assert_eq!(report.music_mood.expect("music mood").ratio, 51);
        let listen_time = report.listen_time.expect("listen time");
        assert_eq!(listen_time.listen_time_min, 30);
        assert_eq!(listen_time.duration_chart.len(), 2);
        let diversity = report.taste_diversity.expect("taste diversity");
        assert_eq!((diversity.score, diversity.genre.value), (88, 6));
        let star_cloud = report.star_cloud.expect("star cloud");
        assert_eq!(star_cloud.main_node.name, "周杰伦");
        assert_eq!(star_cloud.nodes.len(), 1);
        assert_eq!(report.month_song.expect("month song").play_cnt, 2);
        assert_eq!(
            report.month_artist.expect("month artist").listen_time_min,
            14
        );
        assert_eq!(report.lyric_keyword.expect("lyric keyword").cnt, 26);
        let passport = report.passport.expect("passport");
        assert_eq!(
            (passport.visited_country_cnt, passport.total_country_cnt),
            (25, 195)
        );
        assert_eq!(
            report.hearing_health.expect("hearing health").health_score,
            94
        );
        assert_eq!(
            report.recent_play.expect("recent play").subtitle,
            "1分钟前播放了"
        );
        assert_eq!(report.today_moment.expect("today moment").scenes.len(), 1);
        assert_eq!(report.listen_profile.expect("listen profile").sub_type, 17);
        assert_eq!(
            report
                .taste_similarity
                .expect("taste similarity")
                .similarity,
            22
        );

        let report_overview = report.overview.expect("report overview");
        assert_eq!(
            report_overview
                .months
                .iter()
                .map(|entry| (entry.month.as_str(), entry.count))
                .collect::<Vec<_>>(),
            vec![("202611", 145), ("202612", 66)]
        );
        let report_card = report_overview.card.expect("report card");
        assert_eq!(report_card.title, "#12.7循环2次");
        assert_eq!(report_card.subtitle, "#测试歌手的歌你最爱听");
        assert_eq!(report_card.tracks.len(), 1);
        assert_eq!(report_overview.day_tracks.len(), 1);
        assert_eq!(report_overview.modules.len(), 1);
        assert_eq!(report_overview.modules[0].subtitle, "21.6");
        assert_eq!(report_overview.modules[0].chart.len(), 1);
        assert_eq!(
            report_overview
                .listen_time
                .expect("overview listen time")
                .listen_cnt,
            66
        );

        assert_eq!(fixture.transport.call_count(), 5);

        let requests = fixture.transport.requests.lock().await;
        let mut profile_requested = false;
        let mut power_requested = false;
        let mut friend_rank_requested = false;
        let mut report_home_requested = false;
        let mut report_overview_requested = false;
        for (_, raw) in requests.iter() {
            let payload: Value = serde_json::from_slice(raw).expect("request JSON");
            assert_eq!(
                payload.pointer("/comm/ct"),
                Some(&json!("24")),
                "official listening statistics must use the Web profile"
            );
            assert!(payload.get("req_0").is_some());
            let module = payload.pointer("/req_0/module").and_then(Value::as_str);
            let method = payload.pointer("/req_0/method").and_then(Value::as_str);
            match (module, method) {
                (
                    Some("music.individuation.UserMusicProfileSvr"),
                    Some("GetUserMusicProfileList"),
                ) => {
                    assert_eq!(payload.pointer("/req_0/param"), Some(&json!({})));
                    profile_requested = true;
                }
                (Some("music.soundPower.SoundPowerSvr"), Some("QueryLevelDetailPage")) => {
                    assert_eq!(payload.pointer("/req_0/param"), Some(&json!({})));
                    power_requested = true;
                }
                (Some("music.activeCenter.FriendRankSvr"), Some("GetRank")) => {
                    assert_eq!(
                        payload.pointer("/req_0/param"),
                        Some(&json!({
                            "rank_type": 1,
                            "offset": 0,
                            "limit": 20,
                            "last_uin": "",
                            "rankno": 0
                        }))
                    );
                    friend_rank_requested = true;
                }
                (Some("music.individuation.ListenReportSvr"), Some("GetListenReportHome")) => {
                    assert_eq!(payload.pointer("/req_0/param"), Some(&json!({})));
                    report_home_requested = true;
                }
                (Some("music.individuation.ListenReportSvr"), Some("GetOverview")) => {
                    assert_eq!(payload.pointer("/req_0/param"), Some(&json!({})));
                    report_overview_requested = true;
                }
                other => panic!("unexpected request route: {other:?}"),
            }
        }
        assert!(profile_requested);
        assert!(power_requested);
        assert!(friend_rank_requested);
        assert!(report_home_requested);
        assert!(report_overview_requested);
    }

    #[tokio::test]
    async fn listening_statistics_keeps_profile_when_listening_power_fails() {
        let fixture = AccountServiceFixture::authenticated([
            cgi_body(listening_profile_data()),
            TestReply::Error(QQMusicError::Protocol),
        ])
        .await;

        let overview = fixture
            .service
            .listening_statistics()
            .await
            .expect("overview without listening power");

        assert_eq!(overview.profile.rows.len(), 2);
        assert!(overview.power.is_none());
        assert!(overview.report.is_none());
        assert_eq!(fixture.transport.call_count(), 3);
    }

    #[tokio::test]
    async fn listening_statistics_keeps_power_when_friend_rank_fails() {
        let fixture = AccountServiceFixture::authenticated([
            cgi_body(listening_profile_data()),
            cgi_body(sound_power_detail_data()),
            TestReply::Error(QQMusicError::Protocol),
        ])
        .await;

        let overview = fixture
            .service
            .listening_statistics()
            .await
            .expect("overview without friend rank");

        let power = overview.power.expect("listening power");
        assert_eq!(power.today_listen_time_seconds, 5400);
        assert!(power.friend_rank.entries.is_empty());
        assert_eq!(power.friend_rank.my_rank_no, 0);
        assert_eq!(fixture.transport.call_count(), 4);
    }

    #[tokio::test]
    async fn listening_detail_forwards_card_identity_and_normalizes_tracks() {
        let fixture =
            AccountServiceFixture::authenticated([cgi_body(listening_detail_data())]).await;
        let detail = fixture
            .service
            .listening_statistics_detail(AccountListeningStatisticsDetailRequest {
                cmd: 17,
                tj_report: "year-2024".to_owned(),
                ext: Some(json!({ "userMusicProfileSvr_year": "2024" })),
            })
            .await
            .expect("listening detail");

        assert_eq!(detail.title, "你的听歌周榜");
        assert_eq!(detail.subtitle, "每周更新");
        assert_eq!(detail.tj_report, "week-track");
        assert!(detail.is_show_autoplay);
        assert_eq!(detail.autoplay_abt_id, "32016_32016006");
        assert_eq!(detail.stat.cache_status, 2);
        assert_eq!(detail.stat.cache_update_time, 1_797_301_266);
        assert_eq!(detail.stat.now, 1_797_301_267);
        assert_eq!(detail.stat.same_singer_id, 9);
        assert_eq!(detail.tracks.len(), 1);
        let track = &detail.tracks[0];
        assert_eq!(track.id, "qqmusic:track:002bUURG2lNn87");
        assert_eq!(track.title, "Cage (NTv)");
        assert_eq!(track.artists[0].name, "SawanoHiroyuki[nZk]");
        assert_eq!(track.album.title, "narrative / NOISEofRAIN");
        let provider = track.provider.as_ref().expect("provider track reference");
        assert_eq!(provider.numeric_id, Some(222_530_517));

        let payload: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.listening-statistics")
                .await
                .expect("detail request body"),
        )
        .expect("request JSON");
        assert_eq!(payload.pointer("/comm/ct"), Some(&json!("24")));
        assert_eq!(
            payload.pointer("/req_0/module").and_then(Value::as_str),
            Some("music.individuation.UserMusicProfileSvr")
        );
        assert_eq!(
            payload.pointer("/req_0/method").and_then(Value::as_str),
            Some("GetUserMusicProfileDetail")
        );
        assert_eq!(
            payload.pointer("/req_0/param"),
            Some(&json!({
                "cmd": 17,
                "tj_report": "year-2024",
                "ext": { "userMusicProfileSvr_year": "2024" }
            }))
        );
    }

    #[tokio::test]
    async fn listening_detail_serializes_missing_ext_as_empty_object() {
        for ext in [None, Some(Value::Null)] {
            let fixture =
                AccountServiceFixture::authenticated([cgi_body(listening_detail_data())]).await;
            fixture
                .service
                .listening_statistics_detail(AccountListeningStatisticsDetailRequest {
                    cmd: 4,
                    tj_report: String::new(),
                    ext,
                })
                .await
                .expect("listening detail");

            let payload: Value = serde_json::from_slice(
                &fixture
                    .transport
                    .request_body("account.listening-statistics")
                    .await
                    .expect("detail request body"),
            )
            .expect("request JSON");
            assert_eq!(payload.pointer("/comm/ct"), Some(&json!("24")));
            assert_eq!(
                payload.pointer("/req_0/param/ext"),
                Some(&json!({})),
                "missing or null ext must use an empty object"
            );
        }
    }

    #[tokio::test]
    async fn listening_statistics_reuses_the_web_client_for_detail() {
        let fixture = AccountServiceFixture::authenticated([
            cgi_body(listening_profile_data()),
            cgi_body(sound_power_detail_data()),
            cgi_body(friend_rank_data()),
            cgi_body(listen_report_home_data()),
            cgi_body(listen_report_overview_data()),
            cgi_body(listening_detail_data()),
        ])
        .await;

        fixture
            .service
            .listening_statistics()
            .await
            .expect("official listening statistics");
        fixture
            .service
            .listening_statistics_detail(AccountListeningStatisticsDetailRequest {
                cmd: 4,
                tj_report: "week-track".to_owned(),
                ext: None,
            })
            .await
            .expect("listening detail");

        assert_eq!(fixture.transport.call_count(), 6);
        let requests = fixture.transport.requests.lock().await;
        for (_, raw) in requests.iter() {
            let payload: Value = serde_json::from_slice(raw).expect("request JSON");
            assert_eq!(payload.pointer("/comm/ct"), Some(&json!("24")));
            assert!(payload.get("qimeiParams").is_none());
            assert_ne!(
                payload.pointer("/req_0/module").and_then(Value::as_str),
                Some("music.getSession.session")
            );
        }
    }

    #[tokio::test]
    async fn listening_detail_rejects_non_positive_cmd_before_transport() {
        let fixture = AccountServiceFixture::authenticated([]).await;
        for cmd in [0, -3] {
            let result = fixture
                .service
                .listening_statistics_detail(AccountListeningStatisticsDetailRequest {
                    cmd,
                    tj_report: String::new(),
                    ext: None,
                })
                .await;
            assert!(matches!(result, Err(QQMusicError::InvalidRequest)));
        }
        assert_eq!(fixture.transport.call_count(), 0);
    }

    #[test]
    fn favorite_pages_normalize_distinct_provider_cursors_and_total() {
        let first = normalize_favorite_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
        ))
        .expect("page one");
        let second = normalize_favorite_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
        ))
        .expect("page two");
        assert_eq!(first.items.len(), 2);
        assert_eq!(first.next_cursor.as_deref(), Some("cursor:2"));
        assert_eq!(second.next_cursor, None);
        assert_eq!(first.total, Some(3));
        assert!(first.items.iter().all(|song| song.is_favorite));
    }

    #[test]
    fn current_musicu_favorite_shape_uses_req_0_and_new_song_fields() {
        let body = json!({
            "code": 0,
            "req_0": {
                "code": 0,
                "data": {
                    "song_begin": 0,
                    "total_song_num": 1,
                    "songlist": [{
                        "id": 1001,
                        "mid": "SANITIZED_TRACK_CURRENT",
                        "name": "Current Favorite",
                        "singer": [{"mid": "SANITIZED_ARTIST", "name": "Synthetic Artist"}],
                        "album": {"mid": "SANITIZED_ALBUM", "name": "Synthetic Album"},
                        "interval": 203,
                        "file": {"media_mid": "SANITIZED_MEDIA", "size_128mp3": 4096}
                    }]
                }
            }
        });
        let page = normalize_favorite_response(&serde_json::to_vec(&body).unwrap(), 0)
            .expect("current favorite response");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "qqmusic:track:SANITIZED_TRACK_CURRENT");
        assert_eq!(page.items[0].title, "Current Favorite");
        assert!(page.items[0].is_favorite);
    }

    #[tokio::test]
    async fn current_playlist_write_accepts_update_time_result() {
        let fixture = AccountServiceFixture::authenticated([body(
            r#"{"code":0,"req_0":{"code":0,"data":{"result":{"updateTime":1800000000}}}}"#,
        )])
        .await;
        let context = fixture.auth.capture_account_context().await.unwrap();
        assert!(fixture
            .service
            .execute_playlist_write(
                &context,
                "account.playlist.create.write",
                "playlist-create-mutation",
                AccountWrite::CreatePlaylist {
                    name: "Synthetic playlist".into()
                },
            )
            .await
            .unwrap());
        assert_eq!(fixture.transport.call_count(), 1);
    }

    #[test]
    fn current_playlist_shape_accepts_direct_fields_and_skips_only_bad_entries() {
        let body = json!({
            "code": 0,
            "req_0": {
                "code": 0,
                "data": {
                    "total": 2,
                    "v_playlist": [
                        {"dissid": 7001, "name": "Current Playlist", "cover": "https://qpic.y.qq.com/current.png", "songNum": 9, "updateTime": 1_800_000_000, "nick": "Current Owner"},
                        {"id": null, "title": "Provider placeholder"}
                    ]
                }
            }
        });
        let page = normalize_playlist_page_response_with_ownership(
            &serde_json::to_vec(&body).unwrap(),
            0,
            PlaylistOwnership::Owned,
            &["v_playlist"],
        )
        .expect("current playlist response");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "qqmusic:playlist:7001");
        assert_eq!(page.items[0].track_count, 9);
        assert_eq!(page.items[0].owner.display_name, "Current Owner");
        assert_eq!(page.items[0].updated_at_ms, Some(1_800_000_000_000));
        assert_eq!(page.items[0].ownership, PlaylistOwnership::Owned);
        assert_eq!(
            page.items[0].reference,
            AccountPlaylistReference::Owned {
                tid: "7001".to_owned(),
                dir_id: None,
            }
        );
        assert!(page.items[0].capabilities.can_add_tracks);
    }

    #[test]
    fn collected_playlist_has_no_owner_mutation_capabilities() {
        let playlist = normalize_playlist_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-collected.json"
        ))
        .expect("playlist");
        assert_eq!(playlist.ownership, PlaylistOwnership::Collected);
        assert_eq!(
            playlist.reference,
            AccountPlaylistReference::Collected {
                tid: "SANITIZED_PLAYLIST_COLLECTED".to_owned(),
            }
        );
        assert_eq!(playlist.capabilities, read_only_capabilities());
    }

    #[test]
    fn account_playlist_reference_preserves_owned_tid_and_dir_id() {
        let playlist = normalize_playlist_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned playlist");
        assert_eq!(playlist.id, "qqmusic:playlist:SANITIZED_PLAYLIST_OWNED");
        assert_eq!(
            playlist.reference,
            AccountPlaylistReference::Owned {
                tid: "SANITIZED_PLAYLIST_OWNED".to_owned(),
                dir_id: Some(3001),
            }
        );
    }

    #[test]
    fn account_playlist_reference_classifies_favorites_and_system_collections_structurally() {
        let favorite = normalize_playlist_value(&json!({
            "tid": "9412769971",
            "dirId": 201,
            "dirName": "Localized text is not used for classification"
        }))
        .expect("favorite collection");
        assert_eq!(favorite.id, "qqmusic:account-collection:favorites");
        assert_eq!(favorite.ownership, PlaylistOwnership::Favorite);
        assert_eq!(
            favorite.reference,
            AccountPlaylistReference::FavoriteSongs { dir_id: 201 }
        );

        let favorite_from_collected_page = normalize_playlist_value_with_ownership(
            &json!({
                "tid": "9412769971",
                "dirId": 201,
                "dirName": "Favorite songs returned by collected page"
            }),
            Some(PlaylistOwnership::Collected),
        )
        .expect("favorite collection returned by collected-playlist page");
        assert_eq!(
            favorite_from_collected_page.id,
            "qqmusic:account-collection:favorites"
        );
        assert_eq!(
            favorite_from_collected_page.ownership,
            PlaylistOwnership::Favorite
        );
        assert_eq!(
            favorite_from_collected_page.reference,
            AccountPlaylistReference::FavoriteSongs { dir_id: 201 }
        );

        let owned_dir_id_one = normalize_playlist_value_with_ownership(
            &json!({
                "tid": "8507018786",
                "dirId": 1,
                "dirName": "A self-created playlist can use dirId 1"
            }),
            Some(PlaylistOwnership::Owned),
        )
        .expect("self-created playlist with dirId 1");
        assert_eq!(owned_dir_id_one.ownership, PlaylistOwnership::Owned);
        assert_eq!(
            owned_dir_id_one.reference,
            AccountPlaylistReference::Owned {
                tid: "8507018786".to_owned(),
                dir_id: Some(1),
            }
        );

        let system = normalize_playlist_value(&json!({
            "dirId": 9876,
            "dirName": "Synthetic system collection",
            "collectionType": "system"
        }))
        .expect("system collection");
        assert_eq!(system.id, "qqmusic:account-collection:system:9876");
        assert_eq!(system.ownership, PlaylistOwnership::System);
        assert_eq!(
            system.reference,
            AccountPlaylistReference::SystemCollection {
                dir_id: 9876,
                tid: None,
                collection_type: Some("system".to_owned()),
            }
        );
    }

    #[test]
    fn malformed_playlist_identifier_is_typed_instead_of_becoming_display_identity() {
        assert!(matches!(
            normalize_playlist_value(&json!({ "dirName": "Display text only" })),
            Err(QQMusicError::InvalidPlaylistIdentifier)
        ));
    }

    #[test]
    fn owned_playlist_without_lossless_edit_metadata_disables_only_rename() {
        for (raw, expected) in [
            (
                owned_playlist_fixture_missing_tag_field(),
                PlaylistEditSafetyError::SchemaChanged,
            ),
            (
                owned_playlist_fixture_with_tags(),
                PlaylistEditSafetyError::TaggedRenameUnverified,
            ),
        ] {
            let playlist = normalize_playlist_fixture(&raw).expect("playlist remains readable");
            assert_eq!(playlist.ownership, PlaylistOwnership::Owned);
            assert!(!playlist.capabilities.can_rename);
            assert!(playlist.capabilities.can_delete);
            assert!(
                matches!(parse_owned_playlist_edit_snapshot(&raw), Err(error) if error == expected)
            );
        }
    }

    #[test]
    fn owned_untagged_playlist_preserves_present_empty_tag_names_losslessly() {
        let raw = owned_playlist_fixture_with_present_empty_tag_names();
        let playlist = normalize_playlist_fixture(&raw).expect("playlist");
        let edit = parse_owned_playlist_edit_snapshot(&raw).expect("complete empty tags");
        assert!(playlist.capabilities.can_rename);
        assert!(edit.tag_names.is_empty());
        assert_eq!(edit.description, "");
        assert_eq!(edit.picture_url, "");
    }

    #[test]
    fn recent_history_normalizes_synthetic_items_without_raw_account_fields() {
        let page = normalize_recent_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/recent-history.json"
        ))
        .expect("recent history");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].song.id, "qqmusic:track:SANITIZED_TRACK_B");
        assert_eq!(
            page.items[0].source,
            RemotePlayHistorySource::QqmusicAccount
        );
        let json = serde_json::to_string(&page).expect("page serializes");
        assert!(!json.contains("1000000001"));
        assert!(!json.to_ascii_lowercase().contains("cookie"));
    }

    #[test]
    fn current_recent_shape_normalizes_vec_play_record_and_second_timestamp() {
        let body = json!({
            "code": 0,
            "req_0": {
                "code": 0,
                "data": {
                    "total": 1,
                    "vecPlayRecord": [{
                        "unPlayTime": "1800000000",
                        "stSongInfo": {
                            "id": 1002,
                            "mid": "SANITIZED_RECENT_CURRENT",
                            "title": "Current Recent",
                            "singer": [{"mid": "SANITIZED_ARTIST", "name": "Synthetic Artist"}],
                            "album": {"mid": "SANITIZED_ALBUM", "title": "Synthetic Album"},
                            "interval": 188,
                            "file": {"media_mid": "SANITIZED_MEDIA", "size_128mp3": 4096}
                        }
                    }]
                }
            }
        });
        let page = normalize_recent_response(&serde_json::to_vec(&body).unwrap(), 0)
            .expect("current recent response");
        assert_eq!(page.items.len(), 1);
        assert_eq!(
            page.items[0].song.id,
            "qqmusic:track:SANITIZED_RECENT_CURRENT"
        );
        assert_eq!(page.items[0].played_at_ms, Some(1_800_000_000_000));
    }

    #[tokio::test]
    async fn authenticated_write_request_uses_the_current_typed_identity_context() {
        let fixture = AccountServiceFixture::authenticated([
            favorite_success_body(),
            favorite_success_body(),
        ])
        .await;
        for (cookie, key, login_type) in [
            (
                "qm_keyst=SYNTHETIC_QQ_KEY; tmeLoginType=2; other=value",
                "SYNTHETIC_QQ_KEY",
                "2",
            ),
            (
                "qqmusic_key=W_X_SYNTHETIC_WECHAT_KEY",
                "W_X_SYNTHETIC_WECHAT_KEY",
                "1",
            ),
        ] {
            let mut context = fixture.auth.capture_account_context().await.unwrap();
            context.session.cookie_header = cookie.into();
            assert!(fixture
                .service
                .execute_playlist_write(
                    &context,
                    "account.favorite.write",
                    "favorite-mutation",
                    AccountWrite::FavoriteSong {
                        add: true,
                        song_id: 42,
                        song_type: 0
                    },
                )
                .await
                .unwrap());
            let request: Value = serde_json::from_slice(
                &fixture
                    .transport
                    .request_body("account.favorite.write")
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(request.pointer("/comm/ct"), Some(&json!("11")));
            assert_eq!(request.pointer("/comm/cv"), Some(&json!(13_020_508)));
            assert_eq!(request.pointer("/comm/v"), Some(&json!(13_020_508)));
            assert_eq!(request.pointer("/comm/tmeAppID"), Some(&json!("qqmusic")));
            assert_eq!(
                request.pointer("/comm/uid"),
                Some(&json!(context.session.uin))
            );
            assert_eq!(
                request.pointer("/comm/loginUin"),
                Some(&json!(context.session.uin))
            );
            assert_eq!(request.pointer("/comm/authst"), Some(&json!(key)));
            assert_eq!(
                request.pointer("/comm/tmeLoginType"),
                Some(&json!(login_type))
            );
            assert!(request
                .pointer("/comm/g_tk")
                .and_then(Value::as_u64)
                .is_some());
        }
        let mut context = fixture.auth.capture_account_context().await.unwrap();
        context.session.cookie_header = "other=value".into();
        assert!(matches!(
            fixture
                .service
                .execute_playlist_write(
                    &context,
                    "account.favorite.write",
                    "favorite-mutation",
                    AccountWrite::FavoriteSong {
                        add: true,
                        song_id: 42,
                        song_type: 0
                    },
                )
                .await,
            Err(QQMusicError::AuthenticationExpired)
        ));
        assert_eq!(fixture.transport.call_count(), 2);
    }

    #[tokio::test]
    async fn two_page_favorites_commit_one_complete_projection_and_opaque_cursors() {
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
            )),
        ])
        .await;

        let first = fixture
            .service
            .favorite_songs(None, 500)
            .await
            .expect("first page");
        let cursor = first.next_cursor.clone().expect("opaque next cursor");
        assert!(cursor.starts_with("cursor:"));
        assert_eq!(cursor.len(), "cursor:".len() + 32);
        assert_ne!(cursor, "cursor:2");
        assert_eq!(first.items.len(), 2);
        assert!(fixture
            .storage
            .get_json::<AccountLibraryProjection>(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                true,
            )
            .expect("projection lookup")
            .is_none());

        let second = fixture
            .service
            .favorite_songs(Some(cursor), 500)
            .await
            .expect("second page");
        assert_eq!(second.items.len(), 1);
        assert!(second.next_cursor.is_none());
        let projection = fixture
            .storage
            .get_json::<AccountLibraryProjection>(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                true,
            )
            .expect("projection lookup")
            .expect("terminal projection");
        assert_eq!(projection.favorite_ids.len(), 3);
        assert_eq!(fixture.transport.call_count(), 2);
    }

    #[tokio::test]
    async fn playlist_pages_advance_raw_offsets_then_enter_the_saved_phase() {
        let fixture = AccountServiceFixture::authenticated([
            body(
                r#"{"code":0,"req":{"code":0,"data":{"sin":0,"total":3,"v_playlist":[
                {"tid":7001,"dirId":3001,"dirName":"Owned first"},null
            ]}}}"#,
            ),
            body(
                r#"{"code":0,"req":{"code":0,"data":{"sin":2,"total":3,"bFinish":true,"v_playlist":[
                {"tid":7002,"dirId":3002,"dirName":"Owned second"}
            ]}}}"#,
            ),
            body(
                r#"{"code":0,"req":{"code":0,"data":{"offset":0,"bFinish":true,"v_list":[
                {"id":7003,"title":"Saved third"}
            ]}}}"#,
            ),
        ])
        .await;
        enable_playlist_collection(&fixture).await;
        let first = fixture.service.playlists(None, 2).await.unwrap();
        assert_eq!(
            first.items.len(),
            1,
            "malformed row is not a rendered playlist"
        );
        let second = fixture
            .service
            .playlists(first.next_cursor, 2)
            .await
            .unwrap();
        assert_eq!(second.items[0].id, "qqmusic:playlist:7002");
        let request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.playlists")
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(request["req"]["param"]["sin"], 2);
        assert_eq!(request["req"]["param"]["ein"], 3);
        assert_eq!(request["req"]["param"]["uin"], fixture.session.uin);
        let third = fixture
            .service
            .playlists(second.next_cursor, 2)
            .await
            .unwrap();
        assert_eq!(third.items[0].id, "qqmusic:playlist:7003");
        assert_eq!(third.items[0].ownership, PlaylistOwnership::Collected);
        assert!(
            third.next_cursor.is_none(),
            "bFinish closes a list without a total"
        );
        let request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.playlists.saved")
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            request["req"]["param"],
            json!({
                "uin":"SANITIZED_ENCRYPTED_UIN","offset":0,"size":2
            })
        );
        let context = fixture.auth.capture_account_context().await.unwrap();
        assert_eq!(
            fixture
                .service
                .projection_for(&context)
                .unwrap()
                .playlists
                .len(),
            3
        );
        assert_eq!(fixture.transport.call_count(), 3);
    }

    #[tokio::test]
    async fn playlist_list_rejects_repeated_first_page_without_committing_a_partial_library() {
        let fixture = AccountServiceFixture::authenticated([
            body(
                r#"{"code":0,"req":{"code":0,"data":{"sin":0,"total":2,
                "v_playlist":[{"tid":7001,"dirName":"First"}]}}}"#,
            ),
            body(
                r#"{"code":0,"req":{"code":0,"data":{"sin":0,"total":2,
                "v_playlist":[{"tid":7001,"dirName":"First again"}]}}}"#,
            ),
        ])
        .await;
        let first = fixture.service.playlists(None, 1).await.unwrap();
        assert!(matches!(
            fixture.service.playlists(first.next_cursor, 1).await,
            Err(QQMusicError::SchemaChanged)
        ));
        let context = fixture.auth.capture_account_context().await.unwrap();
        assert!(fixture
            .service
            .projection_for(&context)
            .unwrap()
            .playlists
            .is_empty());
        assert_eq!(fixture.transport.call_count(), 2);
    }

    #[tokio::test]
    async fn playlist_list_epoch_changes_discard_late_results_at_read_and_commit_boundaries() {
        for boundary in [
            ReadBoundary::Response,
            ReadBoundary::BeforeRetry,
            ReadBoundary::BeforeCacheCommit,
        ] {
            let reply = if boundary == ReadBoundary::BeforeRetry {
                TestReply::Error(QQMusicError::Offline)
            } else {
                body(
                    r#"{"code":0,"req":{"code":0,"data":{"bFinish":true,
                    "v_playlist":[{"tid":7001,"dirName":"Old account"}]}}}"#,
                )
            };
            let fixture = AccountServiceFixture::authenticated([reply]).await;
            let barrier = fixture.service.set_read_barrier(boundary);
            let service = fixture.service.clone();
            let task = tokio::spawn(async move { service.playlists(None, 100).await });
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                barrier.entered.notified(),
            )
            .await
            .expect("playlist request reaches boundary");
            fixture.auth.logout().await.unwrap();
            barrier.release.notify_one();
            assert!(matches!(task.await.unwrap(), Err(QQMusicError::Cancelled)));
            assert!(fixture
                .storage
                .get_json::<Value>(
                    &AccountCache::projection_key(&fixture.session.account_cache_scope),
                    true,
                )
                .unwrap()
                .is_none());
        }
    }

    #[tokio::test]
    async fn playlist_reconciliation_honors_finish_and_current_credential_scope() {
        for collected in [false, true] {
            let key = if collected { "v_list" } else { "v_playlist" };
            let data = json!({key:[{"tid":7001,"dirName":"Listed"}],"bFinish":true});
            let fixture = AccountServiceFixture::authenticated([body(
                &json!({
                    "code":0,"req":{"code":0,"data":data}
                })
                .to_string(),
            )])
            .await;
            enable_playlist_collection(&fixture).await;
            let context = fixture.auth.capture_account_context().await.unwrap();
            let lists = fixture
                .service
                .fetch_all_playlist_list(
                    &context,
                    RetryClass::ReconciliationRead,
                    "account.playlist.test.reconcile",
                    collected,
                )
                .await
                .unwrap();
            assert_eq!(lists.len(), 1);
            assert_eq!(
                lists[0].ownership,
                if collected {
                    PlaylistOwnership::Collected
                } else {
                    PlaylistOwnership::Owned
                }
            );
            assert_eq!(
                fixture.transport.call_count(),
                1,
                "terminal page must not be re-read"
            );
        }
    }

    #[tokio::test]
    async fn playlist_library_continues_from_owned_into_saved_playlists() {
        let saved = json!({
            "code": 0,
            "req_0": {
                "code": 0,
                "data": {
                    "offset": 0,
                    "total": 1,
                    "v_list": [{
                        "id": 7001,
                        "title": "Saved Public Playlist",
                        "picurl": "https://qpic.y.qq.com/saved.png",
                        "songnum": 4,
                        "nickname": "Public Curator"
                    }]
                }
            }
        });
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlists.json"
            )),
            TestReply::Body(serde_json::to_vec(&saved).unwrap()),
        ])
        .await;
        let mut upgraded = synthetic_session('b');
        upgraded.encrypted_uin = Some("SANITIZED_ENCRYPTED_UIN".to_owned());
        fixture
            .auth
            .complete_confirmation(upgraded)
            .await
            .expect("upgrade account identity");

        let owned = fixture
            .service
            .playlists(None, 100)
            .await
            .expect("owned page");
        let cursor = owned.next_cursor.expect("saved phase cursor");
        assert!(owned
            .items
            .iter()
            .all(|playlist| playlist.ownership == PlaylistOwnership::Owned));

        let saved = fixture
            .service
            .playlists(Some(cursor), 100)
            .await
            .expect("saved page");
        assert_eq!(saved.items.len(), 1);
        assert_eq!(saved.items[0].id, "qqmusic:playlist:7001");
        assert_eq!(saved.items[0].ownership, PlaylistOwnership::Collected);
        assert_eq!(saved.items[0].owner.display_name, "Public Curator");
        assert!(saved.next_cursor.is_none());
    }

    #[tokio::test]
    async fn public_playlist_collection_writes_once_and_reconciles_saved_state() {
        let write =
            body(r#"{"code":0,"req_0":{"code":0,"data":{"result":0,"v_failedPlaylistId":[]}}}"#);
        let saved = json!({
            "code": 0,
            "req_0": {
                "code": 0,
                "data": {
                    "offset": 0,
                    "total": 1,
                    "v_list": [{
                        "id": 7001,
                        "title": "Saved Public Playlist",
                        "songnum": 4,
                        "nickname": "Public Curator"
                    }]
                }
            }
        });
        let fixture = AccountServiceFixture::authenticated([
            write,
            TestReply::Body(serde_json::to_vec(&saved).unwrap()),
        ])
        .await;
        let mut upgraded = synthetic_session('c');
        upgraded.encrypted_uin = Some("SANITIZED_ENCRYPTED_UIN".to_owned());
        fixture
            .auth
            .complete_confirmation(upgraded)
            .await
            .expect("upgrade account identity");

        let result = fixture
            .service
            .set_playlist_collected(CollectPlaylistRequest {
                playlist_id: "qqmusic:playlist:7001".to_owned(),
                collected: true,
                client_operation_id: "playlist-collection-operation".to_owned(),
            })
            .await
            .expect("collection result");
        assert_eq!(result.status, MutationStatus::Applied);
        assert_eq!(
            result
                .playlist
                .as_ref()
                .map(|playlist| playlist.id.as_str()),
            Some("qqmusic:playlist:7001")
        );
        let request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.playlist.collection.write")
                .await
                .expect("collection write request"),
        )
        .unwrap();
        assert_eq!(
            request.pointer("/req_0/method"),
            Some(&json!("FavPlaylist"))
        );
        assert_eq!(
            request.pointer("/req_0/param/v_playlistId/0"),
            Some(&json!(7001))
        );
        assert_eq!(fixture.transport.call_count(), 2);
    }

    #[tokio::test]
    async fn unknown_uncollect_never_treats_a_failed_read_as_confirmed_absence() {
        for case in ["offline", "authentication-expired", "cancelled"] {
            let read_error = match case {
                "offline" => QQMusicError::Offline,
                "authentication-expired" => QQMusicError::AuthenticationExpired,
                "cancelled" => QQMusicError::Cancelled,
                _ => unreachable!(),
            };
            let fixture = AccountServiceFixture::authenticated([
                TestReply::Error(QQMusicError::OutcomeUnknown),
                TestReply::Error(read_error),
            ])
            .await;
            enable_playlist_collection(&fixture).await;
            seed_collected_playlist_projection(&fixture, &[7001]);

            let result = fixture
                .service
                .set_playlist_collected(CollectPlaylistRequest {
                    playlist_id: "qqmusic:playlist:7001".to_owned(),
                    collected: false,
                    client_operation_id: format!("playlist-uncollect-{case}"),
                })
                .await;

            match case {
                "offline" => assert_eq!(
                    result.expect("offline read produces a typed result").status,
                    MutationStatus::OutcomeUnknown
                ),
                "authentication-expired" => {
                    assert!(matches!(result, Err(QQMusicError::AuthenticationExpired)));
                    assert!(matches!(
                        fixture.auth.snapshot().await.account,
                        AccountState::ReauthenticationRequired { .. }
                    ));
                }
                "cancelled" => assert!(matches!(result, Err(QQMusicError::Cancelled))),
                _ => unreachable!(),
            }
            if case != "authentication-expired" {
                assert!(projected_playlist_ids(&fixture)
                    .iter()
                    .any(|id| id == "qqmusic:playlist:7001"));
            }
            assert_eq!(fixture.transport.call_count(), 2);
        }
    }

    #[tokio::test]
    async fn unknown_uncollect_reconciles_only_after_a_complete_absent_read() {
        let fixture = AccountServiceFixture::authenticated([
            TestReply::Error(QQMusicError::OutcomeUnknown),
            collected_playlist_page(&[]),
        ])
        .await;
        enable_playlist_collection(&fixture).await;
        seed_collected_playlist_projection(&fixture, &[7001]);

        let result = fixture
            .service
            .set_playlist_collected(CollectPlaylistRequest {
                playlist_id: "qqmusic:playlist:7001".to_owned(),
                collected: false,
                client_operation_id: "playlist-uncollect-confirmed-absent".to_owned(),
            })
            .await
            .expect("complete absent read reconciles uncollect");

        assert_eq!(result.status, MutationStatus::Reconciled);
        assert!(!projected_playlist_ids(&fixture)
            .iter()
            .any(|id| id == "qqmusic:playlist:7001"));
        assert_eq!(fixture.transport.call_count(), 2);
    }

    #[tokio::test]
    async fn concurrent_collection_projection_updates_do_not_overwrite_each_other() {
        let write =
            || body(r#"{"code":0,"req_0":{"code":0,"data":{"result":0,"v_failedPlaylistId":[]}}}"#);
        let fixture = AccountServiceFixture::authenticated([
            write(),
            collected_playlist_page(&[7001]),
            write(),
            collected_playlist_page(&[7001, 7002]),
        ])
        .await;
        enable_playlist_collection(&fixture).await;
        let barrier = fixture
            .service
            .set_write_barrier(WriteBoundary::BeforeCacheCommit);

        let first_service = Arc::clone(&fixture.service);
        let first = tokio::spawn(async move {
            first_service
                .set_playlist_collected(CollectPlaylistRequest {
                    playlist_id: "qqmusic:playlist:7001".to_owned(),
                    collected: true,
                    client_operation_id: "playlist-collect-concurrent-a".to_owned(),
                })
                .await
        });
        barrier.entered.notified().await;

        let second_service = Arc::clone(&fixture.service);
        let second = tokio::spawn(async move {
            second_service
                .set_playlist_collected(CollectPlaylistRequest {
                    playlist_id: "qqmusic:playlist:7002".to_owned(),
                    collected: true,
                    client_operation_id: "playlist-collect-concurrent-b".to_owned(),
                })
                .await
        });
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                if fixture
                    .transport
                    .operation_count("account.playlist.collection.reconcile")
                    .await
                    == 2
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("second collection completes its readback");
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(50),
                barrier.entered.notified()
            )
            .await
            .is_err(),
            "the second projection update must wait for the first commit lock"
        );
        barrier.release.notify_one();
        assert_eq!(
            first
                .await
                .expect("first collection joins")
                .expect("first collection succeeds")
                .status,
            MutationStatus::Applied
        );
        barrier.entered.notified().await;
        barrier.release.notify_one();
        assert_eq!(
            second
                .await
                .expect("second collection joins")
                .expect("second collection succeeds")
                .status,
            MutationStatus::Applied
        );

        let projected = projected_playlist_ids(&fixture);
        assert!(projected.iter().any(|id| id == "qqmusic:playlist:7001"));
        assert!(projected.iter().any(|id| id == "qqmusic:playlist:7002"));
    }

    #[tokio::test]
    async fn offline_fallback_is_explicitly_stale_but_auth_expiry_is_not() {
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
            )),
        ])
        .await;
        let first = fixture
            .service
            .favorite_songs(None, 50)
            .await
            .expect("first page");
        fixture
            .service
            .favorite_songs(first.next_cursor, 50)
            .await
            .expect("terminal page");
        fixture.clock.advance(FAVORITES_TTL_MS + 1);

        fixture
            .transport
            .push(TestReply::Error(QQMusicError::Offline))
            .await;
        let stale = fixture
            .service
            .favorite_songs(None, 50)
            .await
            .expect("stale page");
        assert!(stale.stale);
        assert_eq!(stale.items.len(), 2);
        assert!(stale.next_cursor.is_none());

        fixture
            .transport
            .push(TestReply::Error(QQMusicError::AuthenticationExpired))
            .await;
        assert!(matches!(
            fixture.service.favorite_songs(None, 50).await,
            Err(QQMusicError::AuthenticationExpired)
        ));
    }

    #[tokio::test]
    async fn interrupted_refresh_preserves_then_terminal_refresh_replaces_projection() {
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
            )),
        ])
        .await;
        let first = fixture.service.favorite_songs(None, 50).await.unwrap();
        fixture
            .service
            .favorite_songs(first.next_cursor, 50)
            .await
            .unwrap();
        let projection_key = AccountCache::projection_key(&fixture.session.account_cache_scope);

        fixture
            .transport
            .push(body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
            )))
            .await;
        fixture.service.favorite_songs(None, 50).await.unwrap();
        let interrupted = fixture
            .storage
            .get_json::<AccountLibraryProjection>(&projection_key, true)
            .unwrap()
            .unwrap();
        assert_eq!(interrupted.favorite_ids.len(), 3);

        fixture.transport.push(terminal_favorites_body()).await;
        fixture.service.favorite_songs(None, 50).await.unwrap();
        let replaced = fixture
            .storage
            .get_json::<AccountLibraryProjection>(&projection_key, true)
            .unwrap()
            .unwrap();
        assert_eq!(replaced.favorite_ids.len(), 1);
        assert_eq!(replaced.favorite_ids[0], "qqmusic:track:SANITIZED_TRACK_C");
    }

    #[tokio::test]
    async fn restart_refetches_nonterminal_cache_before_issuing_a_live_cursor() {
        let first_runtime = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
            )),
        ])
        .await;
        let first_page = first_runtime
            .service
            .favorite_songs(None, 50)
            .await
            .expect("first runtime page one");
        let first_cursor = first_page.next_cursor.expect("first runtime cursor");
        first_runtime
            .service
            .favorite_songs(Some(first_cursor.clone()), 50)
            .await
            .expect("first runtime page two");

        let second_runtime = first_runtime
            .restarted([
                body(include_str!(
                    "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
                )),
                body(include_str!(
                    "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
                )),
            ])
            .await;
        let restored_first = second_runtime
            .service
            .favorite_songs(None, 50)
            .await
            .expect("restored first page is refetched");
        let restored_cursor = restored_first.next_cursor.expect("new live cursor");
        assert_ne!(restored_cursor, first_cursor);
        let restored_second = second_runtime
            .service
            .favorite_songs(Some(restored_cursor), 50)
            .await
            .expect("new cursor reaches page two");
        assert!(restored_second.next_cursor.is_none());
        assert_eq!(second_runtime.transport.call_count(), 2);

        let offline_runtime = second_runtime
            .restarted([TestReply::Error(QQMusicError::Offline)])
            .await;
        let offline = offline_runtime
            .service
            .favorite_songs(None, 50)
            .await
            .expect("offline cached first page");
        assert!(offline.stale);
        assert!(offline.next_cursor.is_none());
    }

    #[tokio::test]
    async fn unknown_or_cross_runtime_cursor_is_rejected_without_transport() {
        let fixture = AccountServiceFixture::authenticated([]).await;
        let error = fixture
            .service
            .favorite_songs(Some(format!("cursor:{}", "0".repeat(32))), 50)
            .await
            .expect_err("unknown cursor");
        assert!(matches!(error, QQMusicError::InvalidRequest));
        assert_eq!(fixture.transport.call_count(), 0);
    }

    #[tokio::test]
    async fn playlist_detail_and_recent_reads_use_normalized_account_surfaces() {
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-2.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlists.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-owned.json"
            )),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/recent-history.json"
            )),
        ])
        .await;
        let first = fixture.service.favorite_songs(None, 50).await.unwrap();
        fixture
            .service
            .favorite_songs(first.next_cursor, 50)
            .await
            .unwrap();
        let playlists = fixture.service.playlists(None, 50).await.unwrap();
        assert_eq!(playlists.items.len(), 2);
        assert!(playlists.next_cursor.is_none());
        let detail = fixture
            .service
            .playlist_tracks(playlists.items[0].clone(), None, 50)
            .await
            .unwrap();
        assert_eq!(detail.tracks.items.len(), 2);
        assert!(detail.tracks.items.iter().all(|song| song.is_favorite));
        let recent = fixture.service.recently_played(None, 50).await.unwrap();
        assert_eq!(recent.items.len(), 2);
        assert!(recent.items.iter().all(|item| item.song.is_favorite));
        assert_eq!(fixture.transport.call_count(), 5);
    }

    #[tokio::test]
    async fn tracks_only_playlist_detail_preserves_custom_cover_and_repairs_old_cache() {
        let mut owned = normalize_playlist_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned summary");
        owned.artwork = artwork_from_provider_url(
            "https://music-file.y.qq.com/songlist/u/synthetic-custom.jpg?imageView2/4/w/600/h/600",
            &owned.title,
            "#102030".into(),
        );
        let mut response: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .unwrap();
        response["req"]["data"]["dirinfo"]["dirName"] = json!("");
        response["req"]["data"]["dirinfo"]["picUrl"] = json!("");
        let fixture = AccountServiceFixture::authenticated([TestReply::Body(
            serde_json::to_vec(&response).unwrap(),
        )])
        .await;
        let detail = fixture
            .service
            .playlist_tracks(owned.clone(), None, 50)
            .await
            .unwrap();
        assert_eq!(detail.summary.title, owned.title);
        assert_eq!(detail.summary.artwork.src, owned.artwork.src);
        assert_eq!(detail.summary.artwork.alt, owned.artwork.alt);
        assert!(detail.summary.artwork.variants.is_empty());
        assert_eq!(detail.tracks.items.len(), 2);

        let context = fixture.auth.capture_account_context().await.unwrap();
        let key = AccountCache::playlist_tracks_key(&context.epoch.scope, &owned.id, None);
        let mut cached: CachedPlaylistDetailPage =
            fixture.storage.get_json(&key, true).unwrap().unwrap();
        cached.summary.artwork.src = "/artwork/stillness.svg".into();
        cached.summary.artwork.alt = "Cover for ".into();
        fixture
            .storage
            .put_json(&key, ACCOUNT_CACHE_KIND, &cached, cached.expires_at_ms)
            .unwrap();
        let repaired = fixture
            .service
            .playlist_tracks(owned.clone(), None, 50)
            .await
            .unwrap();
        assert_eq!(repaired.summary.artwork.src, owned.artwork.src);
        assert_eq!(repaired.summary.artwork.alt, owned.artwork.alt);
        assert_eq!(
            fixture.transport.call_count(),
            1,
            "repair reuses cached songs"
        );
    }

    #[tokio::test]
    async fn playlist_detail_selects_tid_or_favorite_dir_id_from_typed_reference() {
        let owned = normalize_playlist_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned summary");
        let fixture = AccountServiceFixture::authenticated([body(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))])
        .await;
        fixture
            .service
            .playlist_tracks(owned, None, 50)
            .await
            .expect("owned detail");
        let owned_request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.playlist-tracks")
                .await
                .expect("owned request"),
        )
        .expect("owned request JSON");
        assert_eq!(
            owned_request.pointer("/req/param/disstid"),
            Some(&json!("SANITIZED_PLAYLIST_OWNED"))
        );
        assert_eq!(owned_request.pointer("/req/param/dirid"), Some(&json!(0)));
        assert_eq!(
            owned_request.pointer("/req/param/orderlist"),
            Some(&json!(true))
        );
        assert_eq!(
            owned_request.pointer("/req/param/onlysonglist"),
            Some(&json!(1))
        );

        let favorite = normalize_playlist_value(&json!({
            "tid": "9412769971",
            "dirId": 201,
            "dirName": "Synthetic account favorite songs"
        }))
        .expect("favorite summary");
        let fixture = AccountServiceFixture::authenticated([terminal_favorites_body()]).await;
        fixture
            .service
            .playlist_tracks(favorite, None, 50)
            .await
            .expect("favorite detail");
        let favorite_request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.playlist-tracks")
                .await
                .expect("favorite request"),
        )
        .expect("favorite request JSON");
        assert_eq!(
            favorite_request.pointer("/req/param/disstid"),
            Some(&json!(0))
        );
        assert_eq!(
            favorite_request.pointer("/req/param/dirid"),
            Some(&json!(201))
        );
        assert_eq!(
            favorite_request.pointer("/req/param/onlysonglist"),
            Some(&json!(1))
        );
    }

    #[tokio::test]
    async fn invalid_or_unsupported_playlist_reference_fails_before_transport() {
        let fixture = AccountServiceFixture::authenticated([]).await;
        let invalid = AccountPlaylistSummary {
            id: "qqmusic:playlist:mismatched".to_owned(),
            reference: AccountPlaylistReference::Collected {
                tid: "real-provider-tid".to_owned(),
            },
            title: "Synthetic".to_owned(),
            description: String::new(),
            owner: PlaylistOwner {
                id: String::new(),
                display_name: String::new(),
            },
            artwork: Artwork {
                src: String::new(),
                alt: String::new(),
                dominant_color: String::new(),
                variants: Vec::new(),
            },
            ownership: PlaylistOwnership::Collected,
            capabilities: read_only_capabilities(),
            track_count: 0,
            updated_at_ms: None,
        };
        assert!(matches!(
            fixture.service.playlist_tracks(invalid, None, 50).await,
            Err(QQMusicError::InvalidPlaylistIdentifier)
        ));

        let unsupported = AccountPlaylistSummary {
            id: "qqmusic:account-collection:system:9876".to_owned(),
            reference: AccountPlaylistReference::SystemCollection {
                dir_id: 9876,
                tid: None,
                collection_type: Some("system".to_owned()),
            },
            title: "Synthetic system collection".to_owned(),
            description: String::new(),
            owner: PlaylistOwner {
                id: String::new(),
                display_name: String::new(),
            },
            artwork: Artwork {
                src: String::new(),
                alt: String::new(),
                dominant_color: String::new(),
                variants: Vec::new(),
            },
            ownership: PlaylistOwnership::System,
            capabilities: read_only_capabilities(),
            track_count: 0,
            updated_at_ms: None,
        };
        assert!(matches!(
            fixture.service.playlist_tracks(unsupported, None, 50).await,
            Err(QQMusicError::UnsupportedAccountCollection)
        ));
        assert_eq!(fixture.transport.call_count(), 0);
    }

    #[tokio::test]
    async fn logout_or_login_swap_cancels_reads_at_every_commit_boundary() {
        for boundary in [
            ReadBoundary::Response,
            ReadBoundary::BeforeRetry,
            ReadBoundary::BeforeCacheCommit,
        ] {
            let replies = match boundary {
                ReadBoundary::BeforeRetry => vec![TestReply::Error(QQMusicError::Offline)],
                ReadBoundary::Response | ReadBoundary::BeforeCacheCommit => {
                    vec![terminal_favorites_body()]
                }
            };
            let fixture = AccountServiceFixture::authenticated(replies).await;
            let barrier = fixture.service.set_read_barrier(boundary);
            let service = Arc::clone(&fixture.service);
            let read = tokio::spawn(async move { service.favorite_songs(None, 50).await });
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                barrier.entered.notified(),
            )
            .await
            .expect("read reaches boundary");
            fixture.auth.logout().await.expect("logout");
            barrier.release.notify_one();
            assert!(matches!(
                read.await.expect("read joins"),
                Err(QQMusicError::Cancelled)
            ));
            assert!(fixture
                .storage
                .get_json::<Value>(
                    &AccountCache::projection_key(&fixture.session.account_cache_scope),
                    true,
                )
                .expect("projection lookup")
                .is_none());
        }
    }

    fn favorite_request(track: &str, favorite: bool, operation: &str) -> FavoriteMutationRequest {
        FavoriteMutationRequest {
            track_id: format!("qqmusic:track:{track}"),
            favorite,
            client_operation_id: operation.to_owned(),
        }
    }

    fn favorite_success_body() -> TestReply {
        body(include_str!(
            "../../tests/fixtures/qqmusic/account/favorite-success.json"
        ))
    }

    fn favorite_rejected_body() -> TestReply {
        body(include_str!(
            "../../tests/fixtures/qqmusic/account/favorite-rejected.json"
        ))
    }

    #[tokio::test]
    async fn favorite_success_and_rejection_update_only_confirmed_projection_state() {
        let fixture = AccountServiceFixture::authenticated([
            favorite_success_body(),
            favorite_rejected_body(),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/favorites-page-1.json"
            )),
        ])
        .await;
        let accepted = fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_A",
                true,
                "favorite-op-0001",
            ))
            .await
            .expect("accepted favorite");
        assert_eq!(accepted.status, MutationStatus::Applied);
        let projection_key = AccountCache::projection_key(&fixture.session.account_cache_scope);
        let projection = fixture
            .storage
            .get_json::<AccountLibraryProjection>(&projection_key, true)
            .expect("projection lookup")
            .expect("projection after accepted favorite");
        assert_eq!(projection.favorite_ids, ["qqmusic:track:SANITIZED_TRACK_A"]);

        let rejected = fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_A",
                false,
                "favorite-op-0002",
            ))
            .await
            .expect("typed rejection");
        assert_eq!(rejected.status, MutationStatus::Rejected);
        let projection = fixture
            .storage
            .get_json::<AccountLibraryProjection>(&projection_key, true)
            .expect("projection lookup")
            .expect("projection remains");
        assert_eq!(projection.favorite_ids, ["qqmusic:track:SANITIZED_TRACK_A"]);
        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.write")
                .await,
            2
        );
        let request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.favorite.write")
                .await
                .expect("captured favorite request"),
        )
        .expect("favorite request JSON");
        assert_eq!(
            request.pointer("/req_0/module"),
            Some(&json!("music.musicasset.PlaylistDetailWrite"))
        );
        assert_eq!(
            request.pointer("/req_0/method"),
            Some(&json!("DelSonglist"))
        );
        assert_eq!(request.pointer("/req_0/param/dirId"), Some(&json!(201)));
        assert_eq!(request.pointer("/req_0/param/tid"), Some(&json!(0)));
        assert_eq!(request.pointer("/req_0/param/bFmtUtf8"), Some(&json!(true)));
        assert_eq!(
            request.pointer("/req_0/param/v_songInfo/0"),
            Some(&json!({ "songId": 1001, "songType": 0 }))
        );
    }

    #[tokio::test]
    async fn completed_favorite_operation_is_idempotent_and_rejects_conflicting_reuse() {
        let fixture = AccountServiceFixture::authenticated([favorite_success_body()]).await;
        let request = favorite_request("SANITIZED_TRACK_A", true, "favorite-idempotent-operation");
        let first = fixture
            .service
            .set_favorite(request.clone())
            .await
            .expect("first favorite");
        let second = fixture
            .service
            .set_favorite(request)
            .await
            .expect("cached favorite");
        assert_eq!(first.status, second.status);
        assert_eq!(first.favorite, second.favorite);
        assert_eq!(fixture.transport.call_count(), 1);

        assert!(matches!(
            fixture
                .service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_A",
                    false,
                    "favorite-idempotent-operation",
                ))
                .await,
            Err(QQMusicError::InvalidRequest)
        ));
        assert_eq!(fixture.transport.call_count(), 1);
    }

    #[tokio::test]
    async fn favorite_rejects_a_write_without_the_provider_numeric_track_reference() {
        let fixture = AccountServiceFixture::authenticated([favorite_success_body()]).await;
        assert!(matches!(
            fixture
                .service
                .set_favorite(favorite_request(
                    "UNSEEN_TRACK",
                    true,
                    "favorite-unseen-operation",
                ))
                .await,
            Err(QQMusicError::InvalidRequest)
        ));
        assert_eq!(fixture.transport.call_count(), 0);
    }

    #[tokio::test]
    async fn favorite_rejects_numeric_ids_outside_the_typed_boundary_before_transport() {
        let fixture = AccountServiceFixture::authenticated([]).await;
        fixture
            .service
            .track_references
            .lock()
            .await
            .remember("qqmusic:track:SANITIZED_TRACK_A".into(), u64::MAX);
        assert!(matches!(
            fixture
                .service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_A",
                    true,
                    "favorite-overflow",
                ))
                .await,
            Err(QQMusicError::InvalidRequest)
        ));
        assert_eq!(fixture.transport.call_count(), 0);
    }

    #[tokio::test]
    async fn malformed_write_reply_uses_the_same_safe_reconciliation_as_a_timeout() {
        let fixture = AccountServiceFixture::authenticated([
            body("synthetic malformed response"),
            terminal_favorites_body(),
        ])
        .await;
        let result = fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_C",
                true,
                "favorite-malformed-reconcile",
            ))
            .await
            .expect("safe read reconciles the unknown write");
        assert_eq!(result.status, MutationStatus::Reconciled);
        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.write")
                .await,
            1
        );
        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.reconcile")
                .await,
            1
        );
    }

    #[tokio::test]
    async fn favorite_timeout_reconciles_by_safe_read_without_retrying_the_write() {
        let fixture = AccountServiceFixture::authenticated([
            TestReply::Error(QQMusicError::OutcomeUnknown),
            terminal_favorites_body(),
        ])
        .await;
        let result = fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_C",
                true,
                "favorite-op-0003",
            ))
            .await
            .expect("mutation reconciles");

        assert_eq!(result.status, MutationStatus::Reconciled);
        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.write")
                .await,
            1
        );
        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.reconcile")
                .await,
            1
        );
    }

    #[tokio::test]
    async fn favorite_unknown_outcome_uses_one_bounded_read_check() {
        let fixture = AccountServiceFixture::authenticated([
            TestReply::Error(QQMusicError::OutcomeUnknown),
            TestReply::Error(QQMusicError::Offline),
        ])
        .await;
        let result = fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_A",
                true,
                "favorite-op-unknown",
            ))
            .await
            .expect("typed unknown outcome");

        assert_eq!(result.status, MutationStatus::OutcomeUnknown);
        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.write")
                .await,
            1
        );
        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.reconcile")
                .await,
            1
        );
    }

    #[tokio::test]
    async fn provider_rejection_is_idempotent_success_when_safe_read_matches_desired_state() {
        let fixture = AccountServiceFixture::authenticated([
            favorite_rejected_body(),
            terminal_favorites_body(),
        ])
        .await;
        let result = fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_C",
                true,
                "favorite-idempotent-readback",
            ))
            .await
            .expect("idempotent favorite is reconciled");
        assert_eq!(result.status, MutationStatus::Reconciled);
        assert!(result.favorite);
        assert_eq!(fixture.transport.call_count(), 2);
    }

    #[tokio::test]
    async fn concurrent_favorite_for_one_track_is_rejected_before_transport() {
        let fixture = AccountServiceFixture::authenticated([favorite_success_body()]).await;
        let barrier = fixture
            .service
            .set_write_barrier(WriteBoundary::WriteClassified);
        let service = Arc::clone(&fixture.service);
        let first = tokio::spawn(async move {
            service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_A",
                    true,
                    "favorite-op-0004",
                ))
                .await
        });
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            barrier.entered.notified(),
        )
        .await
        .expect("first write reaches barrier");

        assert!(matches!(
            fixture
                .service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_A",
                    false,
                    "favorite-op-0005",
                ))
                .await,
            Err(QQMusicError::MutationInProgress)
        ));
        assert_eq!(fixture.transport.call_count(), 1);
        barrier.release.notify_one();
        first
            .await
            .expect("first write joins")
            .expect("first write succeeds");
    }

    #[tokio::test]
    async fn auth_epoch_change_at_write_or_cache_boundaries_cancels_without_old_cache() {
        for (index, boundary) in [
            WriteBoundary::WriteClassified,
            WriteBoundary::BeforeCacheCommit,
            WriteBoundary::AfterCacheCommit,
        ]
        .into_iter()
        .enumerate()
        {
            let fixture = AccountServiceFixture::authenticated([favorite_success_body()]).await;
            let barrier = fixture.service.set_write_barrier(boundary);
            let service = Arc::clone(&fixture.service);
            let mutation = tokio::spawn(async move {
                service
                    .set_favorite(favorite_request(
                        "SANITIZED_TRACK_A",
                        true,
                        &format!("favorite-boundary-{index}"),
                    ))
                    .await
            });
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                barrier.entered.notified(),
            )
            .await
            .expect("write reaches boundary");
            fixture.auth.logout().await.expect("logout");
            barrier.release.notify_one();

            assert!(matches!(
                mutation.await.expect("mutation joins"),
                Err(QQMusicError::Cancelled)
            ));
            assert!(fixture
                .storage
                .get_json::<AccountLibraryProjection>(
                    &AccountCache::projection_key(&fixture.session.account_cache_scope),
                    true,
                )
                .expect("projection lookup")
                .is_none());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn auth_epoch_change_during_reconciliation_cancels_before_projection_commit() {
        let fixture = AccountServiceFixture::authenticated([
            TestReply::Error(QQMusicError::OutcomeUnknown),
            terminal_favorites_body(),
        ])
        .await;
        let barrier = fixture
            .service
            .set_write_barrier(WriteBoundary::ReconciliationRead);
        let service = Arc::clone(&fixture.service);
        let mutation = tokio::spawn(async move {
            service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_C",
                    true,
                    "favorite-reconcile-boundary",
                ))
                .await
        });
        tokio::time::advance(std::time::Duration::from_millis(300)).await;
        barrier.entered.notified().await;
        fixture.auth.logout().await.expect("logout");
        barrier.release.notify_one();

        assert!(matches!(
            mutation.await.expect("mutation joins"),
            Err(QQMusicError::Cancelled)
        ));
        assert!(fixture
            .storage
            .get_json::<AccountLibraryProjection>(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                true,
            )
            .expect("projection lookup")
            .is_none());
    }

    #[tokio::test]
    async fn favorite_authentication_failure_transitions_to_reauthentication_required() {
        let fixture = AccountServiceFixture::authenticated([TestReply::Error(
            QQMusicError::AuthenticationExpired,
        )])
        .await;

        assert!(matches!(
            fixture
                .service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_A",
                    true,
                    "favorite-auth-expired",
                ))
                .await,
            Err(QQMusicError::AuthenticationExpired)
        ));
        assert!(matches!(
            fixture.auth.snapshot().await.account,
            AccountState::ReauthenticationRequired { .. }
        ));
    }

    #[tokio::test]
    async fn favorite_cgi_authentication_code_transitions_to_reauthentication_required() {
        let fixture = AccountServiceFixture::authenticated([body(
            r#"{"code":0,"req_0":{"code":104401,"data":{}}}"#,
        )])
        .await;

        assert!(matches!(
            fixture
                .service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_A",
                    true,
                    "favorite-cgi-auth-expired",
                ))
                .await,
            Err(QQMusicError::AuthenticationExpired)
        ));
        assert!(matches!(
            fixture.auth.snapshot().await.account,
            AccountState::ReauthenticationRequired { .. }
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn favorite_reconciliation_cgi_authentication_code_requires_reauthentication() {
        let fixture = AccountServiceFixture::authenticated([
            TestReply::Error(QQMusicError::OutcomeUnknown),
            body(r#"{"code":0,"req_0":{"code":104400,"data":{}}}"#),
        ])
        .await;
        let service = Arc::clone(&fixture.service);
        let mutation = tokio::spawn(async move {
            service
                .set_favorite(favorite_request(
                    "SANITIZED_TRACK_A",
                    true,
                    "favorite-reconcile-auth-expired",
                ))
                .await
        });
        tokio::time::advance(std::time::Duration::from_millis(300)).await;

        assert!(matches!(
            mutation.await.expect("mutation joins"),
            Err(QQMusicError::AuthenticationExpired)
        ));
        assert!(matches!(
            fixture.auth.snapshot().await.account,
            AccountState::ReauthenticationRequired { .. }
        ));
    }

    #[tokio::test]
    async fn favorite_operation_id_is_reusable_after_account_epoch_change() {
        let fixture = AccountServiceFixture::authenticated([
            favorite_success_body(),
            favorite_success_body(),
        ])
        .await;
        fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_A",
                true,
                "favorite-shared-operation",
            ))
            .await
            .expect("first epoch write");
        fixture
            .auth
            .complete_confirmation(synthetic_session('b'))
            .await
            .expect("new epoch");
        fixture
            .service
            .set_favorite(favorite_request(
                "SANITIZED_TRACK_A",
                false,
                "favorite-shared-operation",
            ))
            .await
            .expect("second epoch write");

        assert_eq!(
            fixture
                .transport
                .operation_count("account.favorite.write")
                .await,
            2
        );
    }

    fn create_playlist_request() -> CreatePlaylistRequest {
        CreatePlaylistRequest {
            title: "YAQMC Integration Test (2026-08-11T00:00:00Z)".to_owned(),
            client_operation_id: "playlist-create-operation".to_owned(),
        }
    }

    fn rename_playlist_request(title: &str) -> RenamePlaylistRequest {
        RenamePlaylistRequest {
            playlist_id: "qqmusic:playlist:SANITIZED_PLAYLIST_OWNED".to_owned(),
            title: title.to_owned(),
            client_operation_id: "playlist-rename-operation".to_owned(),
        }
    }

    fn playlist_track_request(operation: &str) -> PlaylistTrackMutationRequest {
        PlaylistTrackMutationRequest {
            playlist_id: "qqmusic:playlist:SANITIZED_PLAYLIST_OWNED".to_owned(),
            track_id: "qqmusic:track:SANITIZED_TRACK_C".to_owned(),
            client_operation_id: operation.to_owned(),
        }
    }

    fn delete_playlist_request() -> DeletePlaylistRequest {
        DeletePlaylistRequest {
            playlist_id: "qqmusic:playlist:SANITIZED_PLAYLIST_OWNED".to_owned(),
            client_operation_id: "playlist-delete-operation".to_owned(),
        }
    }

    fn owned_playlist_detail_with_title(title: &str) -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned playlist fixture");
        value["req"]["data"]["dirinfo"]["dirName"] = json!(title);
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    fn live_cgi_get_diss_dirinfo(mut value: Value) -> Value {
        let dirinfo = value["req"]["data"]["dirinfo"]
            .as_object_mut()
            .expect("dirinfo");
        let dir_id = dirinfo.remove("dirId").expect("dirId");
        let title = dirinfo.remove("dirName").unwrap_or(json!(""));
        dirinfo.remove("tid");
        dirinfo.remove("ownership");
        dirinfo.remove("capabilities");
        dirinfo.remove("creator");
        dirinfo.insert("id".to_owned(), dir_id.clone());
        dirinfo.insert("dirid".to_owned(), dir_id);
        dirinfo.insert("title".to_owned(), title);
        value
    }

    fn live_owned_playlist_detail() -> TestReply {
        let value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned playlist fixture");
        TestReply::Body(
            serde_json::to_vec(&live_cgi_get_diss_dirinfo(value)).expect("fixture serializes"),
        )
    }

    fn live_owned_playlist_detail_with_track_c() -> TestReply {
        let TestReply::Body(body) = owned_playlist_detail_with_track_c() else {
            panic!("owned playlist detail with track C is a body");
        };
        let value: Value = serde_json::from_slice(&body).expect("owned playlist JSON");
        TestReply::Body(
            serde_json::to_vec(&live_cgi_get_diss_dirinfo(value)).expect("fixture serializes"),
        )
    }

    fn seed_owned_playlist_projection(fixture: &AccountServiceFixture) {
        let owned = normalize_playlist_fixture(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned playlist");
        let account = validated_account();
        let projection = AccountLibraryProjection {
            favorite_ids: Vec::new(),
            playlists: vec![owned],
            profile: account.profile,
            entitlement: account.entitlement,
            fetched_at_ms: 10_000,
        };
        fixture
            .storage
            .put_json(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                ACCOUNT_CACHE_KIND,
                &projection,
                u64::MAX,
            )
            .expect("seed owned playlist projection");
    }

    async fn enable_playlist_collection(fixture: &AccountServiceFixture) {
        let mut upgraded = fixture.session.clone();
        upgraded.encrypted_uin = Some("SANITIZED_ENCRYPTED_UIN".to_owned());
        fixture
            .auth
            .complete_confirmation(upgraded)
            .await
            .expect("enable collected-playlist operations");
    }

    fn collected_playlist_summary(provider_id: u64) -> AccountPlaylistSummary {
        normalize_playlist_value_with_ownership(
            &json!({
                "id": provider_id,
                "title": format!("Saved Public Playlist {provider_id}"),
                "songnum": 4,
                "nickname": "Public Curator"
            }),
            Some(PlaylistOwnership::Collected),
        )
        .expect("collected playlist summary")
    }

    fn collected_playlist_page(provider_ids: &[u64]) -> TestReply {
        let playlists = provider_ids
            .iter()
            .map(|provider_id| {
                json!({
                    "id": provider_id,
                    "title": format!("Saved Public Playlist {provider_id}"),
                    "songnum": 4,
                    "nickname": "Public Curator"
                })
            })
            .collect::<Vec<_>>();
        TestReply::Body(
            serde_json::to_vec(&json!({
                "code": 0,
                "req_0": {
                    "code": 0,
                    "data": {
                        "offset": 0,
                        "total": playlists.len(),
                        "v_list": playlists
                    }
                }
            }))
            .expect("collected playlist page serializes"),
        )
    }

    fn seed_collected_playlist_projection(fixture: &AccountServiceFixture, provider_ids: &[u64]) {
        let account = validated_account();
        let projection = AccountLibraryProjection {
            favorite_ids: Vec::new(),
            playlists: provider_ids
                .iter()
                .map(|provider_id| collected_playlist_summary(*provider_id))
                .collect(),
            profile: account.profile,
            entitlement: account.entitlement,
            fetched_at_ms: 10_000,
        };
        fixture
            .storage
            .put_json(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                ACCOUNT_CACHE_KIND,
                &projection,
                u64::MAX,
            )
            .expect("seed collected playlist projection");
    }

    fn projected_playlist_ids(fixture: &AccountServiceFixture) -> Vec<String> {
        fixture
            .storage
            .get_json::<AccountLibraryProjection>(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                true,
            )
            .expect("playlist projection lookup")
            .expect("playlist projection")
            .playlists
            .into_iter()
            .map(|playlist| playlist.id)
            .collect()
    }

    fn playlists_with_unique_new_playlist() -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlists.json"
        ))
        .expect("playlist summaries fixture");
        value["req"]["data"]["v_playlist"]
            .as_array_mut()
            .expect("playlist array")
            .push(json!({
                "tid": "SANITIZED_PLAYLIST_NEW",
                "dirId": 3009,
                "dirName": "YAQMC Integration Test (2026-08-11T00:00:00Z)",
                "desc": "",
                "picUrl": "",
                "tagNameList": [],
                "trackCount": 0,
                "ownership": "owned",
                "creator": { "uin": "SANITIZED_ACCOUNT", "nick": "Synthetic Listener" },
                "capabilities": {
                    "canAdd": true,
                    "canRemove": true,
                    "canRename": true,
                    "canDelete": true
                }
            }));
        value["req"]["data"]["total"] = json!(3);
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    fn playlists_with_two_matching_new_playlists() -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlists.json"
        ))
        .expect("playlist summaries fixture");
        let playlists = value["req"]["data"]["v_playlist"]
            .as_array_mut()
            .expect("playlist array");
        for (tid, dir_id) in [
            ("SANITIZED_PLAYLIST_NEW_A", 3009),
            ("SANITIZED_PLAYLIST_NEW_B", 3010),
        ] {
            playlists.push(json!({
                "tid": tid,
                "dirId": dir_id,
                "dirName": "YAQMC Integration Test (2026-08-11T00:00:00Z)",
                "desc": "",
                "picUrl": "",
                "tagNameList": [],
                "trackCount": 0,
                "ownership": "owned",
                "creator": { "uin": "SANITIZED_ACCOUNT", "nick": "Synthetic Listener" },
                "capabilities": {
                    "canAdd": true,
                    "canRemove": true,
                    "canRename": true,
                    "canDelete": true
                }
            }));
        }
        value["req"]["data"]["total"] = json!(4);
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    fn owned_playlist_detail_with_track_c() -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned playlist fixture");
        value["req"]["data"]["songlist"]
            .as_array_mut()
            .expect("song list")
            .push(json!({
                "songid": 1003,
                "songmid": "SANITIZED_TRACK_C",
                "songname": "Synthetic Favorite C",
                "albumid": 2003,
                "albummid": "SANITIZED_ALBUM_C",
                "albumname": "Synthetic Album C",
                "singer": [{ "mid": "SANITIZED_ARTIST_C", "name": "Synthetic Artist" }],
                "interval": 203,
                "cdIdx": 3,
                "strMediaMid": "SANITIZED_MEDIA_C",
                "size128": 4096
            }));
        value["req"]["data"]["total_song_num"] = json!(3);
        value["req"]["data"]["dirinfo"]["trackCount"] = json!(3);
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    fn owned_playlist_detail_without_track_a() -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned playlist fixture");
        value["req"]["data"]["songlist"]
            .as_array_mut()
            .expect("song list")
            .retain(|song| song["songmid"] != "SANITIZED_TRACK_A");
        value["req"]["data"]["total_song_num"] = json!(1);
        value["req"]["data"]["dirinfo"]["trackCount"] = json!(1);
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    fn playlists_without_owned_playlist() -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlists.json"
        ))
        .expect("playlist summaries fixture");
        value["req"]["data"]["v_playlist"]
            .as_array_mut()
            .expect("playlist array")
            .retain(|playlist| playlist["tid"] != "SANITIZED_PLAYLIST_OWNED");
        value["req"]["data"]["total"] = json!(1);
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    fn unsafe_owned_playlist_detail(tagged: bool) -> TestReply {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/qqmusic/account/playlist-owned.json"
        ))
        .expect("owned playlist fixture");
        if tagged {
            value["req"]["data"]["dirinfo"]["tagNameList"] = json!(["Synthetic tag"]);
        } else {
            value["req"]["data"]["dirinfo"]
                .as_object_mut()
                .expect("dirinfo object")
                .remove("tagNameList");
        }
        TestReply::Body(serde_json::to_vec(&value).expect("fixture serializes"))
    }

    #[tokio::test(start_paused = true)]
    async fn unknown_playlist_create_reconciles_by_unique_owned_summary_diff() {
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlists.json"
            )),
            TestReply::Error(QQMusicError::OutcomeUnknown),
            playlists_with_unique_new_playlist(),
        ])
        .await;
        let service = Arc::clone(&fixture.service);
        let mutation =
            tokio::spawn(async move { service.create_playlist(create_playlist_request()).await });
        tokio::time::advance(std::time::Duration::from_millis(300)).await;
        let result = mutation
            .await
            .expect("create joins")
            .expect("create reconciles");

        assert_eq!(result.status, MutationStatus::Reconciled);
        assert_eq!(
            result.playlist.expect("created playlist").id,
            "qqmusic:playlist:SANITIZED_PLAYLIST_NEW"
        );
        assert_eq!(
            fixture
                .transport
                .operation_count("account.playlist.create.write")
                .await,
            1
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ambiguous_unknown_playlist_create_stays_unknown_without_retrying_write() {
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlists.json"
            )),
            TestReply::Error(QQMusicError::OutcomeUnknown),
            playlists_with_two_matching_new_playlists(),
            playlists_with_two_matching_new_playlists(),
            playlists_with_two_matching_new_playlists(),
        ])
        .await;
        let service = Arc::clone(&fixture.service);
        let mutation =
            tokio::spawn(async move { service.create_playlist(create_playlist_request()).await });
        tokio::time::advance(std::time::Duration::from_millis(2_500)).await;
        let result = mutation
            .await
            .expect("create joins")
            .expect("typed unknown result");

        assert_eq!(result.status, MutationStatus::OutcomeUnknown);
        assert_eq!(
            fixture
                .transport
                .operation_count("account.playlist.create.write")
                .await,
            1
        );
        assert_eq!(
            fixture
                .transport
                .operation_count("account.playlist.create.reconcile")
                .await,
            3
        );
    }

    #[tokio::test]
    async fn playlist_reconciliation_read_rejects_wrong_page_before_mutation() {
        let TestReply::Body(raw) = owned_playlist_detail_with_title("Synthetic Owned Playlist")
        else {
            panic!("playlist fixture must contain a response");
        };
        let mut response: Value = serde_json::from_slice(&raw).unwrap();
        response["req"]["data"]["song_begin"] = json!(100);
        let fixture = AccountServiceFixture::authenticated([body(&response.to_string())]).await;
        assert!(matches!(
            fixture
                .service
                .rename_playlist(rename_playlist_request("Must not be written"),)
                .await,
            Err(QQMusicError::SchemaChanged)
        ));
        assert_eq!(
            fixture
                .transport
                .operation_count("account.playlist.rename.write")
                .await,
            0
        );
        assert_eq!(fixture.transport.call_count(), 1);
    }

    #[tokio::test]
    async fn safe_rename_preserves_native_description_picture_and_empty_tags() {
        let fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            owned_playlist_detail_with_title("Renamed safely"),
        ])
        .await;
        let result = fixture
            .service
            .rename_playlist(rename_playlist_request("Renamed safely"))
            .await
            .expect("rename succeeds");
        let request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.playlist.rename.write")
                .await
                .expect("rename request"),
        )
        .expect("rename JSON");

        assert_eq!(result.status, MutationStatus::Applied);
        assert_eq!(request.pointer("/req_0/param/mask"), Some(&json!(15)));
        assert_eq!(
            request.pointer("/req_0/param/dirNewName"),
            Some(&json!("Renamed safely"))
        );
        assert_eq!(request.pointer("/req_0/param/dirNewDesc"), Some(&json!("")));
        assert_eq!(
            request.pointer("/req_0/param/dirNewPicUrl"),
            Some(&json!("https://qpic.y.qq.com/synthetic-owned.png"))
        );
        assert_eq!(
            request.pointer("/req_0/param/dirNewtaglist"),
            Some(&json!(""))
        );
    }

    #[tokio::test]
    async fn incomplete_or_tagged_edit_metadata_blocks_rename_before_write() {
        for tagged in [false, true] {
            let reply = unsafe_owned_playlist_detail(tagged);
            let fixture = AccountServiceFixture::authenticated([reply]).await;
            let result = fixture
                .service
                .rename_playlist(rename_playlist_request("Unsafe rename"))
                .await;

            if tagged {
                assert!(matches!(result, Err(QQMusicError::UnsupportedOperation)));
            } else {
                assert!(matches!(result, Err(QQMusicError::SchemaChanged)));
            }
            assert_eq!(
                fixture
                    .transport
                    .operation_count("account.playlist.rename.write")
                    .await,
                0
            );
        }
    }

    #[tokio::test]
    async fn playlist_track_and_delete_writes_use_exact_payloads_and_confirm_readback() {
        let add_fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            owned_playlist_detail_with_track_c(),
        ])
        .await;
        let add = add_fixture
            .service
            .add_playlist_track(playlist_track_request("playlist-add-exact"))
            .await
            .expect("add succeeds");
        let add_request: Value = serde_json::from_slice(
            &add_fixture
                .transport
                .request_body("account.playlist.add.write")
                .await
                .expect("add request"),
        )
        .expect("add JSON");
        assert_eq!(add.status, MutationStatus::Applied);
        assert_eq!(
            add_request.pointer("/req_0/param/dirId"),
            Some(&json!(3001))
        );
        assert_eq!(add_request.pointer("/req_0/param/tid"), Some(&json!(0)));
        assert_eq!(
            add_request.pointer("/req_0/param/bFmtUtf8"),
            Some(&json!(true))
        );
        assert_eq!(
            add_request.pointer("/req_0/param/v_songInfo/0"),
            Some(&json!({ "songId": 1003, "songType": 0 }))
        );

        let mut remove_request = playlist_track_request("playlist-remove-exact");
        remove_request.track_id = "qqmusic:track:SANITIZED_TRACK_A".to_owned();
        let remove_fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            owned_playlist_detail_without_track_a(),
        ])
        .await;
        let remove = remove_fixture
            .service
            .remove_playlist_track(remove_request)
            .await
            .expect("remove succeeds");
        assert_eq!(remove.status, MutationStatus::Applied);
        assert_eq!(
            remove_fixture
                .transport
                .operation_count("account.playlist.remove.write")
                .await,
            1
        );

        let delete_fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            playlists_without_owned_playlist(),
        ])
        .await;
        let deleted = delete_fixture
            .service
            .delete_playlist(delete_playlist_request())
            .await
            .expect("delete succeeds");
        let delete_request: Value = serde_json::from_slice(
            &delete_fixture
                .transport
                .request_body("account.playlist.delete.write")
                .await
                .expect("delete request"),
        )
        .expect("delete JSON");
        assert_eq!(deleted.status, MutationStatus::Applied);
        assert!(deleted.playlist.is_none());
        assert_eq!(
            delete_request.pointer("/req_0/param/dirId"),
            Some(&json!(3001))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn playlist_track_no_change_reconciles_idempotent_add_and_remove() {
        let rejected = || {
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-rejected.json"
            ))
        };
        let add_fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            rejected(),
            owned_playlist_detail_with_track_c(),
        ])
        .await;
        let add_service = Arc::clone(&add_fixture.service);
        let add = tokio::spawn(async move {
            add_service
                .add_playlist_track(playlist_track_request("playlist-add-idempotent"))
                .await
        });
        tokio::time::advance(std::time::Duration::from_millis(300)).await;
        let add = add
            .await
            .expect("idempotent add joins")
            .expect("idempotent add reconciles");
        assert_eq!(add.status, MutationStatus::Reconciled);
        assert_eq!(
            add_fixture
                .transport
                .operation_count("account.playlist.add.write")
                .await,
            1
        );
        assert_eq!(
            add_fixture
                .transport
                .operation_count("account.playlist.add.reconcile")
                .await,
            1
        );

        let remove_fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            rejected(),
            owned_playlist_detail_without_track_a(),
        ])
        .await;
        let remove_service = Arc::clone(&remove_fixture.service);
        let mut remove_request = playlist_track_request("playlist-remove-idempotent");
        remove_request.track_id = "qqmusic:track:SANITIZED_TRACK_A".to_owned();
        let remove =
            tokio::spawn(async move { remove_service.remove_playlist_track(remove_request).await });
        tokio::time::advance(std::time::Duration::from_millis(300)).await;
        let remove = remove
            .await
            .expect("idempotent remove joins")
            .expect("idempotent remove reconciles");
        assert_eq!(remove.status, MutationStatus::Reconciled);
        assert_eq!(
            remove_fixture
                .transport
                .operation_count("account.playlist.remove.write")
                .await,
            1
        );
        assert_eq!(
            remove_fixture
                .transport
                .operation_count("account.playlist.remove.reconcile")
                .await,
            1
        );
    }

    #[tokio::test]
    async fn playlist_add_uses_live_dissinfo_dirid_and_projected_owned_identity() {
        let fixture = AccountServiceFixture::authenticated([
            live_owned_playlist_detail(),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            live_owned_playlist_detail_with_track_c(),
        ])
        .await;
        seed_owned_playlist_projection(&fixture);

        let add = fixture
            .service
            .add_playlist_track(playlist_track_request("playlist-add-live-dirid"))
            .await
            .expect("add succeeds against live DissInfo shape");
        let add_request: Value = serde_json::from_slice(
            &fixture
                .transport
                .request_body("account.playlist.add.write")
                .await
                .expect("add request"),
        )
        .expect("add JSON");

        assert_eq!(add.status, MutationStatus::Applied);
        assert_eq!(
            add.playlist.as_ref().map(|playlist| playlist.id.as_str()),
            Some("qqmusic:playlist:SANITIZED_PLAYLIST_OWNED")
        );
        assert_eq!(
            add_request.pointer("/req_0/param/dirId"),
            Some(&json!(3001))
        );
        assert_eq!(
            add_request.pointer("/req_0/param/v_songInfo/0"),
            Some(&json!({ "songId": 1003, "songType": 0 }))
        );
    }

    #[tokio::test]
    async fn rejected_playlist_write_is_typed_and_does_not_reconcile_or_commit() {
        let fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-rejected.json"
            )),
        ])
        .await;
        let result = fixture
            .service
            .rename_playlist(rename_playlist_request("Rejected rename"))
            .await
            .expect("typed rejection");

        assert_eq!(result.status, MutationStatus::Rejected);
        assert_eq!(
            fixture
                .transport
                .operation_count("account.playlist.rename.reconcile")
                .await,
            0
        );
        assert!(fixture
            .storage
            .get_json::<AccountLibraryProjection>(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                true,
            )
            .expect("projection lookup")
            .is_none());
    }

    #[tokio::test]
    async fn same_playlist_mutations_serialize_and_completed_ids_are_idempotent() {
        let fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            owned_playlist_detail_with_title("Serialized rename"),
        ])
        .await;
        let barrier = fixture
            .service
            .set_write_barrier(WriteBoundary::WriteClassified);
        let mut request = rename_playlist_request("Serialized rename");
        request.client_operation_id = "playlist-shared-id".to_owned();
        let first_request = request.clone();
        let service = Arc::clone(&fixture.service);
        let first = tokio::spawn(async move { service.rename_playlist(first_request).await });
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            barrier.entered.notified(),
        )
        .await
        .expect("first write reaches barrier");

        assert!(matches!(
            fixture
                .service
                .delete_playlist(delete_playlist_request())
                .await,
            Err(QQMusicError::MutationInProgress)
        ));
        barrier.release.notify_one();
        let first_result = first
            .await
            .expect("first rename joins")
            .expect("first rename succeeds");
        let cached = fixture
            .service
            .rename_playlist(request)
            .await
            .expect("completed result is reused");

        assert!(cached == first_result);
        assert_eq!(
            fixture
                .transport
                .operation_count("account.playlist.rename.write")
                .await,
            1
        );
    }

    #[tokio::test]
    async fn playlist_operation_id_is_reusable_after_account_epoch_change() {
        let fixture = AccountServiceFixture::authenticated([
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            owned_playlist_detail_with_title("First rename"),
            owned_playlist_detail_with_title("Synthetic Owned Playlist"),
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
            )),
            owned_playlist_detail_with_title("Second rename"),
        ])
        .await;
        let mut first = rename_playlist_request("First rename");
        first.client_operation_id = "playlist-reused-operation".to_owned();
        fixture
            .service
            .rename_playlist(first)
            .await
            .expect("first epoch rename");
        fixture
            .auth
            .complete_confirmation(synthetic_session('b'))
            .await
            .expect("new epoch");
        let mut second = rename_playlist_request("Second rename");
        second.client_operation_id = "playlist-reused-operation".to_owned();
        fixture
            .service
            .rename_playlist(second)
            .await
            .expect("second epoch rename");

        assert_eq!(
            fixture
                .transport
                .operation_count("account.playlist.rename.write")
                .await,
            2
        );
    }

    #[tokio::test]
    async fn playlist_epoch_change_at_write_or_cache_boundaries_cancels_without_old_cache() {
        for boundary in [
            WriteBoundary::WriteClassified,
            WriteBoundary::BeforeCacheCommit,
            WriteBoundary::AfterCacheCommit,
        ] {
            let fixture = AccountServiceFixture::authenticated([
                body(include_str!(
                    "../../tests/fixtures/qqmusic/account/playlists.json"
                )),
                body(include_str!(
                    "../../tests/fixtures/qqmusic/account/playlist-mutation-success.json"
                )),
                playlists_with_unique_new_playlist(),
            ])
            .await;
            let barrier = fixture.service.set_write_barrier(boundary);
            let service = Arc::clone(&fixture.service);
            let mutation =
                tokio::spawn(
                    async move { service.create_playlist(create_playlist_request()).await },
                );
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                barrier.entered.notified(),
            )
            .await
            .expect("playlist write reaches boundary");
            fixture.auth.logout().await.expect("logout");
            barrier.release.notify_one();

            assert!(matches!(
                mutation.await.expect("playlist mutation joins"),
                Err(QQMusicError::Cancelled)
            ));
            assert!(fixture
                .storage
                .get_json::<AccountLibraryProjection>(
                    &AccountCache::projection_key(&fixture.session.account_cache_scope),
                    true,
                )
                .expect("projection lookup")
                .is_none());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn playlist_epoch_change_during_reconciliation_cancels_before_projection_commit() {
        let fixture = AccountServiceFixture::authenticated([
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlists.json"
            )),
            TestReply::Error(QQMusicError::OutcomeUnknown),
            playlists_with_unique_new_playlist(),
        ])
        .await;
        let barrier = fixture
            .service
            .set_write_barrier(WriteBoundary::ReconciliationRead);
        let service = Arc::clone(&fixture.service);
        let mutation =
            tokio::spawn(async move { service.create_playlist(create_playlist_request()).await });
        tokio::time::advance(std::time::Duration::from_millis(300)).await;
        barrier.entered.notified().await;
        fixture.auth.logout().await.expect("logout");
        barrier.release.notify_one();

        assert!(matches!(
            mutation.await.expect("playlist mutation joins"),
            Err(QQMusicError::Cancelled)
        ));
        assert!(fixture
            .storage
            .get_json::<AccountLibraryProjection>(
                &AccountCache::projection_key(&fixture.session.account_cache_scope),
                true,
            )
            .expect("projection lookup")
            .is_none());
    }

    #[tokio::test]
    async fn collected_playlist_rejects_every_owner_write_before_write_transport() {
        let collected = || {
            body(include_str!(
                "../../tests/fixtures/qqmusic/account/playlist-collected.json"
            ))
        };
        let fixture = AccountServiceFixture::authenticated([
            collected(),
            collected(),
            collected(),
            collected(),
        ])
        .await;
        let collected_id = "qqmusic:playlist:SANITIZED_PLAYLIST_COLLECTED";
        let mut rename = rename_playlist_request("Denied");
        rename.playlist_id = collected_id.to_owned();
        let mut add = playlist_track_request("playlist-add-operation");
        add.playlist_id = collected_id.to_owned();
        let mut remove = playlist_track_request("playlist-remove-operation");
        remove.playlist_id = collected_id.to_owned();
        let mut delete = delete_playlist_request();
        delete.playlist_id = collected_id.to_owned();

        assert!(matches!(
            fixture.service.rename_playlist(rename).await,
            Err(QQMusicError::AuthorizationRejected)
        ));
        assert!(matches!(
            fixture.service.add_playlist_track(add).await,
            Err(QQMusicError::AuthorizationRejected)
        ));
        assert!(matches!(
            fixture.service.remove_playlist_track(remove).await,
            Err(QQMusicError::AuthorizationRejected)
        ));
        assert!(matches!(
            fixture.service.delete_playlist(delete).await,
            Err(QQMusicError::AuthorizationRejected)
        ));
        assert_eq!(
            fixture
                .transport
                .operations
                .lock()
                .await
                .iter()
                .filter(|operation| operation.ends_with(".write"))
                .count(),
            0
        );
    }
}
