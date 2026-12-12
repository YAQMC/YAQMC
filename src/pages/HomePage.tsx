import { usePlayerStore } from '../application/player-store';
import { ProviderContext } from '../application/provider-context';
import { Play, RefreshCw } from 'lucide-react';
import { Fragment, useContext, type ReactNode } from 'react';
import type { AppRoute } from '../application/navigation';
import type { HomeFeed, Playlist, Song } from '../domain/music';
import { resolveArtworkSource } from '../application/artwork-resolver';
import { MediaCard } from '../components/MediaCard';
import { RecommendationSongGrid } from '../components/RecommendationSongGrid';
import { PageHeading } from '../components/ui/PageHeading';
import { SectionHeading } from '../components/ui/SectionHeading';
import { useHomeLayout, type HomeLayoutSection } from '../application/plugin-pages';
import { useTranslation } from 'react-i18next';

/**
 * 首排入口卡沿用官方客户端的双层标题: 主标题是英文品牌名, 副标题是中文名.
 * 服务端下发的入口卡标题只有中文名, 英文品牌名由这里兜底; 未知入口回退到歌单自身标题.
 */
const OFFICIAL_ENTRY_LABELS = [
  { prefixes: ['百万收藏'], title: 'cardTopFavTitle', subtitle: 'cardTopFavSubtitle' },
  { prefixes: ['歌手漫游'], title: 'cardStarMixTitle', subtitle: 'cardStarMixSubtitle' },
] as const;

interface HomePageProps {
  feed: HomeFeed;
  onNavigate: (route: AppRoute) => void;
  /** 首排标题右上角的手动刷新入口 (由 `useCatalog` 提供). */
  onRefresh?: () => void;
  refreshing?: boolean;
}

export function HomePage({ feed, onNavigate, onRefresh, refreshing = false }: HomePageProps) {
  const { t } = useTranslation('pages', { keyPrefix: 'home' });
  const { t: pages } = useTranslation('pages');
  const layout = useHomeLayout();
  const provider = useContext(ProviderContext);
  const playTracks = usePlayerStore((state) => state.playTracks);
  const startContinuation = usePlayerStore((state) => state.startContinuation);
  const daily = feed.dailySonglist;
  const dailyTrackArtwork = daily?.tracks.find((track) =>
    Boolean(resolveArtworkSource(track.artwork, 'medium').trim()),
  )?.artwork;
  const dailyArtwork =
    daily && !dailyTrackArtwork
      ? { ...daily.artwork, src: '', variants: [], alt: `${daily.title} daily mix` }
      : dailyTrackArtwork;
  // 首排 spotlight 卡的左下角小字: 用首曲做个预览 (歌单尚未加载时为空).
  const trackCaption = (tracks: readonly Song[]): string | undefined => {
    const first = tracks[0];
    if (!first) return undefined;
    const artist = first.artists.map((entry) => entry.name).join(', ');
    return artist ? `${first.title} - ${artist}` : first.title;
  };

  // 已知的官方入口卡按上面的品牌名渲染, 其余入口卡退回服务端下发的标题.
  const entryLabel = (playlist: Playlist) => {
    const known = OFFICIAL_ENTRY_LABELS.find((entry) =>
      entry.prefixes.some((prefix) => playlist.title.startsWith(prefix)),
    );
    return known
      ? { title: t(known.title), subtitle: t(known.subtitle) }
      : { title: playlist.title, subtitle: playlist.description || undefined };
  };

  // 手机端 minister 推荐是账号级、无种子歌曲, 标题优先用服务端下发的文案
  // (如“大家都在听”), 缺失时才回退到基于种子歌曲/通用文案.
  const radarHeading =
    feed.radarTitle ??
    (feed.radarBasedOnSong
      ? t('radarSongsWithSong', { title: feed.radarBasedOnSong })
      : t('radarSongs'));

  // Plugin API v4 may reorder or hide these host-defined sections; their content stays YAQMC's.
  const sections: Record<HomeLayoutSection, ReactNode> = {
    'for-you': (
      <section className="content-section">
        <SectionHeading
          title={t('forYou')}
          actions={
            onRefresh ? (
              <button
                type="button"
                className="home-refresh"
                disabled={refreshing}
                aria-busy={refreshing || undefined}
                onClick={onRefresh}
              >
                <RefreshCw size={14} aria-hidden="true" />
                {refreshing ? t('refreshing') : t('refresh')}
              </button>
            ) : undefined
          }
        />
        <div className="media-grid media-grid--hero">
          {feed.guessSonglist && (
            <MediaCard
              item={feed.guessSonglist}
              type="playlist"
              variant="spotlight"
              title={t('cardForYouTitle')}
              subtitle={t('cardForYouSubtitle')}
              caption={trackCaption(feed.guessSonglist.tracks)}
              onOpen={() => {
                if (provider) {
                  startContinuation(provider.id, 'guess', feed.guessSonglist!.tracks);
                }
              }}
              onPlay={() => {
                if (provider) {
                  startContinuation(provider.id, 'guess', feed.guessSonglist!.tracks);
                }
              }}
            />
          )}

          {daily && (
            <MediaCard
              item={daily}
              type="playlist"
              variant="spotlight"
              artwork={dailyArtwork}
              artworkFallback={<DailyMixArtwork />}
              title={t('cardDailyTitle')}
              subtitle={t('cardDailySubtitle')}
              caption={trackCaption(daily.tracks)}
              onOpen={() => onNavigate({ page: 'playlist', id: daily.id })}
              onPlay={(origin) => playTracks(daily.tracks, undefined, undefined, origin)}
            />
          )}

          {feed.newSongSonglist && (
            <MediaCard
              item={feed.newSongSonglist}
              type="playlist"
              variant="spotlight"
              title={t('cardNewSongsTitle')}
              subtitle={t('cardNewSongsSubtitle')}
              caption={trackCaption(feed.newSongSonglist.tracks)}
              onOpen={() => onNavigate({ page: 'playlist', id: feed.newSongSonglist!.id })}
              onPlay={(origin) =>
                playTracks(feed.newSongSonglist!.tracks, undefined, undefined, origin)
              }
            />
          )}

          {/* 官方入口卡 (百万收藏 / 歌手漫游 …): 与上面三张同排, 自然落到第二行. */}
          {feed.homeShortcuts.map((playlist) => (
            <MediaCard
              key={playlist.id}
              item={playlist}
              type="playlist"
              variant="spotlight"
              previewOnly
              {...entryLabel(playlist)}
              caption={trackCaption(playlist.tracks)}
              onOpen={() => onNavigate({ page: 'playlist', id: playlist.id })}
              onPlay={(origin) => playTracks(playlist.tracks, undefined, undefined, origin)}
            />
          ))}
        </div>
      </section>
    ),
    radar:
      feed.radarSongs.length > 0 ? (
        <section className="content-section">
          <SectionHeading
            title={radarHeading}
            actions={
              <button
                type="button"
                disabled={!provider}
                onClick={() => {
                  const first = feed.radarSongs[0];
                  if (provider && first) {
                    startContinuation(provider.id, 'radar', feed.radarSongs, first.id, [first.id]);
                  }
                }}
              >
                <Play size={14} aria-hidden="true" />
                {t('playAll')}
              </button>
            }
          />
          <RecommendationSongGrid key={feed.radarSongs[0]?.id ?? 'empty'} songs={feed.radarSongs} />
        </section>
      ) : null,
    'recommended-playlists':
      feed.recommendedSonglists.length > 0 ? (
        <section className="content-section">
          <SectionHeading title={t('recommendedSonglists')} />
          <div className="media-grid media-grid--six">
            {feed.recommendedSonglists.map((playlist) => (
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
      ) : null,
  };

  return (
    <div className="page standard-page home-page">
      <PageHeading
        title={t('headingTitle')}
        description={t('headingDescription', { provider: provider?.displayName ?? '' })}
      />
      {layout.order
        .filter((section) => !layout.hidden.has(section))
        .map((section) => (
          <Fragment key={section}>{sections[section]}</Fragment>
        ))}
      {layout.sources.length > 0 && (
        <p className="home-page__layout-source">
          {pages('pluginPage.layoutChangedBy', { plugins: layout.sources.join(', ') })}
        </p>
      )}
    </div>
  );
}

const ENGLISH_MONTHS = [
  'JAN',
  'FEB',
  'MAR',
  'APR',
  'MAY',
  'JUN',
  'JUL',
  'AUG',
  'SEP',
  'OCT',
  'NOV',
  'DEC',
] as const;

function DailyMixArtwork({ date = new Date() }: { date?: Date }) {
  const month = ENGLISH_MONTHS[date.getMonth()] ?? 'DAY';
  const day = String(date.getDate()).padStart(2, '0');
  return (
    <span className="daily-mix-artwork" aria-hidden="true">
      <span className="daily-mix-artwork__month">{month}</span>
      <span className="daily-mix-artwork__day">{day}</span>
      <span className="daily-mix-artwork__label">DAILY MIX</span>
    </span>
  );
}
