import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { FRAME_HARD_CAP_BYTES } from '@yaqmc/client';
import { describe, expect, it, vi } from 'vitest';
import {
  createLyricsSurfaces,
  lyricsSurfaceCreateOptions,
  type LyricsSurfaceKind,
  type LyricsSurfaceWindow,
  type LyricsSurfaces,
} from '../windows/lyrics-surfaces';
import { handleSurfaceHostCommand } from '../windows/surface-auto-hide';
import type {
  LyricsUnlockKind,
  LyricsUnlockOverlays,
  LyricsUnlockWindow,
} from '../windows/lyrics-unlock';
import { hostDenied, loadMethodAclFromFile } from './channels';
import {
  closeToTrayFromPreferences,
  CLIPBOARD_WRITE_TEXT,
  createHostHandlers,
  DIALOG_PICK_FILE,
  DIALOG_PICK_SAVE,
  DIAGNOSTICS_OPEN_LOG_FOLDER,
  DIAGNOSTICS_REVEAL_BUNDLE,
  enabledFromParams,
  HOST_CORE_STATUS,
  HOST_UPDATER_CHECK_METHOD,
  isNativeWaylandSession,
  loginProviderFromParams,
  lyricsKindFromParams,
  lyricsRoleFromCreateOptions,
  lyricsSurfaceCapabilities,
  lyricsUnlockRoleFromKind,
  playerInvokeMethod,
  rememberCloseToTray,
  SHELL_OPEN_EXTERNAL,
  SYSTEM_SHORTCUTS_SET_ENABLED,
  textFromClipboardParams,
  WINDOW_CLOSE,
  WINDOW_MINIMIZE,
  WINDOW_SET_FULLSCREEN,
  WINDOW_TOGGLE_MAXIMIZE,
  urlFromOpenExternalParams,
  type OAuthHostDeps,
} from './host-handlers';
import { IpcRouter } from './router';

const fixturesRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../../../../packages/yaqmc-client/fixtures',
);

const methods = loadMethodAclFromFile(path.join(fixturesRoot, 'methods.json'));

function stubLyricsWindow(): LyricsSurfaceWindow {
  return {
    loadURL: vi.fn(),
    show: vi.fn(),
    hide: vi.fn(),
    setIgnoreMouseEvents: vi.fn(),
    setFocusable: vi.fn(),
    setAlwaysOnTop: vi.fn(),
    setResizable: vi.fn(),
    getBounds: vi.fn(() => ({ x: 80, y: 40, width: 940, height: 190 })),
  };
}

function stubUnlockWindow(): LyricsUnlockWindow {
  return {
    loadURL: vi.fn(),
    show: vi.fn(),
    hide: vi.fn(),
    setIgnoreMouseEvents: vi.fn(),
    setFocusable: vi.fn(),
    setAlwaysOnTop: vi.fn(),
    setSkipTaskbar: vi.fn(),
  };
}

function mockLyrics(): LyricsSurfaces & {
  create: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind) => LyricsSurfaceWindow>>;
  show: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind) => void>>;
  hide: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind) => void>>;
  lock: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind, locked: boolean) => void>>;
  get: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind) => LyricsSurfaceWindow | undefined>>;
  isVisible: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind) => boolean>>;
  restoreGeometry: ReturnType<typeof vi.fn<(kind?: LyricsSurfaceKind) => Promise<void>>>;
  resetPosition: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind) => Promise<void>>>;
  flushGeometry: ReturnType<typeof vi.fn<(kind: LyricsSurfaceKind) => Promise<void>>>;
} {
  const windows = new Map<LyricsSurfaceKind, LyricsSurfaceWindow>();
  return {
    create: vi.fn((kind: LyricsSurfaceKind) => {
      const existing = windows.get(kind);
      if (existing) {
        return existing;
      }
      const window = stubLyricsWindow();
      windows.set(kind, window);
      return window;
    }),
    show: vi.fn((kind: LyricsSurfaceKind) => {
      if (!windows.has(kind)) {
        windows.set(kind, stubLyricsWindow());
      }
    }),
    hide: vi.fn<(kind: LyricsSurfaceKind) => void>(),
    setFullscreen: vi.fn(),
    lock: vi.fn<(kind: LyricsSurfaceKind, locked: boolean) => void>(),
    isLocked: vi.fn<(kind: LyricsSurfaceKind) => boolean>(() => false),
    get: vi.fn((kind: LyricsSurfaceKind) => windows.get(kind)),
    isVisible: vi.fn((kind: LyricsSurfaceKind) => windows.has(kind)),
    restoreGeometry: vi.fn<(kind?: LyricsSurfaceKind) => Promise<void>>(async () => undefined),
    resetPosition: vi.fn<(kind: LyricsSurfaceKind) => Promise<void>>(async () => undefined),
    flushGeometry: vi.fn<(kind: LyricsSurfaceKind) => Promise<void>>(async () => undefined),
  };
}

function mockUnlock(): LyricsUnlockOverlays & {
  create: ReturnType<typeof vi.fn<(kind: LyricsUnlockKind) => LyricsUnlockWindow>>;
  show: ReturnType<typeof vi.fn<(kind: LyricsUnlockKind) => void>>;
  hide: ReturnType<typeof vi.fn<(kind: LyricsUnlockKind) => void>>;
  position: ReturnType<
    typeof vi.fn<
      (
        kind: LyricsUnlockKind,
        surface: { x: number; y: number; width: number; height: number },
      ) => void
    >
  >;
  get: ReturnType<typeof vi.fn<(kind: LyricsUnlockKind) => LyricsUnlockWindow | undefined>>;
} {
  const windows = new Map<LyricsUnlockKind, LyricsUnlockWindow>();
  return {
    create: vi.fn((kind: LyricsUnlockKind) => {
      const existing = windows.get(kind);
      if (existing) {
        return existing;
      }
      const window = stubUnlockWindow();
      windows.set(kind, window);
      return window;
    }),
    show: vi.fn((kind: LyricsUnlockKind) => {
      if (!windows.has(kind)) {
        windows.set(kind, stubUnlockWindow());
      }
    }),
    hide: vi.fn<(kind: LyricsUnlockKind) => void>(),
    position:
      vi.fn<
        (
          kind: LyricsUnlockKind,
          surface: { x: number; y: number; width: number; height: number },
        ) => void
      >(),
    get: vi.fn((kind: LyricsUnlockKind) => windows.get(kind)),
  };
}

function mockDialogs(options?: {
  save?: { canceled: boolean; filePath?: string };
  open?: { canceled: boolean; filePaths: string[] };
}) {
  return {
    showSaveDialog: vi.fn(async () => options?.save ?? { canceled: true }),
    showOpenDialog: vi.fn(async () => options?.open ?? { canceled: true, filePaths: [] }),
  };
}

describe('host handler helpers', () => {
  it('maps tray/shortcut actions onto Core player methods', () => {
    expect(playerInvokeMethod('toggle')).toBe('player_toggle');
    expect(playerInvokeMethod('next')).toBe('player_next');
    expect(playerInvokeMethod('previous')).toBe('player_previous');
  });

  it('treats native Wayland as linux + WAYLAND_DISPLAY without DISPLAY', () => {
    expect(isNativeWaylandSession('win32', { WAYLAND_DISPLAY: 'wayland-0' })).toBe(false);
    expect(isNativeWaylandSession('linux', { WAYLAND_DISPLAY: 'wayland-0' })).toBe(true);
    expect(isNativeWaylandSession('linux', { WAYLAND_DISPLAY: 'wayland-0', DISPLAY: ':0' })).toBe(
      false,
    );
    expect(isNativeWaylandSession('linux', { DISPLAY: ':0' })).toBe(false);
  });

  it('defaults close-to-tray to hide unless closeBehavior is quit', () => {
    expect(closeToTrayFromPreferences(null)).toBe(true);
    expect(closeToTrayFromPreferences('{"version":2}')).toBe(true);
    expect(closeToTrayFromPreferences('{"system":{"closeBehavior":"hide-to-tray"}}')).toBe(true);
    expect(closeToTrayFromPreferences('{"system":{"closeBehavior":"quit"}}')).toBe(false);
    expect(rememberCloseToTray({ key: 'locale' }, false)).toBe(false);
    expect(rememberCloseToTray('{"system":{"closeBehavior":"quit"}}', true)).toBe(false);
  });

  it('reads shell.openExternal urls from a string or { url }', () => {
    expect(urlFromOpenExternalParams('https://github.com/YAQMC/YAQMC')).toBe(
      'https://github.com/YAQMC/YAQMC',
    );
    expect(urlFromOpenExternalParams({ url: 'https://y.qq.com/' })).toBe('https://y.qq.com/');
    expect(urlFromOpenExternalParams({ href: 'https://y.qq.com/' })).toBe('');
    expect(textFromClipboardParams({ text: 'share text' })).toBe('share text');
    expect(() => textFromClipboardParams({ text: '' })).toThrow();
    expect(() => textFromClipboardParams({ text: 'bad\0text' })).toThrow();
    expect(lyricsKindFromParams({ kind: 'island' })).toBe('island');
    expect(lyricsKindFromParams({ kind: 'unlock' })).toBeUndefined();
    expect(loginProviderFromParams({ loginProvider: 'qq' })).toBe('qq');
    expect(loginProviderFromParams({ loginProvider: 'wechat' })).toBe('wechat');
    expect(loginProviderFromParams({ loginProvider: 'phone' })).toBeUndefined();
    expect(enabledFromParams({ enabled: true })).toBe(true);
    expect(enabledFromParams({ enabled: false })).toBe(false);
    expect(enabledFromParams(undefined)).toBe(false);
  });

  it('maps lyrics create geometry onto window roles', () => {
    expect(lyricsRoleFromCreateOptions(lyricsSurfaceCreateOptions('desktop', '/p'))).toBe(
      'lyrics-desktop',
    );
    expect(lyricsRoleFromCreateOptions(lyricsSurfaceCreateOptions('island', '/p'))).toBe(
      'lyrics-island',
    );
    expect(lyricsUnlockRoleFromKind('desktop')).toBe('unlock-desktop');
    expect(lyricsUnlockRoleFromKind('island')).toBe('unlock-island');
  });

  it('degrades lyrics capabilities on native Wayland', () => {
    const wayland = lyricsSurfaceCapabilities({ platform: 'linux', nativeWayland: true });
    expect(wayland.backend).toBe('wayland-native');
    expect(wayland.reliableAlwaysOnTop).toBe(false);
    expect(wayland.limitations.length).toBeGreaterThan(0);
    const win32 = lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false });
    expect(win32.backend).toBe('win32');
    expect(win32.reliableClickThrough).toBe(true);
  });

  it('notes XWayland when the session is Wayland but the window is X11', () => {
    const caps = lyricsSurfaceCapabilities({
      platform: 'linux',
      displayBackend: 'xwayland',
    });
    expect(caps.backend).toBe('xwayland');
    expect(caps.reliableAlwaysOnTop).toBe(true);
    expect(caps.limitations).toEqual([
      'The desktop session is Wayland, but YAQMC is using an X11/XWayland window backend.',
    ]);
  });
});

describe('IpcRouter host intercepts', () => {
  it('writes bounded text through the main-process clipboard and denies surface origins', async () => {
    const writeClipboardText = vi.fn();
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      writeClipboardText,
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    await expect(
      router.invoke(1, { method: CLIPBOARD_WRITE_TEXT, params: { text: 'share text' } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(writeClipboardText).toHaveBeenCalledWith('share text');
    await expect(
      router.invoke(2, { method: CLIPBOARD_WRITE_TEXT, params: { text: 'blocked' } }),
    ).resolves.toEqual({
      ok: false,
      error: hostDenied(CLIPBOARD_WRITE_TEXT, 'lyrics-desktop'),
    });
  });

  it('allowlists shell.openExternal from main and denies other origins', async () => {
    const openExternal = vi.fn(async () => undefined);
    const lyrics = mockLyrics();
    const handlers = createHostHandlers({
      openExternal,
      lyrics,
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    await expect(
      router.invoke(1, {
        method: SHELL_OPEN_EXTERNAL,
        params: { url: 'https://github.com/YAQMC/YAQMC' },
      }),
    ).resolves.toEqual({ ok: true, result: true });
    expect(openExternal).toHaveBeenCalledWith('https://github.com/YAQMC/YAQMC');

    openExternal.mockClear();
    await expect(
      router.invoke(1, { method: SHELL_OPEN_EXTERNAL, params: { url: 'https://evil.example/' } }),
    ).resolves.toEqual({ ok: true, result: false });
    expect(openExternal).not.toHaveBeenCalled();

    await expect(
      router.invoke(2, {
        method: SHELL_OPEN_EXTERNAL,
        params: { url: 'https://github.com/YAQMC/YAQMC' },
      }),
    ).resolves.toEqual({ ok: false, error: hostDenied(SHELL_OPEN_EXTERNAL, 'lyrics-desktop') });
  });

  it('routes window chrome and host.coreStatus from main and denies lyrics', async () => {
    const chrome = {
      minimize: vi.fn(),
      toggleMaximize: vi.fn(),
      close: vi.fn(),
      setFullscreen: vi.fn(),
    };
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      windowChrome: (id) => (id === 1 ? chrome : undefined),
      coreStatus: () => ({ status: 'ready' }),
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    await expect(router.invoke(1, { method: WINDOW_MINIMIZE })).resolves.toEqual({
      ok: true,
      result: undefined,
    });
    expect(chrome.minimize).toHaveBeenCalledTimes(1);
    await expect(router.invoke(1, { method: WINDOW_TOGGLE_MAXIMIZE })).resolves.toEqual({
      ok: true,
      result: undefined,
    });
    expect(chrome.toggleMaximize).toHaveBeenCalledTimes(1);
    await expect(router.invoke(1, { method: WINDOW_CLOSE })).resolves.toEqual({
      ok: true,
      result: undefined,
    });
    expect(chrome.close).toHaveBeenCalledTimes(1);
    await expect(
      router.invoke(1, { method: WINDOW_SET_FULLSCREEN, params: { enabled: true } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(chrome.setFullscreen).toHaveBeenCalledWith(true);
    await expect(router.invoke(1, { method: HOST_CORE_STATUS })).resolves.toEqual({
      ok: true,
      result: { status: 'ready' },
    });

    chrome.minimize.mockClear();
    await expect(router.invoke(2, { method: WINDOW_MINIMIZE })).resolves.toEqual({
      ok: false,
      error: hostDenied(WINDOW_MINIMIZE, 'lyrics-desktop'),
    });
    expect(chrome.minimize).not.toHaveBeenCalled();
    await expect(router.invoke(2, { method: HOST_CORE_STATUS })).resolves.toEqual({
      ok: false,
      error: hostDenied(HOST_CORE_STATUS, 'lyrics-desktop'),
    });
    await expect(
      router.invoke(2, {
        method: SHELL_OPEN_EXTERNAL,
        params: { url: 'https://github.com/YAQMC/YAQMC' },
      }),
    ).resolves.toEqual({ ok: false, error: hostDenied(SHELL_OPEN_EXTERNAL, 'lyrics-desktop') });
  });

  it('maps lyrics reconcile/close/lock helpers and unlock overlays', async () => {
    const lyrics = mockLyrics();
    const unlock = mockUnlock();
    const openSettings = vi.fn();
    const emitSurfaceClosed = vi.fn();
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics,
      unlock,
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: openSettings,
      emitSurfaceClosed,
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'unlock-desktop');

    await expect(
      router.invoke(1, {
        method: 'lyrics_surfaces_reconcile',
        params: {
          surfaces: {
            desktop: { enabled: true, interaction: 'passive-locked' },
            island: { enabled: false },
          },
        },
      }),
    ).resolves.toMatchObject({
      ok: true,
      result: { desktop: true, island: true, platform: 'win32' },
    });
    expect(lyrics.show).toHaveBeenCalledWith('desktop', true);
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', true);
    expect(lyrics.hide).toHaveBeenCalledWith('island');
    expect(unlock.show).not.toHaveBeenCalled();
    expect(unlock.position).not.toHaveBeenCalled();
    expect(unlock.hide).toHaveBeenCalledWith('desktop');
    expect(unlock.hide).toHaveBeenCalledWith('island');

    await expect(
      router.invoke(1, { method: 'lyrics_surface_close', params: { kind: 'desktop' } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(lyrics.hide).toHaveBeenCalledWith('desktop');
    expect(unlock.hide).toHaveBeenCalledWith('desktop');
    expect(emitSurfaceClosed).toHaveBeenCalledWith('desktop');

    await expect(
      router.invoke(1, {
        method: 'lyrics_surface_set_interaction',
        params: { kind: 'desktop', interaction: 'interactive', value: '{"version":2}' },
      }),
    ).resolves.toEqual({
      ok: true,
      result: '{"version":2,"surfaces":{"desktop":{"interaction":"interactive"}}}',
    });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', false);
    expect(unlock.hide).toHaveBeenCalledWith('desktop');

    await expect(router.invoke(1, { method: 'lyrics_surface_show_settings' })).resolves.toEqual({
      ok: true,
      result: undefined,
    });
    expect(openSettings).toHaveBeenCalledTimes(1);

    lyrics.show('desktop');
    lyrics.show('island');
    await expect(router.invoke(1, { method: 'lyrics_surfaces_unlock_all' })).resolves.toEqual({
      ok: true,
      result: 2,
    });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', false);
    expect(lyrics.lock).toHaveBeenCalledWith('island', false);
    expect(unlock.hide).toHaveBeenCalledWith('desktop');
    expect(unlock.hide).toHaveBeenCalledWith('island');

    await expect(
      router.invoke(2, { method: 'lyrics_surface_unlock', params: { kind: 'desktop' } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', false);
    expect(unlock.hide).toHaveBeenCalledWith('desktop');

    await expect(
      router.invoke(1, { method: 'lyrics_surface_reset_position', params: { kind: 'desktop' } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(lyrics.resetPosition).toHaveBeenCalledWith('desktop');
  });

  it('uses the current fullscreen preference of each surface across host commands', async () => {
    const desktop = stubLyricsWindow();
    const island = stubLyricsWindow();
    const lyrics = createLyricsSurfaces({
      createWindow: (options) =>
        lyricsRoleFromCreateOptions(options) === 'lyrics-desktop' ? desktop : island,
      preloadPath: '/tmp/preload.cjs',
    });
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics,
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
    });
    const reconcile = (hideDesktop: boolean) =>
      handlers.lyrics_surfaces_reconcile({
        surfaces: {
          desktop: { enabled: true, hideInFullscreen: hideDesktop },
          island: { enabled: true, hideInFullscreen: true, interaction: 'passive-locked' },
        },
      });

    await reconcile(false);
    handleSurfaceHostCommand(lyrics, { surfaceAutoHide: true });
    expect(desktop.hide).not.toHaveBeenCalled();
    expect(lyrics.isVisible('desktop')).toBe(true);
    expect(lyrics.isVisible('island')).toBe(false);

    await reconcile(true);
    expect(lyrics.isVisible('desktop')).toBe(false);
    expect(island.show).toHaveBeenCalledTimes(1);
    await reconcile(false);
    expect(lyrics.isVisible('desktop')).toBe(true);
    expect(lyrics.isVisible('island')).toBe(false);

    await handlers.lyrics_surface_close({ kind: 'desktop' });
    handleSurfaceHostCommand(lyrics, { surfaceAutoHide: false });
    expect(lyrics.isVisible('desktop')).toBe(false);
    expect(lyrics.isVisible('island')).toBe(true);
    expect(lyrics.isLocked('island')).toBe(true);
  });

  it('keeps a host lock through a stale Main reconcile and isolates unlock origins', async () => {
    const lyrics = mockLyrics();
    const unlock = mockUnlock();
    const coreInvoke = vi.fn(async (method: string, params?: unknown) => {
      if (
        method === 'app_preferences_set' ||
        method === 'app_preferences_set_surface_interaction'
      ) {
        return (params as { value: string }).value;
      }
      if (method === 'app_preferences_get') {
        return '{"version":2,"surfaces":{"desktop":{"interaction":"interactive"},"island":{"interaction":"interactive"}}}';
      }
      return '';
    });
    const emitSurfaceInteraction = vi.fn();
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics,
      unlock,
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      coreInvoke,
      emitSurfaceInteraction,
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');
    router.registerWindow(3, 'lyrics-island');
    router.registerWindow(4, 'unlock-desktop');
    router.registerWindow(5, 'unlock-island');

    await expect(
      router.invoke(2, {
        method: 'lyrics_surface_set_interaction',
        params: { kind: 'desktop', interaction: 'passive-locked', value: '{"version":2}' },
      }),
    ).resolves.toMatchObject({ ok: true });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', true);
    expect(emitSurfaceInteraction).toHaveBeenCalledWith('desktop', 'passive-locked');
    expect(coreInvoke).toHaveBeenCalledWith(
      'app_preferences_set_surface_interaction',
      {
        kind: 'desktop',
        interaction: 'passive-locked',
        value: '{"version":2,"surfaces":{"desktop":{"interaction":"passive-locked"}}}',
      },
      'host',
    );

    lyrics.lock.mockClear();
    unlock.hide.mockClear();
    await expect(
      router.invoke(1, {
        method: 'app_preferences_set',
        params: {
          value:
            '{"version":2,"surfaces":{"desktop":{"interaction":"interactive"},"island":{"interaction":"interactive"}}}',
        },
      }),
    ).resolves.toMatchObject({ ok: true });
    expect(coreInvoke).toHaveBeenCalledWith(
      'app_preferences_set',
      {
        value:
          '{"version":2,"surfaces":{"desktop":{"interaction":"passive-locked"},"island":{"interaction":"interactive"}}}',
      },
      'main',
    );

    lyrics.lock.mockClear();
    unlock.hide.mockClear();
    await expect(
      router.invoke(1, {
        method: 'lyrics_surfaces_reconcile',
        params: {
          surfaces: {
            desktop: { enabled: true, interaction: 'interactive' },
            island: { enabled: true, interaction: 'interactive' },
          },
        },
      }),
    ).resolves.toMatchObject({ ok: true });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', true);
    expect(lyrics.lock).not.toHaveBeenCalledWith('desktop', false);
    expect(unlock.hide).toHaveBeenCalledWith('desktop');

    lyrics.lock.mockClear();
    await expect(
      router.invoke(4, { method: 'lyrics_surface_unlock', params: { kind: 'island' } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(lyrics.lock).not.toHaveBeenCalled();

    await expect(
      router.invoke(2, {
        method: 'lyrics_surface_close',
        params: { kind: 'island' },
      }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(lyrics.hide).not.toHaveBeenCalledWith('island');

    await expect(
      router.invoke(3, {
        method: 'lyrics_surface_set_interaction',
        params: { kind: 'desktop', interaction: 'interactive' },
      }),
    ).resolves.toEqual({ ok: true, result: '' });
    expect(lyrics.lock).not.toHaveBeenCalledWith('desktop', false);

    await expect(
      router.invoke(5, { method: 'lyrics_surface_unlock', params: { kind: 'desktop' } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(lyrics.lock).not.toHaveBeenCalledWith('desktop', false);

    await expect(
      router.invoke(4, { method: 'lyrics_surface_unlock', params: { kind: 'desktop' } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', false);

    lyrics.lock.mockClear();
    await expect(
      router.invoke(1, {
        method: 'lyrics_surfaces_reconcile',
        params: {
          surfaces: {
            desktop: { enabled: true, interaction: 'passive-locked' },
            island: { enabled: true, interaction: 'interactive' },
          },
        },
      }),
    ).resolves.toMatchObject({ ok: true });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', false);

    lyrics.lock.mockClear();
    await expect(
      router.invoke(1, {
        method: 'lyrics_surfaces_reconcile',
        params: {
          surfaces: {
            desktop: { enabled: true, interaction: 'interactive' },
            island: { enabled: true, interaction: 'interactive' },
          },
        },
      }),
    ).resolves.toMatchObject({ ok: true });
    expect(lyrics.lock).toHaveBeenCalledWith('desktop', false);
  });

  it('injects Electron dialogs for typed host pickers', async () => {
    const dialogs = mockDialogs({
      save: { canceled: false, filePath: 'D:\\exports\\YAQMC-diagnostics.zip' },
      open: { canceled: false, filePaths: ['/tmp/wall.png'] },
    });
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      dialogs,
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');

    await expect(
      router.invoke(1, { method: DIALOG_PICK_FILE, params: { kind: 'background-image' } }),
    ).resolves.toEqual({
      ok: true,
      result: '/tmp/wall.png',
    });
    expect(dialogs.showOpenDialog).toHaveBeenCalledWith(
      expect.objectContaining({
        filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'webp', 'bmp', 'gif'] }],
        properties: ['openFile'],
      }),
    );

    dialogs.showOpenDialog.mockResolvedValueOnce({
      canceled: false,
      filePaths: ['/plugins/pack.yaqmc-plugin'],
    });
    await expect(
      router.invoke(1, { method: DIALOG_PICK_FILE, params: { kind: 'plugin-package' } }),
    ).resolves.toEqual({
      ok: true,
      result: '/plugins/pack.yaqmc-plugin',
    });

    dialogs.showOpenDialog.mockResolvedValueOnce({
      canceled: false,
      filePaths: ['/plugins/unpacked'],
    });
    await expect(router.invoke(1, { method: 'plugin_pick_directory' })).resolves.toEqual({
      ok: true,
      result: '/plugins/unpacked',
    });
    expect(dialogs.showOpenDialog).toHaveBeenLastCalledWith(
      expect.objectContaining({ properties: ['openDirectory'] }),
    );

    await expect(router.invoke(1, { method: DIALOG_PICK_SAVE })).resolves.toEqual({
      ok: true,
      result: 'D:\\exports\\YAQMC-diagnostics.zip',
    });
    expect(dialogs.showSaveDialog).toHaveBeenCalledWith(
      expect.objectContaining({
        defaultPath: 'YAQMC-diagnostics.zip',
        filters: [{ name: 'ZIP archive', extensions: ['zip'] }],
      }),
    );

    dialogs.showSaveDialog.mockResolvedValueOnce({ canceled: true });
    await expect(router.invoke(1, { method: DIALOG_PICK_SAVE })).resolves.toEqual({
      ok: true,
      result: null,
    });
  });

  it('resolves relative diagnostics save paths under Downloads and appends .zip', async () => {
    const dialogs = mockDialogs({
      save: { canceled: false, filePath: 'report' },
      open: { canceled: true, filePaths: [] },
    });
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      dialogs,
      downloadsDir: () => 'D:\\Downloads',
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');

    await expect(router.invoke(1, { method: DIALOG_PICK_SAVE })).resolves.toEqual({
      ok: true,
      result: path.join('D:\\Downloads', 'report.zip'),
    });
    expect(dialogs.showSaveDialog).toHaveBeenCalledWith(
      expect.objectContaining({
        defaultPath: path.join('D:\\Downloads', 'YAQMC-diagnostics.zip'),
      }),
    );
  });

  it('authorizes a statistics export once for the choosing window and format', async () => {
    const exportPath = path.join(os.tmpdir(), 'YAQMC-statistics.json');
    const dialogs = mockDialogs({
      save: { canceled: false, filePath: exportPath },
      open: { canceled: true, filePaths: [] },
    });
    const coreInvoke = vi.fn(async () => ({ path: exportPath, bytes: 12, sessionCount: 1 }));
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      dialogs,
      coreInvoke,
    });
    const request = {
      request: { range: '30-days', format: 'json', path: exportPath },
    };

    await expect(
      handlers[DIALOG_PICK_SAVE]?.({ kind: 'statistics-json' }, 1, 'main'),
    ).resolves.toBe(exportPath);
    expect(dialogs.showSaveDialog).toHaveBeenCalledWith(
      expect.objectContaining({
        filters: [{ name: 'JSON document', extensions: ['json'] }],
      }),
    );
    await expect(handlers.statistics_export_to?.(request, 2, 'main')).rejects.toThrow(
      'not authorized',
    );
    await expect(handlers.statistics_export_to?.(request, 1, 'main')).resolves.toEqual({
      path: exportPath,
      bytes: 12,
      sessionCount: 1,
    });
    expect(coreInvoke).toHaveBeenCalledWith('statistics_export_to', request, 'main');
    await expect(handlers.statistics_export_to?.(request, 1, 'main')).rejects.toThrow(
      'not authorized',
    );
  });

  it('opens the Core log folder via shell.openPath and reveals existing zips', async () => {
    const logDir = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-logs-'));
    const openPath = vi.fn(async () => '');
    const showItemInFolder = vi.fn();
    const exists = vi.fn((target: string) => target.endsWith('YAQMC-diagnostics.zip'));
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      folders: {
        logDir: () => logDir,
        openPath,
        showItemInFolder,
        exists,
      },
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    await expect(router.invoke(1, { method: DIAGNOSTICS_OPEN_LOG_FOLDER })).resolves.toEqual({
      ok: true,
      result: logDir,
    });
    expect(openPath).toHaveBeenCalledWith(logDir);

    const zip = path.join(os.tmpdir(), 'yaqmc-exports', 'YAQMC-diagnostics.zip');
    await expect(
      router.invoke(1, { method: DIAGNOSTICS_REVEAL_BUNDLE, params: { path: zip } }),
    ).resolves.toEqual({ ok: true, result: undefined });
    expect(showItemInFolder).toHaveBeenCalledWith(path.resolve(zip));

    openPath.mockClear();
    showItemInFolder.mockClear();
    await expect(router.invoke(2, { method: DIAGNOSTICS_OPEN_LOG_FOLDER })).resolves.toEqual({
      ok: false,
      error: hostDenied(DIAGNOSTICS_OPEN_LOG_FOLDER, 'lyrics-desktop'),
    });
    expect(openPath).not.toHaveBeenCalled();
    await expect(
      router.invoke(2, { method: DIAGNOSTICS_REVEAL_BUNDLE, params: { path: zip } }),
    ).resolves.toEqual({
      ok: false,
      error: hostDenied(DIAGNOSTICS_REVEAL_BUNDLE, 'lyrics-desktop'),
    });
    expect(showItemInFolder).not.toHaveBeenCalled();
  });

  it('surfaces openPath failures and rejects non-zip reveal targets', async () => {
    const logDir = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-logs-fail-'));
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      folders: {
        logDir: () => logDir,
        openPath: async () => 'Failed to open',
        showItemInFolder: vi.fn(),
        exists: () => true,
      },
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');

    await expect(router.invoke(1, { method: DIAGNOSTICS_OPEN_LOG_FOLDER })).resolves.toMatchObject({
      ok: false,
      error: { message: 'Failed to open' },
    });
    await expect(
      router.invoke(1, {
        method: DIAGNOSTICS_REVEAL_BUNDLE,
        params: { path: path.join(os.tmpdir(), 'notepad.exe') },
      }),
    ).resolves.toMatchObject({
      ok: false,
      error: { message: 'path is outside the log directory and is not an existing zip' },
    });
  });

  it('intercepts qqmusic_auth_phone_security with an isolated verification window', async () => {
    let navigate: ((event: { preventDefault(): void }, url: string) => void) | undefined;
    const session = { clearStorageData: vi.fn().mockResolvedValue(undefined) };
    const securityWindow = {
      webContents: {
        on: vi.fn((event: string, listener: (...args: unknown[]) => void) => {
          if (event === 'will-navigate') {
            navigate = listener as (event: { preventDefault(): void }, url: string) => void;
          }
        }),
        setWindowOpenHandler: vi.fn(),
        executeJavaScript: vi.fn().mockResolvedValue(undefined),
      },
      loadURL: vi.fn(),
      close: vi.fn(),
      on: vi.fn(),
    };
    const createWindow = vi.fn<OAuthHostDeps['createWindow']>(() => securityWindow as never);
    const fromPartition = vi.fn<OAuthHostDeps['fromPartition']>(() => session);
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      oauth: {
        createWindow,
        fromPartition,
        isPackaged: true,
        invoke: vi.fn<OAuthHostDeps['invoke']>(async () => ({ ok: true })),
      },
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    const verification = router.invoke(1, {
      method: 'qqmusic_auth_phone_security',
      params: { securityUrl: 'https://captcha.example.test/verify' },
    });
    await vi.waitFor(() =>
      expect(securityWindow.loadURL).toHaveBeenCalledWith('https://captcha.example.test/verify'),
    );
    expect(String(fromPartition.mock.calls[0]?.[0]).startsWith('phone-security:')).toBe(true);
    expect(fromPartition.mock.calls[0]?.[1]).toEqual({ cache: false });
    expect(createWindow).toHaveBeenCalledOnce();
    expect(securityWindow.loadURL).toHaveBeenCalledWith('https://captcha.example.test/verify');
    const bridge = `qqmusic://qq.com/ui/setSecureVerificationStatus?p=${encodeURIComponent(
      JSON.stringify({ status: 0 }),
    )}`;
    navigate?.({ preventDefault: vi.fn() }, bridge);
    await expect(verification).resolves.toEqual({
      ok: true,
      result: { status: 'verified' },
    });

    createWindow.mockClear();
    await expect(
      router.invoke(1, {
        method: 'qqmusic_auth_phone_security',
        params: { securityUrl: 'http://captcha.example.test/verify' },
      }),
    ).resolves.toMatchObject({
      ok: false,
      error: { message: 'phone security verification requires a valid HTTPS URL' },
    });
    expect(createWindow).not.toHaveBeenCalled();
    await expect(
      router.invoke(2, {
        method: 'qqmusic_auth_phone_security',
        params: { securityUrl: 'https://captcha.example.test/verify' },
      }),
    ).resolves.toEqual({
      ok: false,
      error: hostDenied('qqmusic_auth_phone_security', 'lyrics-desktop'),
    });
  });

  it('intercepts qqmusic_auth_oauth_start with an injected OAuth popup', async () => {
    const prepared = {
      attemptId: 'attempt-0',
      url: 'https://graph.qq.com/oauth2.0/show?client_id=1',
      navigationAllowlist: ['https://graph.qq.com/**'],
      callbackMatcher: { urlPrefix: 'https://y.qq.com/portal/wx_redirect.html' },
    };
    const snapshot = {
      state: 'waiting-for-confirmation',
      attemptId: 'attempt-0',
      ownerLeaseId: 'lease-0',
      expiresAtMs: 1,
      pollAfterMs: 1000,
      profile: null,
      entitlement: null,
      revision: 1,
      capabilities: {
        favoritesRead: true,
        favoritesWrite: true,
        playlistRead: true,
        playlistWrite: true,
        recentHistoryRead: true,
      },
    };
    let navigate: ((event: { preventDefault(): void }, url: string) => void) | undefined;
    const oauthWindow = {
      webContents: {
        on: vi.fn(
          (
            event: 'will-navigate' | 'will-redirect',
            listener: (event: { preventDefault(): void }, url: string) => void,
          ) => {
            if (event === 'will-navigate') navigate = listener;
          },
        ),
        setWindowOpenHandler: vi.fn(),
      },
      loadURL: vi.fn(),
      close: vi.fn(),
      on: vi.fn(),
    };
    const createWindow = vi.fn<OAuthHostDeps['createWindow']>(() => oauthWindow);
    const fromPartition = vi.fn<OAuthHostDeps['fromPartition']>(() => ({
      partition: 'oauth-session',
    }));
    const invoke = vi.fn<OAuthHostDeps['invoke']>(async (method) => {
      if (method === 'auth_oauth_prepare') {
        return prepared;
      }
      if (method === 'auth_oauth_complete' || method === 'qqmusic_account_snapshot') {
        return snapshot;
      }
      return { ok: true };
    });
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      oauth: {
        createWindow,
        fromPartition,
        isPackaged: true,
        invoke,
      },
    });
    expect(createWindow).not.toHaveBeenCalled();
    expect(fromPartition).not.toHaveBeenCalled();
    expect(invoke).not.toHaveBeenCalled();

    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    const authorization = router.invoke(1, {
      method: 'qqmusic_auth_oauth_start',
      params: { loginProvider: 'qq' },
    });
    await vi.waitFor(() => expect(oauthWindow.loadURL).toHaveBeenCalledWith(prepared.url));
    // Startup must resolve before any callback, otherwise the renderer cannot
    // obtain the owner lease or heartbeat while the user scans the QR code.
    await expect(authorization).resolves.toEqual({ ok: true, result: snapshot });
    expect(invoke).toHaveBeenCalledWith('qqmusic_account_snapshot');
    expect(invoke).not.toHaveBeenCalledWith('auth_oauth_complete', expect.anything());
    const callbackUrl = `${prepared.callbackMatcher.urlPrefix}?code=authorized`;
    navigate?.({ preventDefault: vi.fn() }, callbackUrl);
    await expect(authorization).resolves.toEqual({ ok: true, result: snapshot });
    expect(invoke).toHaveBeenCalledWith('auth_oauth_prepare', { providerKind: 'qq' });
    expect(fromPartition).toHaveBeenCalledWith('oauth:attempt-0', { cache: false });
    expect(String(fromPartition.mock.calls[0]?.[0]).startsWith('persist:')).toBe(false);
    expect(createWindow).toHaveBeenCalledOnce();
    const createdOptions = createWindow.mock.calls[0]?.[0];
    expect(createdOptions).toMatchObject({
      width: 480,
      height: 640,
      show: true,
    });
    expect(createdOptions?.webPreferences).not.toHaveProperty('preload');
    expect(invoke).toHaveBeenCalledWith('auth_oauth_complete', {
      attemptId: prepared.attemptId,
      callbackUrl,
    });

    invoke.mockClear();
    createWindow.mockClear();
    await expect(
      router.invoke(2, { method: 'qqmusic_auth_oauth_start', params: { loginProvider: 'qq' } }),
    ).resolves.toEqual({
      ok: false,
      error: hostDenied('qqmusic_auth_oauth_start', 'lyrics-desktop'),
    });
    expect(invoke).not.toHaveBeenCalled();
    expect(createWindow).not.toHaveBeenCalled();
  });

  it.each(['qq', 'wechat'])(
    'returns the scoped QQ Music lease before %s authorization finishes',
    async (methodId) => {
      const scope = { providerId: 'qqmusic', profileId: 'work' };
      const attemptId = 'attempt-qq';
      const waiting = { state: 'waiting-for-confirmation', attemptId, ownerLeaseId: 'lease-qq' };
      const prepared = {
        attemptId,
        url: 'https://graph.qq.com/oauth2.0/show',
        navigationAllowlist: ['https://graph.qq.com/**'],
        callbackMatcher: { urlPrefix: 'https://y.qq.com/portal/wx_redirect.html' },
      };
      const invoke = vi.fn<OAuthHostDeps['invoke']>(async (method) =>
        method === 'provider_auth_oauth_prepare' ? prepared : waiting,
      );
      let closed: (() => void) | undefined;
      const popup = {
        webContents: { on: vi.fn(), setWindowOpenHandler: vi.fn() },
        loadURL: vi.fn(),
        close: vi.fn(),
        on: vi.fn((_event: 'closed', listener: () => void) => {
          closed = listener;
        }),
      };
      const handlers = createHostHandlers({
        openExternal: vi.fn(),
        lyrics: mockLyrics(),
        unlock: mockUnlock(),
        capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
        showMainAndOpenSettings: vi.fn(),
        oauth: { createWindow: () => popup, fromPartition: () => ({}), isPackaged: true, invoke },
      });
      const router = new IpcRouter({ methods, hostHandlers: handlers });
      router.registerWindow(1, 'main');
      const started = router.invoke(1, {
        method: 'provider_auth_oauth_start',
        params: { ...scope, methodId },
      });
      try {
        await vi.waitFor(() =>
          expect(invoke).toHaveBeenCalledWith('provider_account_snapshot', scope),
        );
        await expect(started).resolves.toEqual({ ok: true, result: waiting });
        expect(popup.loadURL).toHaveBeenCalledWith(prepared.url);
        expect(invoke).not.toHaveBeenCalledWith('provider_auth_oauth_cancel', expect.anything());
      } finally {
        closed?.();
      }
      await vi.waitFor(() =>
        expect(invoke).toHaveBeenCalledWith('provider_auth_oauth_cancel', { ...scope, attemptId }),
      );
    },
  );

  it.each([undefined, 'wechat-profile'])(
    'keeps provider OAuth startup, callback and cancellation scoped to profile %s',
    async (profileId) => {
      const scope = { providerId: 'plugin.example', ...(profileId ? { profileId } : {}) };
      const prepared = {
        attemptId: 'attempt-provider-0',
        url: 'https://accounts.example.com/authorize?client_id=1',
        navigationAllowlist: ['https://accounts.example.com/**'],
        callbackMatcher: { urlPrefix: 'https://accounts.example.com/callback?state=opaque' },
      };
      const snapshot = {
        state: 'guest',
        profile: null,
        entitlement: null,
        revision: 2,
        capabilities: {
          qrLogin: false,
          favoriteRead: false,
          favoriteWrite: false,
          playlistRead: false,
          playlistWrite: false,
          recentHistoryRead: false,
        },
      };
      let navigate: ((event: { preventDefault(): void }, url: string) => void) | undefined;
      let closed: (() => void) | undefined;
      const oauthWindow = {
        webContents: {
          on: vi.fn(
            (
              event: 'will-navigate' | 'will-redirect',
              listener: (event: { preventDefault(): void }, url: string) => void,
            ) => {
              if (event === 'will-navigate') navigate = listener;
            },
          ),
          setWindowOpenHandler: vi.fn(),
        },
        loadURL: vi.fn(),
        close: vi.fn(),
        on: vi.fn((_event: 'closed', listener: () => void) => {
          closed = listener;
        }),
      };
      const createWindow = vi.fn<OAuthHostDeps['createWindow']>(() => oauthWindow);
      const fromPartition = vi.fn<OAuthHostDeps['fromPartition']>(() => ({
        partition: 'provider-oauth-session',
      }));
      const invoke = vi.fn<OAuthHostDeps['invoke']>(async (method) => {
        if (method === 'provider_auth_oauth_prepare') return prepared;
        if (
          method === 'provider_auth_oauth_complete' ||
          method === 'provider_auth_oauth_cancel' ||
          method === 'provider_account_snapshot'
        )
          return snapshot;
        return { ok: true };
      });
      const handlers = createHostHandlers({
        openExternal: vi.fn(),
        lyrics: mockLyrics(),
        unlock: mockUnlock(),
        capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
        showMainAndOpenSettings: vi.fn(),
        oauth: { createWindow, fromPartition, isPackaged: true, invoke },
      });
      const router = new IpcRouter({ methods, hostHandlers: handlers });
      router.registerWindow(1, 'main');
      router.registerWindow(2, 'lyrics-desktop');

      const authorization = router.invoke(1, {
        method: 'provider_auth_oauth_start',
        params: { ...scope, methodId: 'browser-oauth' },
      });
      await vi.waitFor(() => expect(oauthWindow.loadURL).toHaveBeenCalledWith(prepared.url));
      const beforeCompletion = vi.fn();
      void authorization.then(beforeCompletion);
      await Promise.resolve();
      expect(beforeCompletion).not.toHaveBeenCalled();
      expect(invoke).not.toHaveBeenCalledWith('provider_account_snapshot', scope);
      expect(invoke).not.toHaveBeenCalledWith('provider_auth_oauth_complete', expect.anything());
      const callbackUrl = `${prepared.callbackMatcher.urlPrefix}&code=authorized`;
      navigate?.({ preventDefault: vi.fn() }, callbackUrl);
      await expect(authorization).resolves.toEqual({ ok: true, result: snapshot });
      expect(invoke).toHaveBeenCalledWith('provider_auth_oauth_prepare', {
        ...scope,
        methodId: 'browser-oauth',
      });
      expect(fromPartition).toHaveBeenCalledWith('oauth:plugin.example:attempt-provider-0', {
        cache: false,
      });
      expect(invoke).toHaveBeenCalledWith('provider_auth_oauth_complete', {
        ...scope,
        attemptId: prepared.attemptId,
        callbackUrl,
      });

      const cancelledAuthorization = router.invoke(1, {
        method: 'provider_auth_oauth_start',
        params: { ...scope, methodId: 'browser-oauth' },
      });
      await vi.waitFor(() => expect(oauthWindow.loadURL).toHaveBeenCalledTimes(2));
      closed?.();
      await expect(cancelledAuthorization).resolves.toEqual({ ok: true, result: snapshot });
      expect(invoke).toHaveBeenCalledWith('provider_auth_oauth_cancel', {
        ...scope,
        attemptId: prepared.attemptId,
      });
      for (const invalidProfile of ['', '../other', 42, null]) {
        await expect(
          router.invoke(1, {
            method: 'provider_auth_oauth_start',
            params: {
              providerId: 'plugin.example',
              methodId: 'browser-oauth',
              profileId: invalidProfile,
            },
          }),
        ).resolves.toMatchObject({ ok: false });
      }

      await expect(
        router.invoke(1, {
          method: 'provider_auth_oauth_start',
          params: { providerId: '../escape', methodId: 'browser-oauth' },
        }),
      ).resolves.toMatchObject({
        ok: false,
        error: { message: 'provider_auth_oauth_start requires providerId and methodId' },
      });
      await expect(
        router.invoke(2, {
          method: 'provider_auth_oauth_start',
          params: { providerId: 'plugin.example', methodId: 'browser-oauth' },
        }),
      ).resolves.toEqual({
        ok: false,
        error: hostDenied('provider_auth_oauth_start', 'lyrics-desktop'),
      });
    },
  );

  it('leaves qqmusic_auth_oauth_start unimplemented until OAuth deps are injected', async () => {
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    await expect(
      router.invoke(1, { method: 'qqmusic_auth_oauth_start', params: { loginProvider: 'qq' } }),
    ).resolves.toEqual({
      ok: false,
      error: {
        code: 'host.denied',
        message: 'qqmusic_auth_oauth_start is implemented by the host',
        retryable: false,
      },
    });
  });

  it('injects hostPayload into diagnostics export before forwarding to core', async () => {
    const exportZip = path.join(os.tmpdir(), 'yaqmc-out', 'YAQMC-diagnostics.zip');
    const downloads = path.join(os.tmpdir(), 'yaqmc-downloads');
    const hostPayload = {
      schemaVersion: 1,
      electron: '43.4.0',
      chrome: '',
      node: '',
      windows: [],
      display: {
        backend: 'win32',
        capabilities: {
          alwaysOnTop: true,
          clickThrough: true,
          globalShortcuts: true,
          transparency: true,
        },
      },
      updater: { state: 'idle' },
      restartCounter: 0,
    };
    const coreInvoke = vi.fn(async () => ({ path: exportZip, bytes: 12 }));
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      downloadsDir: () => downloads,
      coreInvoke,
      collectHostPayload: () => hostPayload,
      updater: {
        check: vi.fn(async () => ({ state: 'not-available' })),
        download: vi.fn(async () => ({ state: 'idle' })),
        install: vi.fn(async () => ({ state: 'idle' })),
      },
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    await expect(
      router.invoke(1, {
        method: 'diagnostics_export_bundle_to',
        params: { path: exportZip, request: { includeLogs: true } },
      }),
    ).resolves.toEqual({ ok: true, result: { path: exportZip, bytes: 12 } });
    expect(coreInvoke).toHaveBeenCalledWith(
      'diagnostics_export_bundle_to',
      {
        path: exportZip,
        request: { includeLogs: true, hostPayload },
      },
      'main',
    );

    coreInvoke.mockClear();
    await expect(
      router.invoke(1, {
        method: 'diagnostics_export_bundle_to',
        params: { path: 'report', request: { includeLogs: true } },
      }),
    ).resolves.toEqual({ ok: true, result: { path: exportZip, bytes: 12 } });
    expect(coreInvoke).toHaveBeenCalledWith(
      'diagnostics_export_bundle_to',
      {
        path: path.join(downloads, 'report.zip'),
        request: { includeLogs: true, hostPayload },
      },
      'main',
    );

    coreInvoke.mockClear();
    await expect(
      router.invoke(2, { method: 'diagnostics_export_bundle_to', params: { path: 'x' } }),
    ).resolves.toEqual({
      ok: false,
      error: hostDenied('diagnostics_export_bundle_to', 'lyrics-desktop'),
    });
    expect(coreInvoke).not.toHaveBeenCalled();

    await expect(router.invoke(1, { method: HOST_UPDATER_CHECK_METHOD })).resolves.toEqual({
      ok: true,
      result: { state: 'not-available' },
    });
  });

  it('hydrates managed background dataUri after the Core stdio continuation', async () => {
    const dataDir = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-bg-host-'));
    mkdirSync(path.join(dataDir, 'backgrounds'));
    const png = Buffer.from('\x89PNG\r\n\x1a\nrest', 'binary');
    writeFileSync(path.join(dataDir, 'backgrounds', 'custom-background.png'), png);
    const coreInvoke = vi.fn(async () => ({
      reference: 'backgrounds/custom-background.png',
      dataUri: '',
    }));
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      coreInvoke,
      dataDir: () => dataDir,
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');

    await expect(
      router.invoke(1, {
        method: 'preferences_set_background_from',
        params: { path: 'D:\\Pictures\\wall.png' },
      }),
    ).resolves.toEqual({
      ok: true,
      result: {
        reference: 'backgrounds/custom-background.png',
        dataUri: `data:image/png;base64,${png.toString('base64')}`,
      },
    });
    expect(coreInvoke).toHaveBeenCalledWith(
      'preferences_set_background_from',
      { path: 'D:\\Pictures\\wall.png' },
      'main',
    );
  });

  it('overlays live tray facts onto Core platform_diagnostics via stdio', async () => {
    const coreInvoke = vi.fn(async () => ({
      os: 'linux',
      linux: { displayBackend: 'wayland-native', graphicsMode: 'gpu-off' },
      systemMedia: { specification: 'MPRIS 2.2' },
      desktopIntegration: { trayAvailable: false },
    }));
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'linux', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      coreInvoke,
      platformFacts: () => ({
        displayBackend: 'xwayland',
        graphicsMode: 'auto',
        trayAvailable: true,
        trayError: null,
        globalShortcutsSupported: true,
        globalShortcutsEnabled: true,
      }),
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    await expect(router.invoke(1, { method: 'platform_diagnostics' })).resolves.toEqual({
      ok: true,
      result: expect.objectContaining({
        os: 'linux',
        linux: expect.objectContaining({
          displayBackend: 'xwayland',
          graphicsMode: 'auto',
          webkitgtkVersion: null,
        }),
        capabilities: expect.objectContaining({
          reliableAlwaysOnTop: true,
          notes: [
            'The desktop session is Wayland, but YAQMC is using an X11/XWayland window backend.',
          ],
        }),
        systemMedia: { specification: 'MPRIS 2.2' },
        desktopIntegration: expect.objectContaining({ trayAvailable: true }),
      }),
    });
    expect(coreInvoke).toHaveBeenCalledWith('platform_diagnostics', undefined, 'main');

    await expect(router.invoke(1, { method: 'system_integration_status' })).resolves.toEqual({
      ok: true,
      result: expect.objectContaining({ trayAvailable: true, trayError: null }),
    });

    coreInvoke.mockClear();
    await expect(router.invoke(2, { method: 'platform_diagnostics' })).resolves.toEqual({
      ok: false,
      error: hostDenied('platform_diagnostics', 'lyrics-desktop'),
    });
    expect(coreInvoke).not.toHaveBeenCalled();
  });

  it('keeps system_shortcuts_set_enabled host-owned unimplemented until wired', async () => {
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32' }),
      showMainAndOpenSettings: vi.fn(),
      platformFacts: () => ({
        displayBackend: 'win32',
        graphicsMode: 'auto',
        trayAvailable: true,
        trayError: null,
        globalShortcutsSupported: true,
        globalShortcutsEnabled: false,
      }),
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    await expect(
      router.invoke(1, { method: SYSTEM_SHORTCUTS_SET_ENABLED, params: { enabled: true } }),
    ).resolves.toEqual({
      ok: false,
      error: expect.objectContaining({
        code: 'host.denied',
        message: expect.stringContaining('implemented by the host'),
      }),
    });
  });

  it('implements system_shortcuts_set_enabled on the host and surfaces conflicts', async () => {
    let enabled = false;
    let shortcutError: string | null = null;
    const setShortcutsEnabled = vi.fn((next: boolean) => {
      if (next === true) {
        enabled = true;
        shortcutError = 'shortcut conflict for control+alt+ArrowLeft';
        return;
      }
      enabled = false;
      shortcutError = null;
    });
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32' }),
      showMainAndOpenSettings: vi.fn(),
      platformFacts: () => ({
        displayBackend: 'win32',
        graphicsMode: 'auto',
        trayAvailable: true,
        trayError: null,
        globalShortcutsSupported: true,
        globalShortcutsEnabled: enabled,
        shortcutError,
      }),
      setShortcutsEnabled,
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');

    await expect(
      router.invoke(1, { method: SYSTEM_SHORTCUTS_SET_ENABLED, params: { enabled: true } }),
    ).resolves.toEqual({
      ok: true,
      result: expect.objectContaining({
        globalShortcutsSupported: true,
        globalShortcutsEnabled: true,
        shortcutError: 'shortcut conflict for control+alt+ArrowLeft',
      }),
    });
    expect(setShortcutsEnabled).toHaveBeenCalledWith(true);

    setShortcutsEnabled.mockImplementation(() => {
      throw new Error(
        'configurable global shortcuts are unavailable on the active native Wayland backend; use MPRIS media keys',
      );
    });
    await expect(
      router.invoke(1, { method: SYSTEM_SHORTCUTS_SET_ENABLED, params: { enabled: true } }),
    ).resolves.toEqual({
      ok: false,
      error: expect.objectContaining({
        message: expect.stringContaining('native Wayland'),
      }),
    });
  });

  it('leaves the 32 MiB hard cap unchanged', () => {
    expect(FRAME_HARD_CAP_BYTES).toBe(32 * 1024 * 1024);
  });

  it('exposes registration status and consumes pending deep links only from the main window', async () => {
    const takePendingDeepLink = vi
      .fn()
      .mockReturnValueOnce({ providerId: 'qqmusic', entityId: 'qqmusic:track:001' })
      .mockReturnValue(null);
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'win32' }),
      showMainAndOpenSettings: vi.fn(),
      deepLinkStatus: () => ({ supported: true, registered: true, error: null }),
      takePendingDeepLink,
    });
    const router = new IpcRouter({ methods, hostHandlers: handlers });
    router.registerWindow(1, 'main');
    router.registerWindow(2, 'lyrics-desktop');

    await expect(router.invoke(1, { method: 'deep_link_status' })).resolves.toEqual({
      ok: true,
      result: { supported: true, registered: true, error: null },
    });
    await expect(router.invoke(1, { method: 'deep_link_take_pending' })).resolves.toEqual({
      ok: true,
      result: { providerId: 'qqmusic', entityId: 'qqmusic:track:001' },
    });
    await expect(router.invoke(1, { method: 'deep_link_take_pending' })).resolves.toEqual({
      ok: true,
      result: null,
    });
    await expect(router.invoke(2, { method: 'deep_link_take_pending' })).resolves.toEqual({
      ok: false,
      error: hostDenied('deep_link_take_pending', 'lyrics-desktop'),
    });
  });
});

describe('persisted surface interaction contract', () => {
  it('uses the dedicated core setter and returns the stored document', async () => {
    const stored =
      '{"version":2,"locale":"zh-CN","surfaces":{"island":{"interaction":"passive-locked"}}}';
    const coreInvoke = vi.fn(async (method: string) =>
      method === 'app_preferences_set_surface_interaction' ? stored : {},
    );
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics: mockLyrics(),
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'linux', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      coreInvoke,
    });
    const result = await handlers.lyrics_surface_set_interaction(
      { kind: 'island', interaction: 'passive-locked', value: '{"version":2}' },
      undefined,
      'main',
    );
    expect(result).toBe(stored);
    expect(coreInvoke).toHaveBeenCalledWith(
      'app_preferences_set_surface_interaction',
      {
        kind: 'island',
        interaction: 'passive-locked',
        value: expect.any(String),
      },
      'host',
    );
  });

  it('does not announce or apply a lock when persistence fails', async () => {
    const lyrics = mockLyrics();
    const emitSurfaceInteraction = vi.fn();
    const handlers = createHostHandlers({
      openExternal: vi.fn(),
      lyrics,
      unlock: mockUnlock(),
      capabilities: () => lyricsSurfaceCapabilities({ platform: 'linux', nativeWayland: false }),
      showMainAndOpenSettings: vi.fn(),
      emitSurfaceInteraction,
      coreInvoke: async () => {
        throw new Error('disk write failed');
      },
    });
    await expect(
      handlers.lyrics_surface_set_interaction(
        { kind: 'island', interaction: 'passive-locked', value: '{"version":2}' },
        undefined,
        'main',
      ),
    ).rejects.toThrow('disk write failed');
    expect(lyrics.lock).not.toHaveBeenCalled();
    expect(emitSurfaceInteraction).not.toHaveBeenCalled();
  });
});

it('persists a cached startup lock before announcing the restored state', async () => {
  const stored = '{"version":2,"surfaces":{"island":{"enabled":true,"interaction":"interactive"}}}';
  const events: string[] = [];
  const handlers = createHostHandlers({
    openExternal: vi.fn(),
    lyrics: mockLyrics(),
    unlock: mockUnlock(),
    capabilities: () => lyricsSurfaceCapabilities({ platform: 'linux', nativeWayland: false }),
    showMainAndOpenSettings: vi.fn(),
    emitSurfaceInteraction: () => {
      events.push('announced');
    },
    coreInvoke: async (method, params) => {
      if (method === 'app_preferences_get') return stored;
      if (method === 'app_preferences_set_surface_interaction') {
        events.push('persisted');
        return (params as { value: string }).value;
      }
      throw new Error('unexpected generic save');
    },
  });
  await handlers.lyrics_surfaces_reconcile({
    surfaces: {
      island: { enabled: true, interaction: 'passive-locked' },
    },
  });
  expect(events).toEqual(['persisted', 'announced']);
});

it('serializes lock and unlock writes so native state follows the last request', async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const transitions: string[] = [];
  const handlers = createHostHandlers({
    openExternal: vi.fn(),
    lyrics: mockLyrics(),
    unlock: mockUnlock(),
    capabilities: () => lyricsSurfaceCapabilities({ platform: 'linux', nativeWayland: false }),
    showMainAndOpenSettings: vi.fn(),
    emitSurfaceInteraction: (_kind, interaction) => {
      transitions.push(interaction);
    },
    coreInvoke: async (_method, params) => {
      const { interaction, value } = params as { interaction: string; value: string };
      if (interaction === 'passive-locked') await gate;
      return value;
    },
  });
  const locking = handlers.lyrics_surface_set_interaction({
    kind: 'island',
    interaction: 'passive-locked',
    value: '{"version":2}',
  });
  const unlocking = handlers.lyrics_surface_set_interaction({
    kind: 'island',
    interaction: 'interactive',
    value: '{"version":2}',
  });
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(transitions).toEqual([]);
  release();
  await Promise.all([locking, unlocking]);
  expect(transitions).toEqual(['passive-locked', 'interactive']);
});
