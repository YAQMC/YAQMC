# Music provider contract

> [简体中文](zh-CN/provider-contract.md) | **English**

The current `MusicProvider` remains the compatibility contract while Core migrates
to composable capability views:

- `CatalogProvider` for normalized catalog, Home, Discover, artwork, and cache operations
- `PlaybackSourceProvider` for source resolution and quality selection
- `RecommendationProvider` for continuation batches
- `LyricsProvider` for normalized lyrics
- `AccountProvider` as an optional wrapper around the existing `ProviderAccount`

The compatibility façade projects the built-in QQ provider into all five views,
so this migration changes no user-visible behavior. New catalog-only providers
will not be forced to implement login or account mutations. The legacy
`MusicProvider` is removed only after all Core consumers have moved.

`MusicProvider` exposes public catalog operations rather than upstream payloads:

- home feed and guest library snapshot
- paginated search
- album and playlist/toplist lookup
- normalized lyrics

`ProviderAccount` is the account contract implemented by the native provider for account snapshot/QR lifecycle, favorites,
account playlists, recent history, and typed mutations. Public Home/Search/Explore code depends only on
`MusicProvider`; enabling account features cannot make catalog rendering require a session.

`RecommendationProvider` accepts a structured kind, bounded batch size, opaque cursor, and normalized seed track
references, and returns songs plus the next cursor and an explicit end marker. Core also snapshots the provider's
monotonic account generation so a login, logout, or account replacement invalidates every in-flight batch. An
accountless provider uses the stable guest generation `0`; lack of an account capability never disables its
recommendations. Upstream route names, request JSON, credentials, and provider-specific response DTOs remain behind
the pinned adapter.

All values crossing into React use `src/domain/music.ts`. It re-exports shared DTOs from `@yaqmc/client` and keeps renderer-specific types, including its error codes, local. Song identity distinguishes the provider track MID,
numeric song ID, album MID/ID, and media MID; those identifiers are not treated as interchangeable.

## Provider identity and routing

`ProviderRegistry` owns validated runtime IDs instead of borrowing `&'static str`.
IDs are 1–64 bytes and use lowercase ASCII letters, digits, dots, underscores,
or hyphens; slash, colon, whitespace, uppercase, and control characters are
rejected before registration. This permits configuration/plugin-backed IDs
without leaking strings or accepting path-shaped identifiers.

Songs without a provider reference retain the legacy default-provider behavior.
A song that explicitly names an unknown or disabled provider fails closed as
`TrackUnavailable`; it is never resolved through the default provider or a
same-named track on another platform.

## Normalized playback metadata

A song may include:

- `audioFormats`: codec, nominal quality/bitrate, sample rate, bit depth, and lossless flag when known
- `unavailableQualities`: optional list of tiers the catalog confirms are missing **for this track**. Do not infer absence from an incomplete `audioFormats` list or put account restrictions here. Live resolution can refine the menu.
- `playbackCapability`: full, bounded official preview, or unavailable
- `availability`: available, unavailable, or entitlement required
- `provider`: stable provider ID plus opaque IDs needed by the native resolver
- `subtitle`: optional provider-supplied context label (for example an original-song credit on a search result); display metadata only
- `isOriginal`: optional search-result marker for the original version (原唱); display metadata only

Catalog quality is not proof of entitlement. The native resolver requests a legitimate URL at play time and maps
the provider response into full/preview/unavailable without exposing the URL to the frontend.

## Implementations

### QQMusicProvider

The desktop default is a thin Electron/Core-protocol adapter. Rust owns HTTP, response parsing, artwork caching, lyrics decryption,
source signing, secret storage, and error mapping. Abort signals prevent stale React results from winning after a
new query even though an already-dispatched native command cannot cancel its underlying HTTP request.

Public capabilities include search, album and artist metadata, playlist/toplist read, lyrics, word-timed lyrics,
streaming, and quality selection. The native adapter also implements the account extension. Its capability snapshot
is session-derived: QQ/WeChat OAuth launch is exposed only to the main renderer; favorites and owned-playlist
operations require an authenticated account; recent history is called only when the provider advertises it. The
remote authorization window has no account-command capability. Status remains
`implemented; live account acceptance pending` until the explicit account acceptance gate completes.

### FakeMusicProvider

The fake provider remains a permanent deterministic sibling. It deep-clones fixtures, supports cancellation and
typed missing-entity failures, and covers every lyric renderer state. It is used by browser development, unit tests,
screenshots, and offline provider-independent UI work.

## Plugin-owned protected browser player

The API v3 `playback.resolve` envelope can attach `source.browserPlayer` to a
`protected-hls` source:

```json
{
  "entry": "assets/player.html",
  "scripts": ["assets/hls.min.js"]
}
```

The plugin owns its HLS/EME implementation and DRM request recipes. YAQMC snapshots
the declared files from the active package and serves them in an isolated browser
window, without Node, the application IPC bridge, external network access or
filesystem access. HTML is bounded to 64 KiB, each script to 1 MiB, and the total to
2 MiB with at most eight scripts. Missing, invalid, duplicate or oversized files
fail source resolution; a requested plugin player never falls back to the host player.
Existing sources without this field retain their existing browser implementation.

The page is served at `/{session}/player`; relative `assets/...` URLs serve only
declared scripts. The same session supplies `config`, `m3u8`, `cert`, `license`,
`command?after=N` and `state` routes. `config` returns `serverCertificate`;
`command` returns `{seq,command}` with `type` equal to `play`, `pause`, `seek`
(`positionMs`) or `volume` (`volumeMillis`). The page POSTs JSON to `state` with
`kind` (`ready`, `manifest`, `playing`, `paused`, `buffering`, `seeked`, `duration`,
`ended`, `error` or `diagnostic`), `positionMs` and optional `durationMs`. Errors
can include `message`, `errorType`, `errorDetail` and `httpStatus`. These interfaces
contain no upstream URL or credential. License challenges and certificates remain
opaque to the plugin Wasm instance and pass through the origin-bound request recipes.

Native Android continues using its system DRM/media primitives with the plugin's
manifest, certificate and license recipes; the browser assets apply to desktop
playback. The host supplies the platform runtime, so plugin code does not change
its codec/CDM capabilities or runtime signature requirements. Updating the player
assets requires a plugin update rather than a YAQMC rebuild.

## Downloading the current track from a worker

A provider that permits a separate copy of its own in-memory audio can set `downloadable: true` on its `source: { kind: "cache", key, downloadable: true }` playback recipe. Omission means playback only. The provider is responsible for checking that the recording may be exported before opting in. Preview tracks, built-in QQ Music streams, HTTPS/local recipes and protected HLS do not expose download bytes. No WIT change is required.

An API v6 worker must request `track.download` separately from `track.read`. Capture `sessionId` from `ctx.track.read()` once. Call `ctx.track.readDownloadChunk({ sessionId, offset, length })` starting at offset `0`, with `length` between 1 and 524288 bytes. The result is `{ data, bytesRead, totalBytes, extension, eof }`; `data` is base64 and `extension` has no leading dot. Advance by `bytesRead`, not the base64 length. The cache recipe currently supports at most 4 MiB per asset. A new session rejects the old ID (`track-session-changed`); an unavailable, revoked or preview source returns `track-not-downloadable`. Do not resume with another session ID.

To save on desktop or Android, request `files.read` and `files.write`, then call `ctx.files.pickDirectory({ writable: true })`. If the user cancels, stop. Create a new `.part` file with `ctx.files.writeFile(handle, { path, encoding: 'base64', data })` for the first chunk. For each later chunk call `ctx.files.appendFile(handle, { path, offset, encoding: 'base64', data })`; it requires an existing file of exactly `offset` bytes and a seekable file on Android. Rename only after `eof`; on failure report the incomplete file rather than overwriting or treating it as complete. The host does not provide media URLs, keys or general access to player memory.

## Error contract

Provider errors include a stable `code`, restrained user-facing `message`, and `retryable` flag. Network outage,
timeout, and rate limiting are retryable; authentication expiry, entitlement, missing items, malformed data, and
schema changes are not blindly retried. Pages must keep the last coherent content when possible and must ignore
responses belonging to an obsolete query or route.

Raw DTOs, cookie headers, signed URLs, upstream lyric syntax, and cache paths must never enter this contract.
Account mutations return only `applied`, `rejected`, `reconciled`, or `outcome-unknown`; a timeout is not presented
as success until an operation-specific read confirms it. See [QQ Music provider](qqmusic-provider.md) and
[account library](account-library.md) for the current compatibility surface.
