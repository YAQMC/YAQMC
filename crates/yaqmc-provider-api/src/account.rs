//! Account-facing DTOs. Serde annotations are the frozen desktop wire contract.

use crate::{Artwork, AudioQuality, PlaylistOwner, Song};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
    pub total: Option<u64>,
    pub fetched_at_ms: u64,
    pub stale: bool,
    pub auth_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistCapabilities {
    pub can_add_tracks: bool,
    pub can_remove_tracks: bool,
    pub can_rename: bool,
    pub can_delete: bool,
    pub can_reorder: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaylistOwnership {
    Owned,
    Collected,
    Favorite,
    System,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum AccountPlaylistReference {
    Owned {
        tid: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dir_id: Option<u64>,
    },
    Collected {
        tid: String,
    },
    FavoriteSongs {
        dir_id: u64,
    },
    SystemCollection {
        dir_id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tid: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collection_type: Option<String>,
    },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPlaylistSummary {
    #[serde(default = "crate::profile::default_provider_id")]
    pub provider_id: String,
    #[serde(default = "crate::profile::default_profile_id")]
    pub profile_id: String,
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
    ProviderAccount,
    LocalPlayback,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePlayHistoryItem {
    pub song: Song,
    pub played_at_ms: Option<u64>,
    pub source: RemotePlayHistorySource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningStatisticsCard {
    pub id: String,
    pub cmd: i64,
    pub title: String,
    pub subtitle: String,
    pub cover: Artwork,
    pub year: i64,
    pub track_count: u64,
    pub expandable: bool,
    pub tj_report: String,
    pub r#type: i64,
    pub url: String,
    pub singer_id: i64,
    #[serde(default)]
    pub ext: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningStatisticsRow {
    pub title: String,
    pub cards: Vec<AccountListeningStatisticsCard>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningStatisticsProfile {
    pub rows: Vec<AccountListeningStatisticsRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningStatisticsStat {
    pub cache_status: i64,
    pub cache_update_time: i64,
    pub now: i64,
    pub same_singer_id: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningStatistics {
    pub profile: AccountListeningStatisticsProfile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<AccountListeningPower>,
    /// 官方新版听歌报告 (`ListenReportSvr`), 作为听歌档案的补充.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<AccountListeningReport>,
}

/// 听歌报告主页的账号头部.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportUser {
    pub nick: String,
    pub avatar: String,
    pub persona_code: String,
    pub persona_name: String,
    pub uin: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportValuePoint {
    pub date: String,
    pub value: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportMetric {
    pub label: String,
    pub total_count: i64,
    pub value: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportMusicAge {
    pub age: f64,
    pub diff: f64,
    pub up_or_down: i64,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportMusicMood {
    pub mood: String,
    pub ratio: i64,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportListenTime {
    pub listen_time_min: i64,
    pub diff_min: i64,
    pub up_or_down: i64,
    pub title: String,
    pub duration_chart: Vec<AccountListeningReportValuePoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportTasteDiversity {
    pub score: i64,
    pub genre: AccountListeningReportMetric,
    pub language: AccountListeningReportMetric,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportStarNode {
    pub name: String,
    pub cover: Artwork,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportStarCloud {
    pub title: String,
    pub main_node: AccountListeningReportStarNode,
    pub nodes: Vec<AccountListeningReportStarNode>,
    pub music_cnt: i64,
    pub new_cnt: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportMonthSong {
    pub title: String,
    pub cover: Artwork,
    pub magic_color: String,
    pub play_cnt: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportMonthArtist {
    pub title: String,
    pub cover: Artwork,
    pub listen_time_min: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportLyricKeyword {
    pub title: String,
    pub cover: Artwork,
    pub cnt: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportPassport {
    pub title: String,
    pub cover: Artwork,
    pub has_new_unlock: bool,
    pub total_country_cnt: i64,
    pub visited_country_cnt: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportHearingHealth {
    pub title: String,
    pub health_score: i64,
    pub health_severity: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportRecentPlay {
    pub title: String,
    pub subtitle: String,
    pub cover: Artwork,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportMomentScene {
    pub title: String,
    pub subtitle: String,
    pub desc: String,
    pub cover: Artwork,
    pub date: String,
    pub tag: String,
    pub time_range: String,
    pub has_detail: bool,
    #[serde(rename = "type")]
    pub scene_type: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportTodayMoment {
    pub scenes: Vec<AccountListeningReportMomentScene>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportListenProfile {
    pub title: String,
    pub subtitle: String,
    pub cover: Artwork,
    pub sub_type: i64,
    pub scheme: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportTasteSimilarity {
    pub title: String,
    pub main_cover: Artwork,
    pub sub_cover: Artwork,
    pub similarity: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReport {
    pub user: AccountListeningReportUser,
    pub consecutive_days: i64,
    pub total_days: i64,
    pub report_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music_age: Option<AccountListeningReportMusicAge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music_mood: Option<AccountListeningReportMusicMood>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_time: Option<AccountListeningReportListenTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taste_diversity: Option<AccountListeningReportTasteDiversity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub star_cloud: Option<AccountListeningReportStarCloud>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_song: Option<AccountListeningReportMonthSong>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_artist: Option<AccountListeningReportMonthArtist>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyric_keyword: Option<AccountListeningReportLyricKeyword>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passport: Option<AccountListeningReportPassport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hearing_health: Option<AccountListeningReportHearingHealth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_play: Option<AccountListeningReportRecentPlay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub today_moment: Option<AccountListeningReportTodayMoment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_profile: Option<AccountListeningReportListenProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taste_similarity: Option<AccountListeningReportTasteSimilarity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<AccountListeningReportOverview>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportMonthCount {
    pub month: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportCard {
    pub cmd: i64,
    pub title: String,
    pub subtitle: String,
    pub cover: Artwork,
    pub tracks: Vec<Song>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportChartPoint {
    pub label: String,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportModule {
    pub title: String,
    pub subtitle: String,
    pub words: String,
    pub module_type: i64,
    pub chart: Vec<AccountListeningReportChartPoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportOverviewListenTime {
    pub active_hour: i64,
    pub listen_cnt: i64,
    pub listen_time_sec: i64,
    pub percent: i64,
    pub up_or_down: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningReportOverview {
    /// 月度听歌次数, 按 `YYYYMM` 升序.
    pub months: Vec<AccountListeningReportMonthCount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<AccountListeningReportCard>,
    pub modules: Vec<AccountListeningReportModule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_time: Option<AccountListeningReportOverviewListenTime>,
    pub day_tracks: Vec<Song>,
    pub week_tracks: Vec<Song>,
    pub month_tracks: Vec<Song>,
    pub year_tracks: Vec<Song>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningPowerEquity {
    pub e_type: i64,
    pub name: String,
    pub icon: String,
    pub scheme: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningPowerLevel {
    pub level: i64,
    pub value: i64,
    pub name: String,
    pub icon: String,
    pub current_value: i64,
    pub next_value: i64,
    pub reach_max_level: bool,
    pub is_huge_vip: bool,
    pub next_level_nums: i64,
    pub next_level_icon: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningPowerFriend {
    pub uin: String,
    pub nick: String,
    pub pic: String,
    pub play_time_seconds: i64,
    pub rank_no: i64,
    pub like_num: i64,
    pub like_status: i64,
    pub power_name: String,
    pub power_icon: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningPowerFriendRank {
    pub my_rank_no: i64,
    pub my_play_time_seconds: i64,
    pub my_like_num: i64,
    pub has_more: bool,
    pub rankno: i64,
    pub entries: Vec<AccountListeningPowerFriend>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningPower {
    /// 今日累计有效听歌时间 (秒).
    pub today_listen_time_seconds: i64,
    pub level: AccountListeningPowerLevel,
    pub medal_num: i64,
    pub nick: String,
    pub head_pic: String,
    pub equity_text: String,
    pub equities: Vec<AccountListeningPowerEquity>,
    pub is_huge_vip: bool,
    pub friend_rank: AccountListeningPowerFriendRank,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningStatisticsDetailRequest {
    pub cmd: i64,
    #[serde(default)]
    pub tj_report: String,
    #[serde(default)]
    pub ext: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListeningStatisticsDetail {
    pub title: String,
    pub subtitle: String,
    pub cover: Artwork,
    pub tracks: Vec<Song>,
    pub tj_report: String,
    pub is_show_autoplay: bool,
    pub autoplay_abt_id: String,
    pub stat: AccountListeningStatisticsStat,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntitlementTier {
    Free,
    GreenDiamond,
    MusicVip,
    SuperVip,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecondaryEntitlement {
    LuxuryGreenDiamond,
    AnnualGreenDiamond,
    AnnualLuxuryGreenDiamond,
    Star,
    AnnualStar,
    EightPlatform,
    TwelvePlatform,
    Family,
    Child,
    Trial,
    Couple,
    AdFree,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MembershipState {
    Active,
    Expired,
    Inactive,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntitlementFeature {
    Playback,
    FavoriteWrite,
    PlaylistWrite,
    Quality,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntitlementRestrictionReason {
    MembershipRequired,
    RegionRestricted,
    UpstreamRestricted,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntitlementRestriction {
    pub feature: EntitlementFeature,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<AudioQuality>,
    pub reason: EntitlementRestrictionReason,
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
#[serde(rename_all = "camelCase")]
pub struct AccountProfile {
    pub avatar_url: Option<String>,
    pub nickname: String,
    pub masked_identity: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountCapabilities {
    pub qr_login: bool,
    pub favorite_read: bool,
    pub favorite_write: bool,
    pub playlist_read: bool,
    pub playlist_write: bool,
    pub recent_history_read: bool,
}

/// Outcome of asking the provider to deliver an SMS login code.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PhoneLoginCodeStatus {
    /// The code was accepted for delivery; `attempt_id` authorizes verification.
    Sent,
    /// The provider requires a security (slider) challenge before retrying.
    CaptchaRequired,
    /// Delivery was throttled; the caller should wait before retrying.
    FrequencyLimited,
}

/// Non-secret result of an SMS code delivery request.
///
/// Phone numbers and verification codes are deliberately absent from this DTO
/// so hosts can render the result without retaining sensitive input.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneLoginCodeResult {
    pub status: PhoneLoginCodeStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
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
        /// Optional, provider-owned HTTPS authorization target for native hosts.
        /// Hosts must validate it before adapting it to an installed app's deep link.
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
    #[serde(default = "crate::profile::default_provider_id")]
    pub provider_id: String,
    #[serde(default = "crate::profile::default_profile_id")]
    pub profile_id: String,
    pub revision: u64,
    pub capabilities: AccountCapabilities,
}

impl AccountSnapshot {
    pub fn state_name(&self) -> &'static str {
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
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderErrorCode {
    Offline,
    Timeout,
    AuthenticationExpired,
    AuthorizationRejected,
    VerificationCodeInvalid,
    DeviceLimit,
    EntitlementUnavailable,
    EntitlementUnknown,
    ClientUnsupported,
    RateLimited,
    SchemaChanged,
    SongUnavailable,
    MalformedResponse,
    Unavailable,
    ProviderFailure,
    Cancelled,
    NotFound,
    InvalidRequest,
    UnsupportedOperation,
    MutationInProgress,
    StorageFailure,
    InvalidPlaylistIdentifier,
    UnsupportedAccountCollection,
}

impl ProviderErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Timeout => "timeout",
            Self::AuthenticationExpired => "authentication-expired",
            Self::AuthorizationRejected => "authorization-rejected",
            Self::VerificationCodeInvalid => "verification-code-invalid",
            Self::DeviceLimit => "device-limit",
            Self::EntitlementUnavailable => "entitlement-unavailable",
            Self::EntitlementUnknown => "entitlement-unknown",
            Self::ClientUnsupported => "client-unsupported",
            Self::RateLimited => "rate-limited",
            Self::SchemaChanged => "schema-changed",
            Self::SongUnavailable => "song-unavailable",
            Self::MalformedResponse => "malformed-response",
            Self::Unavailable => "unavailable",
            Self::ProviderFailure => "provider-failure",
            Self::Cancelled => "cancelled",
            Self::NotFound => "not-found",
            Self::InvalidRequest => "invalid-request",
            Self::UnsupportedOperation => "unsupported-operation",
            Self::MutationInProgress => "mutation-in-progress",
            Self::StorageFailure => "storage-failure",
            Self::InvalidPlaylistIdentifier => "invalid-playlist-identifier",
            Self::UnsupportedAccountCollection => "unsupported-account-collection",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MutationStatus {
    Applied,
    Rejected,
    Reconciled,
    OutcomeUnknown,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteMutationRequest {
    pub track_id: String,
    pub favorite: bool,
    pub client_operation_id: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteMutationResult {
    pub client_operation_id: String,
    pub status: MutationStatus,
    pub track_id: String,
    pub favorite: bool,
    pub error_code: Option<ProviderErrorCode>,
    pub auth_revision: u64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePlaylistRequest {
    pub title: String,
    pub client_operation_id: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePlaylistRequest {
    pub playlist_id: String,
    pub title: String,
    pub client_operation_id: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistTrackMutationRequest {
    pub playlist_id: String,
    pub track_id: String,
    pub client_operation_id: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePlaylistRequest {
    pub playlist_id: String,
    pub client_operation_id: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectPlaylistRequest {
    pub playlist_id: String,
    pub collected: bool,
    pub client_operation_id: String,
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

#[cfg(test)]
mod profile_compat_tests {
    use super::*;
    use crate::DEFAULT_PROFILE_ID;
    use serde_json::json;

    #[test]
    fn legacy_playlist_summary_and_snapshot_use_default_profile() {
        let summary: AccountPlaylistSummary = serde_json::from_value(json!({
            "id": "playlist-1",
            "reference": {"kind": "owned", "tid": "tid-1"},
            "title": "Playlist",
            "description": "",
            "owner": {"id": "owner-1", "displayName": "Owner"},
            "artwork": {
                "src": "",
                "alt": "",
                "dominantColor": ""
            },
            "ownership": "owned",
            "capabilities": {
                "canAddTracks": true,
                "canRemoveTracks": true,
                "canRename": true,
                "canDelete": true,
                "canReorder": true
            },
            "trackCount": 0,
            "updatedAtMs": null
        }))
        .expect("legacy playlist summary deserializes");
        assert_eq!(summary.provider_id, "qqmusic");
        assert_eq!(summary.profile_id, DEFAULT_PROFILE_ID);

        let snapshot: AccountSnapshot = serde_json::from_value(json!({
            "state": "guest",
            "profile": null,
            "entitlement": null,
            "revision": 1,
            "capabilities": {
                "qrLogin": true,
                "favoriteRead": true,
                "favoriteWrite": false,
                "playlistRead": true,
                "playlistWrite": false,
                "recentHistoryRead": true
            }
        }))
        .expect("legacy account snapshot deserializes");
        assert_eq!(snapshot.profile_id, DEFAULT_PROFILE_ID);
    }

    #[test]
    fn listening_statistics_wire_fields_keep_expected_camel_case_names() {
        let artwork = Artwork {
            src: String::new(),
            alt: String::new(),
            dominant_color: String::new(),
            variants: Vec::new(),
        };
        let card = AccountListeningStatisticsCard {
            id: "0:0:17".to_owned(),
            cmd: 17,
            title: String::new(),
            subtitle: String::new(),
            cover: artwork.clone(),
            year: 2025,
            track_count: 0,
            expandable: true,
            tj_report: String::new(),
            r#type: 3,
            url: String::new(),
            singer_id: 1,
            ext: None,
        };
        let card_value = serde_json::to_value(card).expect("card serializes");
        assert_eq!(card_value.get("type"), Some(&json!(3)));
        assert_eq!(card_value.get("singerId"), Some(&json!(1)));

        let detail = AccountListeningStatisticsDetail {
            title: String::new(),
            subtitle: String::new(),
            cover: artwork,
            tracks: Vec::new(),
            tj_report: String::new(),
            is_show_autoplay: true,
            autoplay_abt_id: "abt".to_owned(),
            stat: AccountListeningStatisticsStat::default(),
        };
        let detail_value = serde_json::to_value(detail).expect("detail serializes");
        assert_eq!(detail_value["isShowAutoplay"], json!(true));
        assert_eq!(detail_value["autoplayAbtId"], json!("abt"));
        assert_eq!(detail_value["stat"]["sameSingerId"], json!(0));
    }

    #[test]
    fn listening_power_wire_fields_keep_expected_camel_case_names() {
        let power = AccountListeningPower {
            today_listen_time_seconds: 5400,
            level: AccountListeningPowerLevel {
                level: 7,
                value: 30335,
                name: "S7".to_owned(),
                current_value: 22000,
                next_value: 35779,
                reach_max_level: false,
                is_huge_vip: true,
                ..Default::default()
            },
            medal_num: 34,
            equities: vec![AccountListeningPowerEquity {
                e_type: 12,
                name: "专属头像".to_owned(),
                ..Default::default()
            }],
            friend_rank: AccountListeningPowerFriendRank {
                my_rank_no: 2,
                my_play_time_seconds: 3600,
                entries: vec![AccountListeningPowerFriend {
                    uin: "10001".to_owned(),
                    nick: "Friend".to_owned(),
                    play_time_seconds: 4273,
                    rank_no: 1,
                    power_name: "S14".to_owned(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            ..Default::default()
        };
        let value = serde_json::to_value(power).expect("power serializes");
        assert_eq!(value["todayListenTimeSeconds"], json!(5400));
        assert_eq!(value["level"]["nextValue"], json!(35779));
        assert_eq!(value["level"]["reachMaxLevel"], json!(false));
        assert_eq!(value["level"]["isHugeVip"], json!(true));
        assert_eq!(value["medalNum"], json!(34));
        assert_eq!(value["equities"][0]["eType"], json!(12));
        assert_eq!(value["friendRank"]["myRankNo"], json!(2));
        assert_eq!(value["friendRank"]["myPlayTimeSeconds"], json!(3600));
        assert_eq!(
            value["friendRank"]["entries"][0]["playTimeSeconds"],
            json!(4273)
        );
        assert_eq!(value["friendRank"]["entries"][0]["rankNo"], json!(1));
        assert_eq!(value["friendRank"]["entries"][0]["powerName"], json!("S14"));
    }
}
