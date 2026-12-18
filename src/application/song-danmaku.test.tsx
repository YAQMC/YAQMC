import { renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { PropsWithChildren } from 'react';
import { ProviderContext } from './provider-context';
import { initialPlayerState, usePlayerStore } from './player-store';
import { useSongDanmaku } from './song-danmaku';
import { FakeMusicProvider } from '../providers/fake/fake-music-provider';
import type { MusicProvider } from '../providers/music-provider';
import { allSongs } from '../providers/fake/fixtures';

const song = { ...allSongs[0]!, durationMs: 619_000 };

describe('song danmaku windows', () => {
  beforeEach(() => usePlayerStore.setState(initialPlayerState));

  it('merges windows, deduplicates ids, and loads the next window on demand', async () => {
    const getDanmaku = vi.fn(async ({ startTimeSec }: { startTimeSec: number }) => ({
      items: [
        {
          id: startTimeSec === 0 ? 'a' : 'b',
          content: 'a',
          offsetSec: startTimeSec,
          author: '',
          hot: 0,
        },
        {
          id: startTimeSec === 0 ? 'b' : 'c',
          content: 'b',
          offsetSec: startTimeSec + 1,
          author: '',
          hot: 0,
        },
      ],
      startTimeSec,
      endTimeSec: startTimeSec + 299,
      total: 2,
      hasMore: true,
    }));
    const provider: MusicProvider = new FakeMusicProvider();
    provider.getDanmaku = getDanmaku;
    const wrapper = ({ children }: PropsWithChildren) => (
      <ProviderContext.Provider value={provider}>{children}</ProviderContext.Provider>
    );
    const { result, rerender } = renderHook(
      ({ position }: { position: number }) => useSongDanmaku(song, true, position),
      { wrapper, initialProps: { position: 0 } },
    );
    await waitFor(() => expect(result.current.items).toHaveLength(2));
    expect(getDanmaku).toHaveBeenCalledTimes(1);
    expect(getDanmaku.mock.calls[0]![0]).toEqual({ songId: song.id, startTimeSec: 0 });

    rerender({ position: 290 });
    await waitFor(() => expect(getDanmaku).toHaveBeenCalledTimes(2));
    expect(getDanmaku.mock.calls[1]![0]).toEqual({ songId: song.id, startTimeSec: 300 });
    await waitFor(() => expect(result.current.items).toHaveLength(3));

    // The second window reuses boundary id "b"; it must not be stored twice.
    expect(result.current.items.map((item) => item.id).sort()).toEqual(['a', 'b', 'c']);
  });

  it('reports unsupported providers without calling a missing capability', () => {
    const provider = new FakeMusicProvider();
    const wrapper = ({ children }: PropsWithChildren) => (
      <ProviderContext.Provider value={provider}>{children}</ProviderContext.Provider>
    );
    const { result } = renderHook(() => useSongDanmaku(song, true, 0), { wrapper });
    expect(result.current.status).toBe('unsupported');
  });
});
