import { Play } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { openExternalUrl } from '../application/external-links';
import type { AppRoute } from '../application/navigation';
import { usePlayerStore } from '../application/player-store';
import { useMusicProvider } from '../application/provider-context';
import { useDiscover } from '../application/use-discover';
import { CoverCard } from '../components/CoverCard';
import { MediaCard } from '../components/MediaCard';
import { PageHeading } from '../components/ui/PageHeading';
import { SectionHeading } from '../components/ui/SectionHeading';
import { Tabs } from '../components/ui/Tabs';
import type { DiscoverFeed, FeaturedCard, FeaturedCardTarget } from '../domain/music';

type DiscoverTab =
  'featured' | 'charts' | 'newSongs' | 'newAlbums' | 'categories' | 'newMvs' | 'podcasts';

const tabOrder: readonly DiscoverTab[] = [
  'featured',
  'charts',
  'newSongs',
  'newAlbums',
  'categories',
  'newMvs',
  'podcasts',
];
const selectedTabByProvider = new Map<string, DiscoverTab>();

function discoverTabs(feed: DiscoverFeed): DiscoverTab[] {
  return tabOrder.filter((tab) => {
    switch (tab) {
      case 'featured':
        return feed.featured.length > 0 || feed.popularSonglists.length > 0;
      case 'charts':
        return feed.charts.length > 0;
      case 'newSongs':
        return Boolean(feed.newSongs?.tracks.length);
      case 'newAlbums':
        return feed.newAlbums.length > 0;
      case 'categories':
        return feed.categories.length > 0;
      case 'newMvs':
        return feed.newMvs.length > 0;
      case 'podcasts':
        return feed.podcasts.length > 0;
    }
  });
}

function internalFeaturedRoute(target: Exclude<FeaturedCardTarget, { kind: 'url' }>): AppRoute {
  switch (target.kind) {
    case 'album':
      return { page: 'album', id: target.id };
    case 'playlist':
      return { page: 'playlist', id: target.id };
    case 'artist':
      return { page: 'artist', id: target.id };
    case 'song':
      return { page: 'song', id: target.id };
    case 'mv':
      return { page: 'mv', id: target.id };
  }
}

function openFeaturedCard(card: FeaturedCard, onNavigate: (route: AppRoute) => void): void {
  const target = card.target;
  if (!target) return;
  if (target.kind === 'url') {
    void openExternalUrl(target.url).catch(() => undefined);
    return;
  }
  onNavigate(internalFeaturedRoute(target));
}

interface ExplorePageProps {
  onNavigate: (route: AppRoute) => void;
}

export function ExplorePage({ onNavigate }: ExplorePageProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'explore' });
  const provider = useMusicProvider();
  const state = useDiscover();
  const [selection, setSelection] = useState<{ providerId: string; tab: DiscoverTab }>(() => ({
    providerId: provider.id,
    tab: selectedTabByProvider.get(provider.id) ?? 'featured',
  }));
  const tabs = useMemo(
    () => (state.status === 'ready' ? discoverTabs(state.discover) : []),
    [state],
  );
  const rememberedTab = selectedTabByProvider.get(provider.id);
  const requestedTab =
    rememberedTab ?? (selection.providerId === provider.id ? selection.tab : 'featured');
  const activeTab = tabs.includes(requestedTab) ? requestedTab : (tabs[0] ?? null);

  useEffect(() => {
    if (!activeTab || !rememberedTab || tabs.includes(rememberedTab)) return;
    selectedTabByProvider.set(provider.id, activeTab);
  }, [activeTab, provider.id, rememberedTab, tabs]);

  const selectTab = (tab: DiscoverTab) => {
    selectedTabByProvider.set(provider.id, tab);
    setSelection({ providerId: provider.id, tab });
  };

  return (
    <div className="page standard-page explore-page">
      <PageHeading
        title={t('title')}
        description={t('subtitle', { provider: provider.displayName })}
      />

      {state.status === 'loading' && <p className="discover-status">{t('loading')}</p>}
      {state.status === 'error' && (
        <p className="discover-status discover-status--error">{state.message}</p>
      )}

      {state.status === 'ready' && activeTab && (
        <>
          <Tabs
            items={tabs.map((tab) => ({ id: tab, label: tabLabel(tab, t) }))}
            activeId={activeTab}
            onSelect={selectTab}
            label={t('tabsLabel')}
            idPrefix="discover-tab"
            panelId={(id) => `discover-tabpanel-${id}`}
            className="explore-page__tabs"
          />

          {tabs.map((tab) => (
            <section
              key={tab}
              id={`discover-tabpanel-${tab}`}
              className="explore-page__tabpanel"
              role="tabpanel"
              aria-labelledby={`discover-tab-${tab}`}
              hidden={activeTab !== tab}
              tabIndex={activeTab === tab ? 0 : -1}
            >
              {activeTab === tab && (
                <DiscoverTabContent tab={tab} feed={state.discover} onNavigate={onNavigate} />
              )}
            </section>
          ))}
        </>
      )}

      {state.status === 'ready' && !activeTab && <p className="discover-status">{t('empty')}</p>}
    </div>
  );
}

function DiscoverTabContent({
  tab,
  feed,
  onNavigate,
}: {
  tab: DiscoverTab;
  feed: DiscoverFeed;
  onNavigate: (route: AppRoute) => void;
}) {
  const { t } = useTranslation('pages', { keyPrefix: 'explore' });
  const playTracks = usePlayerStore((state) => state.playTracks);

  switch (tab) {
    case 'featured':
      return (
        <>
          {feed.featured.length > 0 && (
            <section className="content-section">
              <SectionHeading title={t('featured')} />
              <div className="media-grid media-grid--four">
                {feed.featured.map((card) => (
                  <CoverCard
                    key={card.id}
                    title={card.title}
                    subtitle={card.subtitle}
                    cover={card.cover}
                    onOpen={card.target ? () => openFeaturedCard(card, onNavigate) : undefined}
                  />
                ))}
              </div>
            </section>
          )}
          {feed.popularSonglists.length > 0 && (
            <section className="content-section content-section--last">
              <SectionHeading title={t('popularSonglists')} />
              <div className="media-grid media-grid--four">
                {feed.popularSonglists.map((playlist) => (
                  <MediaCard
                    key={playlist.id}
                    item={playlist}
                    type="playlist"
                    onOpen={() => onNavigate({ page: 'playlist', id: playlist.id })}
                    onPlay={(origin) => playTracks(playlist.tracks, undefined, undefined, origin)}
                  />
                ))}
              </div>
            </section>
          )}
        </>
      );
    case 'charts':
      return (
        <section className="content-section content-section--last">
          <SectionHeading title={t('charts')} />
          <div className="media-grid media-grid--four">
            {feed.charts.map((chart) => (
              <MediaCard
                key={chart.id}
                item={chart}
                type="playlist"
                onOpen={() => onNavigate({ page: 'playlist', id: chart.id })}
                onPlay={(origin) => playTracks(chart.tracks, undefined, undefined, origin)}
              />
            ))}
          </div>
        </section>
      );
    case 'newSongs':
      return (
        <section className="content-section content-section--last">
          <SectionHeading
            title={t('newSongs')}
            actions={
              feed.newSongs && feed.newSongs.tracks.length > 0 ? (
                <button type="button" onClick={() => playTracks(feed.newSongs!.tracks)}>
                  <Play size={15} fill="currentColor" /> {t('playAll')}
                </button>
              ) : undefined
            }
          />
          <div className="media-grid media-grid--four">
            {feed.newSongs?.tracks.map((song) => (
              <MediaCard
                key={song.id}
                item={song}
                type="song"
                onOpen={() => onNavigate({ page: 'song', id: song.id })}
                onPlay={() => playTracks([song])}
              />
            ))}
          </div>
        </section>
      );
    case 'newAlbums':
      return (
        <section className="content-section content-section--last">
          <SectionHeading title={t('newAlbums')} />
          <div className="media-grid media-grid--four">
            {feed.newAlbums.map((album) => (
              <MediaCard
                key={album.id}
                item={album}
                type="album"
                onOpen={() => onNavigate({ page: 'album', id: album.id })}
                onPlay={(origin) => playTracks(album.tracks, undefined, undefined, origin)}
              />
            ))}
          </div>
        </section>
      );
    case 'categories':
      return (
        <section className="content-section content-section--last">
          <SectionHeading title={t('categories')} />
          <div className="media-grid media-grid--four">
            {feed.categories.map((category) => (
              <CoverCard
                key={category.encArea}
                title={category.title}
                subtitle={t('categoryLabel')}
                cover={category.cover}
                onOpen={() =>
                  onNavigate({
                    page: 'area',
                    encArea: category.encArea,
                    title: category.title,
                  })
                }
              />
            ))}
          </div>
        </section>
      );
    case 'newMvs':
      return (
        <section className="content-section content-section--last">
          <SectionHeading title={t('newMvs')} />
          <div className="media-grid media-grid--four">
            {feed.newMvs.map((mv) => (
              <CoverCard
                key={mv.id}
                title={mv.title}
                subtitle={mv.artist}
                cover={mv.cover}
                onOpen={() => onNavigate({ page: 'mv', id: mv.id })}
                openLabel={t('openMv', { title: mv.title })}
              />
            ))}
          </div>
        </section>
      );
    case 'podcasts':
      return (
        <section className="content-section content-section--last">
          <SectionHeading title={t('podcasts')} />
          <div className="media-grid media-grid--four">
            {feed.podcasts.map((podcast) => (
              <CoverCard
                key={podcast.id}
                title={podcast.title}
                subtitle={podcast.subtitle}
                cover={podcast.cover}
                onOpen={() => onNavigate({ page: 'album', id: podcast.id })}
              />
            ))}
          </div>
        </section>
      );
  }
}

function tabLabel(tab: DiscoverTab, translate: (key: string) => string): string {
  switch (tab) {
    case 'featured':
      return translate('featuredTab');
    case 'charts':
      return translate('charts');
    case 'newSongs':
      return translate('newSongs');
    case 'newAlbums':
      return translate('newAlbums');
    case 'categories':
      return translate('categories');
    case 'newMvs':
      return translate('newMvs');
    case 'podcasts':
      return translate('podcasts');
  }
}
