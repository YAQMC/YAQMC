<p align="center">
  <img src="assets/yaqmc-logo.png" width="168" alt="YAQMC logo">
</p>

<p align="center">
  <a href="README.md">简体中文</a> · <strong>English</strong>
</p>

<h1 align="center">YAQMC</h1>

<p align="center">
  <strong>Yet Another Q Music Client</strong><br>
  A native, unofficial QQ Music client for Windows, Linux and macOS, sharing a Rust Core with a separate native Android client.
</p>

<p align="center">
  <a href="https://github.com/YAQMC/YAQMC/actions/workflows/ci.yml"><img src="https://github.com/YAQMC/YAQMC/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="https://discord.gg/HJbqa3Rdn9"><img src="https://img.shields.io/discord/1566185302937178206?logo=discord&logoColor=white&label=Discord&color=5865F2" alt="Discord community"></a>
  <a href="https://aur.archlinux.org/packages/yaqmc-bin"><img src="https://img.shields.io/aur/version/yaqmc-bin?logo=archlinux&color=1793D1" alt="AUR version"></a>
  <img src="https://img.shields.io/badge/Electron-43-47848F?logo=electron&logoColor=white" alt="Electron 43">
  <img src="https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=111" alt="React 19">
  <img src="https://img.shields.io/badge/Rust-1.88%2B-000?logo=rust&logoColor=white" alt="Rust 1.88 or newer">
</p>

> [!IMPORTANT]
> YAQMC is not affiliated with Tencent or QQ Music. It does not bypass subscriptions, regional restrictions, or
> entitlement checks. For encrypted media whose URL and ekey were issued by the service for the active account,
> YAQMC decrypts only the authorized stream locally; it does not obtain unentitled content.

## Release status

`v0.1.3` is the current stable release line. The release workflow builds Windows, Linux, and macOS artifacts from the
same Git commit and includes SHA-256 checksums. macOS packages are ad-hoc signed unless the release notes state that
Developer ID signing and notarization were used. Hardware acceptance still varies by platform, so read the release
notes before downloading and confirm the architecture and tested scope. The native Android client is maintained
separately in [YAQMC-Android](https://github.com/YAQMC/YAQMC-Android).

## What it can do

### Listening and discovery

- Native playback owned by one Rust `PlayerService`; React, MPRIS/SMTC, tray controls, shortcuts, and the local API
  are projections over the same state machine.
- Browse QQ Music home, Discover, search results, albums, artists, playlists, and MVs.
- Typed search covers songs, artists, albums, playlists, and MVs; song rows show the provider subtitle and an
  Original (原唱) badge where supplied. MV cards open a dedicated player backed by the provider and Core MV stream
  proxy.
- Account-aware audio quality, seekable HTTP Range streaming, bounded caching, queue persistence, one-time signed URL
  recovery, and an optional authenticated loopback API bound to `127.0.0.1`.
- A current-track quality menu in PlayerBar, with Settings remaining the default for later tracks. Account-entitled
  QQ Music `mflac` is decrypted as a seekable stream; only encrypted bytes are retained in the disk cache.
- Mobile-feed home recommendations, including poster-style **For You** cards, official entry cards such as Top Fav
  and Star Mix, a 36-track personalized shelf, and twelve recommended playlists. Manual refresh is available, and
  startup refresh requests are coalesced so overlapping loads do not stack.
- The non-personalized Discover page adds charts, new songs, new albums, categories, new MVs, podcasts, featured
  cards, and popular playlists. Featured cards can navigate to albums, playlists, artists, songs, MVs, or external
  URLs.

### Sign-in and account

- QQ Music desktop PC QR login, restricted incognito QQ and WeChat OAuth pages, and phone verification-code login.
- When QQ Music requires a phone-login security check, YAQMC opens a temporary isolated Electron window, verifies
  completion, and continues the login attempt without reading browser cookies or passwords.
- Profile, membership, favorites, owned playlists, recent playback, and account-aware catalog data are normalized
  from the configured provider. Durable credentials stay in the operating-system secure store.

### Comments and danmaku

- Song comments support hot/latest sorting, pagination with automatic load-more while scrolling, posting, replies,
  likes, and IP-region labels. Reply threads keep pagination manual.
- The lyrics danmaku overlay uses QQ Music's dedicated `GetFeedBullets` endpoint, loads time windows on demand, and
  can be toggled independently of the lyrics.

### Listening insights and cross-device playback

- Local listening statistics are calculated from actual playback progress. The separate Official listening profile
  tab reads QQ Music's listening profile, Sound Power, and listening report.
- An optional **Report listening time** switch is off by default. When enabled, it reports only actual local playback
  seconds, excludes previews, and does not send a per-track history.
- Experimental cross-device playback previews snapshots from another client on the same account, correlates them
  with QQ Music's device list, and can replace the local queue after confirmation. Playback sharing is off by
  default; automatic pause on the original device remains unverified.

### Lyrics, appearance, and extensibility

- Desktop Lyrics and Lyrics Island with word timing, translation/romanization, click-through lock mode, and a
  dedicated on-surface unlock control.
- English, Simplified Chinese, and Traditional Chinese UI; a system-language option; light/dark themes; configurable
  primary and secondary colors; custom backgrounds; per-language fonts; native output-device selection; sleep timer;
  lyric excerpt copying; and optional local [example plugins](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-examples.md), including
  capability-sandboxed API v3 music-platform Components. All examples are disabled by default and are unverified local
  sideloads.
- In **Plugins → Plugin Management**, select **Configuration** on an installed plugin's card to edit its settings. Plugins without settings show **Details** instead.

## Downloads

Electron releases publish the package formats that each supported runner can build natively:

| Platform | Architectures                      | Packages                                                                                |
| -------- | ---------------------------------- | --------------------------------------------------------------------------------------- |
| Windows  | x64 / AMD64, ARM64                 | NSIS `.exe`, portable `.exe`                                                            |
| Linux    | x86_64 / AMD64, ARM64              | AppImage, Debian `.deb`, RPM `.rpm`, portable `.tar.gz`, AUR (`yaqmc-bin`, `yaqmc-git`) |
| macOS    | x64 (Intel), ARM64 (Apple silicon) | `.dmg`, `.zip`; ad-hoc signed unless the release notes state Developer ID notarization  |

AMD64, x86_64, and the release label x64 name the same architecture. Windows i686/x86 packages are no longer published.
macOS packages require macOS 12 or newer, do not support in-app updates or Now Playing media keys yet, and have not
completed hardware acceptance; see [macOS](docs/macos.md).
Arch Linux users can install directly via AUR using [`yaqmc-bin`](https://aur.archlinux.org/packages/yaqmc-bin) (prebuilt binary, recommended) or [`yaqmc-git`](https://aur.archlinux.org/packages/yaqmc-git) (VCS package built from the latest main branch).
Release artifacts include SHA-256 checksums. Linux runtime acceptance remains host-specific—especially on native
Wayland. The x86_64 AppImage and the revision-bound `YAQMC-linux-x64-tester-<commit>` bundle are separate artifacts;
only the tester bundle contains the diagnostics collector, verifier, and acceptance documents described in
[the Linux guide](docs/linux.md).

Android users should use the separate [YAQMC-Android](https://github.com/YAQMC/YAQMC-Android) repository.

## Current status

The guest catalog, native playback, lyric surfaces, account session restore, profile projection, and authenticated
home catalog have deterministic coverage and local native validation. Account reads and mutations are implemented;
live favorite/playlist acceptance is recorded separately from deterministic coverage.

QMC/MFLAC decryption and random seeking have passed an external-sample acceptance test. Live Master-source
resolution still requires QQ Music to issue a URL and ekey for the active account. YAQMC does not implement or
forge the proprietary QQ Music client VMP signer, so that uncompleted entitled-account gate is not reported as
verified.

| Area                            | Windows                                    | Linux                                                      | macOS                                                                        |
| ------------------------------- | ------------------------------------------ | ---------------------------------------------------------- | ---------------------------------------------------------------------------- |
| Desktop client and native audio | Implemented (Electron/Chromium, CPAL)      | Implemented (Electron/Chromium, ALSA/CPAL)                 | Implemented (Electron/Chromium, CoreAudio/CPAL); hardware acceptance pending |
| Media session                   | SMTC                                       | MPRIS 2.2                                                  | Not implemented yet                                                          |
| Tray and close-to-tray          | Implemented                                | Implemented; presentation depends on desktop environment   | Menu-bar item and Dock behavior implemented                                  |
| Lyric overlays                  | Full positioning and interaction semantics | X11/XWayland supported; native Wayland reports limitations | Electron APIs wired; hardware behavior not validated                         |
| Global shortcuts                | Implemented                                | X11 only; disabled on native Wayland                       | Implemented; media keys may require Accessibility permission                 |

## Install prerequisites

- Node.js 26.7.0 exactly, with its bundled npm
- Rust 1.88 or newer
- Windows: MSVC build tools
- macOS: Xcode Command Line Tools
- Debian/Ubuntu: ALSA development files for native audio; `rpm` and `fakeroot` when producing RPM bundles

## Development

Every public contributor can run the deterministic fake-provider renderer:

```powershell
npm ci
npm run dev
```

The complete Electron desktop fetches the exact public `qm-api-rs` production pin through Git:

```powershell
npm run dev:desktop
```

QQ Music transport, account state, cache policy, and playback state live in the shared Rust Core. The Electron host
provides secure storage, audio, and lifecycle integration; the native Android client provides its own equivalents.
See [development](docs/development.md) for the pinned dependency and full boundary.

In a native build, QQ Music guest mode is the default. Add `?provider=fake` to the application URL when recording
deterministic UI evidence.

## Build locally

```powershell
# Build and stage release Core, then frontend assets, Electron Main, and preload
cargo build -p yaqmc-core --release --locked
npm run stage-core -- --profile release
npm run ci:frontend-build
npm run build -w @yaqmc/desktop

# Package the current platform without publishing
npm run package -w @yaqmc/desktop -- --publish never
```

Cross-architecture installer builds should use the corresponding Rust target or a native hosted runner; changing an
artifact filename does not change its architecture.

## Verification

```powershell
npm run format:check
npm run check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
```

Ignored Rust tests may contact a live provider or audible native output. Run them only on a suitable host:

```powershell
cargo test --workspace -- --ignored --nocapture
```

## Architecture

```text
React UI / lyric surfaces / local API / tray / media sessions
                         │
                         ▼
               authoritative PlayerService
                         │
          ┌──────────────┴──────────────┐
          ▼                             ▼
  QQ Music provider              native audio engine
  transport + cache              Rodio / CPAL
```

Security-sensitive account commands are available only to the main renderer through the Electron Main IPC ACL and
are checked again by Core. OAuth windows have a Tencent-only navigation allowlist, reject popups, disable
autofill/devtools, validate an
unpredictable state value, and accept only the registered QQ Music callback. Lyric unlock controls use a separate,
single-command capability and cannot access account or player state.

## Privacy and network access

YAQMC has no first-party analytics IDs or crash-reporting telemetry. Network activity is limited to the configured
music provider; the optional, off-by-default QQ Music listening-time report; background app-update checks against
GitHub Releases in an isolated session; the plugin store and plugin network origins that were explicitly granted;
the isolated phone-login security-check window; and external links that the user opens. See
[security and privacy](docs/security.md) for the complete redaction, storage, and network boundaries.

## Repository map

- `src/domain` — provider-independent music models
- `src/providers` — provider contract, QQ Music adapter, and fake provider
- `src/application` — native-state projections and application coordination
- `src/components`, `src/pages`, `src/surfaces` — desktop UI and lyric windows
- `crates/yaqmc-core/src/player.rs` — authoritative queue/playback state machine
- `crates/yaqmc-core/src/audio.rs` — native decoding/output and device switching
- `crates/yaqmc-core/src/streaming.rs` — seekable HTTP Range source
- `crates/yaqmc-core/src/system_media.rs` — Core-owned MPRIS/SMTC adapters
- `apps/desktop/main` — Electron windows, tray, shortcuts, updater, dialogs, and Core process supervision
- `apps/desktop/preload` — context-isolated renderer bridge
- `scripts/collect-linux-diagnostics.sh` — privacy-bounded tester capture

Start with [architecture](docs/architecture.md), [playback](docs/playback.md),
[YAQMC-Android](https://github.com/YAQMC/YAQMC-Android),
[development](docs/development.md), [data locations and uninstall](docs/data-locations.md),
[streaming](docs/streaming.md), [platform integration](docs/platform-integration.md),
[Linux runtime](docs/linux.md), [macOS](docs/macos.md), [app updates](docs/app-updates.md),
[QQ Music provider](docs/qqmusic-provider.md),
[authentication](docs/authentication.md), [account library](docs/account-library.md),
[home recommendations](docs/home-recommendations.md), [Discover](docs/discover.md),
[song comments and danmaku](docs/song-comments.md),
[listening statistics](docs/listening-statistics.md),
[cross-device playback](docs/cross-device-playback.md),
[entitlement](docs/entitlement.md), [lyrics surfaces](docs/lyrics-surfaces.md),
[lyrics presets](docs/lyrics-presets.md),
[lyrics composer](docs/lyrics-composer.md),
[plugin platform](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-platform.md),
[example plugins](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/plugin-examples.md),
[local API](docs/local-api.md), [logging](docs/logging.md),
[diagnostics](docs/diagnostics.md), [Issue reporting](docs/issue-reporting.md),
[security & privacy](docs/security.md), and [CI](docs/ci.md), or the complete
[English documentation index](docs/README.md). Community guidance is
in [CONTRIBUTING-EN.md](CONTRIBUTING-EN.md), [SUPPORT-EN.md](SUPPORT-EN.md),
[SECURITY-EN.md](SECURITY-EN.md), and [CODE_OF_CONDUCT-EN.md](CODE_OF_CONDUCT-EN.md). Third-party copyright and
license texts are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

The public engineering notes include [official-client interoperability evidence](docs/qqmusic-official-interoperability.md),
[audio-quality classification](docs/audio-quality.md), and [external URI security](docs/deep-link.md).

## Acknowledgements and project policy

For user support, plugin publishing, and development discussion, join the
[YAQMC Discord community](https://discord.gg/HJbqa3Rdn9).

Special thanks to Flechazo for public QMC/MFLAC, Master-quality, and seekable-decryption research ideas, and to
OpenAI Codex for engineering, testing, review, documentation, and release-workflow assistance. The
complete, carefully scoped credits—including the no-source-reuse boundary for unlicensed references—are in
[ACKNOWLEDGEMENTS-EN.md](ACKNOWLEDGEMENTS-EN.md) and the
[provider ledger](docs/qqmusic-provider.md). Reused copyright and license texts remain in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

> [!NOTE]
> YAQMC is licensed under [GPL-3.0-or-later](LICENSE). Binary releases include corresponding source as described in
> the [corresponding-source policy](CORRESPONDING_SOURCE_POLICY.md). Packaged AMLL components are
> `AGPL-3.0-only`; see [third-party notices](THIRD_PARTY_NOTICES.md).

## Related repositories

- [Plugins, SDK and developer documentation](https://github.com/YAQMC/yaqmc-plugins)
- [Website source and Pages deployment](https://github.com/YAQMC/yaqmc.github.io) · [Website](https://yaqmc.github.io/)
