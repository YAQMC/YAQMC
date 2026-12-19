# Changelog

> [简体中文](CHANGELOG.md) | **English**

## 0.1.3 — 2026-12-19

- This repository now ships only the Windows, Linux and macOS desktop application. Android build and release support has been removed; the native Android rewrite has moved to [YAQMC-Android](https://github.com/YAQMC/YAQMC-Android).
- The home feed now uses the mobile recommendation source, with poster-style For You cards, official entry cards, a paged grid of twelve recommended playlists, manual refresh and coalesced startup refreshes.
- Search adds original-version badges, MV search and playback, cancellable requests, input debounce and authenticated rate limiting.
- Comments support posting, replies, likes, automatic pagination and IP location; reply pagination remains manual, and escaped newlines are decoded correctly.
- Playback adds cross-device resume, listening-duration reporting, official listening rankings and listening profiles, with a setting to control duration reporting.
- Lyrics use the dedicated danmaku endpoint and receive fixes for fullscreen layout, surface locking and Windows desktop lyrics.
- Plugins add scoped local-file and audio-export APIs, proxy compatibility and configurable shortcuts; settings add per-language fonts, settings search, a sleep timer and lyric excerpt copying.
- Page headings and cards are unified, sign-in session refresh and duplicate home refreshes are fixed, and security dependencies, the qm-api-rs pin and CI baselines are updated.

## 0.1.3-beta.6 — 2026-12-08

- Windows Settings → Playback now shows the full system endpoint name in the output list and active device details, so speakers such as MIXLINE are distinguishable. Saved device selections are unchanged (#39).
- ARM64 desktop checksum lists no longer include compatibility updater files published only for x64.

## 0.1.3-beta.5 — 2026-12-05

- Support system HTTP(S) proxies for the plugin store and plugin updates without pre-resolving proxy destinations;
- Fix disclosed archive extraction and cookie dependency vulnerabilities while preserving native header download streaming;
- Fix Windows command injection and file matching vulnerabilities in the build toolchain;
- Upgrade RSA dependencies to address the Marvin timing side-channel advisory while preserving provider encryption formats;
- Add grouped plugin settings, inheritance, previews and plugin-provided translations with consistent controls;
- Add per-language fonts, settings search, a sleep timer, lyric excerpt copying and lyric-aligned seeking;
- Disable unavailable track qualities and avoid confirmed missing qualities during automatic selection;
- Fix progress-slider arrow keys and scrolling font lists, retaining account authorization wait and plugin audio export improvements.

## Unreleased (Electron `main`)

- Migrated the desktop host to Electron while keeping the independent Rust Core as the playback authority.
- The next Windows release targets x64/ARM64 NSIS and portable executables; Linux targets x64/ARM64 packages.
- Hardened Core integrity, OAuth callback validation, Windows signing gates, and GitHub Actions dependency pins.
- Public documentation now separates current Electron source from the pre-migration `v0.1.0-beta.6` packages and
  accurately records the AMLL dependency license.

## 0.1.0-beta.6 — 2026-08-13

Public-repository preparation adds a Chinese-first README, a separate English README, 20 bilingual public
technical pages, bilingual community and acknowledgement files, Chinese Issue Forms, a pull-request template,
documentation/link/placeholder CI checks, a tracker-free bilingual GitHub Pages site, and versioned Wiki sources.
The obsolete internal generation-notes paths were removed from the complete public-branch history.

Added restricted QQ/WeChat OAuth, secure session restore, account profile/library surfaces, current-track quality
selection, account-authorized mflac streaming, dedicated lyric-overlay unlock controls, and multi-architecture
Windows/Linux release packages.

Fixed native/frontend auth restore convergence, QQ artwork filtering, guest catalog isolation, shuffle/automatic
advance, lyric timeline changes, overlay lifecycle and lock recovery, control alignment, account response parsing,
recent-history compatibility, and PlayerBar quality-menu overlap.

Windows deterministic/native/visual checks and external QMC/mflac sample seeking passed. Live favorite/playlist
write acceptance, live Master-source acquisition, and final Arch/Wayland AppImage acceptance remain pending. See
the [release](https://github.com/YAQMC/YAQMC/releases/tag/v0.1.0-beta.6) for artifacts and checksums.
