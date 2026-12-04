# Appearance and personalization

> [简体中文](zh-CN/appearance.md) | **English**

Under **Appearance → Fonts by language**, choose installed Chinese, Japanese, Korean and Latin fonts for the interface and web-rendered lyrics. Leave a field blank to keep the interface fallback. Where supported, click **List installed fonts**, then open the arrow next to a language to scroll the list; type part of a name first to filter it. You can still enter a name without granting font access. Shared Han characters use the sung language when known, otherwise the Chinese fallback. Custom fonts use the web lyric renderer on Android.

In Search, enter `/` to find a setting available on this device, open a page or run a playback shortcut. The playback bar shows timed lyrics while seeking; snapping near a line start is opt-in. On the focused playback bar slider, Left/Right moves by five seconds per step; release the key to seek. Tab or Shift+Tab leaves the slider without seeking. The lyrics view can return to the source playlist or album. Use its song menu to copy selected lines, or use the line context menu in web-rendered lyrics. The sleep timer in Playback settings can stop at its deadline or finish the current song first.

Appearance is a versioned, serializable preference domain rather than arbitrary CSS. The stored model separates
color mode, palette/colors, background, surface material, lyric presentation, and independent lyric-window
settings. This keeps a future import/export format possible without accepting user-supplied CSS or JavaScript.

## Theme token generation

`src/application/theme-tokens.ts` accepts the resolved light/dark mode, primary color, secondary color, surface
opacity, and material mode. It validates 3- and 6-digit hex values and derives:

- primary hover, active, selection, and focus colors;
- secondary and muted-secondary colors;
- readable dark or light accent foreground text by relative contrast;
- base, raised, sidebar, player, hover, and pressed surface alpha tokens.

Components consume tokens such as `--accent-primary`, `--accent-ink`, `--surface`, and `--focus`; they do not
patch selected colors into individual controls. Surface opacity is clamped to 85–100% and changes only surface
background alpha, so text, icons, and artwork remain crisp. The system color mode subscribes to
`prefers-color-scheme` changes.

The built-in palette set is deliberately small: Default, Apple Red, Ocean, Violet, Sakura, Mint, Monochrome, and
Custom. Selecting a preset updates both theme colors. Direct picker and hex input changes select Custom and apply
immediately. Invalid input is rejected without replacing the last valid color; Reset Appearance restores only the
appearance section.

Color picker movement is a render-only preview: rapid native input is coalesced to at most one CSS-token update per
animation frame and does not mutate Zustand, localStorage, SQLite, or native IPC. The native `change` event commits
once. Hex typing uses the same preview path with a 240 ms commit debounce; blur/Enter commits and Escape restores the
last committed theme.

## Background model

The supported modes are:

- Default: the normal tokenized application background.
- Album Artwork: the current normalized artwork source behind a controlled tint; artwork influence changes the
  wash while retaining readable surfaces.
- Custom Color: a validated local color behind the same surface system.
- Custom Image: one managed local image with Cover or Contain fit.

The image path never enters the web layer. A native system picker accepts PNG, JPEG, WebP, BMP, or GIF up to
24 MiB; Rust verifies file magic, copies the image to the application data `backgrounds` directory, and persists
only a constrained relative reference. The renderer receives a data URI through a narrow command. A missing or
invalid managed file produces a recoverable Settings notice and can be replaced through the picker.

Background images are rendered once behind the application and fade on source changes. The foreground tint and
tokenized panels prevent raw images from becoming the text surface. No synchronous color extraction or expensive
per-render filtering is performed.

Cover fills the visual viewport while preserving aspect ratio and cropping overflow.
Contain shows the entire image and may letterbox when the aspect ratio does not match.
Letterboxing is intentional, not a display bug. Unused regions use the configured fallback
color (the appearance background color for the app shell, or the lyrics preset fallback
color on the lyrics stage), not a raw renderer black fill.

Appearance → Image fit still controls the application shell. Lyrics stages use the selected
[lyrics preset](lyrics-presets.md) `background.fit` and the shared [Lyrics Composer](lyrics-composer.md)
scene. Built-in immersive lyrics default to Cover unless a previous Contain preference is migrated as
a user override. Range thumbs stay visible so font-size and line-spacing controls remain usable without hover.

## Immersive lyric appearance

The lyric stage projects the same four background choices without bypassing their safety model:

- Default uses the resolved opaque theme base.
- Album Artwork uses only the asynchronously resolved safe artwork data URI plus a readability wash.
- Custom Color uses the validated preference color.
- Custom Image uses the managed local image data URI and its Cover/Contain fit.

The stage publishes stable background-mode and image-fit attributes for acceptance tooling. It never inserts a raw
remote track URL. While an allowed artwork request is pending, fails validation, or belongs to an older track
generation, the renderer uses the safe base color instead. The fullscreen transport consumes that same resolved
source, so it cannot reopen the remote-image boundary.

Windows checkpoint C exercised every background mode across light/dark, English/Chinese, Normal/Focus/native
fullscreen, three window shapes, and reduced motion. Exact case identities and hashes are in
[Windows acceptance](windows-acceptance.md); the result applies to the recorded raw no-bundle binary, not a final
installer.

## Transparency and platform behavior

`Opaque` uses the configured surface alpha directly. `Translucent` lowers only surface alpha within the safe
clamp and enables a restrained CSS backdrop fallback. Electron Main creates a transparent `BrowserWindow` so
Chromium can composite the background; the current implementation does not require Acrylic, private shell APIs, or a
native blur plugin. Linux uses the same CSS/token fallback because compositor behavior differs across X11 and
Wayland. Resizing stability takes priority over a platform-specific material effect.

The synchronous local cache provides flash-free startup. In native mode the full preference object is persisted
under `ui-preferences-v1` in SQLite and broadcast to all application windows. The storage migration marker is
schema version 3.
