import { EventEmitter } from 'node:events';
import { describe, expect, it, vi } from 'vitest';
import { CHANNEL_HOST_COMMAND, FRAME_HARD_CAP_BYTES } from '@yaqmc/client';
import {
  handleSurfaceHostCommand,
  parseHostCommandPayload,
  subscribeSurfaceAutoHide,
  surfaceAutoHideListener,
} from './surface-auto-hide';
import {
  createLyricsSurfaces,
  LYRICS_SURFACE_GEOMETRY,
  LYRICS_SURFACE_GEOMETRY_DEBOUNCE_MS,
  type LyricsSurfaceCreateOptions,
  type LyricsSurfacePersistedGeometry,
  type LyricsSurfaceWindow,
} from './lyrics-surfaces';

type MockSurfaceWindow = LyricsSurfaceWindow & {
  bounds: LyricsSurfacePersistedGeometry;
};

function mockWindow(
  bounds: LyricsSurfacePersistedGeometry = { x: 0, y: 0, width: 940, height: 190 },
): MockSurfaceWindow {
  const window: MockSurfaceWindow = {
    bounds: { ...bounds },
    loadURL: vi.fn(),
    show: vi.fn(),
    hide: vi.fn(),
    setIgnoreMouseEvents: vi.fn(),
    setFocusable: vi.fn(),
    setAlwaysOnTop: vi.fn(),
    setResizable: vi.fn(),
    isDestroyed: () => false,
    getBounds: vi.fn(() => ({ ...window.bounds })),
    setBounds: vi.fn((next) => {
      window.bounds = { ...window.bounds, ...next };
    }),
    on: vi.fn(),
  };
  return window;
}

function setupSurfaces() {
  const desktop = mockWindow();
  const island = mockWindow({ x: 0, y: 0, width: 520, height: 156 });
  const createWindow = vi.fn((options: LyricsSurfaceCreateOptions) =>
    options.width === LYRICS_SURFACE_GEOMETRY.desktop.width ? desktop : island,
  );
  const clock = { setTimeout: vi.fn(), clearTimeout: vi.fn() };
  const surfaces = createLyricsSurfaces({ createWindow, preloadPath: '/tmp/preload.cjs', clock });
  return { surfaces, desktop, island, createWindow, clock };
}

describe('parseHostCommandPayload', () => {
  it('accepts plan §22.2 surfaceAutoHide and protocol raise/quit', () => {
    expect(parseHostCommandPayload({ surfaceAutoHide: true })).toEqual({
      kind: 'surfaceAutoHide',
      hidden: true,
    });
    expect(parseHostCommandPayload({ surfaceAutoHide: false })).toEqual({
      kind: 'surfaceAutoHide',
      hidden: false,
    });
    expect(parseHostCommandPayload({ command: 'raise' })).toEqual({ kind: 'raise' });
    expect(parseHostCommandPayload({ command: 'quit' })).toEqual({ kind: 'quit' });
  });

  it('unwraps a host://command event frame', () => {
    expect(
      parseHostCommandPayload({
        kind: 'event',
        seq: 7,
        channel: CHANNEL_HOST_COMMAND,
        payload: { surfaceAutoHide: true },
      }),
    ).toEqual({ kind: 'surfaceAutoHide', hidden: true });
    expect(
      parseHostCommandPayload({
        kind: 'event',
        seq: 7,
        channel: CHANNEL_HOST_COMMAND,
        payload: { command: 'raise' },
      }),
    ).toEqual({ kind: 'raise' });
  });

  it('ignores unknown payloads', () => {
    expect(parseHostCommandPayload(undefined)).toBeUndefined();
    expect(parseHostCommandPayload(null)).toBeUndefined();
    expect(parseHostCommandPayload({})).toBeUndefined();
    expect(parseHostCommandPayload({ command: 'nope' })).toBeUndefined();
    expect(parseHostCommandPayload({ surfaceAutoHide: 'yes' })).toBeUndefined();
  });
});

describe('fullscreen visibility', () => {
  it('hides desktop and island without destroying them, then restores visibility', () => {
    const { surfaces, desktop, island, createWindow } = setupSurfaces();
    surfaces.show('desktop');
    surfaces.show('island');
    expect(surfaces.isVisible('desktop')).toBe(true);
    expect(surfaces.isVisible('island')).toBe(true);

    surfaces.setFullscreen(true);

    expect(desktop.hide).toHaveBeenCalledTimes(1);
    expect(island.hide).toHaveBeenCalledTimes(1);
    expect(surfaces.get('desktop')).toBe(desktop);
    expect(surfaces.get('island')).toBe(island);
    expect(desktop.isDestroyed?.()).toBe(false);
    expect(island.isDestroyed?.()).toBe(false);
    expect(createWindow).toHaveBeenCalledTimes(2);

    surfaces.setFullscreen(false);

    expect(desktop.show).toHaveBeenCalledTimes(2);
    expect(island.show).toHaveBeenCalledTimes(2);
    expect(surfaces.get('desktop')).toBe(desktop);
    expect(createWindow).toHaveBeenCalledTimes(2);
  });

  it('restores only surfaces that were visible before hide', () => {
    const { surfaces, desktop, island } = setupSurfaces();
    surfaces.show('island');
    surfaces.hide('island');
    surfaces.show('desktop');

    surfaces.setFullscreen(true);
    expect(desktop.hide).toHaveBeenCalledTimes(1);
    expect(island.hide).toHaveBeenCalledTimes(1);
    surfaces.setFullscreen(false);
    expect(desktop.show).toHaveBeenCalledTimes(2);
    expect(island.show).toHaveBeenCalledTimes(1);
  });

  it('ignores duplicate hide commands and restores the original window once', () => {
    const { surfaces, desktop, island } = setupSurfaces();
    surfaces.show('island');
    surfaces.setFullscreen(true);
    surfaces.setFullscreen(true);
    surfaces.setFullscreen(false);
    expect(island.hide).toHaveBeenCalledTimes(1);
    expect(island.show).toHaveBeenCalledTimes(2);
    expect(desktop.show).not.toHaveBeenCalled();
  });

  it('leaves opted-out surfaces alone and never reopens a surface disabled in fullscreen', () => {
    const { surfaces, desktop, island } = setupSurfaces();
    surfaces.show('desktop');
    surfaces.show('island', false);
    surfaces.setFullscreen(true);
    surfaces.hide('desktop');
    surfaces.setFullscreen(false);
    expect(desktop.hide).toHaveBeenCalledTimes(1);
    expect(desktop.show).toHaveBeenCalledTimes(1);
    expect(island.hide).not.toHaveBeenCalled();
    expect(island.show).toHaveBeenCalledTimes(1);
  });

  it('defers the first show and geometry restore while keeping the lock active', () => {
    const { surfaces, desktop, clock } = setupSurfaces();
    surfaces.setFullscreen(true);
    surfaces.show('desktop');
    surfaces.lock('desktop', true);
    expect(surfaces.get('desktop')).toBe(desktop);
    expect(desktop.show).not.toHaveBeenCalled();
    expect(clock.setTimeout).not.toHaveBeenCalled();
    expect(desktop.setIgnoreMouseEvents).toHaveBeenCalledWith(true);
    surfaces.setFullscreen(false);
    expect(desktop.setIgnoreMouseEvents).toHaveBeenCalledTimes(2);
    expect(desktop.show).toHaveBeenCalledTimes(1);
    expect(clock.setTimeout).toHaveBeenCalledWith(expect.any(Function), 350);
  });
});

describe('subscribeSurfaceAutoHide', () => {
  it('hides on host://command payloads and on event frames, ignoring raise/quit', () => {
    const { surfaces, desktop, island } = setupSurfaces();
    surfaces.show('desktop');
    surfaces.show('island');
    const client = new EventEmitter();
    const unsubscribe = subscribeSurfaceAutoHide(client, surfaces);

    client.emit(CHANNEL_HOST_COMMAND, { command: 'raise' });
    client.emit(CHANNEL_HOST_COMMAND, { command: 'quit' });
    expect(desktop.hide).not.toHaveBeenCalled();
    expect(island.hide).not.toHaveBeenCalled();

    client.emit(CHANNEL_HOST_COMMAND, { surfaceAutoHide: true });
    expect(desktop.hide).toHaveBeenCalledTimes(1);
    expect(island.hide).toHaveBeenCalledTimes(1);

    client.emit('event', {
      kind: 'event',
      seq: 8,
      channel: CHANNEL_HOST_COMMAND,
      payload: { surfaceAutoHide: false },
    });
    expect(desktop.show).toHaveBeenCalledTimes(2);
    expect(island.show).toHaveBeenCalledTimes(2);

    unsubscribe();
    client.emit(CHANNEL_HOST_COMMAND, { surfaceAutoHide: true });
    client.emit('event', {
      channel: CHANNEL_HOST_COMMAND,
      payload: { surfaceAutoHide: true },
    });
    expect(desktop.hide).toHaveBeenCalledTimes(1);
    expect(island.hide).toHaveBeenCalledTimes(1);
  });

  it('exports a listener that can be attached to host://command', () => {
    const { surfaces, desktop, island } = setupSurfaces();
    surfaces.show('desktop');
    surfaces.show('island');
    const client = new EventEmitter();
    const listener = surfaceAutoHideListener(surfaces);
    client.on(CHANNEL_HOST_COMMAND, listener);
    handleSurfaceHostCommand(surfaces, { command: 'raise' });
    expect(desktop.hide).not.toHaveBeenCalled();
    expect(island.hide).not.toHaveBeenCalled();
    client.emit(CHANNEL_HOST_COMMAND, { surfaceAutoHide: true });
    expect(desktop.hide).toHaveBeenCalledTimes(1);
    expect(island.hide).toHaveBeenCalledTimes(1);
  });
});

describe('SURF-03 geometry and protocol cap stay', () => {
  it('keeps 350 ms debounce, BASE-04 sizes, and the 32 MiB cap', () => {
    expect(LYRICS_SURFACE_GEOMETRY_DEBOUNCE_MS).toBe(350);
    expect(LYRICS_SURFACE_GEOMETRY.desktop).toMatchObject({ width: 940, height: 190 });
    expect(LYRICS_SURFACE_GEOMETRY.island).toMatchObject({ width: 520, height: 156 });
    expect(FRAME_HARD_CAP_BYTES).toBe(32 * 1024 * 1024);
  });
});
