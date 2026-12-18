import { useState } from 'react';
import type { CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import { usePreferencesStore } from '../application/preferences';
import { usePlayerStore } from '../application/player-store';
import { useSongDanmaku } from '../application/song-danmaku';
import type { SongDanmaku as SongDanmakuItem } from '../domain/music';

const LANES = 3;
const FLIGHT_BASE_MS = 7_500;
const FLIGHT_PER_CHAR_MS = 140;
const MAX_ACTIVE = 24;

function flightMs(item: SongDanmakuItem) {
  return Math.min(
    FLIGHT_BASE_MS + 5_500,
    FLIGHT_BASE_MS + item.content.length * FLIGHT_PER_CHAR_MS,
  );
}

function laneFor(item: SongDanmakuItem) {
  let hash = 0;
  for (let index = 0; index < item.id.length; index++) {
    hash = (hash * 31 + item.id.charCodeAt(index)) >>> 0;
  }
  return hash % LANES;
}

function DanmakuBullet({ item, ageMs }: { item: SongDanmakuItem; ageMs: number }) {
  // Capture the phase once per mount: subsequent position ticks must not reset
  // the CSS animation. Remounts are keyed by timeline revision.
  const [delay] = useState(-ageMs);
  return (
    <span
      className="song-danmaku__item"
      style={
        {
          '--danmaku-lane': laneFor(item),
          '--danmaku-duration': `${flightMs(item)}ms`,
          '--danmaku-delay': `${delay}ms`,
        } as CSSProperties
      }
    >
      {item.content}
    </span>
  );
}

/** Time-synchronized read-only danmaku from the provider's dedicated endpoint. */
export function SongDanmaku() {
  const enabled = usePreferencesStore((state) => state.lyrics.commentDanmaku);
  const song = usePlayerStore((state) => state.queue[state.currentIndex] ?? null);
  const playing = usePlayerStore((state) => state.isPlaying);
  const positionMs = usePlayerStore((state) => state.positionMs);
  const timelineRevision = usePlayerStore((state) => state.timelineRevision);
  const positionSec = positionMs / 1000;
  const state = useSongDanmaku(song, enabled, positionSec);
  const { t } = useTranslation('lyrics');
  if (!enabled) return null;
  const active = state.items
    .filter((item) => {
      const ageMs = positionMs - item.offsetSec * 1000;
      return ageMs >= 0 && ageMs < flightMs(item);
    })
    .slice(-MAX_ACTIVE);
  if (!active.length) return null;
  return (
    <aside className="song-danmaku" aria-label={t('danmaku')} data-paused={!playing || undefined}>
      {active.map((item) => (
        <DanmakuBullet
          key={`${item.id}:${timelineRevision}`}
          item={item}
          ageMs={positionMs - item.offsetSec * 1000}
        />
      ))}
    </aside>
  );
}
