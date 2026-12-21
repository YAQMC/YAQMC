import type { ProviderDescriptor } from '@yaqmc/client';
import type {
  AccountLoginMethodDescriptor,
  AccountPlaylistDetail,
  AccountPlaylistSummary,
  AccountSnapshot,
  Album,
  AreaFeed,
  Artist,
  ArtistCatalogKind,
  ArtistCatalogPage,
  CatalogSearchKind,
  CollectPlaylistRequest,
  CreatePlaylistRequest,
  CreateSongCommentRequest,
  CreatedSongComment,
  DeletePlaylistRequest,
  DiscoverFeed,
  EntityId,
  FavoriteMutationRequest,
  FavoriteMutationResult,
  HomeFeed,
  LibrarySnapshot,
  LyricDocument,
  MusicVideo,
  Page,
  PhoneLoginCodeResult,
  PhoneSecurityVerificationResult,
  Playlist,
  PlaylistMutationResult,
  PlaylistTrackMutationRequest,
  RemotePlayHistoryItem,
  RenamePlaylistRequest,
  SearchResult,
  SetSongCommentLikedRequest,
  ShareTarget,
  Song,
  SongCommentLikeState,
  SongDanmakuRequest,
  SongDanmakuWindow,
} from '../../domain/music';
import { DEFAULT_PROFILE_ID } from '../../domain/music';
import type { AccountMusicProvider, MusicProvider, ShareMusicProvider } from '../music-provider';
import { parseProfileId } from '../provider-registry';
import { nativeProviderRequest } from './native-request';

export class NativeMusicProvider implements MusicProvider {
  readonly id: string;
  readonly profileId: string;
  readonly displayName: string;
  readonly getComments?: MusicProvider['getComments'];
  readonly createComment?: MusicProvider['createComment'];
  readonly setCommentLiked?: MusicProvider['setCommentLiked'];
  readonly getDanmaku?: MusicProvider['getDanmaku'];
  readonly getMusicVideo?: MusicProvider['getMusicVideo'];

  constructor(
    readonly descriptor: ProviderDescriptor,
    profileId = DEFAULT_PROFILE_ID,
  ) {
    this.id = descriptor.providerId;
    this.profileId = parseProfileId(profileId);
    this.displayName = descriptor.displayName;
    if (descriptor.capabilities.comments) {
      this.getComments = (request, signal) =>
        this.request('provider_comments', { request }, signal);
      this.createComment = (request: CreateSongCommentRequest, signal?: AbortSignal) =>
        this.request<CreatedSongComment>('provider_create_comment', { request }, signal);
      this.setCommentLiked = (request: SetSongCommentLikedRequest, signal?: AbortSignal) =>
        this.request<SongCommentLikeState>('provider_set_comment_liked', { request }, signal);
    }
    if (descriptor.capabilities.danmaku) {
      this.getDanmaku = (
        request: SongDanmakuRequest,
        signal?: AbortSignal,
      ): Promise<SongDanmakuWindow> => this.request('provider_danmaku', { request }, signal);
    }
    if (descriptor.capabilities.musicVideos) {
      this.getMusicVideo = (id, signal): Promise<MusicVideo> =>
        this.request('provider_mv', { id }, signal);
    }
  }

  protected request<T>(
    method: Parameters<typeof nativeProviderRequest<T>>[0],
    params: Record<string, unknown>,
    signal?: AbortSignal,
  ): Promise<T> {
    return nativeProviderRequest(
      method,
      { providerId: this.id, profileId: this.profileId, ...params },
      signal,
      this.displayName,
    );
  }

  getHome(signal?: AbortSignal, refresh = false): Promise<HomeFeed> {
    return this.request('provider_home', { refresh }, signal);
  }

  getDiscover(signal?: AbortSignal, refresh = false): Promise<DiscoverFeed> {
    return this.request('provider_discover', { refresh }, signal);
  }

  getArea(encArea: string, signal?: AbortSignal): Promise<AreaFeed> {
    return this.request('provider_area', { encArea }, signal);
  }

  getSong(id: EntityId, signal?: AbortSignal): Promise<Song> {
    return this.request('provider_song', { id }, signal);
  }

  getAlbum(id: EntityId, signal?: AbortSignal): Promise<Album> {
    return this.request('provider_album', { id }, signal);
  }

  getArtist(id: EntityId, signal?: AbortSignal): Promise<Artist> {
    return this.request('provider_artist', { id }, signal);
  }

  getArtistCatalog(
    id: EntityId,
    kind: ArtistCatalogKind,
    signal?: AbortSignal,
    page = 1,
    limit = 20,
  ): Promise<ArtistCatalogPage> {
    return this.request('provider_artist_catalog', { id, kind, page, limit }, signal);
  }

  getPlaylist(id: EntityId, signal?: AbortSignal): Promise<Playlist> {
    return this.request('provider_playlist', { id }, signal);
  }

  getLibrary(signal?: AbortSignal): Promise<LibrarySnapshot> {
    return this.request('provider_library', {}, signal);
  }

  getLyrics(songId: EntityId, signal?: AbortSignal): Promise<LyricDocument | null> {
    return this.request('provider_lyrics', { id: songId }, signal);
  }

  search(
    query: string,
    kind: CatalogSearchKind,
    signal?: AbortSignal,
    page = 1,
    limit = 20,
  ): Promise<SearchResult> {
    return this.request('provider_search', { query, kind, page, limit }, signal);
  }
}

class NativeShareMusicProvider extends NativeMusicProvider implements ShareMusicProvider {
  getSongShareTarget(id: EntityId, signal?: AbortSignal): Promise<ShareTarget> {
    return nativeProviderRequest(
      'catalog_share_song',
      { providerId: this.id, profileId: this.profileId, id },
      signal,
      this.displayName,
    );
  }
}

class NativeAccountMusicProvider extends NativeMusicProvider implements AccountMusicProvider {
  getAccountSnapshot(signal?: AbortSignal): Promise<AccountSnapshot> {
    return this.request('provider_account_snapshot', {}, signal);
  }

  refreshAccount(signal?: AbortSignal): Promise<AccountSnapshot> {
    return this.request('provider_account_refresh', {}, signal);
  }

  getLoginMethods(signal?: AbortSignal): Promise<AccountLoginMethodDescriptor[]> {
    return this.request('provider_account_login_methods', {}, signal);
  }

  startWebLogin(method: string, signal?: AbortSignal): Promise<AccountSnapshot> {
    return this.request('provider_auth_oauth_start', { methodId: method }, signal);
  }

  startQrLogin(signal?: AbortSignal): Promise<AccountSnapshot> {
    return this.request('provider_auth_start', { mobile: true }, signal);
  }

  sendPhoneLoginCode(
    phone: string,
    countryCode: number,
    signal?: AbortSignal,
  ): Promise<PhoneLoginCodeResult> {
    return this.request('provider_auth_phone_send', { phone, countryCode }, signal);
  }

  verifyPhoneLogin(
    attemptId: string,
    authCode: string,
    signal?: AbortSignal,
  ): Promise<AccountSnapshot> {
    return this.request('provider_auth_phone_verify', { attemptId, authCode }, signal);
  }

  verifyPhoneLoginSecurity(
    securityUrl: string,
    signal?: AbortSignal,
  ): Promise<PhoneSecurityVerificationResult> {
    return nativeProviderRequest(
      'qqmusic_auth_phone_security',
      { securityUrl },
      signal,
      this.displayName,
    );
  }

  heartbeatQrLogin(
    attemptId: string,
    ownerLeaseId: string,
    signal?: AbortSignal,
  ): Promise<AccountSnapshot> {
    return this.request('provider_auth_heartbeat', { attemptId, ownerLeaseId }, signal);
  }

  cancelQrLogin(attemptId: string, signal?: AbortSignal): Promise<AccountSnapshot> {
    return this.request('provider_auth_cancel', { attemptId }, signal);
  }

  refreshQrLogin(attemptId: string | null, signal?: AbortSignal): Promise<AccountSnapshot> {
    return this.request('provider_auth_refresh', { attemptId }, signal);
  }

  signOut(signal?: AbortSignal): Promise<AccountSnapshot> {
    return this.request('provider_sign_out', {}, signal);
  }

  getFavoriteSongs(cursor?: string, limit = 50, signal?: AbortSignal): Promise<Page<Song>> {
    return this.request('provider_favorite_songs', { cursor: cursor ?? null, limit }, signal);
  }

  getAccountPlaylists(
    cursor?: string,
    limit = 50,
    signal?: AbortSignal,
  ): Promise<Page<AccountPlaylistSummary>> {
    return this.request('provider_account_playlists', { cursor: cursor ?? null, limit }, signal);
  }

  getAccountPlaylistTracks(
    playlist: AccountPlaylistSummary,
    cursor?: string,
    limit = 50,
    signal?: AbortSignal,
  ): Promise<AccountPlaylistDetail> {
    return this.request(
      'provider_account_playlist_tracks',
      { playlist, cursor: cursor ?? null, limit },
      signal,
    );
  }

  getAccountRecentlyPlayed(
    cursor?: string,
    limit = 50,
    signal?: AbortSignal,
  ): Promise<Page<RemotePlayHistoryItem>> {
    return this.request(
      'provider_account_recently_played',
      { cursor: cursor ?? null, limit },
      signal,
    );
  }

  setFavorite(
    request: FavoriteMutationRequest,
    signal?: AbortSignal,
  ): Promise<FavoriteMutationResult> {
    return this.request('provider_set_favorite', { request }, signal);
  }

  createPlaylist(
    request: CreatePlaylistRequest,
    signal?: AbortSignal,
  ): Promise<PlaylistMutationResult> {
    return this.request('provider_create_playlist', { request }, signal);
  }

  renamePlaylist(
    request: RenamePlaylistRequest,
    signal?: AbortSignal,
  ): Promise<PlaylistMutationResult> {
    return this.request('provider_rename_playlist', { request }, signal);
  }

  addPlaylistTrack(
    request: PlaylistTrackMutationRequest,
    signal?: AbortSignal,
  ): Promise<PlaylistMutationResult> {
    return this.request('provider_add_playlist_track', { request }, signal);
  }

  removePlaylistTrack(
    request: PlaylistTrackMutationRequest,
    signal?: AbortSignal,
  ): Promise<PlaylistMutationResult> {
    return this.request('provider_remove_playlist_track', { request }, signal);
  }

  deletePlaylist(
    request: DeletePlaylistRequest,
    signal?: AbortSignal,
  ): Promise<PlaylistMutationResult> {
    return this.request('provider_delete_playlist', { request }, signal);
  }

  setPlaylistCollected(
    request: CollectPlaylistRequest,
    signal?: AbortSignal,
  ): Promise<PlaylistMutationResult> {
    return this.request('provider_set_playlist_collected', { request }, signal);
  }
}

class NativeAccountShareMusicProvider
  extends NativeAccountMusicProvider
  implements ShareMusicProvider
{
  getSongShareTarget(id: EntityId, signal?: AbortSignal): Promise<ShareTarget> {
    return nativeProviderRequest(
      'catalog_share_song',
      { providerId: this.id, profileId: this.profileId, id },
      signal,
      this.displayName,
    );
  }
}

export function createNativeMusicProvider(
  descriptor: ProviderDescriptor,
  profileId = DEFAULT_PROFILE_ID,
): MusicProvider {
  if (descriptor.capabilities.account && descriptor.capabilities.share) {
    return new NativeAccountShareMusicProvider(descriptor, profileId);
  }
  if (descriptor.capabilities.account) return new NativeAccountMusicProvider(descriptor, profileId);
  if (descriptor.capabilities.share) return new NativeShareMusicProvider(descriptor, profileId);
  return new NativeMusicProvider(descriptor, profileId);
}
