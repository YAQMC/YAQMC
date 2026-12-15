//! Provider-neutral listening duration reporting capability.

use serde::{Deserialize, Serialize};

/// One track's listened duration, submitted after playback moves on.
///
/// Hosts gate this behind an opt-in setting and only emit it for real local
/// playback, never for previews or metadata reads.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayDurationReport {
    /// Provider track id (`track_id`), used for provider-side lookups such as
    /// the short-lived playback `vkey`.
    pub track_id: String,
    /// Numeric catalog song id (`songid`).
    pub song_id: u64,
    /// Seconds actually played, rounded by the host.
    pub played_seconds: u64,
    /// Total audio duration in milliseconds (`audiotime`).
    pub audio_duration_ms: u64,
    /// First artist name (`co_singer`), empty when unknown.
    pub co_singer: String,
    /// Account generation captured when the play began.
    pub account_generation: u64,
}
