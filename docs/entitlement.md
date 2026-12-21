# Playback entitlement

> [简体中文](zh-CN/entitlement.md) | **English**

YAQMC treats catalog metadata, account rights, source availability, and playback authorization as separate inputs.
The QQ Music adapter normalizes account data to provider-independent `AudioQuality`,
`AudioQualityPreference`, and `PlaybackSourceSelection` contracts. Components never infer rights from membership
marketing strings or from a provider quality label.

The deterministic entitlement and playback-epoch test matrix is complete. The QQ account endpoint and authenticated
source selection remain `implemented; live account acceptance pending` until the explicit QR gate is performed.

Authenticated validation reads the provider's direct `VipLogin.VipLoginInter/vip_login_base` response through the
same allowlisted, cancellable transport used by the account runtime. The normalizer consumes only numeric membership
flags and expiry time. If this medium-confidence endpoint is unavailable or changes shape, login remains usable but
the entitlement becomes `unknown` and playback is restricted to Standard; cancellation is never converted into that
fallback. Guest playback is likewise treated conservatively as free/Standard until a source is proven available.

## Deterministic selection

| Preference | Candidate order                                                             |
| ---------- | --------------------------------------------------------------------------- |
| Automatic  | Highest entitled full source, descending to Standard, then official preview |
| Standard   | Standard, then official preview                                             |
| High       | High, Standard, then official preview                                       |
| Lossless   | Lossless, High, Standard, then official preview                             |
| Hi-Res     | Hi-Res, Lossless, High, Standard, then official preview                     |
| Master     | Master, Hi-Res, Lossless, High, Standard, then official preview             |

Automatic selecting Standard for a free account is the requested outcome, not a fallback. For explicit preferences:

- `account-rights` means the track offers the requested quality but the current account does not permit it.
- `source-unavailable` means the requested quality is permitted but no matching format/vkey is currently available.
- `preview-only` means only the provider's normalized official preview is playable.

An excluded paid quality is removed before the single batched vkey request. Missing rights and a missing source remain
distinct native errors when no lower or preview source can be selected.

Hi-Res uses the clear `RS01…flac` candidate. A successful vkey result makes it eligible for preparation, but the CDN
can still reject the file. After one URL refresh, both Automatic and explicit requests descend through lower
entitled qualities if the CDN continues to return an unavailable/expired response (401, 403, 404, or 410) or a
quality-specific transport/5xx failure. Each lower quality is tried once; the selection retains the requested
preference and reports `source-unavailable` without marking the decoder unsupported. Account cancellation,
authentication expiry, and decoder failures do not trigger this recovery.

Master and encrypted lossless candidates use the account-bound `GetEVkey/CgiGetEVkey` path. A membership label is
not sufficient proof: YAQMC only reports the selected quality after both the normalized entitlement and the live
source result permit it. The PlayerBar request applies only to the current song; advancing the queue returns to the
persisted Settings preference.

## Authorization boundary

Account cookies and entitlement are captured with an `(auth generation, opaque account scope)` epoch. The resulting
guard is attached to the resolved source and moved unchanged through the existing cache/progressive preparation and
audio engine. Auth generation invalidation is fail-closed:

1. cancel the old generation token;
2. clear or replace the shared epoch under a synchronous write lock;
3. reject pending preparation/load/play/commit work;
4. stop and clear any loaded source whose retained guard is stale;
5. publish a sanitized stopped snapshot without a provider/network error toast.

Guest/public sources use an unrestricted lifecycle guard while retaining the conservative free/Standard rights
projection. The one-time expired URL refresh, progressive Range reader, full-download cache fallback, Rodio engine,
queue, and lyric clock are unchanged.
