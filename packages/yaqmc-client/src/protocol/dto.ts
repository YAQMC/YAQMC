import type { PluginReleaseInfo } from './plugin-updates';
/** Client wire DTOs; the renderer re-exports shared types from `src/domain/music.ts`. */

/** Profile used by the pre-profile provider API and legacy response decoder. */
export const DEFAULT_PROFILE_ID = 'default';

export type EntityId = string;

export interface DevicePlaybackSourceDevice {
  uid: string;
  name: string;
  ct: number;
}

export interface DevicePlaybackPreview {
  token: string;
  currentSongId: string;
  tracks: Song[];
  updatedAtMs: number;
  queueTruncated: boolean;
  sourceDevice?: DevicePlaybackSourceDevice | null;
  expiresInMs: number;
}

export interface DevicePlaybackSharingStatus {
  enabled: boolean;
  platform: 'android' | 'desktop';
  reportStatus: 'reported' | 'not-sent' | 'unconfirmed';
  lastErrorCode: string | null;
  lastReportedAtMs: number | null;
}

export interface PlayReportStatus {
  enabled: boolean;
  platform: 'android' | 'desktop';
  reportStatus: 'reported' | 'not-sent' | 'unconfirmed';
  lastErrorCode: string | null;
  lastReportedAtMs: number | null;
}

export interface DevicePlaybackResult {
  localStarted: boolean;
  reportStatus: 'reported' | 'not-sent' | 'unconfirmed';
  reportErrorCode: string | null;
  remotePauseConfirmed: boolean;
}

export interface ArtworkVariant {
  src: string;
  width: number;
  height: number;
}

export interface Artwork {
  src: string;
  alt: string;
  dominantColor: string;
  variants?: ArtworkVariant[];
}

export interface ArtistSummary {
  id: EntityId;
  name: string;
}

export interface ArtistPreview {
  id: EntityId;
  name: string;
  artwork: Artwork;
}

export interface AlbumSummary {
  id: EntityId;
  title: string;
}

export interface AlbumPreview {
  id: EntityId;
  title: string;
  artist: ArtistPreview;
  artwork: Artwork;
  releaseYear: number;
}

export interface PlaylistPreview {
  id: EntityId;
  title: string;
  creator: string;
  artwork: Artwork;
  trackCount: number;
}

export type AudioQuality = 'standard' | 'high' | 'lossless' | 'hi-res' | 'master';
export type AudioQualityPreference = 'automatic' | AudioQuality;

export type PlaybackFallbackReason =
  | 'source-unavailable'
  | 'account-rights'
  | 'entitlement-unknown'
  | 'client-unsupported'
  | 'preview-only';

export type EntitlementCapabilityState = 'allowed' | 'denied' | 'unknown';
export type ResourceCapabilityState = 'available' | 'unavailable' | 'unknown';
export type ClientCapabilityState = 'supported' | 'unsupported' | 'unknown';

export interface QualityCapabilityState {
  quality: AudioQuality;
  entitlement: EntitlementCapabilityState;
  resource: ResourceCapabilityState;
  client: ClientCapabilityState;
  playable: boolean;
}

export interface PlaybackSourceSelection {
  requestedQuality: AudioQualityPreference;
  resolvedQuality: AudioQuality;
  fallbackReason?: PlaybackFallbackReason;
  preview: boolean;
  qualityCapabilities?: QualityCapabilityState[];
}

export type AudioCodec = 'mp3' | 'aac' | 'flac' | 'alac' | 'unknown';

export interface AudioFormatInfo {
  quality: AudioQuality;
  codec: AudioCodec;
  bitrateKbps?: number;
  sampleRateHz?: number;
  bitDepth?: number;
  lossless: boolean;
}

export interface ProviderTrackReference {
  providerId: string;
  /** Host-provided original catalog member; never used to route playback. */
  originProviderId?: string;
  profileId: string;
  trackId: string;
  numericId?: number;
  albumId?: string;
  mediaId?: string;
}

export type PlaybackCapability =
  | { status: 'full' }
  | { status: 'preview'; startMs: number; endMs: number }
  | { status: 'unavailable'; reason: string };

export type SongAvailability =
  | { status: 'available' }
  | { status: 'unavailable'; reason: string }
  | { status: 'entitlement-required'; requiredTier: string };

export interface Song {
  id: EntityId;
  title: string;
  /** Optional provider-supplied context label (for example an original-song credit). */
  subtitle?: string;
  /** Search result marks the original version (原唱). */
  isOriginal?: boolean;
  artists: ArtistSummary[];
  album: AlbumSummary;
  artwork: Artwork;
  durationMs: number;
  trackNumber: number;
  isFavorite: boolean;
  quality: AudioQuality;
  availability: SongAvailability;
  audioFormats?: AudioFormatInfo[];
  unavailableQualities?: AudioQuality[];
  playbackCapability?: PlaybackCapability;
  provider?: ProviderTrackReference;
}

export interface ShareTarget {
  providerId: string;
  profileId: string;
  entityKind: 'song';
  entityId: EntityId;
  title: string;
  artists: string[];
  album?: string;
  canonicalHttpsUrl?: string;
}

export interface Album {
  id: EntityId;
  title: string;
  artist: ArtistSummary;
  artwork: Artwork;
  releaseYear: number;
  genre: string;
  description: string;
  tracks: Song[];
}

export interface Artist {
  id: EntityId;
  name: string;
  artwork: Artwork;
  description: string;
  topSongs: Song[];
  albums: AlbumPreview[];
}

export type ArtistCatalogKind = 'song' | 'album' | 'mv';

export type ArtistCatalogPage =
  | {
      kind: 'song';
      artistId: EntityId;
      page: number;
      hasMore: boolean;
      items: Song[];
    }
  | {
      kind: 'album';
      artistId: EntityId;
      page: number;
      hasMore: boolean;
      items: AlbumPreview[];
    }
  | {
      kind: 'mv';
      artistId: EntityId;
      page: number;
      hasMore: boolean;
      items: MvPreview[];
    };

export interface PlaylistOwner {
  id: EntityId;
  displayName: string;
}

export interface Playlist {
  id: EntityId;
  title: string;
  description: string;
  owner: PlaylistOwner;
  artwork: Artwork;
  updatedLabel: string;
  tracks: Song[];
}

export type MediaCollection = { type: 'album'; item: Album } | { type: 'playlist'; item: Playlist };

export interface FeaturedRelease {
  eyebrow: string;
  album: Album;
}

export interface HomeFeed {
  featured: FeaturedRelease;
  recentlyPlayed: MediaCollection[];
  madeForYou: Playlist[];
  newReleases: Album[];
  guessSonglist: Playlist | null;
  recommendedSonglists: Playlist[];
  dailySonglist: Playlist | null;
  newSongSonglist: Playlist | null;
  /** 首页第一排的补充入口卡 (百万收藏 / 歌手漫游 …), 与猜你喜欢/每日30首/新歌推荐同排. */
  homeShortcuts: Playlist[];
  radarBasedOnSong: string | null;
  /** 服务端下发的延伸聆听标题 (如“大家都在听”); 为空时前端回退到本地文案. */
  radarTitle: string | null;
  radarSongs: Song[];
}

export interface DiscoverFeed {
  charts: Playlist[];
  newSongs: Playlist | null;
  newAlbums: Album[];
  popularSonglists: Playlist[];
  categories: Category[];
  podcasts: Podcast[];
  newMvs: NewMv[];
  featured: FeaturedCard[];
}

export interface Category {
  encArea: string;
  title: string;
  cover: string;
}

export interface Podcast {
  id: string;
  title: string;
  subtitle: string;
  cover: string;
}

export interface NewMv {
  id: string;
  title: string;
  cover: string;
  durationMs: number;
  artist: string;
}

export interface MvPreview {
  id: string;
  title: string;
  artist: string;
  artwork: Artwork;
  durationMs: number;
}

export interface MusicVideo extends MvPreview {
  description: string;
  playCount: number;
  streamUrl: string;
}

export type FeaturedCardTarget =
  | { kind: 'album'; id: string }
  | { kind: 'playlist'; id: string }
  | { kind: 'artist'; id: string }
  | { kind: 'song'; id: string }
  | { kind: 'mv'; id: string }
  | { kind: 'url'; url: string };

export interface FeaturedCard {
  id: string;
  title: string;
  subtitle: string;
  cover: string;
  target?: FeaturedCardTarget | null;
}

export interface AreaFeed {
  title: string;
  songlists: Playlist[];
  playlists: Playlist[];
  artists: AreaArtist[];
}

export interface AreaArtist {
  id: string;
  name: string;
  cover: string;
}

export interface LibrarySnapshot {
  favoriteSongs: Song[];
  savedAlbums: Album[];
  savedPlaylists: Playlist[];
}

export type CatalogSearchKind = 'song' | 'artist' | 'album' | 'playlist' | 'mv';

export type SearchResult =
  | { kind: 'song'; query: string; page: number; hasMore: boolean; items: Song[] }
  | {
      kind: 'artist';
      query: string;
      page: number;
      hasMore: boolean;
      items: ArtistPreview[];
    }
  | {
      kind: 'album';
      query: string;
      page: number;
      hasMore: boolean;
      items: AlbumPreview[];
    }
  | {
      kind: 'playlist';
      query: string;
      page: number;
      hasMore: boolean;
      items: PlaylistPreview[];
    }
  | {
      kind: 'mv';
      query: string;
      page: number;
      hasMore: boolean;
      items: MvPreview[];
    };

export type LyricSyncMode = 'unsynchronized' | 'line' | 'word';

export interface LyricVocalist {
  id: EntityId;
  displayName: string;
}

export interface LyricWord {
  startMs: number;
  endMs: number;
  text: string;
}

export interface LyricLine {
  id: EntityId;
  startMs: number | null;
  endMs: number | null;
  text: string;
  translation?: string;
  romanization?: string;
  vocalistId?: EntityId;
  words: LyricWord[];
}

export interface LyricMetadata {
  sourceLabel: string;
  /** BCP 47 tag of the sung language when the provider knows it. */
  language?: string;
  translatedLanguage?: string;
  offsetMs: number;
}

export interface LyricDocument {
  comments?: SongComment[];
  songId: EntityId;
  syncMode: LyricSyncMode;
  metadata: LyricMetadata;
  vocalists: LyricVocalist[];
  lines: LyricLine[];
}

export interface SongComment {
  id: string;
  content: string;
  author: string;
  likedCount: number;
  isLiked?: boolean;
  avatarUrl?: string;
  timeMs?: number;
  replyCount?: number;
  replyTo?: { author: string; content: string };
  location?: string;
}

export type CommentSort = 'hot' | 'new';

export interface SongCommentsRequest {
  songId: string;
  sort: CommentSort;
  cursor?: string | null;
  limit: number;
  parentId?: string | null;
}

export interface SongCommentsPage {
  items: SongComment[];
  nextCursor: string | null;
  total: number | null;
  supportedSorts: CommentSort[];
  repliesSupported: boolean;
  writesSupported?: boolean;
}

export interface CreateSongCommentRequest {
  songId: EntityId;
  content: string;
  replyToCommentId?: string | null;
}

export interface CreatedSongComment {
  id: string;
}

export interface SetSongCommentLikedRequest {
  songId: EntityId;
  commentId: string;
  liked: boolean;
}

export interface SongCommentLikeState {
  commentId: string;
  liked: boolean;
}

export interface SongDanmaku {
  id: string;
  content: string;
  offsetSec: number;
  author: string;
  hot: number;
}

export interface SongDanmakuRequest {
  songId: string;
  startTimeSec: number;
}

export interface SongDanmakuWindow {
  items: SongDanmaku[];
  startTimeSec: number;
  endTimeSec: number;
  total: number;
  hasMore: boolean;
}

export const PROVIDER_ERROR_CODES = [
  'offline',
  'timeout',
  'authentication-expired',
  'authorization-rejected',
  'verification-code-invalid',
  'device-limit',
  'entitlement-unavailable',
  'entitlement-unknown',
  'client-unsupported',
  'rate-limited',
  'schema-changed',
  'song-unavailable',
  'malformed-response',
  'unavailable',
  'provider-failure',
  'cancelled',
  'not-found',
  'invalid-request',
  'provider-unavailable',
  'profile-unavailable',
  'unsupported-operation',
  'comments-limit-exceeded',
  'mutation-in-progress',
  'storage-failure',
  'invalid-playlist-identifier',
  'unsupported-account-collection',
] as const;

export type ProviderErrorCode = (typeof PROVIDER_ERROR_CODES)[number];

export interface Page<T> {
  items: T[];
  nextCursor: string | null;
  total: number | null;
  fetchedAtMs: number;
  stale: boolean;
  authRevision: number;
}

export interface PlaylistCapabilities {
  canAddTracks: boolean;
  canRemoveTracks: boolean;
  canRename: boolean;
  canDelete: boolean;
  canReorder: boolean;
}

export type PlaylistOwnership = 'owned' | 'collected' | 'favorite' | 'system';

export type AccountPlaylistReference =
  | { kind: 'owned'; tid: string; dirId?: number }
  | { kind: 'collected'; tid: string }
  | { kind: 'favorite-songs'; dirId: number }
  | { kind: 'system-collection'; dirId: number; tid?: string; collectionType?: string };

export interface AccountPlaylistSummary {
  providerId: string;
  profileId: string;
  id: EntityId;
  reference: AccountPlaylistReference;
  title: string;
  description: string;
  owner: PlaylistOwner;
  artwork: Artwork;
  ownership: PlaylistOwnership;
  capabilities: PlaylistCapabilities;
  trackCount: number;
  updatedAtMs: number | null;
}

export interface AccountPlaylistDetail {
  summary: AccountPlaylistSummary;
  tracks: Page<Song>;
}

export interface RemotePlayHistoryItem {
  song: Song;
  playedAtMs: number | null;
  source: 'qqmusic-account' | 'local-playback';
}

export interface AccountListeningStatisticsStat {
  cacheStatus: number;
  cacheUpdateTime: number;
  now: number;
  sameSingerId: number;
}

export type AccountListeningStatisticsExt = Record<string, unknown> | unknown[] | null;

export interface AccountListeningStatisticsCard {
  id: string;
  cmd: number;
  title: string;
  subtitle: string;
  cover: Artwork;
  year: number;
  trackCount: number;
  expandable: boolean;
  tjReport: string;
  type: number;
  url: string;
  singerId: number;
  ext: AccountListeningStatisticsExt;
}

export interface AccountListeningStatisticsRow {
  title: string;
  cards: AccountListeningStatisticsCard[];
}

export interface AccountListeningStatisticsProfile {
  rows: AccountListeningStatisticsRow[];
}

export interface AccountListeningPowerEquity {
  eType: number;
  name: string;
  icon: string;
  scheme: string;
}

export interface AccountListeningPowerLevel {
  level: number;
  value: number;
  name: string;
  icon: string;
  currentValue: number;
  nextValue: number;
  reachMaxLevel: boolean;
  isHugeVip: boolean;
  nextLevelNums: number;
  nextLevelIcon: string;
}

export interface AccountListeningPowerFriend {
  uin: string;
  nick: string;
  pic: string;
  playTimeSeconds: number;
  rankNo: number;
  likeNum: number;
  likeStatus: number;
  powerName: string;
  powerIcon: string;
}

export interface AccountListeningPowerFriendRank {
  myRankNo: number;
  myPlayTimeSeconds: number;
  myLikeNum: number;
  hasMore: boolean;
  rankno: number;
  entries: AccountListeningPowerFriend[];
}

export interface AccountListeningPower {
  todayListenTimeSeconds: number;
  level: AccountListeningPowerLevel;
  medalNum: number;
  nick: string;
  headPic: string;
  equityText: string;
  equities: AccountListeningPowerEquity[];
  isHugeVip: boolean;
  friendRank: AccountListeningPowerFriendRank;
}

export interface AccountListeningStatistics {
  profile: AccountListeningStatisticsProfile;
  power: AccountListeningPower | null;
  report?: AccountListeningReport | null;
}

export interface AccountListeningReportUser {
  nick: string;
  avatar: string;
  personaCode: string;
  personaName: string;
  uin: string;
}

export interface AccountListeningReportValuePoint {
  date: string;
  value: number;
}

export interface AccountListeningReportMetric {
  label: string;
  totalCount: number;
  value: number;
}

export interface AccountListeningReportMusicAge {
  age: number;
  diff: number;
  upOrDown: number;
  title: string;
}

export interface AccountListeningReportMusicMood {
  mood: string;
  ratio: number;
  title: string;
}

export interface AccountListeningReportListenTime {
  listenTimeMin: number;
  diffMin: number;
  upOrDown: number;
  title: string;
  durationChart: AccountListeningReportValuePoint[];
}

export interface AccountListeningReportTasteDiversity {
  score: number;
  genre: AccountListeningReportMetric;
  language: AccountListeningReportMetric;
  title: string;
}

export interface AccountListeningReportStarNode {
  name: string;
  cover: Artwork;
}

export interface AccountListeningReportStarCloud {
  title: string;
  mainNode: AccountListeningReportStarNode;
  nodes: AccountListeningReportStarNode[];
  musicCnt: number;
  newCnt: number;
}

export interface AccountListeningReportMonthSong {
  title: string;
  cover: Artwork;
  magicColor: string;
  playCnt: number;
}

export interface AccountListeningReportMonthArtist {
  title: string;
  cover: Artwork;
  listenTimeMin: number;
}

export interface AccountListeningReportLyricKeyword {
  title: string;
  cover: Artwork;
  cnt: number;
}

export interface AccountListeningReportPassport {
  title: string;
  cover: Artwork;
  hasNewUnlock: boolean;
  totalCountryCnt: number;
  visitedCountryCnt: number;
}

export interface AccountListeningReportHearingHealth {
  title: string;
  healthScore: number;
  healthSeverity: string;
}

export interface AccountListeningReportRecentPlay {
  title: string;
  subtitle: string;
  cover: Artwork;
}

export interface AccountListeningReportMomentScene {
  title: string;
  subtitle: string;
  desc: string;
  cover: Artwork;
  date: string;
  tag: string;
  timeRange: string;
  hasDetail: boolean;
  type: number;
}

export interface AccountListeningReportTodayMoment {
  scenes: AccountListeningReportMomentScene[];
}

export interface AccountListeningReportListenProfile {
  title: string;
  subtitle: string;
  cover: Artwork;
  subType: number;
  scheme: string;
}

export interface AccountListeningReportTasteSimilarity {
  title: string;
  mainCover: Artwork;
  subCover: Artwork;
  similarity: number;
}

export interface AccountListeningReportMonthCount {
  month: string;
  count: number;
}

export interface AccountListeningReportCard {
  cmd: number;
  title: string;
  subtitle: string;
  cover: Artwork;
  tracks: Song[];
}

export interface AccountListeningReportChartPoint {
  label: string;
  value: number;
}

export interface AccountListeningReportModule {
  title: string;
  subtitle: string;
  words: string;
  moduleType: number;
  chart: AccountListeningReportChartPoint[];
}

export interface AccountListeningReportOverviewListenTime {
  activeHour: number;
  listenCnt: number;
  listenTimeSec: number;
  percent: number;
  upOrDown: number;
}

export interface AccountListeningReportOverview {
  months: AccountListeningReportMonthCount[];
  card?: AccountListeningReportCard | null;
  modules: AccountListeningReportModule[];
  listenTime?: AccountListeningReportOverviewListenTime | null;
  dayTracks: Song[];
  weekTracks: Song[];
  monthTracks: Song[];
  yearTracks: Song[];
}

export interface AccountListeningReport {
  user: AccountListeningReportUser;
  consecutiveDays: number;
  totalDays: number;
  reportDate: string;
  musicAge?: AccountListeningReportMusicAge | null;
  musicMood?: AccountListeningReportMusicMood | null;
  listenTime?: AccountListeningReportListenTime | null;
  tasteDiversity?: AccountListeningReportTasteDiversity | null;
  starCloud?: AccountListeningReportStarCloud | null;
  monthSong?: AccountListeningReportMonthSong | null;
  monthArtist?: AccountListeningReportMonthArtist | null;
  lyricKeyword?: AccountListeningReportLyricKeyword | null;
  passport?: AccountListeningReportPassport | null;
  hearingHealth?: AccountListeningReportHearingHealth | null;
  recentPlay?: AccountListeningReportRecentPlay | null;
  todayMoment?: AccountListeningReportTodayMoment | null;
  listenProfile?: AccountListeningReportListenProfile | null;
  tasteSimilarity?: AccountListeningReportTasteSimilarity | null;
  overview?: AccountListeningReportOverview | null;
}

export interface AccountListeningStatisticsDetailRequest {
  cmd: number;
  tjReport: string;
  ext: AccountListeningStatisticsExt;
}

export interface AccountListeningStatisticsDetail {
  title: string;
  subtitle: string;
  cover: Artwork;
  tracks: Song[];
  tjReport: string;
  isShowAutoplay: boolean;
  autoplayAbtId: string;
  stat: AccountListeningStatisticsStat;
}

export type EntitlementTier = 'free' | 'green-diamond' | 'music-vip' | 'super-vip' | 'unknown';
export type MembershipState = 'active' | 'expired' | 'inactive' | 'unknown';

export type SecondaryEntitlement =
  | 'luxury-green-diamond'
  | 'annual-green-diamond'
  | 'annual-luxury-green-diamond'
  | 'star'
  | 'annual-star'
  | 'eight-platform'
  | 'twelve-platform'
  | 'family'
  | 'child'
  | 'trial'
  | 'couple'
  | 'ad-free';

export interface EntitlementRestriction {
  feature: 'playback' | 'favorite-write' | 'playlist-write' | 'quality';
  quality?: AudioQuality;
  reason: 'membership-required' | 'region-restricted' | 'upstream-restricted' | 'unknown';
}

export interface AccountEntitlement {
  tier: EntitlementTier;
  membership: MembershipState;
  expiresAtMs: number | null;
  secondaryEntitlements?: SecondaryEntitlement[];
  permittedQualities: AudioQuality[];
  observedMaximumQuality: AudioQuality | null;
  restrictions: EntitlementRestriction[];
}

export interface AccountProfile {
  avatarUrl: string | null;
  nickname: string;
  maskedIdentity: string;
}

export interface CatalogProviderCapabilities {
  search: boolean;
  album: boolean;
  artist: boolean;
  playlist: boolean;
  lyrics: boolean;
  wordTimedLyrics: boolean;
  streaming: boolean;
  qualitySelection: boolean;
}

export interface AccountCapabilities {
  qrLogin: boolean;
  favoriteRead: boolean;
  favoriteWrite: boolean;
  playlistRead: boolean;
  playlistWrite: boolean;
  recentHistoryRead: boolean;
}

export type AccountLoginMethod = 'qq' | 'wechat';

export type PhoneLoginCodeStatus = 'sent' | 'captcha-required' | 'frequency-limited';

export interface PhoneLoginCodeResult {
  status: PhoneLoginCodeStatus;
  attemptId?: string;
  securityUrl?: string;
  expiresAtMs?: number;
}

export interface PhoneSecurityVerificationResult {
  status: 'verified' | 'rejected' | 'cancelled';
}

export interface AccountLoginMethodDescriptor {
  id: string;
  label: string;
  flow: 'oauth' | 'qr';
}

export type AccountState =
  | { state: 'guest'; profile: null; entitlement: null }
  | { state: 'restoring-session'; profile: null; entitlement: null }
  | {
      state: 'starting-login';
      attemptId: string;
      ownerLeaseId: string;
      pollAfterMs: number;
      profile: null;
      entitlement: null;
    }
  | {
      state: 'waiting-for-scan';
      attemptId: string;
      ownerLeaseId: string;
      qrImageDataUri: string;
      expiresAtMs: number;
      pollAfterMs: number;
      launchUrl?: string;
      profile: null;
      entitlement: null;
    }
  | {
      state: 'waiting-for-confirmation';
      attemptId: string;
      ownerLeaseId: string;
      expiresAtMs: number;
      pollAfterMs: number;
      profile: null;
      entitlement: null;
    }
  | { state: 'authenticated'; profile: AccountProfile; entitlement: AccountEntitlement }
  | {
      state: 'session-expired' | 'reauthentication-required' | 'secure-store-unavailable';
      profile: AccountProfile | null;
      entitlement: AccountEntitlement | null;
    }
  | {
      state: 'cancelled' | 'expired' | 'rejected' | 'network-error' | 'protocol-error';
      attemptId: string | null;
      profile: null;
      entitlement: null;
    };

export type AccountSnapshot = AccountState & {
  providerId?: string;
  profileId: string;
  revision: number;
  capabilities: AccountCapabilities;
};

export type MutationStatus = 'applied' | 'rejected' | 'reconciled' | 'outcome-unknown';

export interface FavoriteMutationRequest {
  trackId: EntityId;
  favorite: boolean;
  clientOperationId: string;
}

export interface FavoriteMutationResult {
  clientOperationId: string;
  status: MutationStatus;
  trackId: EntityId;
  favorite: boolean;
  errorCode: ProviderErrorCode | null;
  authRevision: number;
}

export interface CreatePlaylistRequest {
  title: string;
  clientOperationId: string;
}

export interface RenamePlaylistRequest {
  playlistId: EntityId;
  title: string;
  clientOperationId: string;
}

export interface PlaylistTrackMutationRequest {
  playlistId: EntityId;
  trackId: EntityId;
  clientOperationId: string;
}

export interface DeletePlaylistRequest {
  playlistId: EntityId;
  clientOperationId: string;
}

export interface CollectPlaylistRequest {
  playlistId: EntityId;
  collected: boolean;
  clientOperationId: string;
}

export interface PlaylistMutationResult {
  clientOperationId: string;
  status: MutationStatus;
  playlist: AccountPlaylistSummary | null;
  errorCode: ProviderErrorCode | null;
  authRevision: number;
}

export interface PlayTracksRequest {
  tracks: Song[];
  startAtId?: EntityId | null;
  shuffle?: boolean | null;
}

export type ContinuationKind = 'guess' | 'radar';
export type ContinuationRequestState = 'idle' | 'fetching' | 'retrying';
export type ContinuationTerminalReason =
  | 'explicit'
  | 'queue-replaced'
  | 'provider-changed'
  | 'account-changed'
  | 'stopped'
  | 'provider-ended'
  | 'empty-batches'
  | 'seen-limit'
  | 'provider-error';

export interface ContinuationStartRequest {
  providerId: string;
  profileId?: string;
  kind: ContinuationKind;
  tracks: Song[];
  startAtId?: EntityId | null;
  seedTrackIds?: EntityId[];
}

export interface ContinuationSnapshot {
  active: boolean;
  sessionId: number | null;
  providerId: string | null;
  profileId: string | null;
  kind: ContinuationKind | null;
  accountGeneration: number | null;
  cursor: string | null;
  seenCount: number;
  consecutiveEmptyBatches: number;
  requestState: ContinuationRequestState;
  terminalReason: ContinuationTerminalReason | null;
  lastErrorCode: string | null;
  notificationRevision: number;
}

export type RepeatMode = 'off' | 'all' | 'one';
export type PlaybackOrder = 'sequential' | 'shuffle';
export type PrimaryPlaybackMode = 'sequential' | 'shuffle' | 'repeat-one';

export interface QueueEntry {
  id: string;
  track: Song;
}

export type PlaybackState =
  | 'idle'
  | 'loading'
  | 'buffering'
  | 'playing'
  | 'paused'
  | 'stopped'
  | 'ended'
  | 'recoverable-error'
  | 'fatal-error';

export interface PlaybackFailure {
  code: string;
  message: string;
  retryable: boolean;
}

export interface PlayerSnapshot {
  queue: Song[];
  queueEntries: QueueEntry[];
  currentIndex: number | null;
  currentQueueEntryId: string | null;
  positionMs: number;
  isPlaying: boolean;
  volume: number;
  isMuted: boolean;
  repeat: RepeatMode;
  playbackOrder: PlaybackOrder;
  shuffle: boolean;
  primaryPlaybackMode?: PrimaryPlaybackMode;
  shuffleTraversal: string[];
  shuffleCursor: number;
  playbackHistory: string[];
  historyCursor: number;
  upcomingQueueEntryIds: string[];
  playbackState: PlaybackState;
  playbackDurationMs: number | null;
  playbackError?: PlaybackFailure | null;
  sourceSelection?: PlaybackSourceSelection | null;
  sessionId?: number;
  snapshotRevision?: number;
  sourceGeneration?: number;
  lastSeekRevision?: number;
  sampledAtMs?: number;
}

export interface ProviderStatus {
  providerId: string;
  profileId: string;
  displayName: string;
  connection: 'online' | 'cached' | 'offline';
  message: string;
  preferredQuality: AudioQualityPreference;
  capabilities: CatalogProviderCapabilities;
}

export interface ProviderCapabilitySummary {
  comments?: boolean;
  danmaku?: boolean;
  musicVideos?: boolean;
  catalog: boolean;
  playback: boolean;
  recommendations: boolean;
  lyrics: boolean;
  share: boolean;
  account: boolean;
}

export interface ProviderDescriptor {
  providerId: string;
  displayName: string;
  isDefault: boolean;
  available: boolean;
  capabilities: ProviderCapabilitySummary;
}

export interface ProviderProfileDescriptor {
  providerId: string;
  profileId: string;
  label: string;
  enabled: boolean;
}

export type RecommendationKind = 'guess' | 'radar';

export interface RecommendationRequest {
  kind: RecommendationKind;
  limit: number;
  cursor: string | null;
  seeds: Array<{ trackId: string; numericId: number | null }>;
}

export interface RecommendationBatch {
  songs: Song[];
  nextCursor: string | null;
  ended: boolean;
}

export interface CacheStats {
  /** Opaque disposable files managed by the component host, counted once per namespace. */
  componentBytes?: number;
  componentEntries?: number;
  totalBytes: number;
  mediaBytes: number;
  artworkBytes: number;
  mediaEntries: number;
  artworkEntries: number;
  metadataEntries: number;
  lyricEntries: number;
  mediaLimitBytes: number;
  artworkLimitBytes: number;
}

export interface AudioOutputDevice {
  id: string;
  label: string;
  isDefault: boolean;
  isSelected: boolean;
  selectionKind: 'system-default' | 'specific-device';
  resolvedOutput: {
    name: string;
    driver: string;
    host: string;
    sampleRate: number;
    channels: number;
    sampleFormat: string;
  } | null;
}

export interface PlatformCapabilities {
  reliableAlwaysOnTop: boolean;
  clickThrough: boolean;
  transparentWindow: boolean;
  globalPositioning: boolean;
  absoluteWindowPlacement: boolean;
  fullscreenDetection: boolean;
  globalShortcuts: boolean;
  notes: string[];
}

export interface DesktopIntegrationStatus {
  trayAvailable: boolean;
  trayError: string | null;
  globalShortcutsSupported: boolean;
  globalShortcutsEnabled: boolean;
  globalShortcuts: string[];
  shortcutError: string | null;
}

export interface DeepLinkRegistrationStatus {
  supported: boolean;
  registered: boolean;
  error: string | null;
}

export interface PlatformDiagnostics {
  generatedAtUnixMs: number;
  appName: string;
  appVersion: string;
  os: string;
  architecture: string;
  linux: Record<string, unknown> | null;
  capabilities?: PlatformCapabilities;
}

export interface LyricSurfaceProjection {
  timestampMs: number;
  sessionId?: number;
  currentTrack: Song | null;
  positionMs: number;
  isPlaying: boolean;
  playbackState: string;
  playbackDurationMs: number | null;
  syncMode: LyricSyncMode | null;
  lineIndex: number | null;
  wordIndex: number | null;
  currentLine: LyricLine | null;
  nextLine: LyricLine | null;
}

export type SurfaceKind = 'desktop' | 'island';
export type SurfaceInteraction = 'interactive' | 'passive-locked';
export type SurfaceWidth = 'compact' | 'regular' | 'wide';

export interface SurfaceRuntimeConfig {
  enabled: boolean;
  alwaysOnTop: boolean;
  interaction: SurfaceInteraction;
  hideInFullscreen: boolean;
  horizontalPosition: number;
  verticalOffset: number;
  width: SurfaceWidth;
}

export interface SurfaceRuntimeMap {
  desktop: SurfaceRuntimeConfig;
  island: SurfaceRuntimeConfig;
}

export interface SurfaceCapabilities {
  desktop: boolean;
  island: boolean;
  platform: string;
  backend: string;
  reliableAlwaysOnTop: boolean;
  reliableClickThrough: boolean;
  reliableGlobalPositioning: boolean;
  limitations: string[];
}

export interface ManagedBackgroundImage {
  reference: string;
  dataUri: string;
}

export type LocalApiRunState = 'disabled' | 'starting' | 'running' | 'error';

export type LocalApiTokenState = 'configured' | 'explicitly-disabled' | 'unavailable';

export interface LocalApiStatus {
  enabled: boolean;
  state: LocalApiRunState;
  host: '127.0.0.1';
  configuredPort: number;
  boundPort: number | null;
  tokenConfigured: boolean;
  tokenState: LocalApiTokenState;
  lastError: string | null;
}

export type LogLevel = 'error' | 'warn' | 'info' | 'debug' | 'trace';

export interface DebugPerfSample {
  fps: number;
  averageMs: number;
  p95Ms: number;
  maxMs: number;
  longTasks: number;
}

export interface LyricsPresetDiagnostics {
  id: string;
  kind: 'built-in' | 'custom' | 'plugin';
  schemaVersion: number;
  rendererVersion?: number;
}

export interface DiagnosticsRequest {
  accountState?: string;
  membershipTier?: string;
  membershipStatus?: string;
  lyricsPreset?: LyricsPresetDiagnostics;
}

export interface DiagnosticsHostWindowState {
  id: number;
  role: string;
  visible: boolean;
  focused?: boolean;
  bounds?: {
    x: number;
    y: number;
    width: number;
    height: number;
  };
  alwaysOnTop?: boolean;
}

export interface DiagnosticsHostCapabilities {
  alwaysOnTop: boolean;
  clickThrough: boolean;
  globalShortcuts: boolean;
  transparency: boolean;
}

export interface DiagnosticsHostDisplay {
  backend: string;
  capabilities: DiagnosticsHostCapabilities;
}

export interface DiagnosticsHostUpdater {
  state: string;
  canInstall?: boolean;
  allowPrerelease?: boolean;
  channel?: string;
  version?: string;
  releaseUrl?: string;
  error?: string;
}

/** Optional §29.2 graphics facts nested in `host.json`. */
export interface DiagnosticsHostLinuxGraphics {
  platform: string;
  mode: string;
  canonicalMode: string;
  switches: string[];
  deprecatedEnv: boolean;
}

/** Host-collected blob for `host.json` (+ optional `host.log` via `log`). */
export interface DiagnosticsHostPayload {
  schemaVersion: number;
  electron: string;
  chrome: string;
  node: string;
  windows: DiagnosticsHostWindowState[];
  display: DiagnosticsHostDisplay;
  updater: DiagnosticsHostUpdater;
  restartCounter: number;
  log?: string;
  linuxGraphics?: DiagnosticsHostLinuxGraphics;
}

export interface DiagnosticsBundleRequest extends DiagnosticsRequest {
  includeLogs?: boolean;
  overrideUnresolved?: boolean;
  description?: string;
  issueCategory?: string;
  hostPayload?: DiagnosticsHostPayload;
}

export interface AppSection {
  name: string;
  version: string;
  commit: string | null;
  channel: string;
  buildType: string;
}

export interface ProviderSection {
  id: string;
  connection: string;
  accountState: string;
}

export interface PlaybackSection {
  state: string;
}

export interface ErrorRecord {
  code: string;
  domain: string;
  message: string;
  opId: string | null;
  capturedAtUnixMs: number;
}

export interface PluginDiagnostic {
  id: string;
  version: string;
  enabled: boolean;
  status: string;
  entrypointKinds: string[];
  apiVersion: number;
  packageSha256: string;
  permissions: string[];
  riskRating: string;
}

export interface DiagnosticsSnapshot {
  schemaVersion: number;
  sessionId: string;
  generatedAtUnixMs: number;
  app: AppSection;
  platform: PlatformDiagnostics;
  provider: ProviderSection | null;
  playback: PlaybackSection;
  logLevel: LogLevel;
  recentErrors: ErrorRecord[];
  lyricsPreset?: LyricsPresetDiagnostics | null;
  plugins?: PluginDiagnostic[];
}

export interface RedactionReport {
  scannerVersion: number;
  filesScanned: number;
  valuesRedacted: number;
  unresolvedPatterns: string[];
}

export interface BundleManifest {
  schemaVersion: number;
  scannerVersion: number;
  appName: string;
  appVersion: string;
  platform: string;
  architecture: string;
  generatedAtUnixMs: number;
  sessionId: string;
  logFiles: string[];
  includeSnapshot: boolean;
  includeLogs: boolean;
}

export interface BundleExportResult {
  path: string;
  bytes: number;
  sha256: string;
  redaction: RedactionReport;
  warnings: string[];
  manifest: BundleManifest;
}

export type StatisticsRange = '7-days' | '30-days' | '365-days' | 'all-time';
export type StatisticsExportFormat = 'json' | 'csv';

export interface StatisticsEntityTotal {
  providerId: string;
  profileId: string;
  id: string;
  title: string;
  subtitle: string;
  listenedMs: number;
  playCount: number;
}

export interface StatisticsDailyTotal {
  dayStartMs: number;
  listenedMs: number;
  playCount: number;
}

export interface StatisticsDimensionTotal {
  key: string;
  listenedMs: number;
  playCount: number;
}

export interface StatisticsSnapshot {
  range: StatisticsRange;
  fromMs: number;
  toMs: number;
  qualifiedListeningMs: number;
  qualifiedPlayCount: number;
  completedCount: number;
  skippedCount: number;
  skipRate: number;
  recordCount: number;
  databaseBytes: number;
  topSongs: StatisticsEntityTotal[];
  topArtists: StatisticsEntityTotal[];
  topAlbums: StatisticsEntityTotal[];
  daily: StatisticsDailyTotal[];
  qualities: StatisticsDimensionTotal[];
  providers: StatisticsDimensionTotal[];
}

export interface StatisticsExportRequest {
  range: StatisticsRange;
  format: StatisticsExportFormat;
  path: string;
}

export interface StatisticsExportResult {
  path: string;
  bytes: number;
  sessionCount: number;
}

export interface StatisticsClearResult {
  deletedSessions: number;
  revision: number;
}

export interface RecordErrorRequest {
  code: string;
  domain: string;
  message: string;
  opId?: string | null;
}

export interface FrontendLogEntry {
  level: LogLevel;
  target: string;
  message: string;
  opId?: string | null;
  fields?: unknown;
}

export type IssueCategory = 'bug' | 'linux' | 'playback' | 'provider' | 'lyrics' | 'ui' | 'other';

export interface IssueDraft {
  category: IssueCategory;
  summary: string;
  description: string;
  bundleFileName?: string;
  linkedErrorCode?: string;
  linkedOpId?: string;
}

export interface IssuePreview {
  title: string;
  body: string;
  url: string;
  tooLongForBrowser: boolean;
  includedFields: string[];
  template: string;
}

export type PluginStatus =
  'installed' | 'disabled' | 'enabling' | 'active' | 'disabling' | 'failed' | 'incompatible';

export interface PluginScanReport {
  severity: 'low' | 'medium' | 'high' | null;
  findings: Array<{ severity: string; kind: string; count: number; detail: string }>;
}

export interface PluginRecord {
  release?: PluginReleaseInfo | null;
  id: string;
  name: string;
  version: string;
  description?: string | null;
  authors: string[];
  enabled: boolean;
  status: PluginStatus;
  statusReason?: string | null;
  apiVersion: number;
  packageSha256: string;
  source: string;
  unsigned: boolean;
  entrypoints: { styles: number; scenes: number; script: boolean };
  permissions: string[];
  grantedPermissions: string[];
  riskRating: string;
  styleScan: PluginScanReport;
  scriptScan: PluginScanReport;
  compatible: boolean;
  platforms: string[];
  settingsSchema?: unknown;
  networkOrigins?: string[];
  unpackedPath?: string | null;
  lastError?: string | null;
}

export interface ActiveStyleSheet {
  pluginId: string;
  css: string;
}

export interface ActiveSceneResource {
  pluginId: string;
  pluginName: string;
  sceneId: string;
  css?: string | null;
  definition: unknown;
}

export interface ActiveScriptResource {
  packageSha256?: string;
  pluginId: string;
  pluginName?: string;
  source: string;
}

export interface PluginSongBadgeDeclaration {
  id: string;
  providerIds: string[];
  label: string;
  labels?: Record<string, string>;
  color?: string;
}

export interface ActiveSongBadge extends PluginSongBadgeDeclaration {
  pluginId: string;
  pluginName: string;
}

export interface ActivePluginResources {
  safeMode: boolean;
  developerMode: boolean;
  styleOrder: string[];
  styles: ActiveStyleSheet[];
  scenes: ActiveSceneResource[];
  scripts: ActiveScriptResource[];
  songBadges?: ActiveSongBadge[];
  /** Public settings of active style plugins whose settings schema sets `cssVariables: true`. */
  styleSettings?: Record<string, Record<string, unknown>>;
}

export interface PluginInspectResult {
  sha256: string;
  compressedBytes: number;
  expandedBytes: number;
  fileCount: number;
  manifest: {
    id: string;
    name: string;
    version: string;
    authors?: string[];
    apiVersion?: number;
    manifestVersion?: number;
    description?: string;
  };
  permissions: string[];
  styleScan: PluginScanReport;
  scriptScan: PluginScanReport;
  files: string[];
}

export interface PluginInstallRequest {
  path: string;
  enable?: boolean;
  grant?: string[];
}

export interface PluginEnableRequest {
  id: string;
  enabled: boolean;
  grant?: string[];
}

export interface PluginUninstallRequest {
  id: string;
  removeData?: boolean;
}

export interface PluginBridgeRequest {
  token: string;
  method: string;
  payload?: unknown;
}

export interface PluginSettingsWrite {
  id: string;
  values: Record<string, unknown>;
}

export interface PluginAsset {
  mime: string;
  dataBase64: string;
}

export interface PingResult {
  ok: true;
}

export interface OAuthPrepareResult {
  attemptId: string;
  url: string;
  mobileUrl?: string | null;
  navigationAllowlist: string[];
  externalNavigationRules?: Array<{
    scheme: string;
    host: string;
    path: string;
    androidPackages: string[];
  }>;
  callbackMatcher: { urlPrefix: string };
  browserSession?: {
    url: string;
    cookieNames: string[];
    requiredCookieNames: string[];
    credentialOrigins: string[];
    format: 'cookie' | 'kugou-web';
  };
}

export type NamedRequest<T> = { request: T };
