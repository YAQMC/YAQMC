import { describe, expect, it } from 'vitest';
import {
  applyAppearance,
  defaultPreferences,
  formatBackgroundPickerError,
  mergeHydratedSurfaces,
  normalizePreferences,
  preferencesRequireMigration,
  usePreferencesStore,
} from './preferences';
import { defaultLyricsTransportState } from './lyrics-transport';

describe('preference persistence model', () => {
  it('falls back cleanly for missing or future-shaped data', () => {
    expect(normalizePreferences(null)).toEqual(defaultPreferences);
    const normalized = normalizePreferences({ version: 99, locale: 'fr-FR' });
    expect(normalized.version).toBe(2);
    expect(normalized.locale).toBe('system');
    expect(normalized.system.deepLinksEnabled).toBe(true);
    expect(normalized.system.clipboardDeepLinksEnabled).toBe(false);
    expect(
      normalizePreferences({ system: { deepLinksEnabled: false } }).system.deepLinksEnabled,
    ).toBe(false);
    expect(
      normalizePreferences({ system: { clipboardDeepLinksEnabled: true } }).system
        .clipboardDeepLinksEnabled,
    ).toBe(true);
  });

  it('clamps unsafe appearance and lyric-surface values', () => {
    const normalized = normalizePreferences({
      appearance: {
        surfaceOpacity: 12,
        artworkInfluence: 500,
        interfaceFontScale: 500,
        primaryColor: 'broken',
      },
      lyrics: { timingOffsetMs: 8_000 },
      surfaces: { desktop: { fontSize: 500, backgroundOpacity: -4 } },
    });
    expect(normalized.appearance.surfaceOpacity).toBe(85);
    expect(normalized.appearance.artworkInfluence).toBe(100);
    expect(normalized.appearance.interfaceFontScale).toBe(130);
    expect(normalized.appearance.interfaceFontFamily).toBe('application');
    expect(normalized.appearance.primaryColor).toBe('#A8C95E');
    expect(normalized.lyrics.timingOffsetMs).toBe(2_000);
    expect(normalized.surfaces.desktop.fontSize).toBe(64);
    expect(normalized.surfaces.desktop.backgroundOpacity).toBe(0);
  });

  it('applies the normalized interface font scale as a root CSS variable', () => {
    const appearance = normalizePreferences({
      appearance: { interfaceFontScale: 120 },
    }).appearance;

    applyAppearance(appearance, 'dark');

    expect(document.documentElement.style.getPropertyValue('--ui-font-scale')).toBe('1.2');
  });

  it('uses local fonts for specified scripts and removes overrides on reset', () => {
    const appearance = normalizePreferences({
      appearance: { scriptFonts: { ja: ' 游明朝 ', ko: 'Malgun Gothic', zh: 'bad";}', latin: 5 } },
    }).appearance;
    expect(appearance.scriptFonts).toEqual({ ja: '游明朝', ko: 'Malgun Gothic' });
    applyAppearance(appearance, 'dark');
    const css = document.getElementById('yaqmc-script-fonts')?.textContent;
    expect(css).toContain('local("游明朝")');
    expect(css).toContain(':lang(ja)');
    expect(css).not.toContain('bad');
    applyAppearance(defaultPreferences.appearance, 'dark');
    expect(document.getElementById('yaqmc-script-fonts')).toBeNull();
  });

  it('restricts interface fonts to curated stacks and applies the selected stack', () => {
    const appearance = normalizePreferences({
      appearance: { interfaceFontFamily: 'monospace' },
    }).appearance;
    expect(appearance.interfaceFontFamily).toBe('monospace');
    expect(
      normalizePreferences({ appearance: { interfaceFontFamily: 'untrusted-font' } }).appearance
        .interfaceFontFamily,
    ).toBe('application');

    applyAppearance(appearance, 'dark');

    expect(document.documentElement.style.getPropertyValue('--font-ui-text')).toContain(
      'ui-monospace',
    );
  });

  it('preserves independent UI locale and lyric presentation choices', () => {
    const normalized = normalizePreferences({
      locale: 'zh-CN',
      lyrics: { translation: 'hide', romanization: 'show', timingOffsetMs: -320 },
    });
    expect(normalized.locale).toBe('zh-CN');
    expect(normalized.lyrics).toEqual({
      commentDanmaku: true,
      chineseScript: 'original',
      translation: 'hide',
      romanization: 'show',
      timingOffsetMs: -320,
      snapSeek: false,
      fontSize: 'medium',
      coverLayout: 'split',
      focusSidebarCollapsed: false,
      wordEffect: 'jump',
      fontWeight: '700',
      carBluetoothLyrics: false,
    });
  });

  it('normalizes the lyrics focus-sidebar preference as a boolean', () => {
    expect(normalizePreferences({ version: 2 }).lyrics.focusSidebarCollapsed).toBe(false);
    expect(
      normalizePreferences({ version: 2, lyrics: { focusSidebarCollapsed: 'yes' } }).lyrics
        .focusSidebarCollapsed,
    ).toBe(false);
    expect(
      normalizePreferences({ version: 2, lyrics: { focusSidebarCollapsed: true } }).lyrics
        .focusSidebarCollapsed,
    ).toBe(true);
  });

  it('defaults and validates the lyrics word effect', () => {
    expect(normalizePreferences({ version: 2 }).lyrics.wordEffect).toBe('jump');
    expect(
      normalizePreferences({ version: 2, lyrics: { wordEffect: 'jump' } }).lyrics.wordEffect,
    ).toBe('jump');
    expect(
      normalizePreferences({ version: 2, lyrics: { wordEffect: 'fill' } }).lyrics.wordEffect,
    ).toBe('fill');
    expect(
      normalizePreferences({ version: 2, lyrics: { wordEffect: 'unknown' } }).lyrics.wordEffect,
    ).toBe('jump');
  });

  it('validates Chinese script and migrates independent surface secondary sizes', () => {
    const normalized = normalizePreferences({
      version: 2,
      lyrics: { chineseScript: 'traditional' },
      surfaces: {
        desktop: { fontSize: 40 },
        island: { fontSize: 20, secondaryFontSize: 18 },
      },
    });
    expect(normalized.lyrics.chineseScript).toBe('traditional');
    expect(normalized.surfaces.desktop.secondaryFontSize).toBe(20.8);
    expect(normalized.surfaces.island.secondaryFontSize).toBe(18);
    const invalid = normalizePreferences({
      lyrics: { chineseScript: 'invalid' },
      surfaces: { desktop: { secondaryFontSize: 200 }, island: { secondaryFontSize: -1 } },
    });
    expect(invalid.lyrics.chineseScript).toBe('original');
    expect(invalid.surfaces.desktop.secondaryFontSize).toBe(48);
    expect(invalid.surfaces.island.secondaryFontSize).toBe(8);
    expect(
      normalizePreferences({ surfaces: { island: { fontSize: 64 } } }).surfaces.island
        .secondaryFontSize,
    ).toBe(24);
  });

  it('defaults and validates the global lyrics font weight', () => {
    expect(normalizePreferences({ lyrics: { fontWeight: '600' } }).lyrics.fontWeight).toBe('600');
    expect(normalizePreferences({ lyrics: { fontWeight: '550' } }).lyrics.fontWeight).toBe('700');

    usePreferencesStore.setState(defaultPreferences);
    usePreferencesStore.getState().updateLyrics({ fontWeight: '800' });
    expect(usePreferencesStore.getState().lyrics.fontWeight).toBe('800');
  });

  it('normalizes and persists AMLL renderer settings', () => {
    const normalized = normalizePreferences({
      amll: {
        enableSpring: false,
        enableScale: false,
        enableBlur: false,
        hidePassedLines: true,
        wordFadeWidth: 5,
      },
    });
    expect(normalized.amll).toEqual({
      enableSpring: false,
      enableScale: false,
      enableBlur: false,
      hidePassedLines: true,
      wordFadeWidth: 1,
    });
    expect(normalizePreferences({ amll: { wordFadeWidth: 0 } }).amll.wordFadeWidth).toBe(0.05);

    usePreferencesStore.setState(defaultPreferences);
    usePreferencesStore.getState().updateAmll({ enableSpring: false, wordFadeWidth: 0.75 });
    expect(usePreferencesStore.getState().amll).toEqual({
      ...defaultPreferences.amll,
      enableSpring: false,
      wordFadeWidth: 0.75,
    });
    expect(usePreferencesStore.getState().appearance).toEqual(defaultPreferences.appearance);
  });

  it('updates the lyrics focus-sidebar preference without changing appearance', () => {
    usePreferencesStore.setState(defaultPreferences);
    usePreferencesStore.getState().updateLyrics({ focusSidebarCollapsed: true });
    expect(usePreferencesStore.getState().lyrics.focusSidebarCollapsed).toBe(true);
    expect(usePreferencesStore.getState().appearance).toEqual(defaultPreferences.appearance);
  });

  it('preserves the explicit lyric-surface interaction state', () => {
    const normalized = normalizePreferences({
      version: 2,
      surfaces: {
        desktop: {
          enabled: true,
          interaction: 'passive-locked',
          alwaysOnTop: false,
        },
      },
    });
    expect(normalized.surfaces.desktop).toEqual(
      expect.objectContaining({
        enabled: true,
        interaction: 'passive-locked',
        alwaysOnTop: false,
      }),
    );
  });

  it('does not replace surface state for an unchanged native interaction event', () => {
    usePreferencesStore.setState({
      ...defaultPreferences,
      surfaces: {
        desktop: { ...defaultPreferences.surfaces.desktop },
        island: { ...defaultPreferences.surfaces.island },
      },
      persistenceError: null,
    });
    const surfaces = usePreferencesStore.getState().surfaces;

    usePreferencesStore.getState().setSurfaceInteractionLocal('desktop', 'interactive');

    expect(usePreferencesStore.getState().surfaces).toBe(surfaces);
  });

  it('does not let a preferences snapshot unlock a host-locked surface', () => {
    const locked = mergeHydratedSurfaces(
      {
        ...defaultPreferences.surfaces,
        desktop: { ...defaultPreferences.surfaces.desktop, interaction: 'passive-locked' },
      },
      {
        ...defaultPreferences.surfaces,
        desktop: { ...defaultPreferences.surfaces.desktop, interaction: 'interactive' },
        island: { ...defaultPreferences.surfaces.island, interaction: 'passive-locked' },
      },
    );
    expect(locked.desktop.interaction).toBe('passive-locked');
    expect(locked.island.interaction).toBe('passive-locked');
  });

  it('migrates legacy lock/click-through and removes taskbar state', () => {
    const legacy = {
      version: 1,
      surfaces: {
        desktop: { locked: false, clickThrough: true, backgroundOpacity: 48 },
        island: { locked: true },
        taskbar: { enabled: true, locked: true },
      },
    };
    const normalized = normalizePreferences(legacy);
    expect(preferencesRequireMigration(legacy)).toBe(true);
    expect(normalized.version).toBe(2);
    expect(normalized.surfaces.desktop.interaction).toBe('passive-locked');
    expect(normalized.surfaces.desktop.backgroundOpacity).toBe(0);
    expect(normalized.surfaces.island.interaction).toBe('passive-locked');
    expect(normalized.surfaces).not.toHaveProperty('taskbar');
    expect(normalized.system).toEqual(defaultPreferences.system);
    expect(preferencesRequireMigration(normalized)).toBe(false);
  });

  it('resets appearance without deleting locale or lyric preferences', () => {
    usePreferencesStore.setState({
      locale: 'zh-CN',
      appearance: { ...defaultPreferences.appearance, primaryColor: '#123456' },
      lyrics: { ...defaultPreferences.lyrics, timingOffsetMs: 320 },
    });
    usePreferencesStore.getState().resetAppearance();
    expect(usePreferencesStore.getState().appearance).toEqual(defaultPreferences.appearance);
    expect(usePreferencesStore.getState().locale).toBe('zh-CN');
    expect(usePreferencesStore.getState().lyrics.timingOffsetMs).toBe(320);
  });

  it('preserves Traditional Chinese across native preferences and the startup cache', () => {
    expect(normalizePreferences({ locale: 'zh-TW' }).locale).toBe('zh-TW');
    usePreferencesStore.getState().setLocale('zh-TW');
    expect(window.localStorage.getItem('yaqmc.locale')).toBe('zh-TW');
    usePreferencesStore.getState().setLocale('system');
    expect(window.localStorage.getItem('yaqmc.locale')).toBeNull();
  });

  it('writes and clears the synchronous explicit-locale startup cache', () => {
    usePreferencesStore.getState().setLocale('zh-CN');
    expect(window.localStorage.getItem('yaqmc.locale')).toBe('zh-CN');
    usePreferencesStore.getState().setLocale('system');
    expect(window.localStorage.getItem('yaqmc.locale')).toBeNull();
  });

  it('normalizes desktop integration preferences conservatively', () => {
    expect(
      normalizePreferences({
        version: 2,
        system: { closeBehavior: 'quit', globalShortcutsEnabled: true },
      }).system,
    ).toEqual({
      closeBehavior: 'quit',
      globalShortcutsEnabled: true,
      deepLinksEnabled: true,
      clipboardDeepLinksEnabled: false,
      shortcutBindings: defaultPreferences.system.shortcutBindings,
      globalShortcutBindings: defaultPreferences.system.globalShortcutBindings,
      pluginShortcutBindings: {},
    });
    expect(
      normalizePreferences({ system: { closeBehavior: 'invalid', globalShortcutsEnabled: 'yes' } })
        .system,
    ).toEqual(defaultPreferences.system);
  });

  it('updates clipboard deep-link fallback without changing other system settings', () => {
    usePreferencesStore.setState({
      ...defaultPreferences,
      system: { ...defaultPreferences.system },
    });

    usePreferencesStore.getState().updateSystem({ clipboardDeepLinksEnabled: true });

    expect(usePreferencesStore.getState().system).toEqual({
      ...defaultPreferences.system,
      clipboardDeepLinksEnabled: true,
    });
  });

  it('normalizes debug preferences and keeps the FPS counter opt-in by default', () => {
    expect(normalizePreferences({ version: 2 }).debug).toEqual({ showFpsCounter: false });
    expect(
      normalizePreferences({ version: 2, debug: { showFpsCounter: 'yes' } }).debug.showFpsCounter,
    ).toBe(false);
    expect(
      normalizePreferences({ version: 2, debug: { showFpsCounter: true } }).debug.showFpsCounter,
    ).toBe(true);
  });

  it('updates debug preferences without changing appearance or lyrics', () => {
    usePreferencesStore.setState(defaultPreferences);
    usePreferencesStore.getState().updateDebug({ showFpsCounter: true });
    expect(usePreferencesStore.getState().debug.showFpsCounter).toBe(true);
    expect(usePreferencesStore.getState().appearance).toEqual(defaultPreferences.appearance);
    expect(usePreferencesStore.getState().lyrics).toEqual(defaultPreferences.lyrics);
  });

  it('persists lyrics preset selection, overrides, and custom presets', () => {
    const selected = normalizePreferences({
      lyricsPresets: {
        schemaVersion: 1,
        selectedId: 'builtin.vinyl',
        overrides: { 'builtin.vinyl': { typography: { fontScale: 1.1 } } },
        custom: [],
      },
    });
    expect(selected.lyrics.coverLayout).toBe('vinyl');
    expect(selected.lyricsPresets.selectedId).toBe('builtin.vinyl');
    expect(selected.lyricsPresets.overrides['builtin.vinyl']?.typography?.fontScale).toBe(1.1);

    const created = normalizePreferences({
      lyricsPresets: {
        schemaVersion: 1,
        selectedId: 'custom.keep-me',
        overrides: {},
        custom: [
          {
            schemaVersion: 1,
            id: 'custom.keep-me',
            nameKey: 'custom',
            name: 'Studio',
            source: 'custom',
            layout: 'full',
            typography: { fontScale: 1.2, lineHeight: 1.3 },
            artwork: { style: 'square' },
            background: { fit: 'cover', fallbackColor: '#20231C' },
          },
        ],
      },
    });
    expect(created.lyricsPresets.custom[0]?.id).toBe('custom.keep-me');
    expect(created.lyrics.coverLayout).toBe('full');
    expect(preferencesRequireMigration({ version: 2 })).toBe(true);
  });
});

it('defaults the transport bars, normalizes unsafe ids and flags legacy documents', () => {
  const defaults = normalizePreferences({ version: 2 }).transport;
  expect(defaults).toEqual({
    schemaVersion: 1,
    window: 'builtin.transport.window',
    fullscreen: 'builtin.transport.fullscreen',
  });

  const normalized = normalizePreferences({
    version: 2,
    transport: { schemaVersion: 1, window: '  plugin.studio.bar  ', fullscreen: 'not a valid id!' },
  }).transport;
  expect(normalized.window).toBe('plugin.studio.bar');
  expect(normalized.fullscreen).toBe('builtin.transport.fullscreen');

  expect(
    normalizePreferences({
      version: 2,
      transport: { schemaVersion: 9, window: 'plugin.studio.bar', fullscreen: 'plugin.studio.bar' },
    }).transport,
  ).toEqual(defaults);

  const current = normalizePreferences({ version: 2 });
  expect(preferencesRequireMigration(current)).toBe(false);
  const legacy = { ...current } as Record<string, unknown>;
  delete legacy.transport;
  expect(preferencesRequireMigration(legacy)).toBe(true);
  expect(
    preferencesRequireMigration({ ...current, transport: { schemaVersion: 1, window: '' } }),
  ).toBe(true);
});

it('stores window and fullscreen transport selections independently', () => {
  usePreferencesStore.setState({
    ...defaultPreferences,
    transport: { ...defaultLyricsTransportState },
  });
  usePreferencesStore.getState().setTransportPreset('window', 'plugin.studio.bar');

  expect(usePreferencesStore.getState().transport).toEqual({
    schemaVersion: 1,
    window: 'plugin.studio.bar',
    fullscreen: 'builtin.transport.fullscreen',
  });

  usePreferencesStore.getState().setTransportPreset('fullscreen', 'plugin.studio.overlay');
  expect(usePreferencesStore.getState().transport).toEqual({
    schemaVersion: 1,
    window: 'plugin.studio.bar',
    fullscreen: 'plugin.studio.overlay',
  });

  usePreferencesStore.getState().setTransportPreset('fullscreen', '  ');
  expect(usePreferencesStore.getState().transport.fullscreen).toBe('builtin.transport.fullscreen');
});

describe('formatBackgroundPickerError', () => {
  it('keeps generic Core messages and hides filesystem paths', () => {
    expect(
      formatBackgroundPickerError(
        new Error('payload length 1600000 exceeds cap 1048576'),
        'fallback',
      ),
    ).toBe('payload length 1600000 exceeds cap 1048576');
    expect(
      formatBackgroundPickerError(new Error('selected file is not a supported image'), 'fallback'),
    ).toBe('selected file is not a supported image');
    expect(
      formatBackgroundPickerError(new Error('C:\\Users\\alice\\Pictures\\wall.png'), 'fallback'),
    ).toBe('fallback');
    expect(formatBackgroundPickerError(new Error(''), 'fallback')).toBe('fallback');
  });
});

it('updates the startup cache when a host interaction event unlocks a surface', () => {
  usePreferencesStore.getState().hydrate(
    normalizePreferences({
      version: 2,
      surfaces: {
        island: { enabled: true, interaction: 'passive-locked' },
      },
    }),
  );
  usePreferencesStore.getState().setSurfaceInteractionLocal('island', 'interactive');
  const cached = JSON.parse(window.localStorage.getItem('yaqmc.preferences.v2')!);
  expect(cached.surfaces.island.interaction).toBe('interactive');
  expect(cached.surfaces.island.enabled).toBe(true);
});
