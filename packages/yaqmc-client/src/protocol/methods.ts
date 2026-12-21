import type { UpdatePayload } from './events';
import type {
  AccountListeningStatistics,
  AccountListeningStatisticsDetail,
  AccountListeningStatisticsDetailRequest,
  AccountLoginMethod,
  AccountLoginMethodDescriptor,
  AccountPlaylistDetail,
  AccountPlaylistSummary,
  AccountSnapshot,
  ActivePluginResources,
  Album,
  Artist,
  ArtistCatalogKind,
  ArtistCatalogPage,
  AreaFeed,
  AudioOutputDevice,
  AudioQualityPreference,
  BundleExportResult,
  CacheStats,
  CatalogSearchKind,
  CollectPlaylistRequest,
  ContinuationSnapshot,
  ContinuationStartRequest,
  CreatePlaylistRequest,
  CreateSongCommentRequest,
  CreatedSongComment,
  DebugPerfSample,
  DeletePlaylistRequest,
  DeepLinkRegistrationStatus,
  DesktopIntegrationStatus,
  DiagnosticsBundleRequest,
  DiagnosticsRequest,
  DiagnosticsSnapshot,
  DiscoverFeed,
  DevicePlaybackPreview,
  DevicePlaybackResult,
  DevicePlaybackSharingStatus,
  ErrorRecord,
  FavoriteMutationRequest,
  FavoriteMutationResult,
  FrontendLogEntry,
  HomeFeed,
  IssueDraft,
  IssuePreview,
  LibrarySnapshot,
  LocalApiStatus,
  MusicVideo,
  LogLevel,
  LyricDocument,
  LyricSurfaceProjection,
  ManagedBackgroundImage,
  NamedRequest,
  OAuthPrepareResult,
  PingResult,
  PhoneLoginCodeResult,
  PhoneSecurityVerificationResult,
  PlatformDiagnostics,
  PlayReportStatus,
  PlayTracksRequest,
  PlayerSnapshot,
  Playlist,
  PlaylistMutationResult,
  PlaylistTrackMutationRequest,
  PluginAsset,
  PluginBridgeRequest,
  PluginDiagnostic,
  PluginEnableRequest,
  PluginInspectResult,
  PluginInstallRequest,
  PluginRecord,
  PluginSettingsWrite,
  PluginUninstallRequest,
  PrimaryPlaybackMode,
  ProviderStatus,
  ProviderDescriptor,
  ProviderProfileDescriptor,
  RecommendationBatch,
  RecommendationRequest,
  RecordErrorRequest,
  RemotePlayHistoryItem,
  RenamePlaylistRequest,
  RepeatMode,
  SearchResult,
  SetSongCommentLikedRequest,
  ShareTarget,
  SongCommentLikeState,
  Song,
  StatisticsClearResult,
  StatisticsExportRequest,
  StatisticsExportResult,
  StatisticsRange,
  StatisticsSnapshot,
  SurfaceCapabilities,
  SurfaceInteraction,
  SurfaceRuntimeMap,
  Page,
} from './dto';
import type { PlatformAttach } from './types';
import type {
  SongCommentsPage,
  SongCommentsRequest,
  SongDanmakuRequest,
  SongDanmakuWindow,
} from './dto';
import type { OpenCatalogSongPayload } from './events';
import type {
  PluginUpdateInfo,
  PluginUpdatePolicy,
  PluginUpdatePolicyRequest,
  PluginUpdatePrepareRequest,
  PluginUpdateApplyRequest,
  PluginUpdateOperation,
  PluginUpdateRuntimeReadyRequest,
  PluginStoreSearchRequest,
  PluginStoreSearchPage,
  PluginStoreReleasesRequest,
  PluginStoreReleasesPage,
} from './plugin-updates';

export const MIGRATED_METHOD_NAMES = [
  'platform_diagnostics',
  'platform_export_diagnostics',
  'system_integration_status',
  'system_shortcuts_set_enabled',
  'deep_link_status',
  'deep_link_take_pending',
  'audio_output_devices',
  'audio_set_output_device',
  'provider_list',
  'provider_profile_list',
  'provider_profile_create',
  'provider_profile_enable',
  'provider_profile_disable',
  'provider_profile_delete',
  'provider_status',
  'provider_home',
  'provider_discover',
  'provider_area',
  'provider_library',
  'provider_search',
  'provider_search_cancel',
  'provider_song',
  'provider_mv',
  'provider_album',
  'provider_artist',
  'provider_artist_catalog',
  'provider_playlist',
  'provider_lyrics',
  'provider_comments',
  'provider_comments_cancel',
  'provider_create_comment',
  'provider_set_comment_liked',
  'provider_danmaku',
  'provider_danmaku_cancel',
  'provider_device_playback_preview',
  'provider_device_playback_takeover',
  'provider_device_playback_sharing',
  'provider_play_report',
  'provider_recommendation_next',
  'provider_cache_artwork',
  'provider_set_preferred_quality',
  'provider_set_current_quality',
  'provider_account_login_methods',
  'provider_account_snapshot',
  'provider_account_refresh',
  'provider_favorite_songs',
  'provider_account_playlists',
  'provider_account_playlist_tracks',
  'provider_account_recently_played',
  'provider_set_favorite',
  'provider_create_playlist',
  'provider_rename_playlist',
  'provider_add_playlist_track',
  'provider_remove_playlist_track',
  'provider_delete_playlist',
  'provider_set_playlist_collected',
  'provider_auth_start',
  'provider_auth_phone_send',
  'provider_auth_phone_verify',
  'provider_auth_oauth_start',
  'provider_auth_heartbeat',
  'provider_auth_cancel',
  'provider_auth_refresh',
  'provider_sign_out',
  'provider_cache_stats',
  'app_cache_stats',
  'app_clear_cache',
  'provider_clear_cache',
  'qqmusic_status',
  'qqmusic_home',
  'qqmusic_discover',
  'qqmusic_area',
  'qqmusic_library',
  'qqmusic_search',
  'qqmusic_song',
  'qqmusic_mv',
  'qqmusic_album',
  'qqmusic_artist',
  'qqmusic_artist_catalog',
  'qqmusic_playlist',
  'qqmusic_lyrics',
  'catalog_share_song',
  'qqmusic_cache_artwork',
  'qqmusic_set_preferred_quality',
  'qqmusic_set_current_quality',
  'qqmusic_account_snapshot',
  'qqmusic_favorite_songs',
  'qqmusic_account_playlists',
  'qqmusic_account_playlist_tracks',
  'qqmusic_account_recently_played',
  'qqmusic_account_listening_statistics',
  'qqmusic_account_listening_statistics_detail',
  'qqmusic_set_favorite',
  'qqmusic_create_playlist',
  'qqmusic_rename_playlist',
  'qqmusic_add_playlist_track',
  'qqmusic_remove_playlist_track',
  'qqmusic_delete_playlist',
  'qqmusic_set_playlist_collected',
  'qqmusic_auth_start',
  'qqmusic_auth_phone_security',
  'qqmusic_auth_oauth_start',
  'qqmusic_auth_heartbeat',
  'qqmusic_auth_cancel',
  'qqmusic_auth_refresh',
  'qqmusic_sign_out',
  'qqmusic_cache_stats',
  'qqmusic_clear_cache',
  'continuation_snapshot',
  'continuation_start',
  'continuation_end',
  'player_snapshot',
  'player_hydrate_queue',
  'player_play_tracks',
  'player_play_from_queue',
  'player_play_queue_entry',
  'player_play',
  'player_pause',
  'player_stop',
  'player_toggle',
  'player_next',
  'player_previous',
  'player_seek',
  'player_set_volume',
  'player_set_sleep_timer',
  'player_get_sleep_timer',
  'player_toggle_muted',
  'player_toggle_shuffle',
  'player_set_shuffle',
  'player_cycle_repeat',
  'player_set_repeat',
  'player_set_primary_playback_mode',
  'player_add_to_queue',
  'player_add_tracks_to_queue',
  'player_remove_from_queue',
  'player_remove_queue_entry',
  'player_reorder_queue_entry',
  'player_play_next_queue_entry',
  'player_set_lyrics',
  'player_lyrics',
  'lyrics_surface_projection',
  'app_preferences_get',
  'app_preferences_set',
  'appearance_background_load',
  'lyrics_surfaces_reconcile',
  'lyrics_surface_capabilities',
  'lyrics_surface_status',
  'lyrics_surfaces_unlock_all',
  'lyrics_surface_unlock',
  'lyrics_surface_close',
  'lyrics_surface_set_interaction',
  'lyrics_surface_reset_position',
  'lyrics_surface_show_settings',
  'local_api_status',
  'local_api_set_enabled',
  'local_api_set_port',
  'local_api_set_token',
  'local_api_reveal_token',
  'local_api_regenerate_token',
  'debug_perf_sample',
  'diagnostics_snapshot',
  'diagnostics_reveal_bundle',
  'diagnostics_open_log_folder',
  'diagnostics_clear_logs',
  'diagnostics_set_log_level',
  'diagnostics_current_level',
  'diagnostics_recent_errors',
  'diagnostics_record_error',
  'diagnostics_log_frontend',
  'statistics_snapshot',
  'statistics_clear',
  'issue_reporter_preview',
  'issue_reporter_validate_url',
  'plugin_list',
  'plugin_update_policy_get',
  'plugin_update_policy_set',
  'plugin_update_check',
  'plugin_update_prepare',
  'plugin_update_apply',
  'plugin_update_status',
  'plugin_update_cancel',
  'plugin_update_runtime_ready',
  'plugin_update_editing',
  'plugin_store_search',
  'plugin_store_releases',
  'plugin_inspect_path',
  'plugin_install',
  'plugin_set_enabled',
  'plugin_uninstall',
  'plugin_set_safe_mode',
  'plugin_set_developer_mode',
  'plugin_active_resources',
  'plugin_diagnostics',
  'plugin_runtime_start',
  'plugin_runtime_authorize',
  'plugin_runtime_ready',
  'plugin_runtime_stop',
  'plugin_mark_failed',
  'plugin_bridge',
  'plugin_local_files',
  'plugin_pick_directory',
  'plugin_install_unpacked',
  'plugin_reload',
  'plugin_read_asset',
  'plugin_settings_get',
  'plugin_settings_set',
] as const;

export const PROTOCOL_ONLY_METHODS = [
  'host_updater_check',
  'host_updater_download',
  'host_updater_install',
  'host_updater_start',
  'host_updater_status',
  'host_updater_cancel',
  'host_updater_preferences',
  'core_shutdown_cancel',
  'core_ping',
  'platform_attach',
  'core_shutdown_prepare',
  'auth_oauth_prepare',
  'auth_oauth_complete',
  'auth_oauth_cancel',
  'provider_auth_oauth_prepare',
  'provider_auth_oauth_complete',
  'provider_auth_oauth_cancel',
  'app_settings_get',
  'app_settings_set',
  'app_settings_remove',
  'app_preferences_set_surface_interaction',
  'app_preferences_set_surface_enabled',
  'diagnostics_export_bundle_to',
  'statistics_export_to',
  'preferences_set_background_from',
  'plugin_install_from',
] as const;

export const METHOD_NAMES = [...MIGRATED_METHOD_NAMES, ...PROTOCOL_ONLY_METHODS] as const;

export type MigratedMethodName = (typeof MIGRATED_METHOD_NAMES)[number];
export type ProtocolOnlyMethodName = (typeof PROTOCOL_ONLY_METHODS)[number];
export type MethodName = (typeof METHOD_NAMES)[number];

type Exhaustive<T extends Record<MethodName, unknown>> = T;

export type MethodParams = Exhaustive<{
  host_updater_check: void;
  host_updater_download: void;
  host_updater_install: void;
  host_updater_start: { candidateId: string };
  host_updater_status: void;
  host_updater_cancel: void;
  host_updater_preferences: { includePrerelease: boolean };
  core_shutdown_cancel: void;
  platform_diagnostics: void;
  platform_export_diagnostics: void;
  system_integration_status: void;
  system_shortcuts_set_enabled: { enabled: boolean };
  deep_link_status: void;
  deep_link_take_pending: void;
  audio_output_devices: void;
  audio_set_output_device: { deviceId: string };
  provider_list: void;
  provider_profile_list: void;
  provider_profile_create: { providerId: string; label: string };
  provider_profile_enable: { providerId: string; profileId: string };
  provider_profile_disable: { providerId: string; profileId: string };
  provider_profile_delete: { providerId: string; profileId: string };
  provider_status: { providerId: string; profileId?: string };
  provider_home: { providerId: string; profileId?: string; refresh: boolean };
  provider_discover: { providerId: string; profileId?: string; refresh: boolean };
  provider_area: { providerId: string; profileId?: string; encArea: string };
  provider_library: { providerId: string; profileId?: string };
  provider_search: {
    providerId: string;
    profileId?: string;
    query: string;
    kind: CatalogSearchKind;
    page: number;
    limit: number;
    requestId?: string;
  };
  provider_search_cancel: { providerId: string; profileId?: string; requestId: string };
  provider_song: { providerId: string; profileId?: string; id: string };
  provider_mv: { providerId: string; profileId?: string; id: string };
  provider_album: { providerId: string; profileId?: string; id: string };
  provider_artist: { providerId: string; profileId?: string; id: string };
  provider_artist_catalog: {
    providerId: string;
    profileId?: string;
    id: string;
    kind: ArtistCatalogKind;
    page: number;
    limit: number;
  };
  provider_playlist: { providerId: string; profileId?: string; id: string };
  provider_lyrics: { providerId: string; profileId?: string; id: string; requestId?: string };
  provider_comments: {
    providerId: string;
    profileId?: string;
    request: SongCommentsRequest;
    requestId?: string;
  };
  provider_comments_cancel: { providerId: string; profileId?: string; requestId: string };
  provider_create_comment: {
    providerId: string;
    profileId?: string;
    request: CreateSongCommentRequest;
  };
  provider_set_comment_liked: {
    providerId: string;
    profileId?: string;
    request: SetSongCommentLikedRequest;
  };
  provider_danmaku: {
    providerId: string;
    profileId?: string;
    request: SongDanmakuRequest;
    requestId?: string;
  };
  provider_danmaku_cancel: { providerId: string; profileId?: string; requestId: string };
  provider_device_playback_preview: { providerId: string; profileId: string };
  provider_device_playback_sharing: { providerId: string; profileId: string; enabled?: boolean };
  provider_play_report: { providerId: string; profileId: string; enabled?: boolean };
  provider_device_playback_takeover: { providerId: string; profileId: string; token: string };
  provider_recommendation_next: {
    providerId: string;
    profileId?: string;
    request: RecommendationRequest;
  };
  provider_cache_artwork: { providerId: string; profileId?: string; url: string };
  provider_set_preferred_quality: {
    providerId: string;
    profileId?: string;
    quality: AudioQualityPreference;
  };
  provider_set_current_quality: {
    providerId: string;
    profileId?: string;
    quality: AudioQualityPreference;
  };
  provider_account_login_methods: { providerId: string; profileId?: string };
  provider_account_snapshot: { providerId: string; profileId?: string };
  provider_account_refresh: { providerId: string; profileId?: string };
  provider_favorite_songs: {
    providerId: string;
    profileId?: string;
    cursor: string | null;
    limit: number;
  };
  provider_account_playlists: {
    providerId: string;
    profileId?: string;
    cursor: string | null;
    limit: number;
  };
  provider_account_playlist_tracks: {
    providerId: string;
    profileId?: string;
    playlist: AccountPlaylistSummary;
    cursor: string | null;
    limit: number;
  };
  provider_account_recently_played: {
    providerId: string;
    profileId?: string;
    cursor: string | null;
    limit: number;
  };
  provider_set_favorite: {
    providerId: string;
    profileId?: string;
    request: FavoriteMutationRequest;
  };
  provider_create_playlist: {
    providerId: string;
    profileId?: string;
    request: CreatePlaylistRequest;
  };
  provider_rename_playlist: {
    providerId: string;
    profileId?: string;
    request: RenamePlaylistRequest;
  };
  provider_add_playlist_track: {
    providerId: string;
    profileId?: string;
    request: PlaylistTrackMutationRequest;
  };
  provider_remove_playlist_track: {
    providerId: string;
    profileId?: string;
    request: PlaylistTrackMutationRequest;
  };
  provider_delete_playlist: {
    providerId: string;
    profileId?: string;
    request: DeletePlaylistRequest;
  };
  provider_set_playlist_collected: {
    providerId: string;
    profileId?: string;
    request: CollectPlaylistRequest;
  };
  provider_auth_start: { providerId: string; profileId?: string; mobile?: boolean };
  provider_auth_phone_send: {
    providerId: string;
    profileId?: string;
    phone: string;
    countryCode?: number;
  };
  provider_auth_phone_verify: {
    providerId: string;
    profileId?: string;
    attemptId: string;
    authCode: string;
  };
  provider_auth_oauth_start: {
    providerId: string;
    profileId?: string;
    methodId: string;
    attemptId?: string;
  };
  provider_auth_heartbeat: {
    providerId: string;
    profileId?: string;
    attemptId: string;
    ownerLeaseId: string;
  };
  provider_auth_cancel: { providerId: string; profileId?: string; attemptId: string };
  provider_auth_refresh: {
    providerId: string;
    profileId?: string;
    attemptId: string | null;
  };
  provider_sign_out: { providerId: string; profileId?: string };
  provider_cache_stats: { providerId: string; profileId?: string };
  app_cache_stats: void;
  app_clear_cache: void;
  provider_clear_cache: { providerId: string; profileId?: string };
  qqmusic_status: void;
  qqmusic_home: { refresh: boolean };
  qqmusic_discover: { refresh: boolean };
  qqmusic_area: { encArea: string };
  qqmusic_library: void;
  qqmusic_search: {
    query: string;
    kind: CatalogSearchKind;
    page: number;
    limit: number;
    requestId?: string;
  };
  qqmusic_song: { id: string };
  qqmusic_mv: { id: string };
  qqmusic_album: { id: string };
  qqmusic_artist: { id: string };
  qqmusic_artist_catalog: {
    id: string;
    kind: ArtistCatalogKind;
    page: number;
    limit: number;
  };
  qqmusic_playlist: { id: string };
  qqmusic_lyrics: { songId: string; requestId?: string };
  catalog_share_song: { providerId: string; profileId?: string; id: string };
  qqmusic_cache_artwork: { url: string };
  qqmusic_set_preferred_quality: { quality: AudioQualityPreference };
  qqmusic_set_current_quality: { quality: AudioQualityPreference };
  qqmusic_account_snapshot: void;
  qqmusic_favorite_songs: { cursor: string | null; limit: number };
  qqmusic_account_playlists: { cursor: string | null; limit: number };
  qqmusic_account_playlist_tracks: {
    playlist: AccountPlaylistSummary;
    cursor: string | null;
    limit: number;
  };
  qqmusic_account_recently_played: { cursor: string | null; limit: number };
  qqmusic_account_listening_statistics: void;
  qqmusic_account_listening_statistics_detail: AccountListeningStatisticsDetailRequest;
  qqmusic_set_favorite: NamedRequest<FavoriteMutationRequest>;
  qqmusic_create_playlist: NamedRequest<CreatePlaylistRequest>;
  qqmusic_rename_playlist: NamedRequest<RenamePlaylistRequest>;
  qqmusic_add_playlist_track: NamedRequest<PlaylistTrackMutationRequest>;
  qqmusic_remove_playlist_track: NamedRequest<PlaylistTrackMutationRequest>;
  qqmusic_delete_playlist: NamedRequest<DeletePlaylistRequest>;
  qqmusic_set_playlist_collected: NamedRequest<CollectPlaylistRequest>;
  qqmusic_auth_start: void;
  qqmusic_auth_phone_security: { securityUrl: string };
  qqmusic_auth_oauth_start: { loginProvider: AccountLoginMethod };
  qqmusic_auth_heartbeat: { attemptId: string; ownerLeaseId: string };
  qqmusic_auth_cancel: { attemptId: string };
  qqmusic_auth_refresh: { attemptId: string | null };
  qqmusic_sign_out: void;
  qqmusic_cache_stats: void;
  qqmusic_clear_cache: void;
  continuation_snapshot: void;
  continuation_start: NamedRequest<ContinuationStartRequest>;
  continuation_end: void;
  player_snapshot: void;
  player_hydrate_queue: { tracks: Song[] };
  player_play_tracks: NamedRequest<PlayTracksRequest>;
  player_play_from_queue: { index: number };
  player_play_queue_entry: { entryId: string };
  player_play: void;
  player_pause: void;
  player_stop: void;
  player_toggle: void;
  player_next: void;
  player_previous: void;
  player_seek: { positionMs: number };
  player_set_volume: { volume: number };
  player_set_sleep_timer: { minutes: number | null; finishTrack: boolean };
  player_get_sleep_timer: undefined;
  player_toggle_muted: void;
  player_toggle_shuffle: void;
  player_set_shuffle: { enabled: boolean };
  player_cycle_repeat: void;
  player_set_repeat: { mode: RepeatMode };
  player_set_primary_playback_mode: { mode: PrimaryPlaybackMode };
  player_add_to_queue: { track: Song };
  player_add_tracks_to_queue: { tracks: Song[] };
  player_remove_from_queue: { index: number };
  player_remove_queue_entry: { entryId: string };
  player_reorder_queue_entry: { entryId: string; targetIndex: number };
  player_play_next_queue_entry: { entryId: string };
  player_set_lyrics: { document: LyricDocument | null };
  player_lyrics: void;
  lyrics_surface_projection: void;
  app_preferences_get: void;
  app_preferences_set: { value: string };
  appearance_background_load: { reference: string };
  lyrics_surfaces_reconcile: { surfaces: SurfaceRuntimeMap };
  lyrics_surface_capabilities: void;
  lyrics_surface_status: void;
  lyrics_surfaces_unlock_all: void;
  lyrics_surface_unlock: { kind: string };
  lyrics_surface_close: { kind: string };
  lyrics_surface_set_interaction: {
    kind: string;
    interaction: SurfaceInteraction;
    value: string;
  };
  lyrics_surface_reset_position: { kind: string };
  lyrics_surface_show_settings: void;
  local_api_status: void;
  local_api_set_enabled: { enabled: boolean };
  local_api_set_port: { port: number };
  local_api_set_token: { token: string };
  local_api_reveal_token: void;
  local_api_regenerate_token: void;
  debug_perf_sample: { sample: DebugPerfSample };
  diagnostics_snapshot: NamedRequest<DiagnosticsRequest>;
  diagnostics_reveal_bundle: { path: string };
  diagnostics_open_log_folder: void;
  diagnostics_clear_logs: void;
  diagnostics_set_log_level: { level: LogLevel };
  diagnostics_current_level: void;
  diagnostics_recent_errors: void;
  diagnostics_record_error: NamedRequest<RecordErrorRequest>;
  diagnostics_log_frontend: { entries: FrontendLogEntry[] };
  statistics_snapshot: { range: StatisticsRange };
  statistics_clear: void;
  issue_reporter_preview: { draft: IssueDraft; request: DiagnosticsRequest };
  issue_reporter_validate_url: { url: string };
  plugin_list: void;
  plugin_update_policy_get: { id: string };
  plugin_update_policy_set: NamedRequest<PluginUpdatePolicyRequest>;
  plugin_update_check: { pluginId?: string };
  plugin_update_prepare: NamedRequest<PluginUpdatePrepareRequest>;
  plugin_update_apply: NamedRequest<PluginUpdateApplyRequest>;
  plugin_update_status: { operationId?: string };
  plugin_update_cancel: { operationId: string };
  plugin_update_runtime_ready: NamedRequest<PluginUpdateRuntimeReadyRequest>;
  plugin_update_editing: { id: string; editing: boolean };
  plugin_store_search: NamedRequest<PluginStoreSearchRequest>;
  plugin_store_releases: NamedRequest<PluginStoreReleasesRequest>;
  plugin_inspect_path: { path: string };
  plugin_install: NamedRequest<PluginInstallRequest>;
  plugin_set_enabled: NamedRequest<PluginEnableRequest>;
  plugin_uninstall: NamedRequest<PluginUninstallRequest>;
  plugin_set_safe_mode: { enabled: boolean };
  plugin_set_developer_mode: { enabled: boolean };
  plugin_active_resources: void;
  plugin_diagnostics: void;
  plugin_runtime_start: { pluginId: string };
  plugin_runtime_authorize: { token: string; permission: string };
  plugin_runtime_ready: { token: string };
  plugin_runtime_stop: { token: string };
  plugin_mark_failed: { id: string; reason: string };
  plugin_bridge: NamedRequest<PluginBridgeRequest>;
  plugin_local_files: {
    operation: 'authorize' | 'complete';
    request?: unknown;
    requestId?: string;
    value?: unknown;
    error?: string;
  };
  plugin_pick_directory: void;
  plugin_install_unpacked: NamedRequest<PluginInstallRequest>;
  plugin_reload: { id: string };
  plugin_read_asset: { pluginId: string; path: string };
  plugin_settings_get: { id: string };
  plugin_settings_set: NamedRequest<PluginSettingsWrite>;
  core_ping: void;
  platform_attach: PlatformAttach;
  core_shutdown_prepare: void;
  auth_oauth_prepare: { providerKind: AccountLoginMethod };
  auth_oauth_complete: { attemptId: string; callbackUrl: string };
  auth_oauth_cancel: { attemptId: string };
  provider_auth_oauth_prepare: { providerId: string; profileId?: string; methodId: string };
  provider_auth_oauth_complete: {
    providerId: string;
    profileId?: string;
    attemptId: string;
    callbackUrl: string;
    browserSessionCookies?: Array<{ name: string; value: string }>;
  };
  provider_auth_oauth_cancel: { providerId: string; profileId?: string; attemptId: string };
  app_settings_get: { key: string };
  app_settings_set: { key: string; value: string };
  app_preferences_set_surface_interaction: {
    kind: 'desktop' | 'island';
    interaction: 'interactive' | 'passive-locked';
    value: string;
  };
  app_preferences_set_surface_enabled: {
    kind: 'desktop' | 'island';
    enabled: boolean;
    value: string;
  };
  app_settings_remove: { key: string };
  diagnostics_export_bundle_to: { path: string; request: DiagnosticsBundleRequest };
  statistics_export_to: NamedRequest<StatisticsExportRequest>;
  preferences_set_background_from: { path: string };
  plugin_install_from: NamedRequest<PluginInstallRequest>;
}>;

export type MethodResult = Exhaustive<{
  host_updater_check: UpdatePayload;
  host_updater_download: UpdatePayload;
  host_updater_install: UpdatePayload;
  host_updater_start: UpdatePayload;
  host_updater_status: UpdatePayload;
  host_updater_cancel: UpdatePayload;
  host_updater_preferences: UpdatePayload;
  core_shutdown_cancel: void;
  platform_diagnostics: PlatformDiagnostics;
  platform_export_diagnostics: string;
  system_integration_status: DesktopIntegrationStatus;
  system_shortcuts_set_enabled: DesktopIntegrationStatus;
  deep_link_status: DeepLinkRegistrationStatus;
  deep_link_take_pending: OpenCatalogSongPayload | null;
  audio_output_devices: AudioOutputDevice[];
  audio_set_output_device: AudioOutputDevice[];
  provider_list: ProviderDescriptor[];
  provider_profile_list: ProviderProfileDescriptor[];
  provider_profile_create: ProviderProfileDescriptor;
  provider_profile_enable: ProviderProfileDescriptor;
  provider_profile_disable: ProviderProfileDescriptor;
  provider_profile_delete: ProviderProfileDescriptor;
  provider_status: ProviderStatus;
  provider_home: HomeFeed;
  provider_discover: DiscoverFeed;
  provider_area: AreaFeed;
  provider_library: LibrarySnapshot;
  provider_search: SearchResult;
  provider_search_cancel: void;
  provider_song: Song;
  provider_mv: MusicVideo;
  provider_album: Album;
  provider_artist: Artist;
  provider_artist_catalog: ArtistCatalogPage;
  provider_playlist: Playlist;
  provider_lyrics: LyricDocument | null;
  provider_comments: SongCommentsPage;
  provider_comments_cancel: void;
  provider_create_comment: CreatedSongComment;
  provider_set_comment_liked: SongCommentLikeState;
  provider_danmaku: SongDanmakuWindow;
  provider_danmaku_cancel: void;
  provider_device_playback_preview: DevicePlaybackPreview | null;
  provider_device_playback_takeover: DevicePlaybackResult;
  provider_device_playback_sharing: DevicePlaybackSharingStatus;
  provider_play_report: PlayReportStatus;
  provider_recommendation_next: RecommendationBatch;
  provider_cache_artwork: string;
  provider_set_preferred_quality: ProviderStatus;
  provider_set_current_quality: PlayerSnapshot;
  provider_account_login_methods: AccountLoginMethodDescriptor[];
  provider_account_snapshot: AccountSnapshot;
  provider_account_refresh: AccountSnapshot;
  provider_favorite_songs: Page<Song>;
  provider_account_playlists: Page<AccountPlaylistSummary>;
  provider_account_playlist_tracks: AccountPlaylistDetail;
  provider_account_recently_played: Page<RemotePlayHistoryItem>;
  provider_set_favorite: FavoriteMutationResult;
  provider_create_playlist: PlaylistMutationResult;
  provider_rename_playlist: PlaylistMutationResult;
  provider_add_playlist_track: PlaylistMutationResult;
  provider_remove_playlist_track: PlaylistMutationResult;
  provider_delete_playlist: PlaylistMutationResult;
  provider_set_playlist_collected: PlaylistMutationResult;
  provider_auth_start: AccountSnapshot;
  provider_auth_phone_send: PhoneLoginCodeResult;
  provider_auth_phone_verify: AccountSnapshot;
  provider_auth_oauth_start: AccountSnapshot;
  provider_auth_heartbeat: AccountSnapshot;
  provider_auth_cancel: AccountSnapshot;
  provider_auth_refresh: AccountSnapshot;
  provider_sign_out: AccountSnapshot;
  provider_cache_stats: CacheStats;
  app_cache_stats: CacheStats;
  app_clear_cache: CacheStats;
  provider_clear_cache: CacheStats;
  qqmusic_status: ProviderStatus;
  qqmusic_home: HomeFeed;
  qqmusic_discover: DiscoverFeed;
  qqmusic_area: AreaFeed;
  qqmusic_library: LibrarySnapshot;
  qqmusic_search: SearchResult;
  qqmusic_song: Song;
  qqmusic_mv: MusicVideo;
  qqmusic_album: Album;
  qqmusic_artist: Artist;
  qqmusic_artist_catalog: ArtistCatalogPage;
  qqmusic_playlist: Playlist;
  qqmusic_lyrics: LyricDocument | null;
  catalog_share_song: ShareTarget;
  qqmusic_cache_artwork: string;
  qqmusic_set_preferred_quality: ProviderStatus;
  qqmusic_set_current_quality: PlayerSnapshot;
  qqmusic_account_snapshot: AccountSnapshot;
  qqmusic_favorite_songs: Page<Song>;
  qqmusic_account_playlists: Page<AccountPlaylistSummary>;
  qqmusic_account_playlist_tracks: AccountPlaylistDetail;
  qqmusic_account_recently_played: Page<RemotePlayHistoryItem>;
  qqmusic_account_listening_statistics: AccountListeningStatistics;
  qqmusic_account_listening_statistics_detail: AccountListeningStatisticsDetail;
  qqmusic_set_favorite: FavoriteMutationResult;
  qqmusic_create_playlist: PlaylistMutationResult;
  qqmusic_rename_playlist: PlaylistMutationResult;
  qqmusic_add_playlist_track: PlaylistMutationResult;
  qqmusic_remove_playlist_track: PlaylistMutationResult;
  qqmusic_delete_playlist: PlaylistMutationResult;
  qqmusic_set_playlist_collected: PlaylistMutationResult;
  qqmusic_auth_start: AccountSnapshot;
  qqmusic_auth_phone_security: PhoneSecurityVerificationResult;
  qqmusic_auth_oauth_start: AccountSnapshot;
  qqmusic_auth_heartbeat: AccountSnapshot;
  qqmusic_auth_cancel: AccountSnapshot;
  qqmusic_auth_refresh: AccountSnapshot;
  qqmusic_sign_out: AccountSnapshot;
  qqmusic_cache_stats: CacheStats;
  qqmusic_clear_cache: CacheStats;
  continuation_snapshot: ContinuationSnapshot;
  continuation_start: ContinuationSnapshot;
  continuation_end: ContinuationSnapshot;
  player_snapshot: PlayerSnapshot;
  player_hydrate_queue: PlayerSnapshot;
  player_play_tracks: PlayerSnapshot;
  player_play_from_queue: PlayerSnapshot;
  player_play_queue_entry: PlayerSnapshot;
  player_play: PlayerSnapshot;
  player_pause: PlayerSnapshot;
  player_stop: PlayerSnapshot;
  player_toggle: PlayerSnapshot;
  player_next: PlayerSnapshot;
  player_previous: PlayerSnapshot;
  player_seek: PlayerSnapshot;
  player_set_volume: PlayerSnapshot;
  player_set_sleep_timer: null;
  player_get_sleep_timer: [number, boolean] | null;
  player_toggle_muted: PlayerSnapshot;
  player_toggle_shuffle: PlayerSnapshot;
  player_set_shuffle: PlayerSnapshot;
  player_cycle_repeat: PlayerSnapshot;
  player_set_repeat: PlayerSnapshot;
  player_set_primary_playback_mode: PlayerSnapshot;
  player_add_to_queue: PlayerSnapshot;
  player_add_tracks_to_queue: PlayerSnapshot;
  player_remove_from_queue: PlayerSnapshot;
  player_remove_queue_entry: PlayerSnapshot;
  player_reorder_queue_entry: PlayerSnapshot;
  player_play_next_queue_entry: PlayerSnapshot;
  player_set_lyrics: void;
  player_lyrics: LyricDocument | null;
  lyrics_surface_projection: LyricSurfaceProjection;
  app_preferences_get: string | null;
  app_preferences_set: void;
  appearance_background_load: ManagedBackgroundImage | null;
  lyrics_surfaces_reconcile: SurfaceCapabilities;
  lyrics_surface_capabilities: SurfaceCapabilities;
  lyrics_surface_status: Record<string, boolean>;
  lyrics_surfaces_unlock_all: number;
  lyrics_surface_unlock: void;
  lyrics_surface_close: void;
  lyrics_surface_set_interaction: string;
  lyrics_surface_reset_position: void;
  lyrics_surface_show_settings: void;
  local_api_status: LocalApiStatus;
  local_api_set_enabled: LocalApiStatus;
  local_api_set_port: LocalApiStatus;
  local_api_set_token: LocalApiStatus;
  local_api_reveal_token: string;
  local_api_regenerate_token: LocalApiStatus;
  debug_perf_sample: void;
  diagnostics_snapshot: DiagnosticsSnapshot;
  diagnostics_reveal_bundle: void;
  diagnostics_open_log_folder: string;
  diagnostics_clear_logs: number;
  diagnostics_set_log_level: LogLevel;
  diagnostics_current_level: LogLevel;
  diagnostics_recent_errors: ErrorRecord[];
  diagnostics_record_error: void;
  diagnostics_log_frontend: void;
  statistics_snapshot: StatisticsSnapshot;
  statistics_clear: StatisticsClearResult;
  issue_reporter_preview: IssuePreview;
  issue_reporter_validate_url: void;
  plugin_list: PluginRecord[];
  plugin_update_policy_get: PluginUpdateInfo;
  plugin_update_policy_set: PluginUpdatePolicy;
  plugin_update_check: PluginUpdateOperation;
  plugin_update_prepare: PluginUpdateOperation;
  plugin_update_apply: PluginUpdateOperation;
  plugin_update_status: PluginUpdateOperation[];
  plugin_update_cancel: void;
  plugin_update_runtime_ready: void;
  plugin_update_editing: void;
  plugin_store_search: PluginStoreSearchPage;
  plugin_store_releases: PluginStoreReleasesPage;
  plugin_inspect_path: PluginInspectResult;
  plugin_install: PluginRecord;
  plugin_set_enabled: PluginRecord;
  plugin_uninstall: void;
  plugin_set_safe_mode: boolean;
  plugin_set_developer_mode: boolean;
  plugin_active_resources: ActivePluginResources;
  plugin_diagnostics: PluginDiagnostic[];
  plugin_runtime_start: string;
  plugin_runtime_authorize: { ok: boolean };
  plugin_runtime_ready: null;
  plugin_runtime_stop: void;
  plugin_mark_failed: PluginRecord;
  plugin_bridge: unknown;
  plugin_local_files: unknown;
  plugin_pick_directory: string | null;
  plugin_install_unpacked: PluginRecord;
  plugin_reload: PluginRecord;
  plugin_read_asset: PluginAsset;
  plugin_settings_get: Record<string, unknown>;
  plugin_settings_set: Record<string, unknown>;
  core_ping: PingResult;
  platform_attach: void;
  core_shutdown_prepare: void;
  auth_oauth_prepare: OAuthPrepareResult;
  auth_oauth_complete: AccountSnapshot;
  auth_oauth_cancel: AccountSnapshot;
  provider_auth_oauth_prepare: OAuthPrepareResult;
  provider_auth_oauth_complete: AccountSnapshot;
  provider_auth_oauth_cancel: AccountSnapshot;
  app_settings_get: string | null;
  app_settings_set: void;
  app_preferences_set_surface_interaction: string;
  app_preferences_set_surface_enabled: string;
  app_settings_remove: void;
  diagnostics_export_bundle_to: BundleExportResult;
  statistics_export_to: StatisticsExportResult;
  preferences_set_background_from: ManagedBackgroundImage;
  plugin_install_from: PluginRecord;
}>;

export type ParamsOf<M extends MethodName> = MethodParams[M];
export type ResultOf<M extends MethodName> = MethodResult[M];
