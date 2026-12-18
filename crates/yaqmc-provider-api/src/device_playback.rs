//! Experimental remote playback capability. Reports do not acknowledge remote pause.
use crate::Song;
use serde::Serialize;

/// Server-identified device that published a remote snapshot, when the
/// provider can correlate it with the account's listening-device list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSourceDevice {
    /// Opaque server device identifier (`GetListeningDeviceList.uid`).
    pub uid: String,
    /// Server-provided device label, e.g. `PC端 PC`.
    pub name: String,
    /// Platform marker reported by the snapshot (`ct`).
    pub ct: i32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePlaybackSnapshot {
    pub current_song_id: String,
    pub tracks: Vec<Song>,
    pub updated_at_ms: u64,
    pub queue_truncated: bool,
    /// Device that published the snapshot. Absent when the provider cannot
    /// correlate `ct` + `updateTimestampSec` with a device-list entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_device: Option<RemoteSourceDevice>,
    /// Core-only account binding; never supplied by a renderer.
    #[serde(skip)]
    pub account_generation: u64,
}

/// Authoritative local state to publish, independent of any remote snapshot.
pub struct PlaybackReport {
    pub current_song_id: String,
    pub tracks: Vec<Song>,
    pub account_generation: u64,
    pub position_ms: u64,
    pub is_playing: bool,
}
