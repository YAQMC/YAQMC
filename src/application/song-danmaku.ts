import { useContext, useEffect, useMemo, useSyncExternalStore } from 'react';
import { ProviderContext, ProviderRegistryContext } from './provider-context';
import type { Song, SongDanmaku } from '../domain/music';
import type { MusicProvider } from '../providers/music-provider';

export interface DanmakuState {
  items: SongDanmaku[];
  ranges: Array<[number, number]>;
  status: 'idle' | 'loading' | 'ready' | 'error' | 'unsupported';
  loading: boolean;
  error: boolean;
}

const EMPTY: DanmakuState = {
  items: [],
  ranges: [],
  status: 'idle',
  loading: false,
  error: false,
};

const PREFETCH_SEC = 15;
const MAX_ITEMS = 4_000;
const caches = new WeakMap<MusicProvider, Map<string, DanmakuEntry>>();

function trimIdle(cache: Map<string, DanmakuEntry>) {
  let idle = [...cache.values()].filter((entry) => !entry.listeners.size).length;
  for (const [key, entry] of cache) {
    if (idle <= 16) break;
    if (!entry.listeners.size) {
      cache.delete(key);
      idle--;
    }
  }
}

class DanmakuEntry {
  state: DanmakuState = EMPTY;
  listeners = new Set<() => void>();
  controller: AbortController | null = null;
  private queuedStart: number | null = null;
  constructor(
    readonly provider: MusicProvider,
    readonly songId: string,
    readonly onIdle?: () => void,
  ) {}
  snapshot = () => this.state;
  update(state: DanmakuState) {
    this.state = state;
    this.listeners.forEach((listener) => listener());
  }
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
      if (!this.listeners.size && this.controller) {
        this.controller.abort();
        this.controller = null;
        this.queuedStart = null;
        this.state = {
          ...this.state,
          status: this.state.items.length ? 'ready' : 'idle',
          loading: false,
        };
      }
      if (!this.listeners.size) this.onIdle?.();
    };
  };
  private covers(sec: number) {
    return this.state.ranges.some(([start, end]) => sec >= start && sec <= end);
  }
  private rangeFor(sec: number) {
    return this.state.ranges.find(([start, end]) => sec >= start && sec <= end);
  }
  /** Ensure the current playback window and prefetch its successor when near. */
  ensureAround = (positionSec: number, durationSec: number) => {
    if (!this.provider.getDanmaku) {
      if (this.state.status !== 'unsupported')
        this.update({ ...this.state, status: 'unsupported' });
      return;
    }
    if (!this.state.ranges.length) {
      this.request(Math.max(0, Math.floor(positionSec)));
      return;
    }
    const range = this.rangeFor(positionSec);
    if (!range) {
      this.request(Math.max(0, Math.floor(positionSec)));
      return;
    }
    const [, end] = range;
    if (end + 1 < durationSec && positionSec + PREFETCH_SEC >= end && !this.covers(end + 1)) {
      this.request(end + 1);
    }
  };
  private request(startSec: number) {
    if (this.controller) {
      this.queuedStart = startSec;
      return;
    }
    void this.load(startSec);
  }
  private async load(startSec: number) {
    const controller = new AbortController();
    this.controller = controller;
    this.update({
      ...this.state,
      status: this.state.items.length ? 'ready' : 'loading',
      loading: true,
      error: false,
    });
    try {
      const page = await this.provider.getDanmaku!(
        { songId: this.songId, startTimeSec: startSec },
        controller.signal,
      );
      if (controller.signal.aborted) return;
      const items = new Map(this.state.items.map((item) => [item.id, item]));
      for (const item of page.items) items.set(item.id, item);
      const start = Math.max(0, page.startTimeSec);
      const end = Math.max(start, page.endTimeSec);
      const ranges: Array<[number, number]> = [...this.state.ranges, [start, end]];
      this.update({
        items: [...items.values()]
          .sort((a, b) => a.offsetSec - b.offsetSec || b.hot - a.hot || a.id.localeCompare(b.id))
          .slice(-MAX_ITEMS),
        ranges,
        status: 'ready',
        loading: false,
        error: false,
      });
    } catch (error) {
      if (controller.signal.aborted) return;
      const unsupported =
        error &&
        typeof error === 'object' &&
        'code' in error &&
        error.code === 'unsupported-operation';
      this.update({
        ...this.state,
        status: unsupported ? 'unsupported' : this.state.items.length ? 'ready' : 'error',
        loading: false,
        error: !unsupported,
      });
    } finally {
      if (this.controller === controller) {
        this.controller = null;
        const queued = this.queuedStart;
        this.queuedStart = null;
        if (queued !== null && this.listeners.size) this.request(queued);
      }
    }
  }
}

function entryFor(provider: MusicProvider, songId: string) {
  let cache = caches.get(provider);
  if (!cache) {
    cache = new Map();
    caches.set(provider, cache);
  }
  let entry = cache.get(songId);
  if (!entry) {
    const owner = cache;
    entry = new DanmakuEntry(provider, songId, () => trimIdle(owner));
    cache.set(songId, entry);
  }
  return entry;
}

const noopSubscribe = () => () => undefined;
const emptySnapshot = () => EMPTY;

export function useSongDanmaku(song: Song | null, enabled: boolean, positionSec: number) {
  const active = useContext(ProviderContext);
  const registry = useContext(ProviderRegistryContext);
  const reference = song?.provider;
  const provider = reference
    ? (registry?.get(reference.providerId, reference.profileId)?.legacyProvider ??
      (active?.id === reference.providerId && active.profileId === reference.profileId
        ? active
        : null))
    : active;
  const songId = reference?.trackId ?? song?.id;
  const entry = useMemo(
    () => (enabled && provider && songId ? entryFor(provider, songId) : null),
    [enabled, provider, songId],
  );
  const state = useSyncExternalStore(
    entry?.subscribe ?? noopSubscribe,
    entry?.snapshot ?? emptySnapshot,
  );
  const durationSec = song ? song.durationMs / 1000 : 0;
  useEffect(() => {
    if (entry) entry.ensureAround(positionSec, durationSec);
  }, [entry, positionSec, durationSec]);
  return {
    ...state,
    status: enabled && !entry ? ('unsupported' as const) : state.status,
  };
}
