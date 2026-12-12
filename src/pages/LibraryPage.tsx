import { CircleAlert, LogIn, Play } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { AccountListResource, LibraryResource } from '../application/account-runtime';
import type { AppRoute } from '../application/navigation';
import { usePlayerStore } from '../application/player-store';
import type {
  AccountPlaylistSummary,
  AccountSnapshot,
  RemotePlayHistoryItem,
  Song,
} from '../domain/music';
import { TrackList } from '../components/TrackList';
import { Artwork } from '../components/ui/Artwork';
import { EmptyState } from '../components/ui/EmptyState';
import { PageHeading } from '../components/ui/PageHeading';

export type AccountLibraryView = AccountListResource;

interface LibraryPageProps {
  view: AccountLibraryView;
  snapshot: AccountSnapshot;
  favorites: LibraryResource<Song[]>;
  playlists: LibraryResource<AccountPlaylistSummary[]>;
  recent: LibraryResource<RemotePlayHistoryItem[]>;
  onNavigate: (route: AppRoute) => void;
  onSignIn: () => void;
  onRetry: (resource: AccountListResource) => void;
  onLoadMore: (resource: AccountListResource) => void;
}

function resourceData<T>(resource: LibraryResource<T>): T | null {
  if (resource.status === 'ready' || resource.status === 'stale') return resource.data;
  if (resource.status === 'loading' || resource.status === 'error') return resource.data;
  return null;
}

function canLoadMore<T>(resource: LibraryResource<T>): boolean {
  return resource.status === 'ready' && resource.nextCursor !== null;
}

export function LibraryPage({
  view,
  snapshot,
  favorites,
  playlists,
  recent,
  onNavigate,
  onSignIn,
  onRetry,
  onLoadMore,
}: LibraryPageProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'library' });
  const { t: common } = useTranslation('common');
  const playTracks = usePlayerStore((state) => state.playTracks);
  const title = t(
    view === 'favorites'
      ? 'favoriteSongs'
      : view === 'playlists'
        ? 'myPlaylists'
        : 'recentlyPlayed',
  );

  if (snapshot.state !== 'authenticated') {
    const reauthentication =
      snapshot.state === 'session-expired' || snapshot.state === 'reauthentication-required';
    const pending =
      snapshot.state === 'restoring-session' ||
      snapshot.state === 'starting-login' ||
      snapshot.state === 'waiting-for-scan' ||
      snapshot.state === 'waiting-for-confirmation';
    return (
      <div className="page standard-page library-page">
        <PageHeading title={pending ? t('checkingAccount') : t('signInHeading', { title })} />
        <EmptyState
          icon={<LogIn size={24} />}
          title={pending ? t('checkingAccount') : undefined}
          description={
            pending
              ? t('checkingAccountBody')
              : reauthentication
                ? t('reauthBody')
                : t('signInBody')
          }
          announce={pending ? 'status' : undefined}
          action={
            pending ? undefined : (
              <button type="button" className="button button--primary" onClick={onSignIn}>
                {reauthentication ? t('reauthenticate') : t('signIn')}
              </button>
            )
          }
        />
      </div>
    );
  }

  function renderResource<T>(
    resourceName: AccountListResource,
    resource: LibraryResource<T>,
    renderContent: (data: T) => ReactNode,
  ): ReactNode {
    const data = resourceData(resource);
    const initialLoading = resource.status === 'idle' || (resource.status === 'loading' && !data);
    const initialError = resource.status === 'error' && !data;

    if (initialLoading) {
      return (
        <EmptyState
          size="inline"
          title={t('loading', { title })}
          announce="status"
          className="library-page__state"
        />
      );
    }
    if (resource.status === 'account-required') {
      return (
        <EmptyState
          size="inline"
          className="library-page__state"
          icon={<LogIn size={24} />}
          title={t('signIn')}
          description={t('signInBody')}
          action={
            <button type="button" className="button button--primary" onClick={onSignIn}>
              {t('signIn')}
            </button>
          }
        />
      );
    }
    if (resource.status === 'reauthentication-required') {
      return (
        <EmptyState
          size="inline"
          className="library-page__state"
          icon={<LogIn size={24} />}
          title={t('reauthenticate')}
          description={t('reauthBody')}
          action={
            <button type="button" className="button button--primary" onClick={onSignIn}>
              {t('reauthenticate')}
            </button>
          }
        />
      );
    }
    if (initialError && resource.status === 'error') {
      return (
        <EmptyState
          size="inline"
          tone="error"
          titleAs="h2"
          className="library-page__state"
          icon={<CircleAlert size={24} />}
          title={title}
          description={t(`errors.${resource.error}`)}
          announce="alert"
          action={
            <button
              type="button"
              className="button button--secondary"
              onClick={() => onRetry(resourceName)}
            >
              {common('retry')}
            </button>
          }
        />
      );
    }
    if (resource.status === 'empty') {
      return (
        <EmptyState
          size="inline"
          titleAs="h2"
          className="library-page__state"
          title={t('empty', { title })}
          action={
            <button
              type="button"
              className="button button--secondary"
              onClick={() => onRetry(resourceName)}
            >
              {common('retry')}
            </button>
          }
        />
      );
    }
    if (!data) return null;

    return (
      <>
        {resource.status === 'stale' && (
          <div className="account-library-notice" role="status">
            <span>{t('stale')}</span>
            <button type="button" onClick={() => onRetry(resourceName)}>
              {common('retry')}
            </button>
          </div>
        )}
        {resource.status === 'error' && (
          <div className="account-library-notice account-library-notice--error" role="status">
            <span>{t(`errors.${resource.error}`)}</span>
            <button type="button" onClick={() => onRetry(resourceName)}>
              {common('retry')}
            </button>
          </div>
        )}
        {resource.status === 'loading' && (
          <div className="account-library-notice" role="status">
            {t('loadingMore')}
          </div>
        )}

        {renderContent(data)}

        {(canLoadMore(resource) || resource.status === 'loading') && (
          <div className="account-library-pagination">
            <button
              type="button"
              disabled={resource.status === 'loading'}
              onClick={() => onLoadMore(resourceName)}
            >
              {resource.status === 'loading' ? t('loadingMore') : t('loadMore')}
            </button>
          </div>
        )}
      </>
    );
  }

  return (
    <div className="page standard-page library-page" data-library-view={view}>
      <PageHeading
        title={title}
        description={view === 'recent' ? t('remoteHistoryLabel') : undefined}
      />

      {view === 'favorites'
        ? renderResource('favorites', favorites, (songs) => (
            <section className="content-section content-section--last">
              <div className="list-toolbar">
                <span>{common('songCount', { count: songs.length })}</span>
                <button
                  type="button"
                  className="button button--secondary"
                  onClick={() => playTracks(songs)}
                >
                  <Play size={15} fill="currentColor" /> {t('playAll')}
                </button>
              </div>
              <TrackList tracks={songs} showAlbum compact />
            </section>
          ))
        : view === 'recent'
          ? renderResource('recent', recent, (items) => (
              <section className="content-section content-section--last">
                <TrackList tracks={items.map((item) => item.song)} showAlbum compact />
              </section>
            ))
          : renderResource('playlists', playlists, (items) => (
              <section className="content-section content-section--last">
                <div className="account-playlist-grid">
                  {items.map((playlist) => (
                    <button
                      type="button"
                      className="account-playlist-card"
                      key={playlist.id}
                      onClick={() => onNavigate({ page: 'account-playlist', playlist })}
                    >
                      <Artwork artwork={playlist.artwork} />
                      <span className="account-playlist-card__copy">
                        <strong>{playlist.title}</strong>
                        <small>
                          {playlist.owner.displayName} ·{' '}
                          {common('songCount', { count: playlist.trackCount })}
                        </small>
                        <small>
                          {playlist.ownership === 'owned'
                            ? t('ownedPlaylist')
                            : playlist.ownership === 'favorite'
                              ? t('favoriteCollection')
                              : playlist.ownership === 'system'
                                ? t('systemCollection')
                                : t('savedPlaylist')}
                        </small>
                      </span>
                    </button>
                  ))}
                </div>
              </section>
            ))}
    </div>
  );
}
