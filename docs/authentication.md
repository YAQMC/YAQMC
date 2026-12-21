# Authentication and secret storage

> [简体中文](zh-CN/authentication.md) | **English**

## Current product state

Guest mode remains the startup fallback. The built-in QQ Music provider supports desktop PC QR login, QQ and WeChat
OAuth, and QQ Music phone verification-code login:

- Desktop QR login creates a PC session (`QRLoginType::Pc` on the Desktop profile). Legacy mobile QR helpers remain
  internal compatibility code and are not the selected desktop UI path.
- QQ and WeChat authorization open Tencent-hosted OAuth pages in a restricted, incognito Electron `BrowserWindow`.
  The registered QQ Music callback URL is intercepted before navigation, its provider type, return URL, unique CSRF
  state, and bounded code are validated, and the code is exchanged for the normalized QQ Music session.
- Phone login sends a verification code through QQ Music's Android-profile CGI boundary, then verifies the phone and
  code with the same profile. Each attempt is bounded to five minutes, re-sending is throttled to a 60-second interval,
  and rate-limit responses use a 30-second cooldown. A transient verification-code error keeps the attempt available
  for retry.

When QQ Music requires a phone-login security check, the provider returns a bounded HTTPS URL without embedded
credentials. The desktop host opens it in a temporary isolated `BrowserWindow` with its own non-persistent partition,
no preload or Node integration, popups denied, and HTTPS-only main-frame navigation. The window recognizes only the
official completion bridge and reports `verified`, `rejected`, or `cancelled`; YAQMC then continues the original phone
attempt only after successful verification.

This is still a compatibility integration rather than a supported third-party QQ Music SDK contract. Browser cookie
and session import remains unsupported. YAQMC never renders its own password form, reads credentials entered into a
hosted page, asks the user to paste session data, or copies a browser cookie jar into the application.

The normalized state machine includes `guest`, `restoring-session`, `starting-login`, `waiting-for-scan`,
`waiting-for-confirmation`, `authenticated`, `session-expired`, `reauthentication-required`,
`secure-store-unavailable`, `cancelled`, `expired`, `rejected`, `network-error`, and `protocol-error`. React receives
only opaque attempt/lease IDs, cadence/expiry, masked profile data, normalized entitlement, capabilities, and a
revision number.

## Secure storage boundary

`CredentialStore` is the only persistence interface for secrets. `PlatformCredentialStore` uses the Rust `keyring`
crate and the operating system's credential service under application service name `org.yaqmc.desktop`.
Existing secrets under the legacy `dev.music-client.desktop` service name are migrated once on read.
There is no plaintext file, SQLite, browser storage, environment-variable, or log fallback.

QQ Music authentication records are scoped by provider profile. The provider maps its logical slots
`qqmusic-session`, `qqmusic-session-staging`, and `qqmusic-credential-v2` to the physical records:

- `qqmusic:session:v3:<profile_id>:active` — active provider session
- `qqmusic:session:v3:<profile_id>:staging` — transactional candidate slot
- `qqmusic:credential:v3:<profile_id>` — primary library credential envelope in `qmapi` builds

Each physical record carries a versioned envelope containing the provider/profile identity. Only the `default` profile
may migrate pre-profile records; migration writes and reads back the scoped record before best-effort deleting the old
global slot. `local-api-bearer-token` remains a separate random 32-byte loopback API token in the same
`org.yaqmc.desktop` service, not a second keyring client.

The local API configuration file contains only `enabled` and `port`. Builds predating this boundary may have a
`token` property; startup attempts a one-time move to the OS store and always removes the plaintext field. If the OS
store is unavailable, listener startup fails closed and the secret is not written back to disk.

## OAuth ownership and session promotion

Only the main renderer can reach `qqmusic-account` through the Electron Main IPC ACL, and every Core command
independently checks the caller role. Desktop Lyrics, Lyrics Island, and the remote OAuth window cannot call account
commands. The OAuth window permits
only the exact HTTPS hosts required by the selected QQ or WeChat flow, denies popups, disables autofill/devtools,
uses an incognito profile, and validates the callback origin, path, login type, return URL, unique state, and bounded
code. The visible account dialog renews an opaque native owner lease; closing/reloading the owner, closing or losing
the OAuth window, or missing the lease deadline cancels the attempt. Each attempt is bounded to five minutes.
On desktop, starting built-in QQ Music OAuth returns the selected profile's waiting snapshot before the popup
finishes, so the dialog can renew its lease. Component providers still receive the final authorization result.

QR and phone attempts use the same opaque attempt ID and owner-lease lifecycle. Cancelling or replacing an attempt
invalidates its generation and cancels in-flight network work. The phone security-verification window likewise has no
account-command capability and cannot access the main renderer or music credentials.

After confirmation from QR, OAuth, or phone login, the native service follows a transactional sequence. In a
`qmapi` build, activation also persists and reads back the profile-scoped credential record before the authenticated
snapshot can be published:

1. validate the candidate session;
2. load the prior active record;
3. save and read back the staging record;
4. validate the staged record;
5. save and read back the active record;
6. persist and read back the profile-scoped credential record;
7. delete staging and the prior account cache;
8. publish the masked authenticated snapshot.

A single lifecycle mutex serializes promotion, restore, and logout. Generation and opaque-scope checks occur around
awaited storage/network boundaries. Failure before activation clears staging; failure after activation restores both
profile-scoped credential records byte-for-byte. Restore in a `qmapi` build validates the credential envelope first,
refreshes it when possible, and falls back to a valid active session; either valid path synchronizes the other rollback
record. Logout and forced reauthentication remove both profile-scoped slots, clear the account cache and playback
epoch, and propagate secure-storage failures.

## Native transport boundary

Account traffic uses a dedicated direct client with OS/system proxies disabled, exact HTTPS host/path validation,
explicit cancellation, and no automatic redirects. At most three reviewed redirect hops are followed; every hop is
revalidated. Cross-origin secret headers are stripped, and authenticated body-preserving cross-origin redirects are
rejected. Account writes are never automatically retried. Logs keep only redacted URL/header/body shapes.
In production `qmapi` builds, raw favorite and playlist writes use the library CGI client with write retry
classification and cancellation. YAQMC continues to own operation IDs, outcome-unknown reconciliation, account
epochs, cache projection, and typed results.

## Threat model

OS-backed storage protects secrets at rest from ordinary file inspection and accidental inclusion in backups or
bug reports. It does not defend against malware executing as the same signed-in OS user and able to access that
user's credential service or process memory.

The loopback bearer token prevents unauthenticated local web pages and ordinary processes from using `/v1` by
accident. The API also binds only `127.0.0.1`, does not enable CORS, caps bodies at 16 KiB, compares bearer tokens in
constant time, and exposes no generic command/filesystem endpoint. This is defense in depth, not a sandbox against a
fully compromised user session.

Tracked documentation/fixtures are scanned for secrets before packaging. Deterministic tests are complete;
no live OAuth code, account profile, cookie, token, playlist name, or response body is committed as evidence.
