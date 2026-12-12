import { Clapperboard, Disc3, ListMusic, Play, Shuffle } from 'lucide-react';
import { useState, type CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from '../application/navigation-context';
import { usePlayerStore } from '../application/player-store';
import { useMusicProvider } from '../application/provider-context';
import {
  useArtistCatalog,
  type ArtistCatalogCategoryState,
} from '../application/use-artist-catalog';
import { CoverCard } from '../components/CoverCard';
import { TrackList } from '../components/TrackList';
import { Artwork } from '../components/ui/Artwork';
import { EmptyState } from '../components/ui/EmptyState';
import { Tabs } from '../components/ui/Tabs';
import type { AlbumPreview, Artist, ArtistCatalogKind, MvPreview, Song } from '../domain/music';

type ArtistSection = 'top' | ArtistCatalogKind;

const baseTabOrder: ArtistSection[] = ['top', 'song', 'album'];

export function ArtistPage({ artist }: { artist: Artist }) {
  const { t } = useTranslation('pages', { keyPrefix: 'artist' });
  const { t: common } = useTranslation('common');
  const { t: errors } = useTranslation('errors');
  const provider = useMusicProvider();
  const playTracks = usePlayerStore((state) => state.playTracks);
  const tabOrder = provider.getMusicVideo ? [...baseTabOrder, 'mv' as const] : baseTabOrder;
  const [selection, setSelection] = useState<{ artistId: string; section: ArtistSection }>({
    artistId: artist.id,
    section: 'top',
  });
  const activeSection = selection.artistId === artist.id ? selection.section : 'top';
  const activeKind = activeSection === 'top' ? null : activeSection;
  const catalog = useArtistCatalog({ provider, artistId: artist.id, activeKind });
  const description = artist.description.trim();

  const selectSection = (section: ArtistSection) => {
    setSelection({ artistId: artist.id, section });
  };
  return (
    <div className="page detail-page artist-page">
      <section
        className="detail-hero artist-page__hero"
        style={{ '--detail-color': artist.artwork.dominantColor } as CSSProperties}
      >
        <Artwork
          artwork={artist.artwork}
          className="detail-hero__art"
          loading="eager"
          purpose="large"
        />
        <div className="detail-hero__copy">
          <p className="eyebrow">{t('eyebrow')}</p>
          <h1>{artist.name}</h1>
          <p className="detail-hero__meta">
            <span>{common('albumCount', { count: artist.albums.length })}</span>
            <span>·</span>
            <span>{common('songCount', { count: artist.topSongs.length })}</span>
          </p>
          <div className="detail-hero__actions">
            <button
              type="button"
              className="button button--primary"
              disabled={artist.topSongs.length === 0}
              onClick={() => playTracks(artist.topSongs, undefined, false)}
            >
              <Play size={16} fill="currentColor" />
              {t('play')}
            </button>
            <button
              type="button"
              className="button button--secondary"
              disabled={artist.topSongs.length === 0}
              onClick={() => playTracks(artist.topSongs, undefined, true)}
            >
              <Shuffle size={16} />
              {t('shuffle')}
            </button>
          </div>
        </div>
      </section>

      {description && (
        <section className="artist-page__bio" aria-labelledby="artist-biography-heading">
          <h2 id="artist-biography-heading">{t('description', { name: artist.name })}</h2>
          <p>{description}</p>
        </section>
      )}

      <Tabs
        items={tabOrder.map((section) => ({ id: section, label: sectionLabel(section, t) }))}
        activeId={activeSection}
        onSelect={selectSection}
        label={t('tabsLabel')}
        idPrefix="artist-tab"
        panelId={(id) => `artist-tabpanel-${id}`}
        className="artist-page__tabs"
      />

      <section
        id="artist-tabpanel-top"
        className="detail-track-section artist-page__tabpanel"
        role="tabpanel"
        aria-labelledby="artist-tab-top"
        hidden={activeSection !== 'top'}
        tabIndex={0}
      >
        {artist.topSongs.length > 0 ? (
          <TrackList tracks={artist.topSongs} showAlbum titleTarget="album-first" />
        ) : (
          <ArtistEmptyState label={t('emptySongs')} icon="song" />
        )}
      </section>

      <section
        id="artist-tabpanel-song"
        className="artist-page__tabpanel"
        role="tabpanel"
        aria-labelledby="artist-tab-song"
        aria-busy={isBusy(catalog.categories.song)}
        hidden={activeSection !== 'song'}
        tabIndex={0}
      >
        <ArtistCatalogContent
          kind="song"
          category={catalog.categories.song}
          errorMessage={(error) => artistCatalogErrorMessage(error, errors)}
          onRetry={catalog.retry}
          onRetryLoadMore={catalog.retryLoadMore}
          onLoadMore={catalog.loadMore}
        />
      </section>

      <section
        id="artist-tabpanel-album"
        className="artist-page__tabpanel artist-page__albums"
        role="tabpanel"
        aria-labelledby="artist-tab-album"
        aria-busy={isBusy(catalog.categories.album)}
        hidden={activeSection !== 'album'}
        tabIndex={0}
      >
        <ArtistCatalogContent
          kind="album"
          category={catalog.categories.album}
          errorMessage={(error) => artistCatalogErrorMessage(error, errors)}
          onRetry={catalog.retry}
          onRetryLoadMore={catalog.retryLoadMore}
          onLoadMore={catalog.loadMore}
        />
      </section>

      {provider.getMusicVideo && (
        <section
          id="artist-tabpanel-mv"
          className="artist-page__tabpanel artist-page__albums"
          role="tabpanel"
          aria-labelledby="artist-tab-mv"
          aria-busy={isBusy(catalog.categories.mv)}
          hidden={activeSection !== 'mv'}
          tabIndex={0}
        >
          <ArtistCatalogContent
            kind="mv"
            category={catalog.categories.mv}
            errorMessage={(error) => artistCatalogErrorMessage(error, errors)}
            onRetry={catalog.retry}
            onRetryLoadMore={catalog.retryLoadMore}
            onLoadMore={catalog.loadMore}
          />
        </section>
      )}
    </div>
  );
}

function ArtistCatalogContent({
  kind,
  category,
  errorMessage,
  onRetry,
  onRetryLoadMore,
  onLoadMore,
}: {
  kind: ArtistCatalogKind;
  category: ArtistCatalogCategoryState;
  errorMessage: (error: unknown) => string;
  onRetry: () => Promise<void>;
  onRetryLoadMore: () => Promise<void>;
  onLoadMore: () => Promise<void>;
}) {
  const { t } = useTranslation('pages', { keyPrefix: 'artist' });
  const label = kind === 'song' ? t('allSongs') : kind === 'album' ? t('allAlbums') : t('allMvs');

  if (category.status === 'idle' || category.status === 'loading') {
    return <ArtistEmptyState label={t('loading', { category: label })} icon={kind} status />;
  }
  if (category.status === 'error') {
    return (
      <EmptyState
        size="inline"
        tone="error"
        titleAs="h3"
        className="artist-page__empty"
        icon={catalogIcon(kind)}
        title={t('unavailable', { category: label })}
        description={errorMessage(category.error)}
        announce="alert"
        action={
          <button type="button" className="button button--secondary" onClick={() => void onRetry()}>
            {t('retry')}
          </button>
        }
      />
    );
  }
  if (category.items.length === 0 && !category.hasMore) {
    return (
      <ArtistEmptyState
        label={
          kind === 'song' ? t('emptySongs') : kind === 'album' ? t('emptyAlbums') : t('emptyMvs')
        }
        icon={kind}
      />
    );
  }

  return (
    <>
      {category.items.length === 0 ? (
        <ArtistEmptyState
          label={
            kind === 'song' ? t('emptySongs') : kind === 'album' ? t('emptyAlbums') : t('emptyMvs')
          }
          icon={kind}
        />
      ) : kind === 'song' ? (
        <TrackList tracks={category.items as Song[]} showAlbum compact titleTarget="album-first" />
      ) : kind === 'album' ? (
        <ArtistAlbumGrid albums={category.items as AlbumPreview[]} />
      ) : (
        <ArtistMvGrid videos={category.items as MvPreview[]} />
      )}
      {category.paginationError && (
        <div className="search-results__error" role="alert">
          <span>{t('paginationFailed', { category: label.toLowerCase() })}</span>{' '}
          <button type="button" onClick={() => void onRetryLoadMore()}>
            {t('retry')}
          </button>
        </div>
      )}
      {category.hasMore && !category.paginationError && (
        <button
          type="button"
          className="button button--secondary search-results__more"
          disabled={category.loadingMore}
          onClick={() => void onLoadMore()}
        >
          {category.loadingMore
            ? t('loadingMore', { category: label.toLowerCase() })
            : t('loadMore', { category: label.toLowerCase() })}
        </button>
      )}
    </>
  );
}

function ArtistMvGrid({ videos }: { videos: MvPreview[] }) {
  const { t } = useTranslation('pages', { keyPrefix: 'artist' });
  const navigate = useNavigate();
  return (
    <div className="media-grid media-grid--four">
      {videos.map((video, index) => (
        <CoverCard
          key={video.id.trim() || `missing-mv:${index}`}
          title={video.title}
          subtitle={video.artist}
          cover={video.artwork}
          openLabel={t('openMv', { title: video.title })}
          onOpen={video.id.trim() ? () => navigate?.({ page: 'mv', id: video.id }) : undefined}
        />
      ))}
    </div>
  );
}

function ArtistAlbumGrid({ albums }: { albums: AlbumPreview[] }) {
  const { t } = useTranslation('pages', { keyPrefix: 'artist' });
  const navigate = useNavigate();
  return (
    <div className="media-grid media-grid--four">
      {albums.map((album, index) => (
        <CoverCard
          key={album.id.trim() || `missing-album:${index}`}
          title={album.title}
          subtitle={album.releaseYear > 0 ? String(album.releaseYear) : undefined}
          cover={album.artwork}
          openLabel={t('openAlbum', { title: album.title })}
          onOpen={album.id.trim() ? () => navigate?.({ page: 'album', id: album.id }) : undefined}
        />
      ))}
    </div>
  );
}

function ArtistEmptyState({
  label,
  icon,
  status = false,
}: {
  label: string;
  icon: ArtistCatalogKind;
  status?: boolean;
}) {
  return (
    <EmptyState
      size="inline"
      titleAs="h3"
      className="artist-page__empty"
      icon={catalogIcon(icon)}
      title={label}
      announce={status ? 'status' : undefined}
    />
  );
}

function catalogIcon(kind: ArtistCatalogKind) {
  if (kind === 'song') return <ListMusic size={24} />;
  if (kind === 'album') return <Disc3 size={24} />;
  return <Clapperboard size={24} />;
}

function isBusy(category: ArtistCatalogCategoryState): boolean {
  return category.status === 'idle' || category.status === 'loading' || category.loadingMore;
}

function sectionLabel(
  section: ArtistSection,
  translate: (key: 'topSongs' | 'allSongs' | 'allAlbums' | 'allMvs') => string,
): string {
  if (section === 'top') return translate('topSongs');
  if (section === 'song') return translate('allSongs');
  if (section === 'album') return translate('allAlbums');
  return translate('allMvs');
}

function artistCatalogErrorMessage(
  error: unknown,
  translate: (key: 'offline' | 'timeout' | 'rateLimited' | 'catalogFailed') => string,
): string {
  if (error && typeof error === 'object' && 'code' in error) {
    const code = String((error as { code: unknown }).code);
    if (code === 'offline') return translate('offline');
    if (code === 'timeout') return translate('timeout');
    if (code === 'rate-limited') return translate('rateLimited');
  }
  return translate('catalogFailed');
}
