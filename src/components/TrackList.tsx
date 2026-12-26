import { Check, Pause, Play } from 'lucide-react';
import { useContext, useRef, useEffect } from 'react';
import { FocusTrackContext } from '../application/navigation-context';
import type { PlaybackOrigin } from '../application/navigation';
import { usePlayerStore } from '../application/player-store';
import type { Song } from '../domain/music';
import { formatDuration, joinArtistNames } from '../utils/format';
import { FavoriteButton } from './FavoriteButton';
import { ActionMenu } from './ui/ActionMenu';
import { songActionMenuItems, useSongActions } from '../application/song-actions';
import { useContextMenu } from './ui/use-context-menu';
import { useTranslation } from 'react-i18next';
import { EntityLink } from './EntityLink';
import { TrackAccessBadge } from './TrackAccessBadge';
import { PluginSongBadges } from './PluginSongBadges';
import type { ContinuationKind } from '@yaqmc/client';
import { useWindowedRows } from './ui/use-windowed-rows';

interface TrackListProps {
  onPlayTrack?: (id: string) => void;
  origin?: PlaybackOrigin;
  tracks: Song[];
  showAlbum?: boolean;
  showSubtitle?: boolean;
  compact?: boolean;
  titleTarget?: 'song' | 'album-first';
  continuation?: { providerId: string; kind: ContinuationKind };
}

export function TrackList({
  onPlayTrack,
  origin,
  tracks,
  showAlbum = false,
  showSubtitle = false,
  compact = false,
  titleTarget = 'song',
  continuation,
}: TrackListProps) {
  const { t } = useTranslation('player');
  const currentId = usePlayerStore((state) => state.queue[state.currentIndex]?.id);
  const isPlaying = usePlayerStore((state) => state.isPlaying);
  const { setContainer: setRowGroup, ...rows } = useWindowedRows(tracks.length);
  const focusId = useContext(FocusTrackContext);
  const table = useRef<HTMLDivElement>(null);
  const focused = useRef('');
  useEffect(() => {
    if (!focusId) {
      focused.current = '';
      return;
    }
    if (focused.current === focusId) return;
    const index = tracks.findIndex((track) => track.id === focusId);
    if (index < 0) return;
    const row = table.current?.querySelector<HTMLElement>(`[data-row-index="${index}"]`);
    if (row) {
      row.scrollIntoView?.({ block: 'center' });
      row.focus({ preventScroll: true });
      focused.current = focusId;
      return;
    }
    const sample = table.current?.querySelector<HTMLElement>('[data-row-index]');
    const scroller = table.current?.closest('main');
    if (sample && scroller) {
      const rect = sample.getBoundingClientRect();
      scroller.scrollTop +=
        rect.top -
        scroller.getBoundingClientRect().top +
        (index - Number(sample.dataset.rowIndex)) * rect.height -
        scroller.clientHeight / 2;
    }
  }, [focusId, tracks, rows.start, rows.end]);

  return (
    <div
      className={`track-list ${compact ? 'track-list--compact' : ''}`}
      role="table"
      ref={table}
      aria-rowcount={tracks.length + 1}
    >
      <div className="track-list__header" role="row" aria-rowindex={1}>
        <span className="track-list__number" role="columnheader">
          #
        </span>
        <span role="columnheader">{t('title')}</span>
        {showAlbum && (
          <span className="track-list__album" role="columnheader">
            {t('album')}
          </span>
        )}
        <span className="track-list__quality" role="columnheader" aria-label={t('quality')} />
        <span className="track-list__duration" role="columnheader">
          {t('time')}
        </span>
        <span className="track-list__actions" role="columnheader" />
      </div>
      <div role="rowgroup" ref={setRowGroup}>
        {rows.before > 0 && <div aria-hidden="true" style={{ height: rows.before }} />}
        {tracks.slice(rows.start, rows.end).map((track, offset) => {
          const index = rows.start + offset;
          return (
            <TrackRow
              key={track.id.trim() || `missing-track:${index}`}
              track={track}
              tracks={tracks}
              index={index}
              active={Boolean(track.id.trim()) && track.id === currentId}
              isPlaying={isPlaying}
              showAlbum={showAlbum}
              showSubtitle={showSubtitle}
              titleTarget={titleTarget}
              continuation={continuation}
              origin={origin}
              onPlayTrack={onPlayTrack}
            />
          );
        })}
        {rows.after > 0 && <div aria-hidden="true" style={{ height: rows.after }} />}
      </div>
    </div>
  );
}

interface TrackRowProps {
  onPlayTrack?: (id: string) => void;
  origin?: PlaybackOrigin;
  track: Song;
  tracks: Song[];
  index: number;
  active: boolean;
  isPlaying: boolean;
  showAlbum: boolean;
  showSubtitle: boolean;
  titleTarget: 'song' | 'album-first';
  continuation?: { providerId: string; kind: ContinuationKind };
}

function TrackRow({
  onPlayTrack,
  origin,
  track,
  tracks,
  index,
  active,
  isPlaying,
  showAlbum,
  showSubtitle,
  titleTarget,
  continuation,
}: TrackRowProps) {
  const { t } = useTranslation('player');
  const { t: common } = useTranslation('common');
  const playTracks = usePlayerStore((state) => state.playTracks);
  const startContinuation = usePlayerStore((state) => state.startContinuation);
  const togglePlayback = usePlayerStore((state) => state.togglePlayback);
  const hasUsableTrackId = track.id.trim().length > 0;
  const hasUsableAlbumId = track.album.id.trim().length > 0;
  const titleEntity = titleTarget === 'album-first' && hasUsableAlbumId ? 'album' : 'song';
  const titleEntityId = titleEntity === 'album' ? track.album.id : track.id;
  const playbackAction = active && isPlaying ? common('pause') : common('play');
  const activateTrack = () => {
    if (active) {
      togglePlayback();
      return;
    }
    if (continuation) {
      const remainingTracks = tracks.slice(index);
      startContinuation(
        continuation.providerId,
        continuation.kind,
        remainingTracks,
        track.id,
        continuation.kind === 'radar' ? [track.id] : [],
      );
    } else if (onPlayTrack) {
      onPlayTrack(track.id);
    } else {
      playTracks(tracks, track.id, undefined, origin);
    }
  };
  const { items, overlay } = useSongActions(track);
  const contextMenu = useContextMenu(
    t('moreActions', { title: track.title }),
    hasUsableTrackId ? items : [],
  );

  return (
    <div
      className="track-row"
      role="row"
      aria-rowindex={index + 2}
      data-row-index={index}
      tabIndex={hasUsableTrackId ? 0 : undefined}
      data-active={active || undefined}
      {...(hasUsableTrackId ? contextMenu.triggerProps : {})}
    >
      <span className="track-list__number track-row__index" role="cell">
        {hasUsableTrackId ? (
          <button
            type="button"
            className="track-row__play-button"
            onClick={activateTrack}
            aria-label={t('trackAction', {
              action: playbackAction,
              title: track.title,
              artist: joinArtistNames(track.artists),
            })}
          >
            <span className="track-row__ordinal">{index + 1}</span>
            <span className="track-row__play-icon">
              {active && isPlaying ? (
                <Pause size={14} fill="currentColor" />
              ) : (
                <Play size={14} fill="currentColor" />
              )}
            </span>
            {active && isPlaying && (
              <span className="now-playing-bars" aria-hidden="true">
                <i />
                <i />
                <i />
              </span>
            )}
          </button>
        ) : (
          <span className="track-row__ordinal">{index + 1}</span>
        )}
      </span>
      <span className="track-row__primary" role="cell">
        <span className="track-row__title-line">
          <EntityLink entity={titleEntity} id={titleEntityId} className="track-row__title">
            {track.title}
          </EntityLink>
          {track.isOriginal && <span className="track-original-badge">{t('trackOriginal')}</span>}
          <TrackAccessBadge song={track} />
          <PluginSongBadges song={track} />
        </span>
        <span className="track-row__artist">
          {track.artists.map((artist, artistIndex) => (
            <span key={`${artist.id}-${artistIndex}`}>
              {artistIndex > 0 && ', '}
              <EntityLink entity="artist" id={artist.id} className="track-row__artist-link">
                {artist.name}
              </EntityLink>
            </span>
          ))}
          {showSubtitle && track.subtitle?.trim() && (
            <span className="track-row__subtitle" title={track.subtitle}>
              {track.subtitle}
            </span>
          )}
        </span>
      </span>
      {showAlbum && (
        <span className="track-row__album" role="cell">
          <EntityLink entity="album" id={track.album.id} className="track-row__album-link">
            {track.album.title}
          </EntityLink>
        </span>
      )}
      <span className="track-list__quality track-row__quality" role="cell">
        {track.quality === 'lossless' && <Check size={12} aria-label={t('lossless')} />}
      </span>
      <span className="track-list__duration" role="cell">
        {formatDuration(track.durationMs)}
      </span>
      <span className="track-list__actions track-row__actions" role="cell">
        {hasUsableTrackId && (
          <>
            <FavoriteButton
              track={track}
              iconSize={14}
              className="track-row__favorite-action"
              iconClassName="track-row__favorite"
            />
            <ActionMenu label={t('moreActions', { title: track.title })} size="small">
              {songActionMenuItems(items)}
            </ActionMenu>
          </>
        )}
      </span>
      {hasUsableTrackId && contextMenu.menu}
      {hasUsableTrackId && overlay}
    </div>
  );
}
