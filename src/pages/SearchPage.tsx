import { matchesShortcut, settingShortcuts } from '../application/setting-shortcuts';
import { hostCapabilities } from '../application/host-capabilities';
import { LoaderCircle, Search, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { usePlayerStore } from '../application/player-store';
import { useMusicProvider } from '../application/provider-context';
import type { AppRoute } from '../application/navigation';
import { useCatalogSearch } from '../application/use-catalog-search';
import { EntityLink } from '../components/EntityLink';
import { MediaCard } from '../components/MediaCard';
import { TrackList } from '../components/TrackList';
import { Artwork } from '../components/ui/Artwork';
import { EmptyState } from '../components/ui/EmptyState';
import { IconButton } from '../components/ui/IconButton';
import { PageHeading } from '../components/ui/PageHeading';
import { SectionHeading } from '../components/ui/SectionHeading';
import { Tabs } from '../components/ui/Tabs';
import { formatDuration } from '../utils/format';
import type {
  AlbumPreview,
  ArtistPreview,
  CatalogSearchKind,
  HomeFeed,
  MvPreview,
  PlaylistPreview,
  Song,
} from '../domain/music';

interface SearchPageProps {
  initialQuery?: string;
  feed?: HomeFeed | null;
  onNavigate: (route: AppRoute) => void;
}

const tabOrder: readonly CatalogSearchKind[] = ['song', 'artist', 'album', 'playlist', 'mv'];
const SEARCH_DEBOUNCE_MS = 280;

export function SearchPage({ initialQuery = '', feed, onNavigate }: SearchPageProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'search' });
  const { t: errors } = useTranslation('errors');
  const { t: details } = useTranslation('details');
  const { t: settings } = useTranslation('settings');
  const { t: nav } = useTranslation('navigation');
  const { t: player } = useTranslation('player');
  const provider = useMusicProvider();
  const playTracks = usePlayerStore((state) => state.playTracks);
  const [inputValue, setInputValue] = useState(initialQuery);
  const [requestQuery, setRequestQuery] = useState(initialQuery.trim());
  const [isComposing, setIsComposing] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);
  const loadMoreTargetRef = useRef<HTMLDivElement>(null);
  const normalizedInput = inputValue.trim();
  const commandsMode = normalizedInput.startsWith('/');
  const commands = commandsMode
    ? [
        ...settingShortcuts(settings, details, hostCapabilities()).map(({ key, title }) => ({
          key,
          title,
          run: () => onNavigate({ page: 'settings', setting: key }),
        })),
        ...(['settings', 'home', 'explore', 'library', 'favorites'] as const).map((page) => ({
          key: page,
          title: nav(page),
          run: () => onNavigate({ page }),
        })),
        { key: 'next', title: player('next'), run: () => usePlayerStore.getState().next() },
        {
          key: 'previous',
          title: player('previous'),
          run: () => usePlayerStore.getState().previous(),
        },
        {
          key: 'showQueue',
          title: player('showQueue'),
          run: () => usePlayerStore.getState().toggleQueue(),
        },
      ].filter(({ title }) => matchesShortcut(title, normalizedInput.slice(1)))
    : [];
  const search = useCatalogSearch({
    provider,
    query: commandsMode || requestQuery.startsWith('/') ? '' : requestQuery,
  });
  const category = search.categories[search.activeKind];
  const loadMore = search.loadMore;
  const searchKinds = provider.getMusicVideo ? tabOrder : tabOrder.filter((kind) => kind !== 'mv');
  const categoryLabel = t(categoryLabelKey(search.activeKind));
  const queryPending = normalizedInput !== search.query;
  const searching = Boolean(
    !commandsMode &&
    normalizedInput &&
    (queryPending ||
      category.status === 'loading' ||
      category.status === 'idle' ||
      category.loadingMore),
  );

  useEffect(() => inputRef.current?.focus(), []);

  useEffect(() => {
    if (isComposing) return;
    const timer = window.setTimeout(
      () => setRequestQuery(normalizedInput),
      normalizedInput ? SEARCH_DEBOUNCE_MS : 0,
    );
    return () => window.clearTimeout(timer);
  }, [isComposing, normalizedInput]);

  useEffect(() => {
    const target = loadMoreTargetRef.current;
    if (
      !target ||
      !normalizedInput ||
      queryPending ||
      category.status !== 'ready' ||
      !category.hasMore ||
      category.loadingMore ||
      category.paginationError !== null ||
      typeof IntersectionObserver === 'undefined'
    ) {
      return;
    }

    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) void loadMore();
      },
      { rootMargin: '360px 0px' },
    );
    observer.observe(target);
    return () => observer.disconnect();
  }, [
    category.hasMore,
    category.loadingMore,
    category.paginationError,
    category.status,
    normalizedInput,
    queryPending,
    loadMore,
  ]);

  return (
    <div className="page standard-page search-page">
      <form
        className="search-page__field"
        data-searching={searching || undefined}
        role="search"
        onSubmit={(event) => {
          event.preventDefault();
          if (commandsMode) {
            if (!isComposing) commands[0]?.run();
            return;
          }
          setRequestQuery(normalizedInput);
          inputRef.current?.blur();
        }}
      >
        <Search size={20} />
        <input
          ref={inputRef}
          enterKeyHint="search"
          value={inputValue}
          onChange={(event) => setInputValue(event.target.value)}
          onCompositionStart={() => setIsComposing(true)}
          onCompositionEnd={(event) => {
            setIsComposing(false);
            setInputValue(event.currentTarget.value);
          }}
          placeholder={t('placeholder')}
          aria-label={t('label')}
        />
        {inputValue && (
          <IconButton label={t('clear')} size="small" onClick={() => setInputValue('')}>
            <X size={16} />
          </IconButton>
        )}
      </form>

      {!normalizedInput && <p className="search-command-hint">{details('commandHint')}</p>}
      {commandsMode ? (
        <section aria-label={details('commands')} className="settings-card search-commands">
          <h2>{details('commands')}</h2>
          {commands.length ? (
            commands.map(({ key, title, run }) => (
              <button type="button" className="button button--quiet" key={key} onClick={run}>
                {title}
              </button>
            ))
          ) : (
            <p>{details('empty')}</p>
          )}
        </section>
      ) : !normalizedInput ? (
        <>
          <PageHeading
            className="search-page__intro"
            title={t('introTitle')}
            description={
              provider.id === 'qqmusic'
                ? t('introQq')
                : provider.id === 'fake'
                  ? t('introOffline')
                  : t('introPlatform', { provider: provider.displayName })
            }
          />
          <section className="content-section content-section--last">
            <SectionHeading title={t('browsePlaylists')} />
            {feed && feed.madeForYou.length > 0 ? (
              <div className="media-grid media-grid--four">
                {feed.madeForYou.map((playlist) => (
                  <MediaCard
                    key={playlist.id}
                    item={playlist}
                    type="playlist"
                    onOpen={() => onNavigate({ page: 'playlist', id: playlist.id })}
                    onPlay={(origin) => playTracks(playlist.tracks, undefined, undefined, origin)}
                  />
                ))}
              </div>
            ) : (
              <p className="search-page__placeholder">{t('noPlaylists')}</p>
            )}
          </section>
        </>
      ) : (
        <div className="search-results">
          <PageHeading className="search-results__heading" title={`“${normalizedInput}”`} />
          <Tabs
            items={searchKinds.map((kind) => ({ id: kind, label: t(categoryLabelKey(kind)) }))}
            activeId={search.activeKind}
            onSelect={search.setActiveKind}
            label={t('tabsLabel')}
            idPrefix="search-tab"
            panelId="search-tabpanel"
          />
          <section
            id="search-tabpanel"
            role="tabpanel"
            aria-labelledby={`search-tab-${search.activeKind}`}
            aria-busy={
              queryPending ||
              category.status === 'loading' ||
              category.status === 'idle' ||
              category.loadingMore
            }
            tabIndex={0}
          >
            {queryPending || category.status === 'loading' || category.status === 'idle' ? (
              <EmptyState
                icon={<Search size={24} />}
                title={t('loadingCategory', { category: categoryLabel })}
                announce="status"
              />
            ) : category.status === 'error' ? (
              <EmptyState
                icon={<Search size={24} />}
                tone="error"
                title={t('unavailable')}
                description={searchErrorMessage(category.error, errors)}
                announce="alert"
                action={
                  <button
                    type="button"
                    className="button button--secondary"
                    onClick={() => void search.retry()}
                  >
                    {t('retry')}
                  </button>
                }
              />
            ) : category.items.length === 0 ? (
              <EmptyState
                icon={<Search size={24} />}
                title={t('noMatches', { query: normalizedInput })}
                description={t('emptyCategory', { category: categoryLabel.toLowerCase() })}
              />
            ) : (
              <>
                {search.activeKind === 'song' && (
                  <section className="content-section search-results__songs">
                    <TrackList
                      tracks={category.items as Song[]}
                      showAlbum
                      showSubtitle
                      compact
                      origin={{
                        title: search.query,
                        route: { page: 'search', query: search.query },
                      }}
                    />
                  </section>
                )}
                {search.activeKind === 'artist' && (
                  <PreviewGrid kind="artist" items={category.items as ArtistPreview[]} />
                )}
                {search.activeKind === 'album' && (
                  <PreviewGrid kind="album" items={category.items as AlbumPreview[]} />
                )}
                {search.activeKind === 'playlist' && (
                  <PreviewGrid kind="playlist" items={category.items as PlaylistPreview[]} />
                )}
                {search.activeKind === 'mv' && (
                  <PreviewGrid kind="mv" items={category.items as MvPreview[]} />
                )}
              </>
            )}
            {category.status === 'ready' && category.paginationError !== null && (
              <div className="search-results__error" role="alert">
                <span>{t('paginationFailed', { category: categoryLabel.toLowerCase() })}</span>{' '}
                <button type="button" onClick={() => void search.retryLoadMore()}>
                  {t('retry')}
                </button>
              </div>
            )}
            {category.status === 'ready' &&
              category.hasMore &&
              category.paginationError === null && (
                <div
                  ref={loadMoreTargetRef}
                  className="search-results__sentinel"
                  data-yaqmc="search-load-sentinel"
                  role={category.loadingMore ? 'status' : undefined}
                  aria-label={category.loadingMore ? t('loading') : undefined}
                >
                  {category.loadingMore && <LoaderCircle size={20} aria-hidden="true" />}
                </div>
              )}
          </section>
        </div>
      )}
    </div>
  );
}

function PreviewGrid({
  kind,
  items,
}: {
  kind: 'artist' | 'album' | 'playlist' | 'mv';
  items: ArtistPreview[] | AlbumPreview[] | PlaylistPreview[] | MvPreview[];
}) {
  const { t } = useTranslation('pages', { keyPrefix: 'search' });
  return (
    <div className="catalog-preview-grid">
      {items.map((item, index) =>
        kind === 'artist' ? (
          <article className="catalog-preview-card" key={`${kind}-${item.id.trim() || index}`}>
            <EntityLink
              entity="artist"
              id={item.id}
              className="catalog-preview-card__link"
              ariaLabel={(item as ArtistPreview).name}
            >
              <Artwork artwork={(item as ArtistPreview).artwork} />
              <strong>{(item as ArtistPreview).name}</strong>
            </EntityLink>
          </article>
        ) : kind === 'album' ? (
          <article className="catalog-preview-card" key={`${kind}-${item.id.trim() || index}`}>
            <EntityLink
              entity="album"
              id={item.id}
              className="catalog-preview-card__link"
              ariaLabel={(item as AlbumPreview).title}
            >
              <Artwork artwork={(item as AlbumPreview).artwork} />
              <strong>{(item as AlbumPreview).title}</strong>
            </EntityLink>
            <EntityLink
              entity="artist"
              id={(item as AlbumPreview).artist.id}
              className="catalog-preview-card__artist"
              ariaLabel={(item as AlbumPreview).artist.name}
            >
              {(item as AlbumPreview).artist.name}
            </EntityLink>
            {(item as AlbumPreview).releaseYear > 0 && (
              <span className="catalog-preview-card__year">
                {(item as AlbumPreview).releaseYear}
              </span>
            )}
          </article>
        ) : kind === 'playlist' ? (
          <article className="catalog-preview-card" key={`${kind}-${item.id.trim() || index}`}>
            <EntityLink
              entity="playlist"
              id={item.id}
              className="catalog-preview-card__link"
              ariaLabel={(item as PlaylistPreview).title}
            >
              <Artwork artwork={(item as PlaylistPreview).artwork} />
              <strong>{(item as PlaylistPreview).title}</strong>
            </EntityLink>
            {(item as PlaylistPreview).creator && (
              <span className="catalog-preview-card__artist">
                {(item as PlaylistPreview).creator}
              </span>
            )}
            <span className="catalog-preview-card__year">
              {t('playlistTrackCount', { count: (item as PlaylistPreview).trackCount })}
            </span>
          </article>
        ) : (
          <article className="catalog-preview-card" key={`${kind}-${item.id.trim() || index}`}>
            <EntityLink
              entity="mv"
              id={item.id}
              className="catalog-preview-card__link"
              ariaLabel={(item as MvPreview).title}
            >
              <Artwork artwork={(item as MvPreview).artwork} />
              <strong>{(item as MvPreview).title}</strong>
            </EntityLink>
            {(item as MvPreview).artist && (
              <span className="catalog-preview-card__artist">{(item as MvPreview).artist}</span>
            )}
            {(item as MvPreview).durationMs > 0 && (
              <span className="catalog-preview-card__year">
                {formatDuration((item as MvPreview).durationMs)}
              </span>
            )}
          </article>
        ),
      )}
    </div>
  );
}

function categoryLabelKey(
  kind: CatalogSearchKind,
): 'songs' | 'artists' | 'albums' | 'playlists' | 'mvs' {
  switch (kind) {
    case 'song':
      return 'songs';
    case 'artist':
      return 'artists';
    case 'album':
      return 'albums';
    case 'playlist':
      return 'playlists';
    case 'mv':
      return 'mvs';
  }
}

function searchErrorMessage(
  error: unknown,
  translate: (key: 'offline' | 'timeout' | 'rateLimited' | 'searchFailed') => string,
): string {
  if (error && typeof error === 'object' && 'code' in error) {
    const code = String((error as { code: unknown }).code);
    if (code === 'offline') return translate('offline');
    if (code === 'timeout') return translate('timeout');
    if (code === 'rate-limited') return translate('rateLimited');
  }
  return translate('searchFailed');
}
