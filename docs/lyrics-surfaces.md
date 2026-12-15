# Lyrics surfaces

> [简体中文](zh-CN/lyrics-surfaces.md) | **English**

The immersive in-app view remains the full lyrics experience. Desktop Lyrics and Lyrics Island are dedicated,
lightweight Electron `BrowserWindow` renderers. Both consume the same Rust `LyricSurfaceProjection` and normalized
`LyricDocument`;
neither polls the local HTTP API or owns a playback clock.

```text
PlayerService + one native audio clock
                 |
        LyricSurfaceProjection
                 |
       lyrics://projection events
             /          \
    Desktop Lyrics   Lyrics Island
```

## Three independent concepts

Visibility, interaction, and presentation are deliberately separate:

```text
Desktop Lyrics
  visible:       true / false
  interaction:   interactive / passive-locked
  presentation:  transparent lyrics, with optional configured background

Lyrics Island
  visible:       true / false
  interaction:   interactive / passive-locked
  presentation:  intentional compact island body
```

`enabled` controls lifecycle and visibility. `interaction` controls native input and activation behavior. Visual
presentation controls the lyric text, intentional background, and temporary editing chrome. Do not reintroduce
independent `locked`, `clickThrough`, `focusable`, and hover booleans as user-facing state.

## Interaction contract

An interactive surface accepts pointer input, may be dragged, and reveals its editing controls on hover. An
interactive Desktop Lyrics window is resizable. The hover state is presentation-only and does not recreate the
renderer.

A `passive-locked` surface is a desktop overlay, not an application window awaiting input. Before it is shown,
Electron Main applies:

```text
setFocusable(false)
setIgnoreMouseEvents(true)
setResizable(false)
```

Unlocking restores cursor events and focusability (plus Desktop Lyrics resizing) without calling `set_focus`.
Because the passive surface itself cannot receive a pointer event, Electron Main overlays a separate 42×42
single-purpose unlock `BrowserWindow` at its upper-right corner. The lyric window remains fully click-through; only
this small control accepts input. Its sandboxed preload and window-role IPC ACL expose only
`lyrics_surface_unlock` and cannot read player, account, or preference-document state. Settings still provides
per-surface **Unlock** and **Unlock all** actions,
and the tray keeps the global recovery action.

Interaction changes are serialized in Electron Main. The host-only Core command
`app_preferences_set_surface_interaction` atomically stores the requested interaction and returns the actual persisted
preference document before Main applies the native window policy. The UI rolls back if that command fails, and ordinary preference writes preserve the
canonical interaction fields, so a delayed event from another renderer cannot re-lock a surface that was just
unlocked. Host interaction events also update the startup cache. When restoring a cached locked surface, Main
persists that state before showing the window, repairing older installs whose cache and database disagree.
Track, line, word, artwork, pause, and resume events only update renderer state and never focus or recreate a surface.

Windows currently satisfies the no-activate contract through Electron `BrowserWindow` focusability and cursor-event APIs; no
custom window procedure, system hook, Explorer injection, or shell modification is installed. The auxiliary
windows remain undecorated, shadowless, skipped in the taskbar, initially unfocused, and initially hidden. A
restored locked window is constructed non-focusable, configured for click-through, and only then shown. The unlock
control is independently skipped in the taskbar and hidden whenever its surface is interactive, disabled, closed,
or hidden for fullscreen.

## Desktop Lyrics presentation

Desktop Lyrics and Lyrics Island share the **Word jump** preference with the main lyrics view.
Word timing drives continuous fill and a synchronized lift animation; pausing freezes the current
progress, seeking resynchronizes it, and hidden surfaces stop their visual clocks. Reduced motion
disables the lift and line entrance animations. Lyrics without word timestamps retain line-based
presentation rather than synthesizing word timing.

Each surface has an independent **Translation and romanization font size** control, separate from
the primary lyric size (8–48 px on Desktop Lyrics, 8–24 px on Lyrics Island). Existing preferences
without this field migrate from the previous 52% secondary-size ratio.

**Settings → Lyrics → Chinese lyric script** selects original text or Traditional Chinese (Taiwan).
OpenCC converts lyric text and translations locally across all lyrics views, including the shared
Android render model. Source documents, timing, romanization, and the interface language are preserved.

The default presentation background is transparent. In unlocked idle state only the lyric text and its dedicated
text shadow are visible. Pointer entry reveals a low-alpha editing backdrop, subtle container outline, drag
affordance, lock action, playback controls, Settings, and close. Pointer leave hides that chrome after a short
hysteresis delay. Locked mode never renders controls or drag attributes and native input passes through the full
window bounds; the separately overlaid unlock control remains visible at the upper-right.

The text shadow/outline is always a lyric-readability treatment. The editing container outline is separate and is
visible only during interactive hover. If the user explicitly raises Desktop Lyrics background opacity, that
presentation background may remain visible while idle or locked.

## Lyrics Island presentation

The island body is intentional presentation and remains visible when locked. Interactive hover may expand the
island to show track details, a next line, playback controls, and progress. A locked island stays collapsed,
does not react to hover, exposes no controls or drag region, and remains click-through while lyric content keeps
updating. Its separate unlock control remains directly reachable.

## Fullscreen, geometry, and displays

Windows checks the foreground window every 800 ms. Clicking the desktop on any monitor leaves lyrics visible.
Desktop Lyrics and Lyrics Island each have a **Hide in fullscreen** setting. Turning it off while an app is
fullscreen shows that surface immediately. A surface closed while hidden stays closed when fullscreen ends.
Temporary hiding preserves the lock, and the host reapplies click-through before showing a locked surface.
On Linux, fullscreen detection is unavailable and lyrics stay visible.

Position and size are saved in SQLite after a 350 ms debounce. Physical coordinates may be negative. A saved
window must overlap a current monitor work area by at least 80×40 pixels; otherwise a safe default is calculated.
After asynchronous geometry restoration, Main reapplies the passive input policy if the surface is still locked;
unlocking during restoration does not re-lock it. Locking does not move a window. Settings exposes an explicit
position reset for each remaining surface.

## Removed taskbar-adjacent overlay

The previous `lyrics-taskbar` work-area overlay has been removed. It was positioned near the Windows taskbar but
was not part of the taskbar experience. Its toggle, renderer route, lifecycle, geometry, styles, translations, and
capability entry no longer exist. SQLite migration v4 removes its saved geometry, and preference schema v2 drops
the legacy configuration while safely accepting old documents during migration.

Taskbar Lyrics is unsupported. A future implementation must use a robust, non-invasive Windows mechanism; this
project will not use Explorer injection, shell hooks, or undocumented taskbar modification.

## Platform limits

- Windows supports both surfaces, click-through, focusability, always-on-top, transparent windows, fullscreen
  detection, and multi-monitor geometry restoration.
- Linux shares the state model and Electron host IPC. Exact click-through, topmost, transparency, and focus behavior may
  vary by X11/Wayland compositor. Linux runtime acceptance has not been performed and is not claimed.

Each renderer interpolates active-word fill with `requestAnimationFrame` only while playback is active. Paused
views update once and sleep. Surface memory is primarily the fixed cost of each renderer rather than duplicated
lyrics or playback engines.
