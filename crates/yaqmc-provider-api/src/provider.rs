//! Object-safe music-provider contracts derived from the current QQMusic service.

use crate::{
    AccountListeningStatistics, AccountListeningStatisticsDetail,
    AccountListeningStatisticsDetailRequest, AccountLoginMethodDescriptor, AccountPlaylistDetail,
    AccountPlaylistSummary, AccountSnapshot, Album, AreaFeed, Artist, ArtistCatalogKind,
    ArtistCatalogPage, AudioQualityPreference, CacheStats, CatalogProviderCapabilities,
    CatalogSearchKind, CollectPlaylistRequest, CreatePlaylistRequest, DeletePlaylistRequest,
    DiscoverFeed, FavoriteMutationRequest, FavoriteMutationResult, HomeFeed, LibrarySnapshot,
    LyricDocument, MvPlaybackSource, OAuthLoginProvider, OAuthPrepareResult, Page,
    PhoneLoginCodeResult, PlaybackSourceResolver, Playlist, PlaylistMutationResult,
    PlaylistTrackMutationRequest, ProviderResult, ProviderStatus, RemotePlayHistoryItem,
    RenamePlaylistRequest, SearchResult, ShareTarget, Song,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RecommendationKind {
    Guess,
    Radar,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationSeed {
    pub track_id: String,
    pub numeric_id: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationRequest {
    pub kind: RecommendationKind,
    pub limit: u32,
    pub cursor: Option<String>,
    pub seeds: Vec<RecommendationSeed>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationBatch {
    pub songs: Vec<Song>,
    pub next_cursor: Option<String>,
    pub ended: bool,
}

#[async_trait]
pub trait ProviderAccount: Send + Sync {
    /// Monotonic identity generation. Login attempts, account switches, logout,
    /// and credential replacement advance it; passive snapshot revisions do not.
    fn account_generation(&self) -> u64;
    async fn account_snapshot(&self) -> AccountSnapshot;
    /// Revalidate remote profile and entitlement data when supported. Providers
    /// without a remote refresh operation keep their current snapshot.
    async fn refresh_account(&self) -> ProviderResult<AccountSnapshot> {
        Ok(self.account_snapshot().await)
    }
    async fn favorite_songs(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> ProviderResult<Page<Song>>;
    async fn account_playlists(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> ProviderResult<Page<AccountPlaylistSummary>>;
    async fn account_playlist_tracks(
        &self,
        playlist: AccountPlaylistSummary,
        cursor: Option<String>,
        limit: u32,
    ) -> ProviderResult<AccountPlaylistDetail>;
    async fn account_recently_played(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> ProviderResult<Page<RemotePlayHistoryItem>>;
    async fn listening_statistics(&self) -> ProviderResult<AccountListeningStatistics> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".to_owned(),
            message: "this provider does not support official listening statistics".to_owned(),
            retryable: false,
        })
    }
    async fn listening_statistics_detail(
        &self,
        _request: AccountListeningStatisticsDetailRequest,
    ) -> ProviderResult<AccountListeningStatisticsDetail> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".to_owned(),
            message: "this provider does not support official listening statistics".to_owned(),
            retryable: false,
        })
    }
    async fn set_favorite(
        &self,
        request: FavoriteMutationRequest,
    ) -> ProviderResult<FavoriteMutationResult>;
    async fn create_playlist(
        &self,
        request: CreatePlaylistRequest,
    ) -> ProviderResult<PlaylistMutationResult>;
    async fn rename_playlist(
        &self,
        request: RenamePlaylistRequest,
    ) -> ProviderResult<PlaylistMutationResult>;
    async fn add_playlist_track(
        &self,
        request: PlaylistTrackMutationRequest,
    ) -> ProviderResult<PlaylistMutationResult>;
    async fn remove_playlist_track(
        &self,
        request: PlaylistTrackMutationRequest,
    ) -> ProviderResult<PlaylistMutationResult>;
    async fn delete_playlist(
        &self,
        request: DeletePlaylistRequest,
    ) -> ProviderResult<PlaylistMutationResult>;
    async fn set_playlist_collected(
        &self,
        request: CollectPlaylistRequest,
    ) -> ProviderResult<PlaylistMutationResult>;

    async fn start_qr_login(&self) -> ProviderResult<AccountSnapshot>;
    async fn start_mobile_login(&self) -> ProviderResult<AccountSnapshot> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".to_owned(),
            message: "this provider does not support native mobile login".to_owned(),
            retryable: false,
        })
    }
    /// Send an SMS verification code for an unencrypted phone number.
    ///
    /// A successful `Sent` result carries the opaque attempt id that must be
    /// passed to [`ProviderAccount::complete_phone_login`].
    async fn send_phone_login_code(
        &self,
        _phone: String,
        _country_code: u32,
    ) -> ProviderResult<PhoneLoginCodeResult> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".to_owned(),
            message: "this provider does not support phone login".to_owned(),
            retryable: false,
        })
    }
    /// Exchange an SMS verification code for the provider's authenticated account.
    async fn complete_phone_login(
        &self,
        _attempt_id: &str,
        _auth_code: String,
    ) -> ProviderResult<AccountSnapshot> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".to_owned(),
            message: "this provider does not support phone login".to_owned(),
            retryable: false,
        })
    }
    async fn prepare_oauth_login(
        &self,
        provider: OAuthLoginProvider,
    ) -> ProviderResult<OAuthPrepareResult>;
    async fn complete_oauth_login(
        &self,
        attempt_id: &str,
        callback_url: reqwest::Url,
    ) -> ProviderResult<AccountSnapshot>;
    async fn complete_browser_session_login(
        &self,
        _attempt_id: &str,
        _callback_url: reqwest::Url,
        _cookies: Vec<crate::BrowserSessionCookie>,
    ) -> ProviderResult<AccountSnapshot> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".to_owned(),
            message: "this provider does not support browser session login".to_owned(),
            retryable: false,
        })
    }
    async fn cancel_oauth_login(&self, attempt_id: &str) -> ProviderResult<AccountSnapshot>;
    async fn heartbeat_qr_login(
        &self,
        attempt_id: String,
        owner_lease_id: String,
    ) -> ProviderResult<AccountSnapshot>;
    async fn is_oauth_login(&self, attempt_id: &str) -> bool;
    async fn cancel_qr_login(&self, attempt_id: String) -> ProviderResult<AccountSnapshot>;
    async fn refresh_qr_login(&self, attempt_id: Option<String>)
        -> ProviderResult<AccountSnapshot>;
    async fn restore_session(&self);
    async fn sign_out(&self) -> ProviderResult<AccountSnapshot>;
}

/// Provider-neutral catalog capability exposed by the compatibility façade.
///
/// Method names are intentionally capability-prefixed while the monolithic
/// [`MusicProvider`] remains public, avoiding ambiguous method resolution for
/// existing consumers during the incremental migration.
#[async_trait]
pub trait CatalogProvider: Send + Sync {
    fn catalog_capabilities(&self) -> CatalogProviderCapabilities;
    async fn catalog_status(&self) -> ProviderStatus;
    async fn catalog_search(
        &self,
        query: String,
        kind: CatalogSearchKind,
        page: u32,
        limit: u32,
    ) -> ProviderResult<SearchResult>;
    async fn catalog_song(&self, id: String) -> ProviderResult<Song>;
    async fn catalog_album(&self, id: String) -> ProviderResult<Album>;
    async fn catalog_artist(&self, id: String) -> ProviderResult<Artist>;
    async fn catalog_artist_page(
        &self,
        id: String,
        kind: ArtistCatalogKind,
        page: u32,
        limit: u32,
    ) -> ProviderResult<ArtistCatalogPage>;
    async fn catalog_playlist(&self, id: String) -> ProviderResult<Playlist>;
    async fn catalog_home(&self, refresh: bool) -> ProviderResult<HomeFeed>;
    async fn catalog_discover(&self, refresh: bool) -> ProviderResult<DiscoverFeed>;
    async fn catalog_area(&self, enc_area: String) -> ProviderResult<AreaFeed>;
    fn catalog_library(&self) -> LibrarySnapshot;
    async fn catalog_artwork_data_uri(&self, url: String) -> ProviderResult<String>;
    fn catalog_cache_stats(&self) -> ProviderResult<CacheStats>;
    fn catalog_clear_cache(&self) -> ProviderResult<CacheStats>;
    async fn catalog_remember_songs(&self, songs: &[Song]);
}

/// Playback-source capability. Sensitive URLs and headers remain behind this
/// Core-side trait object and never cross into the renderer.
#[async_trait]
pub trait PlaybackSourceProvider: PlaybackSourceResolver + Send + Sync {
    fn playback_media_http_client(&self) -> reqwest::Client;
    async fn playback_set_preferred_quality(
        &self,
        quality: AudioQualityPreference,
    ) -> ProviderResult<ProviderStatus>;
    async fn playback_set_current_quality(
        &self,
        track_id: String,
        quality: AudioQualityPreference,
    ) -> ProviderResult<()>;
}

#[async_trait]
pub trait RecommendationProvider: Send + Sync {
    async fn recommendation_next(
        &self,
        request: RecommendationRequest,
    ) -> ProviderResult<RecommendationBatch>;
}

#[async_trait]
pub trait LyricsProvider: Send + Sync {
    async fn lyrics_for_song(&self, song_id: String) -> ProviderResult<Option<LyricDocument>>;
}

#[async_trait]
pub trait ShareProvider: Send + Sync {
    async fn share_song(&self, id: String) -> ProviderResult<ShareTarget>;
}

/// Optional account capability. It deliberately wraps the existing account
/// contract so catalog-only providers do not have to implement login or
/// mutation methods.
#[async_trait]
pub trait AccountProvider: Send + Sync {
    fn provider_account(&self) -> &dyn ProviderAccount;
    async fn account_login_methods(&self) -> ProviderResult<Vec<AccountLoginMethodDescriptor>>;
    async fn account_prepare_login(&self, method_id: &str) -> ProviderResult<OAuthPrepareResult>;
}

#[async_trait]
pub trait MusicProvider: PlaybackSourceResolver + ProviderAccount + Send + Sync {
    /// Stable runtime ID. The registry validates and owns a copy, so providers
    /// loaded from configuration or plugins do not require leaked static data.
    fn id(&self) -> &str;
    /// Validated local identity of this provider instance. Legacy providers
    /// remain attached to the compatibility `default` profile.
    fn profile_key(&self) -> crate::ProviderProfileKey {
        crate::ProviderProfileKey {
            provider_id: self.id().to_owned(),
            profile_id: crate::DEFAULT_PROFILE_ID.to_owned(),
        }
    }
    fn display_name(&self) -> &str {
        self.id()
    }
    fn account(&self) -> &dyn ProviderAccount;
    /// Optional read-only comments capability for retained built-in providers.
    fn comments_provider(&self) -> Option<&dyn crate::CommentsProvider> {
        None
    }
    /// Optional read-only time-windowed danmaku capability for retained built-in providers.
    fn danmaku_provider(&self) -> Option<&dyn crate::DanmakuProvider> {
        None
    }
    /// Whether the provider implements the optional music-video playback contract.
    fn supports_music_videos(&self) -> bool {
        false
    }
    async fn remote_playback(&self) -> ProviderResult<Option<crate::RemotePlaybackSnapshot>> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".into(),
            message: "remote playback is unsupported".into(),
            retryable: false,
        })
    }
    /// Publish one explicit transition. Success means a report receipt, never a remote pause.
    async fn report_remote_playback(&self, _report: &crate::PlaybackReport) -> ProviderResult<()> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".into(),
            message: "remote playback is unsupported".into(),
            retryable: false,
        })
    }
    /// Report one track's listened duration. Hosts gate this behind an opt-in
    /// setting; the provider must not send anything on its own.
    async fn report_play_duration(
        &self,
        _report: &crate::PlayDurationReport,
    ) -> ProviderResult<()> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".into(),
            message: "listening duration reporting is unsupported".into(),
            retryable: false,
        })
    }
    fn media_http_client(&self) -> reqwest::Client;
    fn capabilities(&self) -> CatalogProviderCapabilities;
    async fn status(&self) -> ProviderStatus;
    async fn set_preferred_quality(
        &self,
        quality: AudioQualityPreference,
    ) -> ProviderResult<ProviderStatus>;
    async fn set_current_quality(
        &self,
        track_id: String,
        quality: AudioQualityPreference,
    ) -> ProviderResult<()>;
    async fn search(
        &self,
        query: String,
        kind: CatalogSearchKind,
        page: u32,
        limit: u32,
    ) -> ProviderResult<SearchResult>;
    async fn song(&self, id: String) -> ProviderResult<Song>;
    async fn music_video(&self, _id: String) -> ProviderResult<MvPlaybackSource> {
        Err(crate::ProviderCommandError {
            code: "unsupported-operation".to_owned(),
            message: "this provider does not support music videos".to_owned(),
            retryable: false,
        })
    }
    async fn album(&self, id: String) -> ProviderResult<Album>;
    async fn artist(&self, id: String) -> ProviderResult<Artist>;
    async fn artist_catalog(
        &self,
        id: String,
        kind: ArtistCatalogKind,
        page: u32,
        limit: u32,
    ) -> ProviderResult<ArtistCatalogPage>;
    async fn playlist(&self, id: String) -> ProviderResult<Playlist>;
    async fn home(&self, refresh: bool) -> ProviderResult<HomeFeed>;
    async fn discover(&self, refresh: bool) -> ProviderResult<DiscoverFeed>;
    async fn area(&self, enc_area: String) -> ProviderResult<AreaFeed>;
    fn library(&self) -> LibrarySnapshot;
    async fn lyrics(&self, song_id: String) -> ProviderResult<Option<LyricDocument>>;
    async fn recommendation_next(
        &self,
        request: RecommendationRequest,
    ) -> ProviderResult<RecommendationBatch>;
    async fn share_song(&self, id: String) -> ProviderResult<ShareTarget>;
    async fn artwork_data_uri(&self, url: String) -> ProviderResult<String>;
    fn cache_stats(&self) -> ProviderResult<CacheStats>;
    fn clear_cache(&self) -> ProviderResult<CacheStats>;
    async fn remember_songs(&self, songs: &[Song]);
}
