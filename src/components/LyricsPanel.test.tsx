import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { defaultPreferences, usePreferencesStore } from '../application/preferences';
import { initialPlayerState, usePlayerStore } from '../application/player-store';
import { resetLyricsStageForTests, useLyricsStageStore } from '../application/lyrics-stage-machine';
import { useLyricsStore } from '../application/lyrics-store';
import type { LyricDocument } from '../domain/music';
import { allSongs, lyricsBySong } from '../providers/fake/fixtures';
import '../styles/components.css';
import '../styles/lyrics-scene.css';
import '../styles/platform.css';
import { LyricsPanel } from './LyricsPanel';
import * as sceneAssets from '../application/plugin-asset';

const layout = vi.hoisted(() => ({ compact: false }));
vi.mock('../application/use-compact-player-layout', () => ({
  useCompactPlayerLayout: () => layout.compact,
}));

vi.mock('../application/yaqmc-runtime', () => ({
  getHostBridge: () => ({ kind: 'electron' }),
  getYaqmcClient: () => ({
    invoke: vi.fn().mockResolvedValue('data:image/png;base64,AA=='),
    on: () => () => undefined,
    bridge: { kind: 'electron' },
    host: {
      window: {
        minimize: async () => undefined,
        toggleMaximize: async () => undefined,
        close: async () => undefined,
      },
      shell: { openExternal: async () => undefined },
    },
  }),
}));

function props(overrides: Partial<React.ComponentProps<typeof LyricsPanel>> = {}) {
  return { focus: false, fullscreen: false, fullscreenError: null, onClose: vi.fn(), ...overrides };
}

// jsdom has no AnimationEvent, so the panel only sees animationName when the
// event is built by hand - exactly like the real browser dispatches it.
function stageAnimationEvent(type: string, animationName: string): Event {
  const event = new Event(type, { bubbles: true, cancelable: false });
  Object.defineProperty(event, 'animationName', { value: animationName, configurable: true });
  return event;
}

function unsynchronizedDocument(): LyricDocument {
  return {
    songId: 'quiet-light',
    syncMode: 'unsynchronized',
    metadata: { sourceLabel: 'test', offsetMs: 0 },
    vocalists: [],
    lines: [{ id: 'one', text: 'Plain lyric', startMs: 1_000, endMs: null, words: [] }],
  };
}

describe('LyricsPanel', () => {
  beforeEach(() => {
    layout.compact = false;
    resetLyricsStageForTests();
    vi.spyOn(console, 'log').mockImplementation(() => undefined);
    const song = allSongs.find((candidate) => candidate.id === 'quiet-light');
    if (!song) throw new Error('quiet-light fixture is missing');
    usePlayerStore.setState({
      ...initialPlayerState,
      queue: [song],
      currentIndex: 0,
      lyricsOpen: true,
      isPlaying: false,
      positionMs: 4_500,
    });
    useLyricsStore.setState({
      songId: song.id,
      status: 'ready',
      document: lyricsBySong[song.id] ?? null,
      error: null,
    });
    usePreferencesStore.setState({
      ...defaultPreferences,
      appearance: { ...defaultPreferences.appearance },
      lyrics: { ...defaultPreferences.lyrics },
      lyricsPresets: defaultPreferences.lyricsPresets,
      backgroundImageData: null,
      backgroundImageMissing: false,
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    vi.restoreAllMocks();
    resetLyricsStageForTests();
  });

  it('mounts the official AMLL lyric renderer for synchronized lyrics', () => {
    const { container } = render(<LyricsPanel {...props()} />);

    expect(container.querySelector('.lyrics-stage__amll')).toBeInTheDocument();
    expect(container.querySelector('.amll-lyric-player.dom')).toBeInTheDocument();
  });

  it('keeps an invisible desktop drag strip when controls hide and removes it in fullscreen', () => {
    useLyricsStore.setState({ document: unsynchronizedDocument(), status: 'ready' });
    vi.useFakeTimers();
    const { container, rerender } = render(<LyricsPanel {...props()} />);
    act(() => vi.advanceTimersByTime(2_400));
    expect(container.querySelector('.lyrics-stage__topbar')).toHaveAttribute('data-hidden');
    expect(container.querySelector('.lyrics-stage__drag-region')).toHaveClass('yaqmc-drag');
    rerender(<LyricsPanel {...props({ fullscreen: true })} />);
    expect(container.querySelector('.lyrics-stage__drag-region')).not.toBeInTheDocument();
  });

  it('settles portrait resource loading instead of restarting it after every internal render', async () => {
    useLyricsStore.setState({ document: unsynchronizedDocument(), status: 'ready' });
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: HTMLElement,
    ) {
      return this.classList.contains('lyrics-scene')
        ? new DOMRect(0, 0, 1080, 1920)
        : new DOMRect();
    });
    let loads = 0;
    const assets = vi.spyOn(sceneAssets, 'resolveSceneAssetUrl').mockImplementation(() => {
      loads += 1;
      // Bound a regression's microtask loop so the test fails without hanging.
      return loads <= 2 ? Promise.resolve(null) : new Promise<string | null>(() => {});
    });
    const { container } = render(<LyricsPanel {...props()} />);
    await act(async () => {});
    expect(container.querySelector('.lyrics-scene')).toHaveAttribute(
      'data-orientation',
      'portrait',
    );
    expect(assets.mock.calls.length).toBeLessThanOrEqual(2);
  });

  it('reveals auto-hidden lyrics controls when a touch pointer presses the stage', () => {
    vi.useFakeTimers();
    useLyricsStore.setState({ document: unsynchronizedDocument(), status: 'ready' });
    const { container } = render(<LyricsPanel {...props()} />);
    const stage = screen.getByRole('region', { name: 'Synchronized lyrics' });
    const chrome = container.querySelector('.lyrics-stage__chrome');

    act(() => vi.advanceTimersByTime(2_400));
    expect(chrome).toHaveAttribute('data-hidden');

    fireEvent.pointerDown(stage, { pointerType: 'touch', clientY: 200 });
    expect(chrome).not.toHaveAttribute('data-hidden');

    act(() => vi.advanceTimersByTime(2_400));
    expect(chrome).toHaveAttribute('data-hidden');
    vi.useRealTimers();
  });

  it('keeps compact controls usable without a pointer move and reuses flow widgets', () => {
    layout.compact = true;
    vi.useFakeTimers();
    useLyricsStore.setState({ document: unsynchronizedDocument(), status: 'ready' });
    const { container, rerender } = render(<LyricsPanel {...props()} />);
    act(() => vi.advanceTimersByTime(10_000));
    expect(container.querySelector('.lyrics-scene__transport')).not.toHaveAttribute('data-hidden');
    expect(container.querySelector('.lyrics-stage__chrome')).not.toHaveAttribute('data-hidden');
    const songId = container.querySelector('.lyrics-stage')?.getAttribute('data-song-id');
    for (const widget of container.querySelectorAll<HTMLElement>('.lyrics-scene__widget')) {
      expect(widget.style.position).not.toBe('absolute');
    }
    rerender(<LyricsPanel {...props({ fullscreen: true })} />);
    expect(container.querySelector('.lyrics-scene__transport')).not.toHaveAttribute('data-hidden');
    expect(container.querySelector('.lyrics-stage__chrome')).not.toHaveAttribute('data-hidden');
    expect(container.querySelector('.lyrics-stage')).toHaveAttribute('data-song-id', songId);
  });

  it('passes the selected lyrics font weight into the scene CSS variables', () => {
    usePreferencesStore.setState({
      lyrics: { ...defaultPreferences.lyrics, fontWeight: '600' },
    });
    const { container } = render(<LyricsPanel {...props()} />);
    const scene = container.querySelector<HTMLElement>('.lyrics-scene');

    expect(scene).not.toBeNull();
    expect(scene?.style.getPropertyValue('--lyrics-font-weight')).toBe('600');
  });

  it('marks the AMLL renderer when word jump is disabled', () => {
    usePreferencesStore.setState({
      lyrics: { ...defaultPreferences.lyrics, wordEffect: 'fill' },
    });
    const { container } = render(<LyricsPanel {...props()} />);

    expect(container.querySelector('.lyrics-stage__amll')).toHaveAttribute(
      'data-word-jump',
      'false',
    );
  });

  it('keeps an accessible static fallback for unsynchronized lyrics', () => {
    useLyricsStore.setState({ document: unsynchronizedDocument(), status: 'ready' });
    render(<LyricsPanel {...props()} />);

    const line = screen.getByRole('button', { name: 'Plain lyric' });
    fireEvent.click(line);
    expect(usePlayerStore.getState().positionMs).toBe(1_000);
  });

  it('preserves a localized missing-lyrics state without creating the renderer', () => {
    useLyricsStore.setState({ document: null, status: 'missing' });
    const { container } = render(<LyricsPanel {...props()} />);

    expect(screen.getByText(/no lyrics found|暂无歌词|歌词不可用/i)).toBeInTheDocument();
    expect(container.querySelector('.amll-lyric-player')).toBeNull();
    const message = container.querySelector<HTMLElement>('.lyrics-stage__message')!;
    expect(getComputedStyle(message).color).toContain('--lyrics-foreground');
    expect(getComputedStyle(message.querySelector('strong')!).color).toContain(
      '--lyrics-foreground',
    );
  });

  it('keeps one lyrics surface through the entrance without a duplicate song header', () => {
    const { container } = render(<LyricsPanel {...props()} />);
    const stage = container.querySelector<HTMLElement>('.lyrics-stage');
    const context = container.querySelector<HTMLElement>('.lyrics-stage__context');

    expect(stage).toHaveAttribute('data-stage', 'entering');
    expect(context).toBeNull();

    act(() => stage!.dispatchEvent(stageAnimationEvent('animationend', 'lyrics-stage-enter')));

    expect(container.querySelector('.lyrics-stage')).toBe(stage);
    expect(stage).toHaveAttribute('data-stage', 'open');
    expect(container.querySelectorAll('.lyrics-stage')).toHaveLength(1);
  });

  it('settles plugin-replaced stage animations, and closes at once when they last 0s', () => {
    const { container } = render(<LyricsPanel {...props()} />);
    const stage = container.querySelector<HTMLElement>('.lyrics-stage')!;
    expect(stage).toHaveAttribute('data-yaqmc', 'lyrics-stage');
    act(() => stage.dispatchEvent(stageAnimationEvent('animationend', 'plugin-fade')));
    expect(stage).toHaveAttribute('data-stage', 'open');

    stage.style.animationDuration = '0s';
    act(() => useLyricsStageStore.getState().requestClose());
    expect(useLyricsStageStore.getState().stage).toBe('closed');
  });

  it('holds a fresh entrance offscreen until two frames have painted, then arms it', () => {
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => {
      frames.push(callback);
      return frames.length;
    });
    const { container } = render(<LyricsPanel {...props()} />);
    const stage = container.querySelector<HTMLElement>('.lyrics-stage')!;

    expect(stage).toHaveAttribute('data-stage', 'entering');
    expect(stage).not.toHaveAttribute('data-stage-armed');
    stage.style.animationDuration = '500ms'; // jsdom does not compute the stylesheet's shorthand
    act(() => frames.splice(0).forEach((callback) => callback(16)));
    expect(stage).not.toHaveAttribute('data-stage-armed');
    act(() => frames.splice(0).forEach((callback) => callback(32)));
    expect(stage).toHaveAttribute('data-stage-armed');
    expect(stage.style.animationDelay).toBe('');
  });

  it('opens without a transition when reduced motion is requested', () => {
    const matchMedia = window.matchMedia;
    window.matchMedia = ((query: string) => ({
      ...matchMedia(query),
      matches: query === '(prefers-reduced-motion: reduce)',
    })) as typeof window.matchMedia;
    try {
      const { container } = render(<LyricsPanel {...props()} />);
      expect(container.querySelector('.lyrics-stage')).toHaveAttribute('data-stage', 'open');
    } finally {
      window.matchMedia = matchMedia;
    }
  });

  it('runs the entrance transition once without touching playback or refetching lyrics', () => {
    const lyricsBefore = useLyricsStore.getState().document;
    const playerBefore = usePlayerStore.getState();
    const { container } = render(<LyricsPanel {...props()} />);
    const stage = container.querySelector<HTMLElement>('.lyrics-stage')!;

    act(() => stage.dispatchEvent(stageAnimationEvent('animationend', 'lyrics-stage-enter')));
    expect(stage).toHaveAttribute('data-stage', 'open');
    const generation = stage.dataset.stageGeneration;

    act(() => stage.dispatchEvent(stageAnimationEvent('animationend', 'lyrics-stage-enter')));
    act(() => stage.dispatchEvent(stageAnimationEvent('animationend', 'lyrics-stage-exit')));

    expect(stage).toHaveAttribute('data-stage', 'open');
    expect(stage.dataset.stageGeneration).toBe(generation);
    expect(container.querySelector('.lyrics-stage')).toBe(stage);

    const playerAfter = usePlayerStore.getState();
    expect(playerAfter.queue).toBe(playerBefore.queue);
    expect(playerAfter.currentIndex).toBe(playerBefore.currentIndex);
    expect(playerAfter.isPlaying).toBe(playerBefore.isPlaying);
    expect(playerAfter.positionMs).toBe(playerBefore.positionMs);
    expect(playerAfter.lyricsOpen).toBe(true);
    expect(useLyricsStore.getState().document).toBe(lyricsBefore);
  });

  it('honours prefers-reduced-motion without dropping the visible state transition', () => {
    const originalMatchMedia = window.matchMedia;
    window.matchMedia = ((query: string) => ({
      matches: query.includes('prefers-reduced-motion'),
      media: query,
      onchange: null,
      addListener: () => undefined,
      removeListener: () => undefined,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      dispatchEvent: () => true,
    })) as typeof window.matchMedia;
    try {
      const { container } = render(<LyricsPanel {...props()} />);
      const stage = container.querySelector<HTMLElement>('.lyrics-stage');
      const context = container.querySelector<HTMLElement>('.lyrics-stage__context');

      expect(stage).toHaveAttribute('data-stage', 'open');
      expect(context).toBeNull();
    } finally {
      window.matchMedia = originalMatchMedia;
    }
  });

  it('keeps the empty lyrics page operable when nothing is playing', () => {
    useLyricsStore.setState({ songId: null, status: 'idle', document: null, error: null });
    usePlayerStore.setState({ queue: [], currentIndex: -1 });
    const { container } = render(<LyricsPanel {...props()} />);
    const context = container.querySelector<HTMLElement>('.lyrics-stage__context');

    expect(container.querySelector('.lyrics-stage')).toHaveAttribute('data-stage', 'entering');
    expect(context).toBeNull();
    expect(screen.getByRole('button', { name: 'Collapse lyrics page' })).toBeVisible();
    expect(container.querySelector('.lyrics-transport')).toBeNull();
    expect(container.querySelector('.lyrics-stage__context-artwork img')).toBeNull();
  });

  it('switches fullscreen controls below the cover and restores the floating card without changing windowed preferences', () => {
    const windowPreset = 'builtin.transport.fullscreen';
    usePreferencesStore.setState({
      transport: { ...defaultPreferences.transport, window: windowPreset },
    });
    const { container, rerender } = render(<LyricsPanel {...props({ fullscreen: true })} />);
    expect(container.querySelector('.lyrics-fullscreen-transport')).toBeInTheDocument();

    act(() =>
      usePreferencesStore.getState().setTransportPreset('fullscreen', 'builtin.transport.window'),
    );
    expect(usePreferencesStore.getState().transport).toMatchObject({
      window: windowPreset,
      fullscreen: 'builtin.transport.window',
    });
    expect(container.querySelector('.lyrics-fullscreen-transport')).toBeNull();
    expect(container.querySelector('.lyrics-scene__transport .lyrics-transport')).toHaveAttribute(
      'data-surface',
      'fullscreen',
    );
    expect(container.querySelectorAll('.lyrics-transport')).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    expect(usePlayerStore.getState().isPlaying).toBe(true);

    rerender(<LyricsPanel {...props()} />);
    expect(container.querySelector('.lyrics-transport')).toHaveAttribute(
      'data-transport-preset',
      windowPreset,
    );
    rerender(<LyricsPanel {...props({ fullscreen: true })} />);
    expect(container.querySelector('.lyrics-fullscreen-transport')).toBeNull();

    act(() =>
      usePreferencesStore
        .getState()
        .setTransportPreset('fullscreen', 'builtin.transport.fullscreen'),
    );
    expect(container.querySelector('.lyrics-fullscreen-transport')).toBeInTheDocument();
    expect(container.querySelectorAll('.lyrics-transport')).toHaveLength(1);
    expect(usePreferencesStore.getState().transport.window).toBe(windowPreset);
  });

  it('keeps the scene transport slider on the committed position while paused', () => {
    const { container } = render(<LyricsPanel {...props()} />);
    const slider = container.querySelector<HTMLInputElement>(
      '.lyrics-scene__transport input[type="range"]',
    )!;
    expect(slider.value).toBe('4500');

    fireEvent.pointerDown(slider);
    fireEvent.input(slider, { target: { value: '60000' } });
    fireEvent.pointerUp(slider);
    expect(usePlayerStore.getState().positionMs).toBe(60_000);
    expect(slider.value).toBe('60000');

    act(() => usePlayerStore.setState({ isPlaying: true }));
    act(() => usePlayerStore.getState().seek(120_000));
    act(() => usePlayerStore.setState({ isPlaying: false }));
    expect(slider.value).toBe('120000');
  });

  it('renders the configured window and fullscreen transport bars around one renderer', () => {
    const { container, rerender } = render(<LyricsPanel {...props()} />);
    const windowBar = container.querySelector<HTMLElement>('.lyrics-transport');

    expect(windowBar).toHaveAttribute('data-transport-preset', 'builtin.transport.window');
    expect(container.querySelectorAll('.lyrics-transport')).toHaveLength(1);
    expect(windowBar?.querySelector('button[aria-label="Play"]')).not.toBeNull();
    expect(windowBar?.querySelector('button[aria-label="Previous track"]')).not.toBeNull();
    expect(windowBar?.querySelector('button[aria-label="Next track"]')).not.toBeNull();
    expect(windowBar?.querySelector('input[type="range"]')).not.toBeNull();

    rerender(<LyricsPanel {...props({ fullscreen: true })} />);
    const fullscreenBar = container.querySelector<HTMLElement>('.lyrics-transport');

    expect(fullscreenBar).toHaveAttribute('data-transport-preset', 'builtin.transport.fullscreen');
    expect(container.querySelectorAll('.lyrics-transport')).toHaveLength(1);
    expect(fullscreenBar?.querySelector('.lyrics-transport__track')).toBeNull();
    expect(fullscreenBar?.querySelector('.lyrics-transport__artwork')).toBeNull();
  });
});
