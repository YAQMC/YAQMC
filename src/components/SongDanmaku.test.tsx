import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PropsWithChildren } from 'react';
import { ProviderContext } from '../application/provider-context';
import { defaultPreferences, usePreferencesStore } from '../application/preferences';
import { initialPlayerState, usePlayerStore } from '../application/player-store';
import type { SongDanmakuWindow } from '../domain/music';
import { FakeMusicProvider } from '../providers/fake/fake-music-provider';
import type { MusicProvider } from '../providers/music-provider';
import { allSongs } from '../providers/fake/fixtures';
import { SongDanmaku } from './SongDanmaku';

const baseSong = { ...allSongs[0]!, durationMs: 319_000 };
const window: SongDanmakuWindow = {
  items: [
    { id: 'now', content: '<script>now</script>', offsetSec: 0, author: 'Listener', hot: 0 },
    { id: 'later', content: 'later', offsetSec: 5, author: 'Listener', hot: 0 },
  ],
  startTimeSec: 0,
  endTimeSec: 299,
  total: 2,
  hasMore: true,
};

function setup(getDanmaku = vi.fn().mockResolvedValue(window)) {
  const provider: MusicProvider = new FakeMusicProvider();
  provider.getDanmaku = getDanmaku;
  const wrapper = ({ children }: PropsWithChildren) => (
    <ProviderContext.Provider value={provider}>{children}</ProviderContext.Provider>
  );
  return { provider, getDanmaku, wrapper };
}

function reset(player: Partial<typeof initialPlayerState> = {}) {
  usePlayerStore.setState({
    ...initialPlayerState,
    queue: [baseSong],
    currentIndex: 0,
    positionMs: 0,
    isPlaying: true,
    ...player,
  });
}

describe('time-synchronized song danmaku', () => {
  beforeEach(() => {
    usePreferencesStore.setState({
      lyrics: { ...defaultPreferences.lyrics, commentDanmaku: true },
    });
    reset();
  });
  afterEach(cleanup);

  it('renders dedicated bullets at their playback offsets without HTML', async () => {
    const { wrapper } = setup();
    const { container, rerender } = render(<SongDanmaku />, { wrapper });
    await waitFor(() => expect(screen.getByText('<script>now</script>')).toBeInTheDocument());
    expect(screen.queryByText('later')).toBeNull();
    expect(container.querySelector('script')).toBeNull();
    expect(screen.queryByRole('button')).toBeNull();

    act(() => usePlayerStore.setState({ positionMs: 5_000 }));
    await waitFor(() => expect(screen.getByText('later')).toBeInTheDocument());

    act(() => usePlayerStore.setState({ isPlaying: false }));
    expect(container.querySelector('.song-danmaku')).toHaveAttribute('data-paused');

    act(() => {
      usePreferencesStore.setState({
        lyrics: { ...defaultPreferences.lyrics, commentDanmaku: false },
      });
    });
    rerender(<SongDanmaku />);
    expect(container).toBeEmptyDOMElement();
  });

  it('removes bullets after their flight and clears them on seek', async () => {
    const { wrapper } = setup(vi.fn().mockResolvedValue({ ...window, items: [window.items[0]!] }));
    const { container } = render(<SongDanmaku />, { wrapper });
    await screen.findByText('<script>now</script>');
    for (const position of [3_000, 6_000, 9_000, 12_000]) {
      act(() => usePlayerStore.setState({ positionMs: position }));
    }
    expect(container.querySelector('.song-danmaku__item')).toBeNull();

    act(() => usePlayerStore.setState({ positionMs: 0 }));
    await screen.findByText('<script>now</script>');
    act(() => usePlayerStore.setState({ positionMs: 60_000 }));
    expect(container.querySelector('.song-danmaku__item')).toBeNull();
  });

  it('prefetches the next window near the current window end', async () => {
    const { getDanmaku, wrapper } = setup();
    render(<SongDanmaku />, { wrapper });
    await waitFor(() => expect(getDanmaku).toHaveBeenCalledTimes(1));
    expect(getDanmaku.mock.calls[0]![0]).toEqual({ songId: baseSong.id, startTimeSec: 0 });
    act(() => usePlayerStore.setState({ positionMs: 290_000 }));
    await waitFor(() =>
      expect(getDanmaku).toHaveBeenCalledWith(
        { songId: baseSong.id, startTimeSec: 300 },
        expect.anything(),
      ),
    );
  });

  it('does not fetch while disabled', () => {
    const { getDanmaku, wrapper } = setup();
    usePreferencesStore.setState({
      lyrics: { ...defaultPreferences.lyrics, commentDanmaku: false },
    });
    const { container } = render(<SongDanmaku />, { wrapper });
    expect(container).toBeEmptyDOMElement();
    expect(getDanmaku).not.toHaveBeenCalled();
  });
});
