import { ChevronLeft, ChevronRight, Play } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { usePlayerStore } from '../application/player-store';
import type { Song } from '../domain/music';
import { Artwork } from './ui/Artwork';
import { FavoriteButton } from './FavoriteButton';
import { SongActionsMenu } from './SongActionsMenu';
import { EntityLink } from './EntityLink';
import { IconButton } from './ui/IconButton';
import { PluginSongBadges } from './PluginSongBadges';
import { TrackAccessBadge } from './TrackAccessBadge';

interface RecommendationSongGridProps {
  songs: Song[];
  /** Rows per page; the desktop reference shows 3 rows across 2 columns. */
  perPage?: number;
}

const DEFAULT_PER_PAGE = 6;

/**
 * Two-column, paged song list used by the home recommendation shelf.
 *
 * Mirrors the desktop QQ Music "听《X》也会喜欢" module: compact rows (artwork +
 * title/artist) laid out column-first so each page reads 3 rows on the left and
 * 3 on the right, with previous/next controls instead of a long scroll.
 */
export function RecommendationSongGrid({
  songs,
  perPage = DEFAULT_PER_PAGE,
}: RecommendationSongGridProps) {
  const { t } = useTranslation('player');
  const { t: common } = useTranslation('common');
  const { t: home } = useTranslation('pages', { keyPrefix: 'home' });
  const playTracks = usePlayerStore((state) => state.playTracks);
  const togglePlayback = usePlayerStore((state) => state.togglePlayback);
  const currentId = usePlayerStore((state) => state.queue[state.currentIndex]?.id);
  const isPlaying = usePlayerStore((state) => state.isPlaying);
  const [page, setPage] = useState(0);

  const pageCount = Math.max(1, Math.ceil(songs.length / perPage));
  const safePage = Math.min(page, pageCount - 1);
  const start = safePage * perPage;
  const visible = songs.slice(start, start + perPage);

  const play = (song: Song) => {
    if (currentId === song.id) {
      togglePlayback();
      return;
    }
    playTracks(songs, song.id);
  };

  return (
    <div className="recommendation-grid">
      <button
        type="button"
        className="recommendation-grid__nav recommendation-grid__nav--prev"
        aria-label={home('previousPage')}
        disabled={safePage === 0}
        onClick={() => setPage((value) => Math.max(0, value - 1))}
      >
        <ChevronLeft size={20} aria-hidden="true" />
      </button>

      <div className="recommendation-grid__pages">
        {visible.map((song) => {
          const active = song.id === currentId;
          const playable = song.id.trim().length > 0;
          return (
            <div
              key={song.id}
              className="recommendation-row"
              role="row"
              tabIndex={playable ? 0 : undefined}
              data-active={active || undefined}
              onClick={() => play(song)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                  event.preventDefault();
                  play(song);
                }
              }}
            >
              <span className="recommendation-row__art">
                <Artwork artwork={song.artwork} />
              </span>
              <span className="recommendation-row__primary">
                <span className="recommendation-row__title-line">
                  <EntityLink entity="song" id={song.id} className="recommendation-row__title">
                    {song.title}
                  </EntityLink>
                  <TrackAccessBadge song={song} />
                  <PluginSongBadges song={song} />
                </span>
                <span className="recommendation-row__artist">
                  {song.artists.map((artist, index) => (
                    <span key={`${artist.id}-${index}`}>
                      {index > 0 && ', '}
                      <EntityLink
                        entity="artist"
                        id={artist.id}
                        className="recommendation-row__artist-link"
                      >
                        {artist.name}
                      </EntityLink>
                    </span>
                  ))}
                </span>
              </span>
              {/*
                行本身点一下就播放, 所以操作区必须自己截住事件: 触发按钮和
                菜单面板(portal 到 body)在 React 树里都是这一行的后代, 不截住
                会让「三个点」和红心顺带把歌播了.
              */}
              <span
                className="recommendation-row__actions"
                onClick={(event) => event.stopPropagation()}
                onKeyDown={(event) => event.stopPropagation()}
              >
                <IconButton
                  label={active && isPlaying ? common('pause') : common('play')}
                  size="small"
                  onClick={(event) => {
                    event.stopPropagation();
                    play(song);
                  }}
                >
                  <Play size={14} fill="currentColor" />
                </IconButton>
                <FavoriteButton track={song} iconSize={14} />
                <SongActionsMenu track={song} label={t('moreActions', { title: song.title })} />
              </span>
            </div>
          );
        })}
      </div>

      <button
        type="button"
        className="recommendation-grid__nav recommendation-grid__nav--next"
        aria-label={home('nextPage')}
        disabled={safePage >= pageCount - 1}
        onClick={() => setPage((value) => Math.min(pageCount - 1, value + 1))}
      >
        <ChevronRight size={20} aria-hidden="true" />
      </button>
    </div>
  );
}
