//! P14-A adapter from the retained in-tree implementation to provider-api.

use crate::qqmusic::{self, QQMusicError, QQMusicService};
use async_trait::async_trait;
use yaqmc_provider_api as api;
use yaqmc_provider_api::ProviderScopedOutput;

mod account;

fn provider_error(error: QQMusicError) -> api::ProviderCommandError {
    api::ProviderCommandError {
        code: error.code().to_owned(),
        message: error.to_string(),
        retryable: error.retryable(),
    }
}

fn scoped_song(
    mut song: api::Song,
    profile: &api::ProviderProfileKey,
) -> api::ProviderResult<api::Song> {
    let Some(reference) = &mut song.provider else {
        return Ok(song);
    };
    if reference.provider_id == profile.provider_id
        && reference.profile_id == api::DEFAULT_PROFILE_ID
    {
        reference.profile_id.clone_from(&profile.profile_id);
    }
    song.validate_profile_scope(profile)
}

fn scope_tracks(
    tracks: &mut Vec<api::Song>,
    profile: &api::ProviderProfileKey,
) -> api::ProviderResult<()> {
    *tracks = std::mem::take(tracks)
        .into_iter()
        .map(|song| scoped_song(song, profile))
        .collect::<api::ProviderResult<_>>()?;
    Ok(())
}

fn scope_home(
    feed: &mut api::HomeFeed,
    profile: &api::ProviderProfileKey,
) -> api::ProviderResult<()> {
    scope_tracks(&mut feed.featured.album.tracks, profile)?;
    for item in &mut feed.recently_played {
        scope_tracks(
            match item {
                api::MediaCollection::Album(album) => &mut album.tracks,
                api::MediaCollection::Playlist(playlist) => &mut playlist.tracks,
            },
            profile,
        )?;
    }
    for playlist in feed
        .made_for_you
        .iter_mut()
        .chain(&mut feed.guess_songlist)
        .chain(&mut feed.recommended_songlists)
        .chain(&mut feed.daily_songlist)
        .chain(&mut feed.new_song_songlist)
    {
        scope_tracks(&mut playlist.tracks, profile)?;
    }
    for album in &mut feed.new_releases {
        scope_tracks(&mut album.tracks, profile)?;
    }
    scope_tracks(&mut feed.radar_songs, profile)
}

fn map_page<Source, Target>(
    page: api::Page<Source>,
    map_item: impl FnMut(Source) -> api::ProviderResult<Target>,
) -> api::ProviderResult<api::Page<Target>> {
    Ok(api::Page {
        items: page
            .items
            .into_iter()
            .map(map_item)
            .collect::<api::ProviderResult<_>>()?,
        next_cursor: page.next_cursor,
        total: page.total,
        fetched_at_ms: page.fetched_at_ms,
        stale: page.stale,
        auth_revision: page.auth_revision,
    })
}

fn map_recommendation_songs(
    songs: Vec<api::Song>,
    profile: &api::ProviderProfileKey,
) -> api::ProviderResult<Vec<api::Song>> {
    let invalid = || {
        api::ProviderCommandError::invalid_request(
            "recommendation returned a foreign provider profile",
        )
    };
    songs
        .into_iter()
        .map(|song| {
            if song.provider.is_none() {
                return Err(invalid());
            }
            scoped_song(song, profile).map_err(|_| invalid())
        })
        .collect()
}

impl qqmusic::ProviderStatus {
    fn into_scoped(self, profile: &api::ProviderProfileKey) -> api::ProviderStatus {
        api::ProviderStatus {
            provider_id: self.provider_id,
            profile_id: profile.profile_id.clone(),
            display_name: self.display_name,
            connection: self.connection,
            message: self.message,
            preferred_quality: self.preferred_quality,
            capabilities: self.capabilities,
        }
    }
}

fn local_oauth_provider(provider: api::OAuthLoginProvider) -> qqmusic::OAuthLoginProvider {
    match provider {
        api::OAuthLoginProvider::Qq => qqmusic::OAuthLoginProvider::Qq,
        api::OAuthLoginProvider::Wechat => qqmusic::OAuthLoginProvider::Wechat,
    }
}

fn share_target_for_song(
    song: api::Song,
    profile_id: &str,
) -> api::ProviderResult<api::ShareTarget> {
    let entity_id = song.id.trim();
    let title = song.title.trim();
    if entity_id.is_empty() || entity_id.len() > 256 || title.is_empty() {
        return Err(api::ProviderCommandError::invalid_request(
            "the song cannot be shared",
        ));
    }
    let provider = song
        .provider
        .as_ref()
        .filter(|provider| provider.provider_id == "qqmusic");
    if let Some(provider) = provider {
        let input_profile = api::ProviderProfileKey::new("qqmusic", &provider.profile_id)
            .map_err(|_| api::ProviderCommandError::invalid_request("song profile is invalid"))?;
        if input_profile.profile_id != api::DEFAULT_PROFILE_ID
            && input_profile.profile_id != profile_id
        {
            return Err(api::ProviderCommandError::invalid_request(
                "song belongs to a different QQ Music profile",
            ));
        }
    }
    let canonical_https_url =
        provider.and_then(|provider| qqmusic_api::canonical_song_url(&provider.track_id));
    Ok(api::ShareTarget {
        provider_id: "qqmusic".to_owned(),
        profile_id: profile_id.to_owned(),
        entity_kind: api::ShareEntityKind::Song,
        entity_id: entity_id.to_owned(),
        title: title.to_owned(),
        artists: song
            .artists
            .into_iter()
            .map(|artist| artist.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect(),
        album: (!song.album.title.trim().is_empty()).then(|| song.album.title.trim().to_owned()),
        canonical_https_url,
    })
}

#[async_trait]
impl api::ProviderAccount for QQMusicService {
    fn account_generation(&self) -> u64 {
        QQMusicService::account_generation(self)
    }

    async fn account_snapshot(&self) -> api::AccountSnapshot {
        QQMusicService::account_snapshot(self)
            .await
            .into_scoped(self.profile_key())
    }

    async fn refresh_account(&self) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::refresh_account(self)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn favorite_songs(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> api::ProviderResult<api::Page<api::Song>> {
        let value = QQMusicService::favorite_songs(self, cursor, limit)
            .await
            .map_err(provider_error)?;
        map_page(value, |song| scoped_song(song, self.profile_key()))
    }

    async fn account_playlists(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> api::ProviderResult<api::Page<api::AccountPlaylistSummary>> {
        let value = QQMusicService::account_playlists(self, cursor, limit)
            .await
            .map_err(provider_error)?;
        map_page(value, |playlist| {
            Ok(playlist.into_scoped(self.profile_key()))
        })
    }

    async fn account_playlist_tracks(
        &self,
        playlist: api::AccountPlaylistSummary,
        cursor: Option<String>,
        limit: u32,
    ) -> api::ProviderResult<api::AccountPlaylistDetail> {
        let playlist = playlist.into();
        let value = QQMusicService::account_playlist_tracks(self, playlist, cursor, limit)
            .await
            .map_err(provider_error)?;
        Ok(api::AccountPlaylistDetail {
            summary: value.summary.into_scoped(self.profile_key()),
            tracks: map_page(value.tracks, |song| scoped_song(song, self.profile_key()))?,
        })
    }

    async fn account_recently_played(
        &self,
        cursor: Option<String>,
        limit: u32,
    ) -> api::ProviderResult<api::Page<api::RemotePlayHistoryItem>> {
        let value = QQMusicService::account_recently_played(self, cursor, limit)
            .await
            .map_err(provider_error)?;
        map_page(value, |item| item.into_scoped(self.profile_key()))
    }

    async fn listening_statistics(&self) -> api::ProviderResult<api::AccountListeningStatistics> {
        let mut value = QQMusicService::listening_statistics(self)
            .await
            .map_err(provider_error)?;
        if let Some(overview) = value
            .report
            .as_mut()
            .and_then(|report| report.overview.as_mut())
        {
            let profile = self.profile_key();
            if let Some(card) = overview.card.as_mut() {
                scope_tracks(&mut card.tracks, profile)?;
            }
            scope_tracks(&mut overview.day_tracks, profile)?;
            scope_tracks(&mut overview.week_tracks, profile)?;
            scope_tracks(&mut overview.month_tracks, profile)?;
            scope_tracks(&mut overview.year_tracks, profile)?;
        }
        Ok(value)
    }

    async fn listening_statistics_detail(
        &self,
        request: api::AccountListeningStatisticsDetailRequest,
    ) -> api::ProviderResult<api::AccountListeningStatisticsDetail> {
        let mut value = QQMusicService::listening_statistics_detail(self, request)
            .await
            .map_err(provider_error)?;
        scope_tracks(&mut value.tracks, self.profile_key())?;
        Ok(value)
    }

    async fn set_favorite(
        &self,
        request: api::FavoriteMutationRequest,
    ) -> api::ProviderResult<api::FavoriteMutationResult> {
        QQMusicService::set_favorite(self, request)
            .await
            .map_err(provider_error)
    }

    async fn create_playlist(
        &self,
        request: api::CreatePlaylistRequest,
    ) -> api::ProviderResult<api::PlaylistMutationResult> {
        let value = QQMusicService::create_playlist(self, request)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn rename_playlist(
        &self,
        request: api::RenamePlaylistRequest,
    ) -> api::ProviderResult<api::PlaylistMutationResult> {
        let value = QQMusicService::rename_playlist(self, request)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn add_playlist_track(
        &self,
        request: api::PlaylistTrackMutationRequest,
    ) -> api::ProviderResult<api::PlaylistMutationResult> {
        let value = QQMusicService::add_playlist_track(self, request)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn remove_playlist_track(
        &self,
        request: api::PlaylistTrackMutationRequest,
    ) -> api::ProviderResult<api::PlaylistMutationResult> {
        let value = QQMusicService::remove_playlist_track(self, request)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn delete_playlist(
        &self,
        request: api::DeletePlaylistRequest,
    ) -> api::ProviderResult<api::PlaylistMutationResult> {
        let value = QQMusicService::delete_playlist(self, request)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn set_playlist_collected(
        &self,
        request: api::CollectPlaylistRequest,
    ) -> api::ProviderResult<api::PlaylistMutationResult> {
        let value = QQMusicService::set_playlist_collected(self, request)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn start_qr_login(&self) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::start_qr_login(self)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn start_mobile_login(&self) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::start_mobile_login(self)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn send_phone_login_code(
        &self,
        phone: String,
        country_code: u32,
    ) -> api::ProviderResult<api::PhoneLoginCodeResult> {
        QQMusicService::send_phone_login_code(self, phone, country_code)
            .await
            .map_err(provider_error)
    }

    async fn complete_phone_login(
        &self,
        attempt_id: &str,
        auth_code: String,
    ) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::complete_phone_login(self, attempt_id, auth_code)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn prepare_oauth_login(
        &self,
        provider: api::OAuthLoginProvider,
    ) -> api::ProviderResult<api::OAuthPrepareResult> {
        let local_provider = local_oauth_provider(provider);
        let launch = QQMusicService::start_oauth_login(self, local_provider)
            .await
            .map_err(provider_error)?;
        let result = qqmusic::OAuthPrepareResult::from_launch(local_provider, launch);
        Ok(api::OAuthPrepareResult {
            browser_session: None,
            attempt_id: result.attempt_id,
            url: result.url,
            mobile_url: result.mobile_url,
            navigation_allowlist: result.navigation_allowlist,
            external_navigation_rules: result
                .external_navigation_rules
                .into_iter()
                .map(|rule| api::OAuthExternalNavigationRule {
                    scheme: rule.scheme,
                    host: rule.host,
                    path: rule.path,
                    android_packages: rule.android_packages,
                })
                .collect(),
            callback_matcher: api::OAuthCallbackMatcher {
                url_prefix: result.callback_matcher.url_prefix,
            },
            snapshot: result.snapshot.into_scoped(self.profile_key()),
        })
    }

    async fn complete_oauth_login(
        &self,
        attempt_id: &str,
        callback_url: reqwest::Url,
    ) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::complete_oauth_login_callback(self, attempt_id, callback_url)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn cancel_oauth_login(
        &self,
        attempt_id: &str,
    ) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::cancel_oauth_login(self, attempt_id)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn heartbeat_qr_login(
        &self,
        attempt_id: String,
        owner_lease_id: String,
    ) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::heartbeat_qr_login(self, attempt_id, owner_lease_id)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn is_oauth_login(&self, attempt_id: &str) -> bool {
        QQMusicService::is_oauth_login(self, attempt_id).await
    }

    async fn cancel_qr_login(
        &self,
        attempt_id: String,
    ) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::cancel_qr_login(self, attempt_id)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn refresh_qr_login(
        &self,
        attempt_id: Option<String>,
    ) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::refresh_qr_login(self, attempt_id)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn restore_session(&self) {
        QQMusicService::restore_session(self).await;
    }

    async fn sign_out(&self) -> api::ProviderResult<api::AccountSnapshot> {
        let value = QQMusicService::sign_out(self)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }
}

#[async_trait]
impl api::MusicProvider for QQMusicService {
    async fn remote_playback(&self) -> api::ProviderResult<Option<api::RemotePlaybackSnapshot>> {
        let remote = self
            .remote_playback_snapshot()
            .await
            .map_err(provider_error)?;
        remote
            .map(|mut remote| {
                scope_tracks(&mut remote.tracks, self.profile_key())?;
                Ok(remote)
            })
            .transpose()
    }

    async fn report_remote_playback(
        &self,
        report: &api::PlaybackReport,
    ) -> api::ProviderResult<()> {
        self.publish_remote_playback(report)
            .await
            .map_err(provider_error)
    }
    async fn report_play_duration(
        &self,
        report: &api::PlayDurationReport,
    ) -> api::ProviderResult<()> {
        self.publish_play_duration_report(report)
            .await
            .map_err(provider_error)
    }
    fn comments_provider(&self) -> Option<&dyn api::CommentsProvider> {
        Some(self)
    }
    fn danmaku_provider(&self) -> Option<&dyn api::DanmakuProvider> {
        Some(self)
    }
    fn supports_music_videos(&self) -> bool {
        true
    }
    fn id(&self) -> &str {
        "qqmusic"
    }

    fn profile_key(&self) -> api::ProviderProfileKey {
        self.profile_key().clone()
    }

    fn display_name(&self) -> &str {
        "QQ Music"
    }

    fn account(&self) -> &dyn api::ProviderAccount {
        self
    }

    fn media_http_client(&self) -> reqwest::Client {
        QQMusicService::http_client(self)
    }

    fn capabilities(&self) -> api::CatalogProviderCapabilities {
        QQMusicService::capabilities(self)
    }

    async fn status(&self) -> api::ProviderStatus {
        QQMusicService::status(self)
            .await
            .into_scoped(self.profile_key())
    }

    async fn set_preferred_quality(
        &self,
        quality: api::AudioQualityPreference,
    ) -> api::ProviderResult<api::ProviderStatus> {
        let value = QQMusicService::set_preferred_quality(self, quality)
            .await
            .map_err(provider_error)?;
        Ok(value.into_scoped(self.profile_key()))
    }

    async fn set_current_quality(
        &self,
        track_id: String,
        quality: api::AudioQualityPreference,
    ) -> api::ProviderResult<()> {
        QQMusicService::set_current_quality(self, track_id, quality)
            .await
            .map_err(provider_error)
    }

    async fn search(
        &self,
        query: String,
        kind: api::CatalogSearchKind,
        page: u32,
        limit: u32,
    ) -> api::ProviderResult<api::SearchResult> {
        let mut value = QQMusicService::search(self, query, kind, page, limit)
            .await
            .map_err(provider_error)?;
        if let api::SearchResult::Song { items, .. } = &mut value {
            scope_tracks(items, self.profile_key())?;
        }
        Ok(value)
    }

    async fn song(&self, id: String) -> api::ProviderResult<api::Song> {
        let value = QQMusicService::song(self, id)
            .await
            .map_err(provider_error)?;
        scoped_song(value, self.profile_key())
    }

    async fn music_video(&self, id: String) -> api::ProviderResult<api::MvPlaybackSource> {
        QQMusicService::music_video(self, id)
            .await
            .map_err(provider_error)
    }

    async fn album(&self, id: String) -> api::ProviderResult<api::Album> {
        let mut value = QQMusicService::album(self, id)
            .await
            .map_err(provider_error)?;
        scope_tracks(&mut value.tracks, self.profile_key())?;
        Ok(value)
    }

    async fn artist(&self, id: String) -> api::ProviderResult<api::Artist> {
        let mut value = QQMusicService::artist(self, id)
            .await
            .map_err(provider_error)?;
        scope_tracks(&mut value.top_songs, self.profile_key())?;
        Ok(value)
    }

    async fn artist_catalog(
        &self,
        id: String,
        kind: api::ArtistCatalogKind,
        page: u32,
        limit: u32,
    ) -> api::ProviderResult<api::ArtistCatalogPage> {
        let mut value = QQMusicService::artist_catalog(self, id, kind, page, limit)
            .await
            .map_err(provider_error)?;
        if let api::ArtistCatalogPage::Song { items, .. } = &mut value {
            scope_tracks(items, self.profile_key())?;
        }
        Ok(value)
    }

    async fn playlist(&self, id: String) -> api::ProviderResult<api::Playlist> {
        let mut value = QQMusicService::playlist(self, id)
            .await
            .map_err(provider_error)?;
        scope_tracks(&mut value.tracks, self.profile_key())?;
        Ok(value)
    }

    async fn home(&self, refresh: bool) -> api::ProviderResult<api::HomeFeed> {
        let mut value = QQMusicService::home(self, refresh)
            .await
            .map_err(provider_error)?;
        scope_home(&mut value, self.profile_key())?;
        Ok(value)
    }

    async fn discover(&self, refresh: bool) -> api::ProviderResult<api::DiscoverFeed> {
        let mut value = QQMusicService::discover(self, refresh)
            .await
            .map_err(provider_error)?;
        for playlist in value
            .charts
            .iter_mut()
            .chain(&mut value.new_songs)
            .chain(&mut value.popular_songlists)
        {
            scope_tracks(&mut playlist.tracks, self.profile_key())?;
        }
        for album in &mut value.new_albums {
            scope_tracks(&mut album.tracks, self.profile_key())?;
        }
        Ok(value)
    }

    async fn area(&self, enc_area: String) -> api::ProviderResult<api::AreaFeed> {
        let mut value = QQMusicService::area(self, enc_area)
            .await
            .map_err(provider_error)?;
        for playlist in value.songlists.iter_mut().chain(&mut value.playlists) {
            scope_tracks(&mut playlist.tracks, self.profile_key())?;
        }
        Ok(value)
    }

    fn library(&self) -> api::LibrarySnapshot {
        QQMusicService::library(self)
    }

    async fn lyrics(&self, song_id: String) -> api::ProviderResult<Option<api::LyricDocument>> {
        QQMusicService::lyrics(self, song_id)
            .await
            .map_err(provider_error)
    }

    async fn recommendation_next(
        &self,
        request: api::RecommendationRequest,
    ) -> api::ProviderResult<api::RecommendationBatch> {
        let limit = request.limit.clamp(1, 30);
        let cursor = request
            .cursor
            .as_deref()
            .unwrap_or(match request.kind {
                api::RecommendationKind::Guess => "0",
                api::RecommendationKind::Radar => "1",
            })
            .parse::<u32>()
            .map_err(|_| {
                api::ProviderCommandError::invalid_request("recommendation cursor is invalid")
            })?;
        let seed_ids = request
            .seeds
            .iter()
            .filter_map(|seed| seed.numeric_id)
            .collect::<Vec<_>>();
        let songs = match request.kind {
            api::RecommendationKind::Guess => {
                QQMusicService::guess_recommendation_page(self, limit, cursor, &seed_ids).await
            }
            api::RecommendationKind::Radar => {
                if seed_ids.is_empty() {
                    return Err(api::ProviderCommandError::invalid_request(
                        "radar recommendations require a numeric entrance track",
                    ));
                }
                QQMusicService::radar_next_with_context(self, cursor.max(1), limit, &seed_ids).await
            }
        }
        .map_err(provider_error)?;
        let songs = map_recommendation_songs(songs, self.profile_key())?;
        let next_cursor = match request.kind {
            api::RecommendationKind::Guess => cursor.saturating_add(songs.len() as u32),
            api::RecommendationKind::Radar => cursor.max(1).saturating_add(1),
        };
        Ok(api::RecommendationBatch {
            songs,
            next_cursor: Some(next_cursor.to_string()),
            ended: false,
        })
    }

    async fn share_song(&self, id: String) -> api::ProviderResult<api::ShareTarget> {
        let song = QQMusicService::song(self, id)
            .await
            .map_err(provider_error)?;
        share_target_for_song(song, &self.profile_key().profile_id)
    }

    async fn artwork_data_uri(&self, url: String) -> api::ProviderResult<String> {
        QQMusicService::artwork_data_uri(self, url)
            .await
            .map_err(provider_error)
    }

    fn cache_stats(&self) -> api::ProviderResult<api::CacheStats> {
        QQMusicService::cache_stats(self).map_err(provider_error)
    }

    fn clear_cache(&self) -> api::ProviderResult<api::CacheStats> {
        QQMusicService::clear_cache(self).map_err(provider_error)
    }

    async fn remember_songs(&self, songs: &[api::Song]) {
        QQMusicService::remember_songs(self, songs).await;
    }
}

#[async_trait]
impl api::CommentsProvider for QQMusicService {
    async fn song_comments(
        &self,
        request: api::SongCommentsRequest,
    ) -> api::ProviderResult<api::SongCommentsPage> {
        request.validate()?;
        QQMusicService::song_comments(self, request)
            .await
            .map_err(provider_error)?
            .bounded()
    }

    async fn song_comments_with_cancellation(
        &self,
        request: api::SongCommentsRequest,
        cancellation: tokio_util::sync::CancellationToken,
    ) -> api::ProviderResult<api::SongCommentsPage> {
        QQMusicService::song_comments_with_cancellation(self, request, cancellation)
            .await
            .map_err(provider_error)?
            .bounded()
    }

    async fn create_song_comment(
        &self,
        request: api::CreateSongCommentRequest,
    ) -> api::ProviderResult<api::CreatedSongComment> {
        QQMusicService::create_song_comment(self, request)
            .await
            .map_err(provider_error)
    }

    async fn set_song_comment_liked(
        &self,
        request: api::SetSongCommentLikedRequest,
    ) -> api::ProviderResult<api::SongCommentLikeState> {
        QQMusicService::set_song_comment_liked(self, request)
            .await
            .map_err(provider_error)
    }
}

#[async_trait]
impl api::DanmakuProvider for QQMusicService {
    async fn song_danmaku(
        &self,
        request: api::SongDanmakuRequest,
    ) -> api::ProviderResult<api::SongDanmakuWindow> {
        request.validate()?;
        QQMusicService::song_danmaku(self, request)
            .await
            .map_err(provider_error)?
            .bounded()
    }

    async fn song_danmaku_with_cancellation(
        &self,
        request: api::SongDanmakuRequest,
        cancellation: tokio_util::sync::CancellationToken,
    ) -> api::ProviderResult<api::SongDanmakuWindow> {
        QQMusicService::song_danmaku_with_cancellation(self, request, cancellation)
            .await
            .map_err(provider_error)?
            .bounded()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(track_id: &str) -> api::Song {
        api::Song {
            id: "qqmusic:track:001X3HEN1oK0Jr".to_owned(),
            title: "Quiet Light".to_owned(),
            subtitle: None,
            is_original: false,
            artists: vec![api::ArtistSummary {
                id: "qqmusic:artist:test".to_owned(),
                name: "Mira Vale".to_owned(),
            }],
            album: api::AlbumSummary {
                id: "qqmusic:album:test".to_owned(),
                title: "Paper Sun".to_owned(),
            },
            artwork: api::Artwork {
                src: "/cover.svg".to_owned(),
                alt: "Cover".to_owned(),
                dominant_color: "#000000".to_owned(),
                variants: Vec::new(),
            },
            duration_ms: 120_000,
            track_number: 1,
            is_favorite: false,
            quality: api::AudioQuality::High,
            availability: api::SongAvailability::Available,
            audio_formats: Vec::new(),
            unavailable_qualities: Vec::new(),
            playback_capability: None,
            provider: Some(api::ProviderTrackReference {
                provider_id: "qqmusic".to_owned(),
                origin_provider_id: None,
                profile_id: api::DEFAULT_PROFILE_ID.to_owned(),
                track_id: track_id.to_owned(),
                numeric_id: None,
                album_id: None,
                media_id: None,
            }),
        }
    }

    #[test]
    fn share_target_uses_the_pinned_public_link_helper() {
        let target = share_target_for_song(song("001X3HEN1oK0Jr"), api::DEFAULT_PROFILE_ID)
            .expect("share target");
        assert_eq!(target.provider_id, "qqmusic");
        assert_eq!(target.entity_kind, api::ShareEntityKind::Song);
        assert_eq!(target.entity_id, "qqmusic:track:001X3HEN1oK0Jr");
        assert_eq!(
            target.canonical_https_url.as_deref(),
            Some("https://y.qq.com/n/ryqq/songDetail/001X3HEN1oK0Jr")
        );
    }

    #[test]
    fn invalid_provider_track_id_keeps_text_and_internal_link_metadata_only() {
        let target =
            share_target_for_song(song("../escape"), api::DEFAULT_PROFILE_ID).expect("text target");
        assert_eq!(target.canonical_https_url, None);
        assert_eq!(target.title, "Quiet Light");
        assert_eq!(target.artists, ["Mira Vale"]);
    }

    #[test]
    fn song_mapping_materializes_the_legacy_profile() {
        let mut value = song("001X3HEN1oK0Jr");
        value
            .provider
            .as_mut()
            .expect("provider reference")
            .profile_id = api::DEFAULT_PROFILE_ID.to_owned();
        let profile = api::ProviderProfileKey::new("qqmusic", "work").expect("profile key");

        let mapped: api::Song = scoped_song(value, &profile).expect("mapped song");

        assert_eq!(
            mapped.provider.expect("provider reference").profile_id,
            "work"
        );
    }

    #[test]
    fn share_target_accepts_the_current_non_default_profile() {
        let mut value = song("001X3HEN1oK0Jr");
        value
            .provider
            .as_mut()
            .expect("provider reference")
            .profile_id = "work".to_owned();

        let target = share_target_for_song(value, "work").expect("share target");

        assert_eq!(target.profile_id, "work");
    }

    #[test]
    fn share_keeps_legacy_and_text_only_targets_but_rejects_another_qq_account() {
        let mut track = song("001X3HEN1oK0Jr");
        assert_eq!(
            share_target_for_song(track.clone(), "work")
                .unwrap()
                .profile_id,
            "work"
        );
        track.provider.as_mut().unwrap().profile_id = "personal".to_owned();
        assert_eq!(
            share_target_for_song(track.clone(), "work")
                .unwrap_err()
                .code,
            "invalid-request"
        );
        track.provider.as_mut().unwrap().provider_id = "other-provider".to_owned();
        assert!(share_target_for_song(track, "work")
            .unwrap()
            .canonical_https_url
            .is_none());
    }

    #[test]
    fn guess_and_radar_recommendations_materialize_the_work_profile() {
        let profile = api::ProviderProfileKey::new("qqmusic", "work").expect("profile key");
        for _kind in [
            api::RecommendationKind::Guess,
            api::RecommendationKind::Radar,
        ] {
            let songs = map_recommendation_songs(vec![song("001X3HEN1oK0Jr")], &profile)
                .expect("scoped recommendation songs");
            assert_eq!(
                songs[0].provider.as_ref().expect("song scope").profile_id,
                "work"
            );
        }
    }

    #[test]
    fn recommendations_reject_missing_or_foreign_scope_without_relabeling_it() {
        let profile = api::ProviderProfileKey::new("qqmusic", "work").expect("profile key");
        for identity in [
            None,
            Some(("other-provider", "default")),
            Some(("qqmusic", "personal")),
        ] {
            let mut track = song("001X3HEN1oK0Jr");
            if let Some((provider_id, profile_id)) = identity {
                let reference = track.provider.as_mut().expect("song reference");
                reference.provider_id = provider_id.to_owned();
                reference.profile_id = profile_id.to_owned();
            } else {
                track.provider = None;
            }
            let error = map_recommendation_songs(vec![track], &profile)
                .expect_err("foreign or absent scope");
            assert_eq!(error.code, "invalid-request");
            assert!(!error.retryable);
        }
    }

    #[test]
    fn home_materializes_songs_in_albums_playlists_and_recommendations() {
        let profile = api::ProviderProfileKey::new("qqmusic", "work").unwrap();
        let track = song("001X3HEN1oK0Jr");
        let album = json!({"id":"album", "title":"Album", "artist":track.artists[0], "artwork":track.artwork,
            "releaseYear":2025, "genre":"", "description":"", "tracks":[track]});
        let playlist = json!({"id":"playlist", "title":"Playlist", "owner":{"id":"owner","displayName":"Owner"},
            "artwork":track.artwork, "updatedLabel":"", "description":"", "tracks":[track]});
        let mut feed: api::HomeFeed = serde_json::from_value(json!({
            "featured":{"eyebrow":"Featured", "album":album}, "newReleases":[album],
            "recentlyPlayed":[{"type":"album", "item":album}, {"type":"playlist", "item":playlist}],
            "madeForYou":[playlist], "guessSonglist":playlist, "recommendedSonglists":[playlist],
            "dailySonglist":playlist, "newSongSonglist":playlist, "radarSongs":[track]
        }))
        .unwrap();
        scope_home(&mut feed, &profile).unwrap();
        let feed = feed
            .validate_profile_scope(&profile)
            .expect("every nested song belongs to work");
        assert_eq!(feed.new_releases[0].tracks[0].id, track.id);
        assert_eq!(
            feed.radar_songs[0].provider.as_ref().unwrap().track_id,
            "001X3HEN1oK0Jr"
        );
    }

    #[test]
    fn legacy_history_without_profile_id_keeps_cursor_source_and_timestamp() {
        let profile = api::ProviderProfileKey::new("qqmusic", "work").unwrap();
        let mut track = serde_json::to_value(song("001X3HEN1oK0Jr")).unwrap();
        track["provider"]
            .as_object_mut()
            .unwrap()
            .remove("profileId");
        let mut expected = json!({
            "items":[{"song":track, "source":"local-playback", "playedAtMs":123}],
            "nextCursor":"page-2", "total":9, "stale":true, "fetchedAtMs":456, "authRevision":7
        });
        let page: api::Page<qqmusic::account::RemotePlayHistoryItem> =
            serde_json::from_value(expected.clone()).unwrap();
        let mapped = map_page(page, |item| item.into_scoped(&profile)).unwrap();
        expected["items"][0]["song"]["provider"]["profileId"] = json!("work");
        assert_eq!(serde_json::to_value(mapped).unwrap(), expected);
    }

    #[test]
    fn official_listening_detail_tracks_materialize_the_active_profile() {
        let profile = api::ProviderProfileKey::new("qqmusic", "work").expect("profile key");
        let track = song("001X3HEN1oK0Jr");
        let mut detail = api::AccountListeningStatisticsDetail {
            title: "Official card".to_owned(),
            subtitle: String::new(),
            cover: track.artwork.clone(),
            tracks: vec![track],
            tj_report: String::new(),
            is_show_autoplay: false,
            autoplay_abt_id: String::new(),
            stat: Default::default(),
        };

        scope_tracks(&mut detail.tracks, &profile).expect("scope official listening tracks");

        assert_eq!(
            detail.tracks[0]
                .provider
                .as_ref()
                .expect("scoped provider reference")
                .profile_id,
            "work"
        );
    }

    #[test]
    fn scoped_snapshot_preserves_legacy_entitlement_and_pending_login_fields() {
        let profile = api::ProviderProfileKey::new("qqmusic", "work").unwrap();
        let capabilities = json!({"qrLogin":true, "favoriteRead":true, "favoriteWrite":false,
            "playlistRead":true, "playlistWrite":false, "recentHistoryRead":true});
        for mut wire in [
            json!({"state":"waiting-for-scan", "profile":null, "entitlement":null,
                "attemptId":"attempt", "ownerLeaseId":"owner", "qrImageDataUri":"qr",
                "expiresAtMs":20, "pollAfterMs":2, "launchUrl":"https://example.invalid/login"}),
            json!({"state":"authenticated", "profile":{"avatarUrl":null, "nickname":"Test", "maskedIdentity":"***"},
                "entitlement":{"tier":"music-vip", "membership":"active", "expiresAtMs":null,
                    "permittedQualities":["high"], "observedMaximumQuality":"high", "restrictions":[]}}),
        ] {
            wire["revision"] = json!(42);
            wire["capabilities"] = capabilities.clone();
            let local: qqmusic::account::AccountSnapshot =
                serde_json::from_value(wire.clone()).unwrap();
            let mapped = local.into_scoped(&profile);
            wire["providerId"] = json!("qqmusic");
            wire["profileId"] = json!("work");
            if wire["state"] == "authenticated" {
                wire["entitlement"]["tier"] = json!("green-diamond");
            }
            assert_eq!(serde_json::to_value(mapped).unwrap(), wire);
        }
    }
}
