import type {
  AccountPlaylistSummary,
  AudioQuality,
  EntityId,
  MutationStatus,
  Song,
} from '@yaqmc/client';

export type {
  AccountCapabilities,
  AccountEntitlement,
  AccountPlaylistDetail,
  AccountPlaylistReference,
  AccountPlaylistSummary,
  AccountProfile,
  AccountSnapshot,
  AccountState,
  Album,
  AlbumPreview,
  AlbumSummary,
  AreaArtist,
  AreaFeed,
  Artist,
  ArtistCatalogKind,
  ArtistCatalogPage,
  ArtistPreview,
  ArtistSummary,
  Artwork,
  ArtworkVariant,
  AudioCodec,
  AudioFormatInfo,
  AudioQuality,
  AudioQualityPreference,
  CatalogProviderCapabilities,
  CatalogSearchKind,
  Category,
  ClientCapabilityState,
  CollectPlaylistRequest,
  CommentSort,
  CreatePlaylistRequest,
  CreateSongCommentRequest,
  CreatedSongComment,
  DeletePlaylistRequest,
  DiscoverFeed,
  EntitlementCapabilityState,
  EntitlementRestriction,
  EntitlementTier,
  EntityId,
  FavoriteMutationRequest,
  FeaturedCard,
  FeaturedCardTarget,
  FeaturedRelease,
  HomeFeed,
  LibrarySnapshot,
  LyricDocument,
  LyricLine,
  LyricMetadata,
  LyricSyncMode,
  LyricVocalist,
  LyricWord,
  MediaCollection,
  MembershipState,
  MusicVideo,
  MutationStatus,
  MvPreview,
  NewMv,
  Page,
  PhoneLoginCodeResult,
  PhoneSecurityVerificationResult,
  PlaybackCapability,
  PlaybackFallbackReason,
  PlaybackSourceSelection,
  Playlist,
  PlaylistCapabilities,
  PlaylistOwner,
  PlaylistOwnership,
  PlaylistPreview,
  PlaylistTrackMutationRequest,
  Podcast,
  ProviderTrackReference,
  QualityCapabilityState,
  RenamePlaylistRequest,
  ResourceCapabilityState,
  SetSongCommentLikedRequest,
  SearchResult,
  SecondaryEntitlement,
  ShareTarget,
  Song,
  SongAvailability,
  SongComment,
  SongCommentsPage,
  SongCommentsRequest,
  SongCommentLikeState,
  SongDanmaku,
  SongDanmakuRequest,
  SongDanmakuWindow,
} from '@yaqmc/client';

/** Compatibility profile used by legacy single-account provider data. */
export const DEFAULT_PROFILE_ID = 'default';

export interface PlaybackSource {
  songId: EntityId;
  quality: AudioQuality;
  url: string;
  expiresAt?: string;
}

export const PROVIDER_ERROR_CODES = [
  'mobile-login-required',
  'provider-backend-unavailable',
  'provider-not-configured',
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

export interface RemotePlayHistoryItem {
  song: Song;
  playedAtMs: number | null;
  source: 'qqmusic-account' | 'provider-account' | 'local-playback';
}

export type AccountLoginMethod = string;

export interface AccountLoginMethodDescriptor {
  id: AccountLoginMethod;
  label: string;
  flow: 'oauth' | 'qr';
}

export interface FavoriteMutationResult {
  clientOperationId: string;
  status: MutationStatus;
  trackId: EntityId;
  favorite: boolean;
  errorCode: ProviderErrorCode | null;
  authRevision: number;
}

export interface PlaylistMutationResult {
  clientOperationId: string;
  status: MutationStatus;
  playlist: AccountPlaylistSummary | null;
  errorCode: ProviderErrorCode | null;
  authRevision: number;
}

export class ProviderError extends Error {
  constructor(
    public readonly code: ProviderErrorCode,
    message: string,
    public readonly retryable: boolean,
    options?: ErrorOptions,
  ) {
    super(message, options);
    this.name = 'ProviderError';
  }
}
