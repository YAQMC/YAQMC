pub use crate::playback_types::{AudioCodec, AudioFormatInfo, AudioQuality};
use crate::{
    audio::{AudioEngine, AudioEngineError, AudioOutputDevice},
    logging,
    media::{
        AudioFormat, MediaPreparer, OpaquePlaybackSource, PlaybackEpochGuard, PlaybackLocation,
        PlaybackSourceError, PlaybackSourceResolver, ResolvedPlaybackSource,
    },
    playback_session::SeekMailbox,
    playback_types::{AudioQualityPreference, PlaybackSourceSelection},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use tokio::sync::{broadcast, RwLock};
pub use yaqmc_provider_api::model::{
    AlbumSummary, ArtistSummary, Artwork, ArtworkVariant, LyricDocument, LyricLine, LyricMetadata,
    LyricSyncMode, LyricVocalist, LyricWord, PlaybackCapability, ProviderTrackReference, Song,
    SongAvailability,
};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayTracksRequest {
    pub tracks: Vec<Song>,
    pub start_at_id: Option<String>,
    #[serde(default)]
    pub shuffle: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackOrder {
    #[default]
    Sequential,
    Shuffle,
}

impl PlaybackOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sequential => "sequential",
            Self::Shuffle => "shuffle",
        }
    }
}

/// Player-facing projection of [`PlaybackOrder`] + [`RepeatMode`].
///
/// This is not a replacement for the two authoritative enums. Repeat All remains
/// a first-class [`RepeatMode::All`] value for the HTTP API, MPRIS, and
/// persistence; the primary control only highlights Sequential / Shuffle /
/// Repeat One.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PrimaryPlaybackMode {
    #[default]
    Sequential,
    Shuffle,
    RepeatOne,
}

impl PrimaryPlaybackMode {
    pub fn from_state(order: PlaybackOrder, repeat: RepeatMode) -> Self {
        if repeat == RepeatMode::One {
            Self::RepeatOne
        } else if order == PlaybackOrder::Shuffle {
            Self::Shuffle
        } else {
            Self::Sequential
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sequential => "sequential",
            Self::Shuffle => "shuffle",
            Self::RepeatOne => "repeat-one",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    pub id: String,
    pub track: Song,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    pub queue: Vec<Song>,
    #[serde(default)]
    pub queue_entries: Vec<QueueEntry>,
    pub current_index: Option<usize>,
    #[serde(default)]
    pub current_queue_entry_id: Option<String>,
    pub position_ms: u64,
    pub is_playing: bool,
    pub volume: f64,
    pub is_muted: bool,
    pub repeat: RepeatMode,
    #[serde(default)]
    pub playback_order: PlaybackOrder,
    pub shuffle: bool,
    #[serde(default)]
    pub primary_playback_mode: PrimaryPlaybackMode,
    #[serde(default)]
    pub shuffle_traversal: Vec<String>,
    #[serde(default)]
    pub shuffle_cursor: usize,
    #[serde(default)]
    pub playback_history: Vec<String>,
    #[serde(default)]
    pub history_cursor: usize,
    #[serde(default)]
    pub upcoming_queue_entry_ids: Vec<String>,
    pub playback_state: PlaybackState,
    pub playback_duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playback_error: Option<PlaybackFailure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_selection: Option<PlaybackSourceSelection>,
    #[serde(default)]
    pub session_id: u64,
    #[serde(default)]
    pub snapshot_revision: u64,
    #[serde(default)]
    pub source_generation: u64,
    #[serde(default)]
    pub last_seek_revision: u64,
    /// Unix time at which `position_ms` was sampled. Renderers interpolate
    /// from this stamp so stdio transit delay is not baked into the lyric clock.
    #[serde(default)]
    pub sampled_at_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackState {
    #[default]
    Idle,
    Loading,
    Buffering,
    Playing,
    Paused,
    Stopped,
    Ended,
    RecoverableError,
    FatalError,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackFailure {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    pub current_index: Option<usize>,
    pub current_queue_entry_id: Option<String>,
    pub tracks: Vec<Song>,
    pub entries: Vec<QueueEntry>,
    pub playback_order: PlaybackOrder,
    pub shuffle: bool,
    pub upcoming_queue_entry_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentLyricState {
    pub song_id: Option<String>,
    #[serde(default)]
    pub session_id: u64,
    pub position_ms: u64,
    pub line_index: Option<usize>,
    pub word_index: Option<usize>,
    pub line: Option<LyricLine>,
    pub word: Option<LyricWord>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricSurfaceProjection {
    pub timestamp_ms: u64,
    #[serde(default)]
    pub session_id: u64,
    pub current_track: Option<Song>,
    pub position_ms: u64,
    pub is_playing: bool,
    pub playback_state: PlaybackState,
    pub playback_duration_ms: Option<u64>,
    pub sync_mode: Option<LyricSyncMode>,
    pub line_index: Option<usize>,
    pub word_index: Option<usize>,
    pub current_line: Option<LyricLine>,
    pub next_line: Option<LyricLine>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiEvent {
    pub version: u8,
    #[serde(rename = "type")]
    pub event_type: String,
    pub timestamp_ms: u64,
    pub data: Value,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackTransitionReason {
    Completed,
    Skipped,
    QueueReplaced,
    Recovery,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackLifecycleEvent {
    pub from_session_id: u64,
    pub reason: PlaybackTransitionReason,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackContextEvent {
    pub source_context: String,
}

pub struct ObserverFollowupEvent {
    pub event_type: &'static str,
    pub data: Value,
}

pub trait PlayerEventObserver: Send + Sync {
    fn observe(&self, event: &ApiEvent) -> Option<ObserverFollowupEvent>;
}

#[derive(Debug, Error)]
pub enum PlayerError {
    #[error("the queue is empty")]
    EmptyQueue,
    #[error("queue index {0} is out of range")]
    IndexOutOfRange(usize),
    #[error("queue entry {0} does not exist")]
    QueueEntryNotFound(String),
    #[error("the requested queue has no playable tracks")]
    NoPlayableTracks,
    #[error("volume must be between 0 and 1")]
    InvalidVolume,
    #[error("playback failed: {0}")]
    Playback(String),
}

struct ActivePlayback {
    guard: PlaybackEpochGuard,
    download: Option<(AudioFormat, Arc<dyn OpaquePlaybackSource>)>,
}

#[derive(Default)]
struct PlayerCore {
    sleep_timer: Option<(Instant, bool)>,
    queue: Vec<Song>,
    queue_entry_ids: Vec<String>,
    current_index: Option<usize>,
    position_ms: u64,
    playback_state: PlaybackState,
    playback_duration_ms: Option<u64>,
    playback_error: Option<PlaybackFailure>,
    timeline_offset_ms: u64,
    volume: f64,
    is_muted: bool,
    repeat: RepeatMode,
    playback_order: PlaybackOrder,
    shuffle_traversal: Vec<String>,
    shuffle_cursor: usize,
    playback_history: Vec<String>,
    history_cursor: usize,
    shuffle_generation: u64,
    lyrics: Option<LyricDocument>,
    source_selection: Option<PlaybackSourceSelection>,
    active_playback: Option<ActivePlayback>,
    session_id: u64,
    snapshot_revision: u64,
    source_generation: u64,
}

impl PlayerCore {
    fn current_entry_id(&self) -> Option<&str> {
        self.current_index
            .and_then(|index| self.queue_entry_ids.get(index))
            .map(String::as_str)
    }

    fn entries(&self) -> Vec<QueueEntry> {
        self.queue_entry_ids
            .iter()
            .cloned()
            .zip(self.queue.iter().cloned())
            .map(|(id, track)| QueueEntry { id, track })
            .collect()
    }

    fn index_of_entry(&self, entry_id: &str) -> Option<usize> {
        self.queue_entry_ids.iter().position(|id| id == entry_id)
    }

    fn upcoming_entry_ids(&self) -> Vec<String> {
        let Some(current) = self.current_index else {
            return Vec::new();
        };
        match self.playback_order {
            PlaybackOrder::Sequential => self.queue_entry_ids[current + 1..].to_vec(),
            PlaybackOrder::Shuffle => self.shuffle_traversal[self
                .shuffle_cursor
                .saturating_add(1)
                .min(self.shuffle_traversal.len())..]
                .to_vec(),
        }
    }

    fn rebuild_shuffle_traversal(&mut self) {
        self.shuffle_generation = self.shuffle_generation.wrapping_add(1);
        let Some(current) = self.current_entry_id().map(str::to_owned) else {
            self.shuffle_traversal.clear();
            self.shuffle_cursor = 0;
            return;
        };
        let mut remaining = self
            .queue_entry_ids
            .iter()
            .filter(|id| **id != current)
            .cloned()
            .collect::<Vec<_>>();
        deterministic_shuffle(&mut remaining, self.shuffle_generation);
        self.shuffle_traversal = std::iter::once(current.clone()).chain(remaining).collect();
        self.shuffle_cursor = 0;
        let mut played_history = self
            .playback_history
            .iter()
            .take(self.history_cursor.saturating_add(1))
            .filter(|id| self.queue_entry_ids.contains(id))
            .cloned()
            .collect::<Vec<_>>();
        if played_history.last() != Some(&current) {
            played_history.push(current);
        }
        self.playback_history = played_history;
        self.history_cursor = self.playback_history.len().saturating_sub(1);
    }

    fn set_playback_order(&mut self, order: PlaybackOrder) {
        if self.playback_order == order {
            return;
        }
        self.playback_order = order;
        if order == PlaybackOrder::Shuffle {
            self.playback_history.clear();
            self.history_cursor = 0;
            self.rebuild_shuffle_traversal();
        } else {
            self.shuffle_traversal.clear();
            self.shuffle_cursor = 0;
            self.playback_history.clear();
            self.history_cursor = 0;
        }
    }

    fn record_loaded_entry(&mut self, entry_id: &str) {
        if self.playback_order != PlaybackOrder::Shuffle {
            return;
        }
        if let Some(index) = self.shuffle_traversal.iter().position(|id| id == entry_id) {
            self.shuffle_cursor = index;
        }
        if self
            .playback_history
            .get(self.history_cursor)
            .is_some_and(|id| id == entry_id)
        {
            return;
        }
        if self
            .playback_history
            .get(self.history_cursor.saturating_add(1))
            .is_some_and(|id| id == entry_id)
        {
            self.history_cursor = self.history_cursor.saturating_add(1);
            return;
        }
        self.playback_history
            .truncate(self.history_cursor.saturating_add(1));
        self.playback_history.push(entry_id.to_owned());
        self.history_cursor = self.playback_history.len().saturating_sub(1);
    }

    fn queue_materially_changed(&mut self) {
        if self.playback_order == PlaybackOrder::Shuffle {
            self.rebuild_shuffle_traversal();
        }
    }

    fn snapshot(&self) -> PlayerSnapshot {
        PlayerSnapshot {
            queue: self.queue.clone(),
            queue_entries: self.entries(),
            current_index: self.current_index,
            current_queue_entry_id: self.current_entry_id().map(str::to_owned),
            position_ms: self.position_ms,
            is_playing: self.playback_state == PlaybackState::Playing,
            volume: self.volume,
            is_muted: self.is_muted,
            repeat: self.repeat,
            playback_order: self.playback_order,
            shuffle: self.playback_order == PlaybackOrder::Shuffle,
            primary_playback_mode: PrimaryPlaybackMode::from_state(
                self.playback_order,
                self.repeat,
            ),
            shuffle_traversal: self.shuffle_traversal.clone(),
            shuffle_cursor: self.shuffle_cursor,
            playback_history: self.playback_history.clone(),
            history_cursor: self.history_cursor,
            upcoming_queue_entry_ids: self.upcoming_entry_ids(),
            playback_state: self.playback_state,
            playback_duration_ms: self.playback_duration_ms,
            playback_error: self.playback_error.clone(),
            source_selection: self.source_selection.clone(),
            session_id: self.session_id,
            snapshot_revision: self.snapshot_revision,
            source_generation: self.source_generation,
            last_seek_revision: 0,
            sampled_at_ms: 0,
        }
    }

    fn current_song(&self) -> Option<&Song> {
        self.current_index.and_then(|index| self.queue.get(index))
    }
}

/// Lightweight player view for background reporting services. Unlike a full
/// [`PlayerSnapshot`], it clones only the current track instead of the queue.
#[derive(Clone, Debug)]
pub(crate) struct PlayReportSample {
    pub playback_state: PlaybackState,
    pub is_playing: bool,
    pub position_ms: u64,
    pub session_id: u64,
    pub last_seek_revision: u64,
    pub current_song: Option<Song>,
    pub current_queue_entry_id: Option<String>,
    /// False while no source is resolved or the active source is an official preview.
    pub reportable_source: bool,
}

pub struct PlayerService {
    core: Arc<RwLock<PlayerCore>>,
    events: broadcast::Sender<ApiEvent>,
    clock_running: AtomicBool,
    background_mode: AtomicBool,
    clock_wake: Arc<tokio::sync::Notify>,
    transition_running: AtomicBool,
    recovery_running: AtomicBool,
    runtime_expiry_retry_available: AtomicBool,
    runtime_decoder_fallback_available: AtomicBool,
    load_generation: Arc<AtomicU64>,
    session_id: AtomicU64,
    seek_mailbox: SeekMailbox,
    seek_applied_at: Mutex<Option<Instant>>,
    audio: Arc<dyn AudioEngine>,
    resolver: Arc<dyn PlaybackSourceResolver>,
    preparer: Arc<dyn MediaPreparer>,
    event_observer: Mutex<Option<Arc<dyn PlayerEventObserver>>>,
}

impl PlayerService {
    pub fn with_runtime(
        audio: Arc<dyn AudioEngine>,
        resolver: Arc<dyn PlaybackSourceResolver>,
        preparer: Arc<dyn MediaPreparer>,
    ) -> Self {
        let (events, _) = broadcast::channel(256);
        Self {
            core: Arc::new(RwLock::new(PlayerCore {
                volume: 0.72,
                ..PlayerCore::default()
            })),
            events,
            clock_running: AtomicBool::new(false),
            background_mode: AtomicBool::new(false),
            clock_wake: Arc::new(tokio::sync::Notify::new()),
            transition_running: AtomicBool::new(false),
            recovery_running: AtomicBool::new(false),
            runtime_expiry_retry_available: AtomicBool::new(true),
            runtime_decoder_fallback_available: AtomicBool::new(true),
            load_generation: Arc::new(AtomicU64::new(0)),
            session_id: AtomicU64::new(0),
            seek_mailbox: SeekMailbox::default(),
            seek_applied_at: Mutex::new(None),
            audio,
            resolver,
            preparer,
            event_observer: Mutex::new(None),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        )
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ApiEvent> {
        self.events.subscribe()
    }

    pub(crate) fn set_event_observer(&self, observer: Arc<dyn PlayerEventObserver>) {
        *self
            .event_observer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(observer);
    }

    pub async fn snapshot(&self) -> PlayerSnapshot {
        self.stamped(self.core.read().await.snapshot())
    }

    pub(crate) async fn play_report_sample(&self) -> PlayReportSample {
        let core = self.core.read().await;
        let reportable_source = core
            .source_selection
            .as_ref()
            .is_some_and(|selection| !selection.preview);
        PlayReportSample {
            playback_state: core.playback_state,
            is_playing: core.playback_state == PlaybackState::Playing,
            position_ms: core.position_ms,
            session_id: core.session_id,
            last_seek_revision: self.seek_mailbox.current_revision(),
            current_song: core.current_song().cloned(),
            current_queue_entry_id: core.current_entry_id().map(str::to_owned),
            reportable_source,
        }
    }

    fn stamped(&self, mut snapshot: PlayerSnapshot) -> PlayerSnapshot {
        snapshot.last_seek_revision = self.seek_mailbox.current_revision();
        snapshot.sampled_at_ms = unix_timestamp_ms();
        snapshot
    }

    /// The position a loading session must start from: the latest seek published for it, since
    /// `apply_latest_seek` cannot reach an unloaded engine (#26), otherwise the requested resume.
    fn loading_resume_target(&self, session: u64, requested_ms: u64) -> u64 {
        self.seek_mailbox
            .latest()
            .filter(|intent| intent.session_id == session)
            .map_or(requested_ms, |intent| intent.position_ms)
    }

    fn mark_seek_applied(&self) {
        *self
            .seek_applied_at
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Instant::now());
    }

    pub async fn current_track(&self) -> Option<Song> {
        self.core.read().await.current_song().cloned()
    }

    pub(crate) async fn download_chunk(
        &self,
        session: u64,
        offset: usize,
        length: usize,
    ) -> Result<(AudioFormat, usize, Vec<u8>), &'static str> {
        if !(1..=512 * 1024).contains(&length) {
            return Err("invalid-download-range");
        }
        let core = self.core.read().await;
        if core.session_id != session {
            return Err("track-session-changed");
        }
        let active = core
            .active_playback
            .as_ref()
            .ok_or("track-not-downloadable")?;
        active
            .guard
            .validate_and_run(|| {
                let (format, source) = active.download.as_ref().ok_or("track-not-downloadable")?;
                let bytes = source.download_bytes().ok_or("track-not-downloadable")?;
                let remaining = bytes.get(offset..).ok_or("invalid-download-range")?;
                Ok((
                    *format,
                    bytes.len(),
                    remaining[..length.min(remaining.len())].to_vec(),
                ))
            })
            .map_err(|_| "track-not-downloadable")?
    }

    pub async fn queue_snapshot(&self) -> QueueSnapshot {
        let core = self.core.read().await;
        QueueSnapshot {
            current_index: core.current_index,
            current_queue_entry_id: core.current_entry_id().map(str::to_owned),
            tracks: core.queue.clone(),
            entries: core.entries(),
            playback_order: core.playback_order,
            shuffle: core.playback_order == PlaybackOrder::Shuffle,
            upcoming_queue_entry_ids: core.upcoming_entry_ids(),
        }
    }

    pub async fn lyrics(&self) -> Option<LyricDocument> {
        self.core.read().await.lyrics.clone()
    }

    pub async fn current_lyric_state(&self) -> CurrentLyricState {
        let core = self.core.read().await;
        current_lyric_state(&core)
    }

    pub async fn lyric_surface_projection(&self) -> LyricSurfaceProjection {
        let core = self.core.read().await;
        let lyric = current_lyric_state(&core);
        let next_line = lyric.line_index.and_then(|index| {
            core.lyrics
                .as_ref()
                .and_then(|document| document.lines.get(index + 1))
                .cloned()
        });
        LyricSurfaceProjection {
            timestamp_ms: unix_timestamp_ms(),
            session_id: core.session_id,
            current_track: core.current_song().cloned(),
            position_ms: core.position_ms,
            is_playing: core.playback_state == PlaybackState::Playing,
            playback_state: core.playback_state,
            playback_duration_ms: core.playback_duration_ms,
            sync_mode: core.lyrics.as_ref().map(|document| document.sync_mode),
            line_index: lyric.line_index,
            word_index: lyric.word_index,
            current_line: lyric.line,
            next_line,
        }
    }

    async fn mutate<F>(&self, event_type: &str, mutation: F) -> Result<PlayerSnapshot, PlayerError>
    where
        F: FnOnce(&mut PlayerCore) -> Result<(), PlayerError>,
    {
        let snapshot = {
            let mut core = self.core.write().await;
            mutation(&mut core)?;
            core.snapshot_revision = core.snapshot_revision.saturating_add(1);
            self.stamped(core.snapshot())
        };
        self.publish(event_type, &snapshot);
        self.clock_wake.notify_one();
        Ok(snapshot)
    }

    pub async fn hydrate_queue(&self, tracks: Vec<Song>) -> PlayerSnapshot {
        let mut core = self.core.write().await;
        if core.queue.is_empty() && !tracks.is_empty() {
            core.queue = tracks;
            core.queue_entry_ids = (0..core.queue.len())
                .map(|_| new_queue_entry_id())
                .collect();
            core.current_index = Some(0);
            core.queue_materially_changed();
        }
        let snapshot = self.stamped(core.snapshot());
        drop(core);
        self.publish("queue.changed", &snapshot);
        snapshot
    }

    pub async fn restore(&self, snapshot: PlayerSnapshot) -> PlayerSnapshot {
        let restored = {
            let mut core = self.core.write().await;
            if snapshot.queue_entries.len() == snapshot.queue.len()
                && snapshot
                    .queue_entries
                    .iter()
                    .zip(&snapshot.queue)
                    .all(|(entry, track)| entry.track == *track)
            {
                core.queue = snapshot
                    .queue_entries
                    .iter()
                    .map(|entry| entry.track.clone())
                    .collect();
                core.queue_entry_ids = snapshot
                    .queue_entries
                    .iter()
                    .map(|entry| entry.id.clone())
                    .collect();
            } else {
                core.queue = snapshot.queue;
                core.queue_entry_ids = (0..core.queue.len())
                    .map(|_| new_queue_entry_id())
                    .collect();
            }
            core.current_index = snapshot
                .current_queue_entry_id
                .as_deref()
                .and_then(|id| core.index_of_entry(id))
                .or_else(|| {
                    snapshot
                        .current_index
                        .filter(|index| *index < core.queue.len())
                });
            core.volume = snapshot.volume.clamp(0.0, 1.0);
            core.is_muted = snapshot.is_muted;
            core.repeat = snapshot.repeat;
            core.playback_order = if snapshot.shuffle {
                PlaybackOrder::Shuffle
            } else {
                snapshot.playback_order
            };
            core.shuffle_traversal = snapshot
                .shuffle_traversal
                .into_iter()
                .filter(|id| core.queue_entry_ids.contains(id))
                .collect();
            core.shuffle_cursor = snapshot.shuffle_cursor;
            core.playback_history = snapshot
                .playback_history
                .into_iter()
                .filter(|id| core.queue_entry_ids.contains(id))
                .collect();
            core.history_cursor = snapshot.history_cursor;
            if core.playback_order == PlaybackOrder::Shuffle
                && (core.shuffle_traversal.len() != core.queue.len()
                    || core.shuffle_cursor >= core.shuffle_traversal.len())
            {
                core.rebuild_shuffle_traversal();
            }
            core.playback_duration_ms = snapshot.playback_duration_ms.or_else(|| {
                core.current_index
                    .and_then(|index| core.queue.get(index))
                    .map(|song| song.duration_ms)
            });
            let duration = core.playback_duration_ms.unwrap_or(0);
            core.position_ms = if snapshot.position_ms < duration {
                snapshot.position_ms
            } else {
                0
            };
            core.playback_state = if core.current_index.is_some() {
                PlaybackState::Paused
            } else {
                PlaybackState::Idle
            };
            core.playback_error = None;
            core.timeline_offset_ms = 0;
            core.source_selection = None;
            core.active_playback = None;
            core.lyrics = None;
            core.snapshot()
        };
        let _ = self.audio.set_volume(if restored.is_muted {
            0.0
        } else {
            restored.volume as f32
        });
        let restored = self.stamped(restored);
        self.publish("queue.changed", &restored);
        restored
    }

    pub async fn play_tracks(
        &self,
        request: PlayTracksRequest,
    ) -> Result<PlayerSnapshot, PlayerError> {
        self.play_tracks_with_context(request, "direct").await
    }

    pub(crate) async fn play_tracks_with_context(
        &self,
        request: PlayTracksRequest,
        source_context: &str,
    ) -> Result<PlayerSnapshot, PlayerError> {
        self.play_tracks_if_unchanged(request, source_context, None)
            .await
    }

    /// An explicit remote resume must not overwrite user actions while its network read was pending.
    pub(crate) async fn play_tracks_if_unchanged(
        &self,
        request: PlayTracksRequest,
        source_context: &str,
        expected: Option<&PlayerSnapshot>,
    ) -> Result<PlayerSnapshot, PlayerError> {
        let tracks: Vec<_> = request
            .tracks
            .into_iter()
            .filter(|track| track.availability.is_available())
            .collect();
        if tracks.is_empty() {
            return Err(PlayerError::NoPlayableTracks);
        }
        let index = request
            .start_at_id
            .as_deref()
            .and_then(|id| tracks.iter().position(|track| track.id == id))
            .unwrap_or(0);
        {
            let mut core = self.core.write().await;
            if expected.is_some_and(|previous| {
                core.session_id != previous.session_id
                    || core.current_index != previous.current_index
                    || core.playback_state != previous.playback_state
                    || core.playback_order != previous.playback_order
                    || core.repeat != previous.repeat
                    || self.seek_mailbox.current_revision() != previous.last_seek_revision
                    || core
                        .queue_entry_ids
                        .iter()
                        .ne(previous.queue_entries.iter().map(|entry| &entry.id))
            }) {
                return Err(PlayerError::Playback(
                    "local playback changed during the remote read".into(),
                ));
            }
            self.publish_transition(PlaybackTransitionReason::QueueReplaced);
            self.publish(
                "player.context",
                &PlaybackContextEvent {
                    source_context: source_context.to_owned(),
                },
            );
            core.queue = tracks;
            core.queue_entry_ids = (0..core.queue.len())
                .map(|_| new_queue_entry_id())
                .collect();
            core.current_index = Some(index);
            core.active_playback = None;
            core.position_ms = 0;
            core.lyrics = None;
            if let Some(shuffle) = request.shuffle {
                let order = if shuffle {
                    PlaybackOrder::Shuffle
                } else {
                    PlaybackOrder::Sequential
                };
                if core.playback_order == order {
                    core.queue_materially_changed();
                } else {
                    core.set_playback_order(order);
                }
            } else {
                core.queue_materially_changed();
            }
        }
        self.load_index(index, true, 0).await
    }

    pub async fn play_from_queue(&self, index: usize) -> Result<PlayerSnapshot, PlayerError> {
        if index >= self.core.read().await.queue.len() {
            return Err(PlayerError::IndexOutOfRange(index));
        }
        self.publish_transition(PlaybackTransitionReason::Skipped);
        self.load_index(index, true, 0).await
    }

    pub async fn reload_current(&self) -> Result<PlayerSnapshot, PlayerError> {
        let (index, position_ms, autoplay) = {
            let core = self.core.read().await;
            (
                core.current_index.ok_or(PlayerError::EmptyQueue)?,
                core.position_ms,
                matches!(
                    core.playback_state,
                    PlaybackState::Playing | PlaybackState::Buffering
                ),
            )
        };
        self.publish_transition(PlaybackTransitionReason::Recovery);
        self.load_index(index, autoplay, position_ms).await
    }

    pub async fn play(&self) -> Result<PlayerSnapshot, PlayerError> {
        let (index, position, resumable, guard) = {
            let core = self.core.read().await;
            let engine = self.audio.snapshot();
            (
                core.current_index.ok_or(PlayerError::EmptyQueue)?,
                core.position_ms,
                engine.loaded && engine.source_error.is_none(),
                core.active_playback
                    .as_ref()
                    .map(|active| active.guard.clone()),
            )
        };
        if guard
            .as_ref()
            .is_some_and(|guard| guard.validate().is_err())
        {
            return Err(self.cancel_active_source().await);
        }
        // Explicit play retries a failed source with a new session. Resuming a
        // terminal decoder/DRM session cannot recover it or refresh its recipe.
        if !resumable {
            return self.load_index(index, true, position).await;
        }
        if let Err(error) = self.audio.play() {
            return Err(self.record_audio_failure(&error, None).await);
        }
        let Some(guard) = guard else {
            return self
                .mutate("player.playback", |core| {
                    core.playback_state = PlaybackState::Playing;
                    core.playback_error = None;
                    Ok(())
                })
                .await;
        };
        let commit = {
            let mut core = self.core.write().await;
            if guard.validate().is_err() {
                Err(PlaybackSourceError::Cancelled)
            } else if !core
                .active_playback
                .as_ref()
                .is_some_and(|active| active.guard.same_instance(&guard))
            {
                return Ok(core.snapshot());
            } else {
                let result = guard.validate_and_run(|| {
                    core.playback_state = PlaybackState::Playing;
                    core.playback_error = None;
                    core.snapshot()
                });
                if let Ok(snapshot) = &result {
                    self.publish("player.playback", snapshot);
                    self.clock_wake.notify_one();
                }
                result
            }
        };
        match commit {
            Ok(snapshot) => Ok(snapshot),
            Err(_) => Err(self.cancel_active_source().await),
        }
    }

    pub async fn pause(&self) -> Result<PlayerSnapshot, PlayerError> {
        self.load_generation.fetch_add(1, Ordering::AcqRel);
        if let Err(error) = self.audio.pause() {
            return Err(self.record_audio_failure(&error, None).await);
        }
        let engine_position = self.audio.snapshot().position_ms;
        self.mutate("player.playback", |core| {
            core.position_ms = core.timeline_offset_ms.saturating_add(engine_position);
            core.playback_state = PlaybackState::Paused;
            Ok(())
        })
        .await
    }

    pub async fn stop(&self) -> Result<PlayerSnapshot, PlayerError> {
        self.load_generation.fetch_add(1, Ordering::AcqRel);
        if let Err(error) = self.audio.stop() {
            return Err(self.record_audio_failure(&error, None).await);
        }
        self.mutate("player.playback", |core| {
            core.position_ms = core.timeline_offset_ms;
            core.playback_state = PlaybackState::Stopped;
            core.playback_error = None;
            core.source_selection = None;
            core.active_playback = None;
            Ok(())
        })
        .await
    }

    pub async fn toggle(&self) -> Result<PlayerSnapshot, PlayerError> {
        if self.core.read().await.playback_state == PlaybackState::Playing {
            self.pause().await
        } else {
            self.play().await
        }
    }

    pub async fn next(&self) -> Result<PlayerSnapshot, PlayerError> {
        let candidates = self.next_candidates().await?;
        self.publish_transition(PlaybackTransitionReason::Skipped);
        self.load_candidates(candidates).await
    }

    pub async fn previous(&self) -> Result<PlayerSnapshot, PlayerError> {
        let (current, local_position, timeline_offset) = {
            let core = self.core.read().await;
            (
                core.current_index.ok_or(PlayerError::EmptyQueue)?,
                core.position_ms.saturating_sub(core.timeline_offset_ms),
                core.timeline_offset_ms,
            )
        };
        if local_position > 4_000 {
            self.seek(timeline_offset).await
        } else {
            let target = {
                let mut core = self.core.write().await;
                if core.playback_order == PlaybackOrder::Shuffle && core.history_cursor > 0 {
                    core.history_cursor -= 1;
                    core.playback_history
                        .get(core.history_cursor)
                        .and_then(|id| core.index_of_entry(id))
                        .unwrap_or(current)
                } else {
                    current.saturating_sub(1)
                }
            };
            self.publish_transition(PlaybackTransitionReason::Skipped);
            self.load_index(target, true, 0).await
        }
    }

    pub async fn seek(&self, position_ms: u64) -> Result<PlayerSnapshot, PlayerError> {
        let session_id = self.session_id.load(Ordering::Acquire);
        if session_id == 0 {
            let index = self
                .core
                .read()
                .await
                .current_index
                .ok_or(PlayerError::EmptyQueue)?;
            return self.load_index(index, false, position_ms).await;
        }
        let intent = self.seek_mailbox.publish(session_id, position_ms);
        tracing::debug!(
            target: "player.seek",
            session = intent.session_id,
            revision = intent.revision,
            position_ms = intent.position_ms,
            "seek intent published"
        );
        let started = Instant::now();
        let snapshot = self.apply_latest_seek(intent).await;
        tracing::info!(
            target: "player.seek.hop",
            session = intent.session_id,
            revision = intent.revision,
            position_ms = intent.position_ms,
            core_apply_ms = started.elapsed().as_millis() as u64,
            "player.seek settled"
        );
        snapshot
    }

    #[cfg(test)]
    async fn apply_seek_intent_for_test(
        &self,
        intent: crate::playback_session::SeekIntent,
    ) -> Result<PlayerSnapshot, PlayerError> {
        self.apply_latest_seek(intent).await
    }

    async fn apply_latest_seek(
        &self,
        intent: crate::playback_session::SeekIntent,
    ) -> Result<PlayerSnapshot, PlayerError> {
        if !self
            .seek_mailbox
            .is_current(intent, self.session_id.load(Ordering::Acquire))
        {
            return Ok(self.snapshot().await);
        }
        let (bounded, offset, index, loaded, reload_source, session_now) = {
            let core = self.core.read().await;
            let song = core.current_song().ok_or(PlayerError::EmptyQueue)?;
            let duration = core.playback_duration_ms.unwrap_or(song.duration_ms);
            let engine = self.audio.snapshot();
            (
                intent.position_ms.clamp(core.timeline_offset_ms, duration),
                core.timeline_offset_ms,
                core.current_index.expect("current song has an index"),
                engine.loaded,
                core.playback_state == PlaybackState::Ended
                    || engine_requires_reload_for_seek(&engine, &core),
                core.session_id,
            )
        };
        if !self.seek_mailbox.is_current(intent, session_now) {
            return Ok(self.snapshot().await);
        }
        if reload_source {
            self.mark_seek_applied();
            return self.load_index(index, true, bounded).await;
        }
        if !loaded {
            return self
                .mutate("player.seeked", move |core| {
                    if core.session_id != intent.session_id {
                        return Ok(());
                    }
                    core.position_ms = bounded;
                    Ok(())
                })
                .await;
        }
        if let Err(error) = self
            .audio
            .seek(Duration::from_millis(bounded.saturating_sub(offset)))
        {
            if !self.seek_mailbox.is_current(intent, session_now) {
                return Ok(self.snapshot().await);
            }
            return Err(self
                .record_audio_failure(&error, Some(intent.session_id))
                .await);
        }
        self.mark_seek_applied();
        tracing::debug!(
            target: "player.seek.hop",
            session = intent.session_id,
            revision = intent.revision,
            "audio seek queued"
        );
        if !self
            .seek_mailbox
            .is_current(intent, self.session_id.load(Ordering::Acquire))
        {
            return Ok(self.snapshot().await);
        }
        self.mutate("player.seeked", move |core| {
            if core.session_id != intent.session_id {
                return Ok(());
            }
            core.position_ms = bounded;
            Ok(())
        })
        .await
    }

    pub async fn set_sleep_timer(&self, minutes: Option<u16>, finish_track: bool) {
        self.core.write().await.sleep_timer = minutes.map(|value| {
            (
                Instant::now() + Duration::from_secs(u64::from(value) * 60),
                finish_track,
            )
        });
        self.wake_clock();
    }

    pub async fn sleep_timer(&self) -> Option<(u64, bool)> {
        self.core
            .read()
            .await
            .sleep_timer
            .map(|(deadline, finish)| {
                (
                    deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis() as u64,
                    finish,
                )
            })
    }

    pub async fn set_volume(&self, volume: f64) -> Result<PlayerSnapshot, PlayerError> {
        if !(0.0..=1.0).contains(&volume) || !volume.is_finite() {
            return Err(PlayerError::InvalidVolume);
        }
        if let Err(error) = self.audio.set_volume(volume as f32) {
            return Err(self.record_audio_failure(&error, None).await);
        }
        self.mutate("player.volume", move |core| {
            core.volume = volume;
            core.is_muted = false;
            Ok(())
        })
        .await
    }

    pub async fn toggle_muted(&self) -> Result<PlayerSnapshot, PlayerError> {
        let (muted, volume) = {
            let core = self.core.read().await;
            (!core.is_muted, core.volume)
        };
        if let Err(error) = self
            .audio
            .set_volume(if muted { 0.0 } else { volume as f32 })
        {
            return Err(self.record_audio_failure(&error, None).await);
        }
        self.mutate("player.volume", |core| {
            core.is_muted = !core.is_muted;
            Ok(())
        })
        .await
    }

    pub async fn set_shuffle(&self, enabled: bool) -> PlayerSnapshot {
        let op = logging::new_op_id();
        let from = self.core.read().await.playback_order;
        let snapshot = self
            .mutate("player.mode", move |core| {
                core.set_playback_order(if enabled {
                    PlaybackOrder::Shuffle
                } else {
                    PlaybackOrder::Sequential
                });
                Ok(())
            })
            .await
            .expect("shuffle cannot fail");
        tracing::info!(
            target: "player.mode",
            op = %op,
            from = ?from,
            to = ?snapshot.playback_order,
            repeat = ?snapshot.repeat,
            primary = snapshot.primary_playback_mode.as_str(),
            "authoritative playback order changed"
        );
        snapshot
    }

    pub async fn toggle_shuffle(&self) -> PlayerSnapshot {
        let enabled = self.core.read().await.playback_order != PlaybackOrder::Shuffle;
        self.set_shuffle(enabled).await
    }

    pub async fn set_repeat(&self, repeat: RepeatMode) -> PlayerSnapshot {
        let op = logging::new_op_id();
        let from = self.core.read().await.repeat;
        let snapshot = self
            .mutate("player.mode", move |core| {
                core.repeat = repeat;
                Ok(())
            })
            .await
            .expect("repeat cannot fail");
        tracing::info!(
            target: "player.mode",
            op = %op,
            from_repeat = ?from,
            to_repeat = ?repeat,
            order = ?snapshot.playback_order,
            primary = snapshot.primary_playback_mode.as_str(),
            "repeat mode changed"
        );
        snapshot
    }

    pub async fn cycle_repeat(&self) -> PlayerSnapshot {
        let next = match self.core.read().await.repeat {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        self.set_repeat(next).await
    }

    /// Atomically apply a player-facing primary mode without restarting playback.
    ///
    /// Sequential / Shuffle force [`RepeatMode::Off`] so the three visible modes are
    /// exclusive. Repeat One keeps the current [`PlaybackOrder`] so leaving Repeat
    /// One can restore Sequential or Shuffle without the user re-selecting it.
    pub async fn set_primary_playback_mode(&self, mode: PrimaryPlaybackMode) -> PlayerSnapshot {
        let op = logging::new_op_id();
        let (from_order, from_repeat) = {
            let core = self.core.read().await;
            (core.playback_order, core.repeat)
        };
        let from = PrimaryPlaybackMode::from_state(from_order, from_repeat);
        let snapshot = self
            .mutate("player.mode", move |core| {
                match mode {
                    PrimaryPlaybackMode::Sequential => {
                        core.repeat = RepeatMode::Off;
                        core.set_playback_order(PlaybackOrder::Sequential);
                    }
                    PrimaryPlaybackMode::Shuffle => {
                        core.repeat = RepeatMode::Off;
                        core.set_playback_order(PlaybackOrder::Shuffle);
                    }
                    PrimaryPlaybackMode::RepeatOne => {
                        core.repeat = RepeatMode::One;
                    }
                }
                Ok(())
            })
            .await
            .expect("primary playback mode cannot fail");
        tracing::info!(
            target: "player.mode",
            op = %op,
            from = from.as_str(),
            to = mode.as_str(),
            order = ?snapshot.playback_order,
            repeat = ?snapshot.repeat,
            "primary playback mode changed"
        );
        snapshot
    }

    pub async fn add_to_queue(&self, track: Song) -> PlayerSnapshot {
        self.mutate("queue.changed", move |core| {
            core.queue.push(track);
            core.queue_entry_ids.push(new_queue_entry_id());
            if core.current_index.is_none() {
                core.current_index = Some(0);
            }
            core.queue_materially_changed();
            Ok(())
        })
        .await
        .expect("queue append cannot fail")
    }

    pub async fn add_tracks_to_queue(&self, tracks: Vec<Song>) -> PlayerSnapshot {
        self.mutate("queue.changed", move |core| {
            let count = tracks.len();
            core.queue.extend(tracks);
            core.queue_entry_ids
                .extend((0..count).map(|_| new_queue_entry_id()));
            if core.current_index.is_none() && !core.queue.is_empty() {
                core.current_index = Some(0);
            }
            core.queue_materially_changed();
            Ok(())
        })
        .await
        .expect("queue append cannot fail")
    }

    /// Atomically appends tracks only while at least one continuation-owned
    /// queue entry still exists. A concurrent queue replacement therefore
    /// cannot receive a stale recommendation response.
    pub(crate) async fn append_tracks_if_queue_contains(
        &self,
        expected_entry_ids: &[String],
        tracks: Vec<Song>,
    ) -> Option<PlayerSnapshot> {
        if tracks.is_empty() {
            return Some(self.snapshot().await);
        }
        let (snapshot, resume_ended) = {
            let mut core = self.core.write().await;
            if !expected_entry_ids
                .iter()
                .any(|expected| core.queue_entry_ids.contains(expected))
            {
                return None;
            }
            let count = tracks.len();
            let resume_ended =
                core.playback_state == PlaybackState::Ended && core.repeat != RepeatMode::One;
            core.queue.extend(tracks);
            core.queue_entry_ids
                .extend((0..count).map(|_| new_queue_entry_id()));
            core.queue_materially_changed();
            (self.stamped(core.snapshot()), resume_ended)
        };
        self.publish("queue.changed", &snapshot);
        if resume_ended {
            match self.next().await {
                Ok(resumed) => Some(resumed),
                Err(error) => {
                    tracing::warn!(target: "player.eos", %error, "late continuation append could not resume playback");
                    Some(snapshot)
                }
            }
        } else {
            Some(snapshot)
        }
    }

    pub async fn remove_from_queue(&self, index: usize) -> Result<PlayerSnapshot, PlayerError> {
        let (snapshot, reload, became_empty, removed_current) = {
            let mut core = self.core.write().await;
            if index >= core.queue.len() {
                return Err(PlayerError::IndexOutOfRange(index));
            }
            let removed_current = core.current_index == Some(index);
            let autoplay = core.playback_state == PlaybackState::Playing;
            core.queue.remove(index);
            core.queue_entry_ids.remove(index);
            if core.queue.is_empty() {
                core.current_index = None;
                core.position_ms = 0;
                core.playback_state = PlaybackState::Idle;
                core.playback_duration_ms = None;
                core.source_selection = None;
                core.active_playback = None;
            } else if let Some(current) = core.current_index {
                core.current_index = Some(if index < current {
                    current - 1
                } else {
                    current.min(core.queue.len() - 1)
                });
            }
            let reload =
                removed_current.then_some((core.current_index.expect("non-empty queue"), autoplay));
            core.queue_materially_changed();
            (
                core.snapshot(),
                reload,
                core.queue.is_empty(),
                removed_current,
            )
        };
        if removed_current {
            self.publish_transition(if became_empty {
                PlaybackTransitionReason::QueueReplaced
            } else {
                PlaybackTransitionReason::Skipped
            });
        }
        self.publish("queue.changed", &snapshot);
        if became_empty {
            self.load_generation.fetch_add(1, Ordering::AcqRel);
            let _ = self.audio.stop();
        }
        if let Some((next_index, autoplay)) = reload {
            return self.load_index(next_index, autoplay, 0).await;
        }
        Ok(snapshot)
    }

    pub async fn play_queue_entry(&self, entry_id: &str) -> Result<PlayerSnapshot, PlayerError> {
        let index = self
            .core
            .read()
            .await
            .index_of_entry(entry_id)
            .ok_or_else(|| PlayerError::QueueEntryNotFound(entry_id.to_owned()))?;
        self.publish_transition(PlaybackTransitionReason::Skipped);
        self.load_index(index, true, 0).await
    }

    pub async fn remove_queue_entry(&self, entry_id: &str) -> Result<PlayerSnapshot, PlayerError> {
        let index = self
            .core
            .read()
            .await
            .index_of_entry(entry_id)
            .ok_or_else(|| PlayerError::QueueEntryNotFound(entry_id.to_owned()))?;
        self.remove_from_queue(index).await
    }

    pub async fn reorder_queue_entry(
        &self,
        entry_id: &str,
        target_index: usize,
    ) -> Result<PlayerSnapshot, PlayerError> {
        let snapshot = {
            let mut core = self.core.write().await;
            let from = core
                .index_of_entry(entry_id)
                .ok_or_else(|| PlayerError::QueueEntryNotFound(entry_id.to_owned()))?;
            if target_index >= core.queue.len() {
                return Err(PlayerError::IndexOutOfRange(target_index));
            }
            if from == target_index {
                return Ok(core.snapshot());
            }
            let current_id = core.current_entry_id().map(str::to_owned);
            let track = core.queue.remove(from);
            let id = core.queue_entry_ids.remove(from);
            core.queue.insert(target_index, track);
            core.queue_entry_ids.insert(target_index, id);
            core.current_index = current_id
                .as_deref()
                .and_then(|current| core.index_of_entry(current));
            // Reorder always edits the canonical queue. Shuffle keeps the
            // current entry/history and deterministically rebuilds the future.
            core.queue_materially_changed();
            core.snapshot()
        };
        tracing::info!(
            target: "queue.reorder",
            queue_entry_id = %entry_id,
            target_index,
            "authoritative queue entry reordered"
        );
        self.publish("queue.changed", &snapshot);
        Ok(snapshot)
    }

    pub async fn play_next_queue_entry(
        &self,
        entry_id: &str,
    ) -> Result<PlayerSnapshot, PlayerError> {
        let snapshot = {
            let mut core = self.core.write().await;
            let from = core
                .index_of_entry(entry_id)
                .ok_or_else(|| PlayerError::QueueEntryNotFound(entry_id.to_owned()))?;
            let current = core.current_index.ok_or(PlayerError::EmptyQueue)?;
            if from == current {
                return Ok(core.snapshot());
            }
            let current_id = core.current_entry_id().map(str::to_owned);
            let track = core.queue.remove(from);
            let id = core.queue_entry_ids.remove(from);
            let current_after_remove = current_id
                .as_deref()
                .and_then(|current| core.index_of_entry(current))
                .ok_or(PlayerError::EmptyQueue)?;
            let target = (current_after_remove + 1).min(core.queue.len());
            core.queue.insert(target, track);
            core.queue_entry_ids.insert(target, id.clone());
            core.current_index = current_id
                .as_deref()
                .and_then(|current| core.index_of_entry(current));
            if core.playback_order == PlaybackOrder::Shuffle {
                let played_count = core.history_cursor.saturating_add(1);
                core.playback_history.truncate(played_count);
                core.shuffle_traversal.retain(|candidate| candidate != &id);
                let insert_at = (core.shuffle_cursor + 1).min(core.shuffle_traversal.len());
                core.shuffle_traversal.insert(insert_at, id);
            }
            core.snapshot()
        };
        self.publish("queue.changed", &snapshot);
        Ok(snapshot)
    }

    pub fn output_devices(&self) -> Result<Vec<AudioOutputDevice>, PlayerError> {
        self.audio
            .output_devices()
            .map_err(|error| PlayerError::Playback(audio_failure(&error).message))
    }

    pub fn set_output_device(
        &self,
        device_id: &str,
    ) -> Result<Vec<AudioOutputDevice>, PlayerError> {
        self.audio
            .set_output_device(device_id)
            .map_err(|error| PlayerError::Playback(audio_failure(&error).message))?;
        self.output_devices()
    }

    async fn load_index(
        &self,
        index: usize,
        autoplay: bool,
        resume_position_ms: u64,
    ) -> Result<PlayerSnapshot, PlayerError> {
        self.load_index_with_policy(index, autoplay, resume_position_ms, true, None)
            .await
    }

    async fn load_index_with_policy(
        &self,
        index: usize,
        autoplay: bool,
        resume_position_ms: u64,
        allow_runtime_expiry_retry: bool,
        required_session: Option<u64>,
    ) -> Result<PlayerSnapshot, PlayerError> {
        self.load_index_with_options(
            index,
            autoplay,
            resume_position_ms,
            allow_runtime_expiry_retry,
            required_session,
            false,
        )
        .await
    }

    async fn load_index_with_options(
        &self,
        index: usize,
        autoplay: bool,
        resume_position_ms: u64,
        allow_runtime_expiry_retry: bool,
        required_session: Option<u64>,
        force_client_fallback: bool,
    ) -> Result<PlayerSnapshot, PlayerError> {
        self.runtime_expiry_retry_available
            .store(allow_runtime_expiry_retry, Ordering::Release);
        self.runtime_decoder_fallback_available
            .store(!force_client_fallback, Ordering::Release);
        let (song, start_snapshot, generation, session) = {
            let mut core = self.core.write().await;
            if let Some(required) = required_session {
                if core.session_id != required {
                    tracing::debug!(
                        target: "player.session",
                        required,
                        current = core.session_id,
                        "discarded stale load for a previous playback session"
                    );
                    return Ok(core.snapshot());
                }
            }
            if index >= core.queue.len() {
                return Err(PlayerError::IndexOutOfRange(index));
            }
            let generation = self.load_generation.fetch_add(1, Ordering::AcqRel) + 1;
            let session = self.session_id.fetch_add(1, Ordering::AcqRel) + 1;
            self.seek_mailbox.invalidate();
            let previous_song_id = core.current_song().map(|song| song.id.clone());
            let entry_id = core.queue_entry_ids[index].clone();
            core.current_index = Some(index);
            core.record_loaded_entry(&entry_id);
            core.position_ms = resume_position_ms.min(core.queue[index].duration_ms);
            core.playback_state = PlaybackState::Loading;
            core.playback_error = None;
            core.playback_duration_ms = Some(core.queue[index].duration_ms);
            core.timeline_offset_ms = 0;
            core.source_selection = None;
            core.active_playback = None;
            core.session_id = session;
            core.source_generation = 0;
            core.snapshot_revision = core.snapshot_revision.saturating_add(1);
            if previous_song_id.as_deref() != Some(core.queue[index].id.as_str()) {
                core.lyrics = None;
            }
            let start_snapshot = self.stamped(core.snapshot());
            (
                core.queue[index].clone(),
                start_snapshot,
                generation,
                session,
            )
        };
        let _ = self.audio.stop();
        self.publish("player.track", &start_snapshot);

        let resolved = if force_client_fallback {
            let failed = match self.resolver.resolve(&song).await {
                Ok(source) => source,
                Err(error) => return self.fail_load(generation, &error).await,
            };
            if !automatic_client_fallback_candidate(&failed.selection) {
                return self
                    .fail_load(generation, &PlaybackSourceError::DecoderUnsupported)
                    .await;
            }
            tracing::info!(
                target: "player.source",
                failed_quality = ?failed.selection.resolved_quality,
                "retrying asynchronously rejected decoder source with clear client fallback"
            );
            match self
                .resolver
                .resolve_client_fallback(&song, &failed.selection)
                .await
            {
                Ok(source) => source,
                Err(error) => return self.fail_load(generation, &error).await,
            }
        } else {
            match self.resolver.resolve(&song).await {
                Ok(source) => source,
                Err(error) => return self.fail_load(generation, &error).await,
            }
        };
        if generation != self.load_generation.load(Ordering::Acquire) {
            return Ok(self.snapshot().await);
        }
        let mut failed_selection = resolved.selection.clone();
        let mut source_guard = resolved.epoch_guard.clone();
        let prepare = |source: ResolvedPlaybackSource| {
            let download = match &source.location {
                PlaybackLocation::Opaque(opaque)
                    if !source.is_preview
                        && !source.selection.preview
                        && opaque.download_bytes().is_some() =>
                {
                    Some((source.format, Arc::clone(opaque)))
                }
                _ => None,
            };
            async move {
                let buffering = {
                    let mut core = self.core.write().await;
                    if generation != self.load_generation.load(Ordering::Acquire) {
                        return Err(PlaybackSourceError::Cancelled);
                    }
                    source.epoch_guard.validate()?;
                    core.source_selection = Some(source.selection.clone());
                    core.playback_state = PlaybackState::Buffering;
                    core.snapshot_revision = core.snapshot_revision.saturating_add(1);
                    self.stamped(core.snapshot())
                };
                self.publish("player.playback", &buffering);
                self.preparer
                    .prepare(source)
                    .await
                    .map(|prepared| (prepared, download))
            }
        };
        let mut preparation = match prepare(resolved).await {
            Ok(source) => Ok(source),
            Err(PlaybackSourceError::UrlExpired) if allow_runtime_expiry_retry => {
                if let Err(error) = source_guard.validate() {
                    return self.fail_load(generation, &error).await;
                }
                let refreshed = match self.resolver.resolve(&song).await {
                    Ok(source) => source,
                    Err(error) => return self.fail_load(generation, &error).await,
                };
                if generation != self.load_generation.load(Ordering::Acquire) {
                    return Ok(self.snapshot().await);
                }
                if let Err(error) = source_guard.validate() {
                    return self.fail_load(generation, &error).await;
                }
                failed_selection = refreshed.selection.clone();
                source_guard = refreshed.epoch_guard.clone();
                prepare(refreshed).await
            }
            Err(error) => Err(error),
        };
        // A successful vkey response does not prove the CDN file is readable.
        // A media host can also fail with a transport/5xx error for just one quality.
        // Refresh expired links once above, then descend through lower qualities for
        // both automatic and explicit requests. Strict descent bounds recovery even
        // if a provider returns a bad fallback.
        while matches!(
            &preparation,
            Err(PlaybackSourceError::UrlExpired | PlaybackSourceError::Network)
        ) && !failed_selection.preview
            && failed_selection.resolved_quality != AudioQuality::Standard
        {
            if generation != self.load_generation.load(Ordering::Acquire) {
                return Ok(self.snapshot().await);
            }
            if let Err(error) = source_guard.validate() {
                return self.fail_load(generation, &error).await;
            }
            tracing::warn!(
                target: "player.source",
                failed_quality = ?failed_selection.resolved_quality,
                requested_quality = ?failed_selection.requested_quality,
                error = ?preparation.as_ref().err(),
                "media source failed; trying a lower quality"
            );
            let preparation_error = preparation.as_ref().unwrap_err().clone();
            let fallback = match self
                .resolver
                .resolve_unavailable_fallback(&song, &failed_selection)
                .await
            {
                Ok(source) => source,
                // Providers without a fallback keep the original, useful media error.
                Err(PlaybackSourceError::UrlExpired) => {
                    return self.fail_load(generation, &preparation_error).await
                }
                Err(error) => return self.fail_load(generation, &error).await,
            };
            if generation != self.load_generation.load(Ordering::Acquire) {
                return Ok(self.snapshot().await);
            }
            if let Err(error) = source_guard.validate() {
                return self.fail_load(generation, &error).await;
            }
            if fallback.selection.requested_quality != failed_selection.requested_quality
                || quality_rank(fallback.selection.resolved_quality)
                    >= quality_rank(failed_selection.resolved_quality)
            {
                return self.fail_load(generation, &preparation_error).await;
            }
            failed_selection = fallback.selection.clone();
            source_guard = fallback.epoch_guard.clone();
            preparation = prepare(fallback).await;
        }
        let (mut prepared, mut download) = match preparation {
            Ok(source) => source,
            Err(error)
                if matches!(
                    error,
                    PlaybackSourceError::DecryptionFailed | PlaybackSourceError::DecoderUnsupported
                ) && automatic_client_fallback_candidate(&failed_selection) =>
            {
                tracing::warn!(
                    target: "player.source",
                    failed_quality = ?failed_selection.resolved_quality,
                    "automatic encrypted source failed during media preparation; trying one clear fallback"
                );
                let fallback = match self
                    .resolver
                    .resolve_client_fallback(&song, &failed_selection)
                    .await
                {
                    Ok(source) => source,
                    Err(fallback_error) => {
                        return self.fail_load(generation, &fallback_error).await
                    }
                };
                if generation != self.load_generation.load(Ordering::Acquire) {
                    return Ok(self.snapshot().await);
                }
                match prepare(fallback).await {
                    Ok(source) => source,
                    Err(fallback_error) => {
                        return self.fail_load(generation, &fallback_error).await
                    }
                }
            }
            Err(error) => return self.fail_load(generation, &error).await,
        };
        if generation != self.load_generation.load(Ordering::Acquire) {
            return Ok(self.snapshot().await);
        }

        if prepared.epoch_guard.validate().is_err() {
            return self
                .fail_load(generation, &PlaybackSourceError::Cancelled)
                .await;
        }
        prepared.load_generation = generation;
        let metadata = match self.audio.load(&prepared) {
            Ok(metadata) => metadata,
            Err(AudioEngineError::StaleCommand) => return Ok(self.snapshot().await),
            Err(error)
                if matches!(
                    error,
                    AudioEngineError::DecryptionFailed | AudioEngineError::DecoderUnsupported
                ) && automatic_client_fallback_candidate(&prepared.selection) =>
            {
                let failed_selection = prepared.selection.clone();
                tracing::warn!(
                    target: "player.source",
                    failed_quality = ?failed_selection.resolved_quality,
                    "automatic encrypted source failed the native probe; trying one clear fallback"
                );
                let _ = self.audio.stop();
                let fallback = match self
                    .resolver
                    .resolve_client_fallback(&song, &failed_selection)
                    .await
                {
                    Ok(source) => source,
                    Err(fallback_error) => {
                        return self.fail_load(generation, &fallback_error).await
                    }
                };
                if generation != self.load_generation.load(Ordering::Acquire) {
                    return Ok(self.snapshot().await);
                }
                let (fallback, fallback_download) = match prepare(fallback).await {
                    Ok(source) => source,
                    Err(fallback_error) => {
                        return self.fail_load(generation, &fallback_error).await
                    }
                };
                if fallback.epoch_guard.validate().is_err() {
                    return self
                        .fail_load(generation, &PlaybackSourceError::Cancelled)
                        .await;
                }
                if generation != self.load_generation.load(Ordering::Acquire) {
                    return Ok(self.snapshot().await);
                }
                let mut fallback = fallback;
                fallback.load_generation = generation;
                let metadata = match self.audio.load(&fallback) {
                    Ok(metadata) => metadata,
                    Err(AudioEngineError::StaleCommand) => return Ok(self.snapshot().await),
                    Err(fallback_error) => {
                        return Err(self
                            .record_audio_failure(&fallback_error, Some(session))
                            .await)
                    }
                };
                prepared = fallback;
                download = fallback_download;
                metadata
            }
            Err(error) => return Err(self.record_audio_failure(&error, Some(session)).await),
        };
        if prepared.epoch_guard.validate().is_err() {
            let _ = self.audio.stop();
            return self
                .fail_load(generation, &PlaybackSourceError::Cancelled)
                .await;
        }
        if generation != self.load_generation.load(Ordering::Acquire) {
            return Ok(self.snapshot().await);
        }
        let (volume, muted) = {
            let core = self.core.read().await;
            (core.volume, core.is_muted)
        };
        if let Err(error) = self
            .audio
            .set_volume(if muted { 0.0 } else { volume as f32 })
        {
            return Err(self.record_audio_failure(&error, Some(session)).await);
        }
        let resume_position_ms = self.loading_resume_target(session, resume_position_ms);
        let local_resume = resume_position_ms.saturating_sub(prepared.timeline_offset_ms);
        if local_resume > 0 {
            if let Err(error) = self.audio.seek(Duration::from_millis(local_resume)) {
                return Err(self.record_audio_failure(&error, Some(session)).await);
            }
        }
        if autoplay {
            if prepared.epoch_guard.validate().is_err() {
                let _ = self.audio.stop();
                return self
                    .fail_load(generation, &PlaybackSourceError::Cancelled)
                    .await;
            }
            if let Err(error) = self.audio.play() {
                return Err(self.record_audio_failure(&error, Some(session)).await);
            }
            if prepared.epoch_guard.validate().is_err() {
                let _ = self.audio.stop();
                return self
                    .fail_load(generation, &PlaybackSourceError::Cancelled)
                    .await;
            }
        }

        // A seek that arrived while the engine reported `loaded == false` only moved
        // `core.position_ms`; apply it to the engine before committing the loaded state.
        let latest_resume = self.loading_resume_target(session, resume_position_ms);
        if latest_resume != resume_position_ms {
            let local = latest_resume.saturating_sub(prepared.timeline_offset_ms);
            if let Err(error) = self.audio.seek(Duration::from_millis(local)) {
                return Err(self.record_audio_failure(&error, Some(session)).await);
            }
        }
        let resume_position_ms = latest_resume;
        let engine_generation = self.audio.snapshot().source_generation;
        let commit = {
            let mut core = self.core.write().await;
            if generation != self.load_generation.load(Ordering::Acquire) {
                let snapshot = self.stamped(core.snapshot());
                drop(core);
                return Ok(snapshot);
            }
            let playable_duration = metadata
                .duration_ms
                .map(|duration| prepared.timeline_offset_ms.saturating_add(duration))
                .or(prepared.timeline_end_ms)
                .unwrap_or(song.duration_ms);
            prepared.epoch_guard.validate_and_run(|| {
                core.timeline_offset_ms = prepared.timeline_offset_ms;
                core.position_ms = resume_position_ms
                    .max(prepared.timeline_offset_ms)
                    .min(playable_duration);
                core.playback_duration_ms = Some(playable_duration);
                core.playback_state = if autoplay {
                    PlaybackState::Playing
                } else {
                    PlaybackState::Paused
                };
                core.playback_error = None;
                core.source_selection = Some(prepared.selection.clone());
                core.active_playback = Some(ActivePlayback {
                    guard: prepared.epoch_guard.clone(),
                    download,
                });
                core.source_generation = engine_generation;
                core.snapshot_revision = core.snapshot_revision.saturating_add(1);
                core.snapshot()
            })
        };
        let snapshot = match commit {
            Ok(snapshot) => self.stamped(snapshot),
            Err(_) => {
                let _ = self.audio.stop();
                return self
                    .fail_load(generation, &PlaybackSourceError::Cancelled)
                    .await;
            }
        };
        self.publish("player.playback", &snapshot);
        self.watch_epoch_invalidation(prepared.epoch_guard);
        Ok(snapshot)
    }

    async fn fail_load(
        &self,
        generation: u64,
        error: &PlaybackSourceError,
    ) -> Result<PlayerSnapshot, PlayerError> {
        if generation != self.load_generation.load(Ordering::Acquire) {
            return Ok(self.snapshot().await);
        }
        if matches!(error, PlaybackSourceError::Cancelled) {
            return Err(self.cancel_active_source().await);
        }
        let failure = source_failure(error);
        tracing::warn!(
            target: "player.source",
            error_code = failure.code,
            retryable = failure.retryable,
            "playback source resolution failed"
        );
        let snapshot = {
            let mut core = self.core.write().await;
            core.playback_state = if failure.retryable {
                PlaybackState::RecoverableError
            } else {
                PlaybackState::FatalError
            };
            core.playback_error = Some(failure.clone());
            if !matches!(
                error,
                PlaybackSourceError::Network | PlaybackSourceError::UrlExpired
            ) {
                core.source_selection = None;
            }
            core.active_playback = None;
            core.snapshot_revision = core.snapshot_revision.saturating_add(1);
            core.snapshot()
        };
        self.publish("player.error", &snapshot);
        Err(PlayerError::Playback(failure.message))
    }

    async fn record_audio_failure(
        &self,
        error: &AudioEngineError,
        session: Option<u64>,
    ) -> PlayerError {
        if matches!(error, AudioEngineError::SourceCancelled) {
            return self.cancel_active_source().await;
        }
        if matches!(error, AudioEngineError::StaleCommand) {
            return PlayerError::Playback(audio_failure(error).message);
        }
        let failure = audio_failure(error);
        tracing::warn!(
            target: "player.audio",
            error_code = failure.code,
            retryable = failure.retryable,
            session = session,
            "native audio probe or playback failed"
        );
        if session.is_some_and(|session| session != self.session_id.load(Ordering::Acquire)) {
            return PlayerError::Playback(failure.message);
        }
        let snapshot = {
            let mut core = self.core.write().await;
            if session.is_some_and(|session| session != core.session_id) {
                return PlayerError::Playback(failure.message);
            }
            core.playback_state = if failure.retryable {
                PlaybackState::RecoverableError
            } else {
                PlaybackState::FatalError
            };
            core.playback_error = Some(failure.clone());
            core.source_selection = None;
            core.active_playback = None;
            core.snapshot_revision = core.snapshot_revision.saturating_add(1);
            core.snapshot()
        };
        self.publish("player.error", &snapshot);
        PlayerError::Playback(failure.message)
    }

    async fn cancel_active_source(&self) -> PlayerError {
        self.load_generation.fetch_add(1, Ordering::AcqRel);
        let _ = self.audio.stop();
        let snapshot = {
            let mut core = self.core.write().await;
            core.playback_state = if core.current_index.is_some() {
                PlaybackState::Stopped
            } else {
                PlaybackState::Idle
            };
            core.playback_error = None;
            core.source_selection = None;
            core.active_playback = None;
            core.snapshot()
        };
        self.publish("player.playback", &snapshot);
        PlayerError::Playback("The account-bound playback source was cancelled.".to_owned())
    }

    fn watch_epoch_invalidation(&self, guard: PlaybackEpochGuard) {
        if !guard.is_account_bound() {
            return;
        }
        let cancellation = guard.cancellation_token();
        let core = Arc::clone(&self.core);
        let audio = Arc::clone(&self.audio);
        let events = self.events.clone();
        let load_generation = Arc::clone(&self.load_generation);
        tokio::spawn(async move {
            cancellation.cancelled().await;
            let snapshot = {
                let mut core = core.write().await;
                if !core
                    .active_playback
                    .as_ref()
                    .is_some_and(|active| active.guard.same_instance(&guard))
                {
                    return;
                }
                load_generation.fetch_add(1, Ordering::AcqRel);
                let _ = audio.stop();
                core.playback_state = if core.current_index.is_some() {
                    PlaybackState::Stopped
                } else {
                    PlaybackState::Idle
                };
                core.playback_error = None;
                core.source_selection = None;
                core.active_playback = None;
                core.snapshot()
            };
            let data = serde_json::to_value(&snapshot).unwrap_or_else(|_| json!({}));
            let _ = events.send(ApiEvent {
                version: 1,
                event_type: "player.playback".to_owned(),
                timestamp_ms: unix_timestamp_ms(),
                data,
            });
        });
    }

    async fn next_candidates(&self) -> Result<Vec<usize>, PlayerError> {
        let mut core = self.core.write().await;
        let current = core.current_index.ok_or(PlayerError::EmptyQueue)?;
        if core.queue.is_empty() {
            return Err(PlayerError::EmptyQueue);
        }
        let mut candidates = match core.playback_order {
            PlaybackOrder::Sequential => (current + 1..core.queue.len()).collect::<Vec<_>>(),
            PlaybackOrder::Shuffle => {
                let ids = if core.history_cursor + 1 < core.playback_history.len() {
                    core.playback_history[core.history_cursor + 1..].to_vec()
                } else {
                    core.shuffle_traversal[core
                        .shuffle_cursor
                        .saturating_add(1)
                        .min(core.shuffle_traversal.len())..]
                        .to_vec()
                };
                ids.iter()
                    .filter_map(|id| core.index_of_entry(id))
                    .collect::<Vec<_>>()
            }
        };
        if candidates.is_empty() && core.repeat == RepeatMode::All {
            match core.playback_order {
                PlaybackOrder::Sequential => candidates.extend(0..=current),
                PlaybackOrder::Shuffle => {
                    core.rebuild_shuffle_traversal();
                    candidates = core.shuffle_traversal[1..]
                        .iter()
                        .filter_map(|id| core.index_of_entry(id))
                        .collect();
                    if candidates.is_empty() {
                        candidates.push(current);
                    }
                }
            }
        }
        Ok(candidates)
    }

    async fn load_candidates(&self, candidates: Vec<usize>) -> Result<PlayerSnapshot, PlayerError> {
        if candidates.is_empty() {
            return Ok(self.mark_ended().await);
        }
        let mut last_error = None;
        for index in candidates {
            match self.load_index(index, true, 0).await {
                Ok(snapshot) => return Ok(snapshot),
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or(PlayerError::NoPlayableTracks))
    }

    async fn mark_ended(&self) -> PlayerSnapshot {
        self.load_generation.fetch_add(1, Ordering::AcqRel);
        let _ = self.audio.stop();
        let snapshot = {
            let mut core = self.core.write().await;
            if let Some(duration) = core.playback_duration_ms {
                core.position_ms = duration;
            }
            core.playback_state = PlaybackState::Ended;
            core.source_selection = None;
            core.active_playback = None;
            self.stamped(core.snapshot())
        };
        self.publish("player.playback", &snapshot);
        snapshot
    }

    async fn handle_end(self: Arc<Self>, session_id: u64) {
        if session_id != self.session_id.load(Ordering::Acquire) {
            self.transition_running.store(false, Ordering::Release);
            return;
        }
        self.publish_transition(PlaybackTransitionReason::Completed);
        let repeat = self.core.read().await.repeat;
        let result = if repeat == RepeatMode::One {
            let index = {
                let core = self.core.read().await;
                if core.session_id != session_id {
                    None
                } else {
                    core.current_index
                }
            };
            tracing::info!(
                target: "player.eos",
                session = session_id,
                repeat = "one",
                "repeating current queue entry"
            );
            match index {
                Some(index) => self.load_index(index, true, 0).await,
                None => Ok(self.snapshot().await),
            }
        } else if self.session_id.load(Ordering::Acquire) != session_id {
            Ok(self.snapshot().await)
        } else {
            match self.next_candidates().await {
                Ok(candidates) => self.load_candidates(candidates).await,
                Err(error) => Err(error),
            }
        };
        if let Err(error) = result {
            tracing::warn!(target: "player", error = %error, "automatic queue transition failed");
        }
        self.transition_running.store(false, Ordering::Release);
    }

    pub async fn set_lyrics(&self, document: Option<LyricDocument>) {
        let state = {
            let mut core = self.core.write().await;
            let current_song_id = core
                .current_index
                .and_then(|index| core.queue.get(index))
                .map(|song| song.id.as_str());
            if document
                .as_ref()
                .is_none_or(|candidate| Some(candidate.song_id.as_str()) == current_song_id)
            {
                core.lyrics = document;
            }
            current_lyric_state(&core)
        };
        self.publish("lyrics.changed", &state);
    }

    pub fn start_clock(self: &Arc<Self>) {
        let handle = tokio::runtime::Handle::try_current()
            .expect("PlayerService::start_clock requires an entered Tokio runtime");
        self.start_clock_on_runtime(&handle);
    }

    pub fn set_background_mode(&self, background: bool) {
        self.background_mode.store(background, Ordering::Release);
        self.clock_wake.notify_one();
    }

    pub fn wake_clock(&self) {
        self.clock_wake.notify_one();
    }

    pub fn effective_clock_delay(&self, is_playing: bool) -> Duration {
        #[cfg(target_os = "android")]
        {
            if !is_playing {
                Duration::from_millis(1_000)
            } else if self.background_mode.load(Ordering::Relaxed) {
                Duration::from_millis(1_000)
            } else {
                Duration::from_millis(200)
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            if self.background_mode.load(Ordering::Relaxed) {
                Duration::from_millis(1_000)
            } else if is_playing {
                Duration::from_millis(50)
            } else {
                Duration::from_millis(250)
            }
        }
    }

    /// Starts the clock from a synchronous host composition point.
    ///
    /// The host owns runtime construction; Core only schedules its existing task on that runtime.
    pub fn start_clock_on_runtime(self: &Arc<Self>, handle: &tokio::runtime::Handle) {
        if self.clock_running.swap(true, Ordering::AcqRel) {
            return;
        }
        let service = Arc::clone(self);
        handle.spawn(async move {
            let mut last_position_event = Instant::now();
            let mut previous_song_id: Option<String> = None;
            let mut previous_line_index: Option<usize> = None;
            let mut previous_word_index: Option<usize> = None;
            let mut stall_session = 0_u64;
            let mut last_moving_position = 0_u64;
            let mut last_position_move_at = Instant::now();
            let mut last_stall_log = Instant::now()
                .checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now);
            let mut tick_delay = Duration::ZERO;
            tracing::info!(target: "player.eos", "clock eos-gate 2026-08-20a playhead-recover");

            while service.clock_running.load(Ordering::Acquire) {
                if !tick_delay.is_zero() {
                    tokio::select! {
                        _ = tokio::time::sleep(tick_delay) => {}
                        _ = service.clock_wake.notified() => {}
                    }
                }
                if !service.clock_running.load(Ordering::Acquire) {
                    break;
                }
                let now = Instant::now();
                let engine = service.audio.snapshot();
                let pending_seek = service.seek_mailbox.latest();
                // Hold the requested position until the engine has applied the seek: a cold
                // progressive range can take seconds, and its pre-seek playhead must not snap
                // the timeline back meanwhile (#26).
                let hold_active = engine.seeking
                    || service
                        .seek_applied_at
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .is_some_and(|applied_at| applied_at.elapsed() < Duration::from_millis(500));
                let (
                    snapshot,
                    should_advance,
                    playback_changed,
                    sleep_pause,
                    lyric_state,
                    recovery,
                    eos_session,
                ) = {
                    let mut core = service.core.write().await;
                    let previous_state = core.playback_state;
                    let engine_matches = engine.loaded
                        && core.source_generation != 0
                        && engine.source_generation == core.source_generation;
                    let decoder_fallback_candidate = engine_matches
                        && engine.decoder_error.is_some()
                        && core
                            .source_selection
                            .as_ref()
                            .is_some_and(automatic_client_fallback_candidate);
                    let recovery = if engine.source_url_expired
                        && !service.recovery_running.swap(true, Ordering::AcqRel)
                    {
                        if service
                            .runtime_expiry_retry_available
                            .swap(false, Ordering::AcqRel)
                        {
                            let candidate = core.current_index.map(|index| {
                                (
                                    index,
                                    core.position_ms,
                                    matches!(
                                        previous_state,
                                        PlaybackState::Playing | PlaybackState::Buffering
                                    ),
                                )
                            });
                            if candidate.is_none() {
                                service.recovery_running.store(false, Ordering::Release);
                            }
                            candidate.map(|(index, position_ms, autoplay)| {
                                (index, position_ms, autoplay, false)
                            })
                        } else {
                            service.recovery_running.store(false, Ordering::Release);
                            None
                        }
                    } else if decoder_fallback_candidate
                        && service
                            .runtime_decoder_fallback_available
                            .swap(false, Ordering::AcqRel)
                        && !service.recovery_running.swap(true, Ordering::AcqRel)
                    {
                        let candidate = core.current_index.map(|index| {
                            (
                                index,
                                core.position_ms,
                                matches!(
                                    previous_state,
                                    PlaybackState::Playing | PlaybackState::Buffering
                                ),
                            )
                        });
                        if candidate.is_none() {
                            service.recovery_running.store(false, Ordering::Release);
                        }
                        candidate.map(|(index, position_ms, autoplay)| {
                            (index, position_ms, autoplay, true)
                        })
                    } else {
                        None
                    };
                    if engine_matches {
                        let engine_pos =
                            core.timeline_offset_ms.saturating_add(engine.position_ms);
                        let hold_seek = hold_active
                            && pending_seek.is_some_and(|intent| {
                                intent.session_id == core.session_id
                                    && engine_pos.abs_diff(intent.position_ms) > 80
                                    && !engine.ended
                            });
                        if !hold_seek {
                            core.position_ms = engine_pos;
                        }
                        if let Some(duration) = engine.duration_ms {
                            core.playback_duration_ms =
                                Some(core.timeline_offset_ms.saturating_add(duration));
                        }
                    }
                    if let Some(message) = &engine.decoder_error {
                        if recovery.is_some() {
                            core.playback_state = PlaybackState::Buffering;
                            core.playback_error = None;
                        } else {
                            core.playback_state = PlaybackState::FatalError;
                            core.playback_error = Some(PlaybackFailure {
                                code: "decoder-unsupported".to_owned(),
                                message: message.clone(),
                                retryable: false,
                            });
                        }
                    } else if let Some(message) = &engine.source_error {
                        if recovery.is_some() {
                            core.playback_state = PlaybackState::Buffering;
                            core.playback_error = None;
                        } else {
                            core.playback_state = PlaybackState::RecoverableError;
                            core.playback_error = Some(PlaybackFailure {
                                code: if engine.source_url_expired {
                                    "playback-link-expired"
                                } else {
                                    "streaming-failure"
                                }
                                .to_owned(),
                                message: message.clone(),
                                retryable: true,
                            });
                        }
                    } else if let Some(message) = &engine.output_error {
                        core.playback_state = PlaybackState::RecoverableError;
                        core.playback_error = Some(PlaybackFailure {
                            code: "output-device-unavailable".to_owned(),
                            message: message.clone(),
                            retryable: true,
                        });
                    } else if engine.buffering
                        && matches!(
                            core.playback_state,
                            PlaybackState::Playing | PlaybackState::Buffering
                        )
                    {
                        core.playback_state = PlaybackState::Buffering;
                    } else if engine_matches
                        && engine.playing
                        && core.playback_state == PlaybackState::Buffering
                    {
                        core.playback_state = PlaybackState::Playing;
                        core.playback_error = None;
                    }
                    let stalled = !hold_active
                        && stall_session == core.session_id
                        && core.position_ms > 0
                        && !engine.paused
                        && matches!(
                            previous_state,
                            PlaybackState::Playing | PlaybackState::Buffering
                        )
                        && core.position_ms.abs_diff(last_moving_position) <= TIMELINE_END_SLACK_MS
                        && last_position_move_at.elapsed() >= Duration::from_millis(STALL_EOS_MS);
                    let matches = engine_matches_core(&engine, &core);
                    let should_advance = !hold_active
                        && natural_end_of_stream(&engine, &core, previous_state, stalled);
                    let active = matches!(previous_state, PlaybackState::Playing | PlaybackState::Buffering);
                    let sleep_due = core.sleep_timer.is_some_and(|(deadline, finish)| now >= deadline && (!finish || should_advance || !active));
                    if sleep_due { core.sleep_timer = None; }
                    if stalled && last_stall_log.elapsed() >= Duration::from_secs(2) {
                        last_stall_log = now;
                        tracing::info!(
                            target: "player.eos",
                            session = core.session_id,
                            hold_active,
                            matches,
                            ended = engine.ended,
                            playing = engine.playing,
                            paused = engine.paused,
                            buffering = engine.buffering,
                            loaded = engine.loaded,
                            source_error = engine.source_error.is_some(),
                            output_error = engine.output_error.is_some(),
                            core_gen = core.source_generation,
                            engine_gen = engine.source_generation,
                            load_generation = service.load_generation.load(Ordering::Acquire),
                            engine_position_ms = engine.position_ms,
                            position_ms = core.position_ms,
                            duration_ms = core.playback_duration_ms,
                            downloaded = engine.progressive_downloaded_bytes,
                            total = engine.progressive_total_bytes,
                            should_advance,
                            "eos-gate stall sample"
                        );
                    }
                    if hold_active || core.session_id != stall_session {
                        stall_session = core.session_id;
                        last_moving_position = core.position_ms;
                        last_position_move_at = now;
                    } else if engine.paused
                        || matches!(core.playback_state, PlaybackState::Paused)
                        || core.position_ms.abs_diff(last_moving_position)
                            > TIMELINE_END_SLACK_MS
                    {
                        last_moving_position = core.position_ms;
                        last_position_move_at = now;
                    }
                    if should_advance {
                        tracing::info!(
                            target: "player.eos",
                            session = core.session_id,
                            ended = engine.ended,
                            playing = engine.playing,
                            stalled,
                            position_ms = core.position_ms,
                            duration_ms = core.playback_duration_ms,
                            "natural end of stream observed"
                        );
                    }
                    let snapshot = service.stamped(core.snapshot());
                    let lyrics = current_lyric_state(&core);
                    let eos_session = core.session_id;
                    (
                        snapshot,
                        should_advance,
                        previous_state != core.playback_state,
                        sleep_due && (active || should_advance),
                        lyrics,
                        recovery,
                        eos_session,
                    )
                };

                if sleep_pause {
                    if service.session_id.load(Ordering::Acquire) == eos_session {
                        if should_advance {
                            service.publish_transition(PlaybackTransitionReason::Completed);
                            service.mark_ended().await;
                        } else {
                            let _ = service.pause().await;
                        }
                    }
                    continue;
                }
                if playback_changed {
                    service.publish("player.playback", &snapshot);
                }
                if snapshot.is_playing
                    && last_position_event.elapsed() >= Duration::from_millis(250)
                {
                    service.publish("player.position", &snapshot);
                    last_position_event = now;
                }
                if should_advance && !service.transition_running.swap(true, Ordering::AcqRel) {
                    let transition = Arc::clone(&service);
                    tokio::spawn(async move { transition.handle_end(eos_session).await });
                }
                if let Some((index, position_ms, autoplay, decoder_fallback)) = recovery {
                    let recovery_session = snapshot.session_id;
                    let recovery_service = Arc::clone(&service);
                    tokio::spawn(async move {
                        if recovery_service.session_id.load(Ordering::Acquire) != recovery_session {
                            tracing::debug!(
                                target: "player.session",
                                session = recovery_session,
                                "discarded stale progressive URL recovery"
                            );
                            recovery_service
                                .recovery_running
                                .store(false, Ordering::Release);
                            return;
                        }
                        recovery_service
                            .publish_transition(PlaybackTransitionReason::Recovery);
                        if decoder_fallback {
                            tracing::info!(target: "player.source", position_ms, session = recovery_session, "reloading after asynchronous decoder failure with clear client fallback");
                            if let Err(error) = recovery_service
                                .load_index_with_options(
                                    index,
                                    autoplay,
                                    position_ms,
                                    false,
                                    Some(recovery_session),
                                    true,
                                )
                                .await
                            {
                                tracing::warn!(target: "player.source", error = %error, "asynchronous decoder fallback failed");
                            }
                        } else {
                            tracing::info!(target: "stream.range", position_ms, session = recovery_session, "re-resolving an expired progressive media URL once");
                            if let Err(error) = recovery_service
                                .load_index_with_policy(
                                    index,
                                    autoplay,
                                    position_ms,
                                    false,
                                    Some(recovery_session),
                                )
                                .await
                            {
                                tracing::warn!(target: "stream.range", error = %error, "progressive URL recovery failed");
                            }
                        }
                        recovery_service
                            .recovery_running
                            .store(false, Ordering::Release);
                    });
                }

                let cursor_changed = previous_song_id != lyric_state.song_id
                    || previous_line_index != lyric_state.line_index
                    || previous_word_index != lyric_state.word_index;
                if cursor_changed {
                    let event_type = if previous_song_id != lyric_state.song_id
                        || previous_line_index != lyric_state.line_index
                    {
                        "lyrics.line"
                    } else {
                        "lyrics.word"
                    };
                    service.publish(event_type, &lyric_state);
                    previous_song_id = lyric_state.song_id.clone();
                    previous_line_index = lyric_state.line_index;
                    previous_word_index = lyric_state.word_index;
                }
                tick_delay = service.effective_clock_delay(snapshot.is_playing);
            }
        });
    }

    pub fn stop_clock(&self) {
        self.clock_running.store(false, Ordering::Release);
        self.clock_wake.notify_one();
        self.load_generation.fetch_add(1, Ordering::AcqRel);
        let _ = self.audio.stop();
    }

    fn publish<T: Serialize>(&self, event_type: &str, value: &T) {
        let data = serde_json::to_value(value).unwrap_or_else(|_| json!({}));
        let event = ApiEvent {
            version: 1,
            event_type: event_type.to_owned(),
            timestamp_ms: unix_timestamp_ms(),
            data,
        };
        let observer = self
            .event_observer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let followup = observer.and_then(|observer| observer.observe(&event));
        let _ = self.events.send(event);
        if let Some(followup) = followup {
            let _ = self.events.send(ApiEvent {
                version: 1,
                event_type: followup.event_type.to_owned(),
                timestamp_ms: unix_timestamp_ms(),
                data: followup.data,
            });
        }
    }

    fn publish_transition(&self, reason: PlaybackTransitionReason) {
        let from_session_id = self.session_id.load(Ordering::Acquire);
        if from_session_id == 0 {
            return;
        }
        self.publish(
            "player.transition",
            &PlaybackLifecycleEvent {
                from_session_id,
                reason,
            },
        );
    }

    pub(crate) fn publish_api_event<T: Serialize>(&self, event_type: &str, value: &T) {
        self.publish(event_type, value);
    }
}

fn quality_rank(quality: AudioQuality) -> u8 {
    match quality {
        AudioQuality::Standard => 1,
        AudioQuality::High => 2,
        AudioQuality::Lossless => 3,
        AudioQuality::HiRes => 4,
        AudioQuality::Master => 5,
    }
}

fn automatic_client_fallback_candidate(selection: &PlaybackSourceSelection) -> bool {
    selection.requested_quality == AudioQualityPreference::Automatic
        && matches!(
            selection.resolved_quality,
            AudioQuality::Lossless | AudioQuality::HiRes | AudioQuality::Master
        )
}

fn source_failure(error: &PlaybackSourceError) -> PlaybackFailure {
    let (code, message, retryable) = match error {
        PlaybackSourceError::UrlUnavailable => (
            "media-url-unavailable",
            "No playable media source is available for this track.",
            true,
        ),
        PlaybackSourceError::UrlExpired => (
            "media-url-expired",
            "The playback link expired before it could be prepared.",
            true,
        ),
        PlaybackSourceError::Network => (
            "network-failure",
            "The track could not be loaded from the network.",
            true,
        ),
        PlaybackSourceError::RangeUnsupported => (
            "http-range-unsupported",
            "This media server does not support seekable playback.",
            false,
        ),
        PlaybackSourceError::ResponseTooLarge => (
            "media-too-large",
            "The track exceeds the configured temporary-media limit.",
            false,
        ),
        PlaybackSourceError::DecoderUnsupported => (
            "decoder-unsupported",
            "This audio format is not supported by the native decoder.",
            false,
        ),
        PlaybackSourceError::EntitlementInsufficient => (
            "entitlement-insufficient",
            "The active platform account is not entitled to this track or quality.",
            false,
        ),
        PlaybackSourceError::MembershipRequired => (
            "membership-required",
            "The platform did not grant this account access to the membership track.",
            false,
        ),
        PlaybackSourceError::PurchaseRequired => (
            "purchase-required",
            "This track requires a separate purchase by the current account.",
            false,
        ),
        PlaybackSourceError::CopyrightRestricted => (
            "copyright-restricted",
            "The platform does not permit playback of this track under its licensing restrictions.",
            false,
        ),
        PlaybackSourceError::ProviderUnsupported => (
            "provider-playback-unsupported",
            "The music plugin does not support this playback operation.",
            false,
        ),
        PlaybackSourceError::ProviderUnavailable => (
            "provider-unavailable",
            "The music plugin is unavailable; check its configuration and permissions.",
            false,
        ),
        PlaybackSourceError::ProviderFailure => (
            "provider-playback-failed",
            "The music plugin could not resolve a valid playback source.",
            false,
        ),
        PlaybackSourceError::EntitlementUnknown => (
            "entitlement-unknown",
            "The platform account entitlement could not be confirmed.",
            true,
        ),
        PlaybackSourceError::AuthenticationExpired => (
            "authentication-expired",
            "The platform session expired and must be authorized again.",
            false,
        ),
        PlaybackSourceError::TrackUnavailable => (
            "track-unavailable",
            "This track is not currently available for playback.",
            false,
        ),
        PlaybackSourceError::CacheFailure => (
            "media-cache-failure",
            "The temporary media cache could not prepare this track.",
            true,
        ),
        PlaybackSourceError::DecryptionFailed => (
            "media-decryption-failed",
            "The encrypted media source could not be decrypted.",
            true,
        ),
        PlaybackSourceError::Cancelled => (
            "source-cancelled",
            "The account-bound playback source was cancelled.",
            false,
        ),
    };
    PlaybackFailure {
        code: code.to_owned(),
        message: message.to_owned(),
        retryable,
    }
}

fn audio_failure(error: &AudioEngineError) -> PlaybackFailure {
    let (code, message, retryable) = match error {
        AudioEngineError::InvalidOutputSelection => (
            "invalid-output-selection",
            "The requested audio output selection is invalid.",
            false,
        ),
        AudioEngineError::OutputDeviceUnavailable | AudioEngineError::OutputDeviceOpenFailed => (
            "output-device-unavailable",
            "No usable audio output device is available.",
            true,
        ),
        AudioEngineError::MediaOpenFailed => (
            "media-open-failed",
            "The prepared audio file could not be opened.",
            true,
        ),
        AudioEngineError::DecoderUnsupported => (
            "decoder-unsupported",
            "The native decoder rejected this audio format.",
            false,
        ),
        AudioEngineError::DecryptionFailed => (
            "media-decryption-failed",
            "The encrypted QQ Music source did not decrypt to valid FLAC media.",
            true,
        ),
        AudioEngineError::SeekUnsupported => (
            "seek-unsupported",
            "This media source cannot seek to the requested position.",
            false,
        ),
        AudioEngineError::StreamingFailed => (
            "streaming-failure",
            "The progressive media stream could not continue.",
            true,
        ),
        AudioEngineError::WorkerUnavailable | AudioEngineError::WorkerTimeout => (
            "audio-engine-unavailable",
            "The native audio engine is not responding.",
            true,
        ),
        AudioEngineError::SourceCancelled => (
            "source-cancelled",
            "The account-bound playback source was cancelled.",
            false,
        ),
        AudioEngineError::StaleCommand => (
            "stale-playback-command",
            "A superseded playback command was ignored.",
            false,
        ),
    };
    PlaybackFailure {
        code: code.to_owned(),
        message: message.to_owned(),
        retryable,
    }
}

fn current_lyric_state(core: &PlayerCore) -> CurrentLyricState {
    let song_id = core.current_song().map(|song| song.id.clone());
    let empty = || CurrentLyricState {
        song_id: song_id.clone(),
        session_id: core.session_id,
        position_ms: core.position_ms,
        line_index: None,
        word_index: None,
        line: None,
        word: None,
    };
    let Some(document) = core.lyrics.as_ref() else {
        return empty();
    };
    if document.sync_mode == LyricSyncMode::Unsynchronized
        || song_id.as_deref() != Some(document.song_id.as_str())
    {
        return empty();
    }
    let position = core.position_ms as i128 - document.metadata.offset_ms as i128;
    if position < 0 {
        return empty();
    }
    let position = position as u64;
    let line_index = document.lines.iter().enumerate().position(|(index, line)| {
        let Some(start) = line.start_ms else {
            return false;
        };
        let end = line.end_ms.or_else(|| {
            document.lines[index + 1..]
                .iter()
                .find_map(|candidate| candidate.start_ms)
        });
        position >= start && end.is_none_or(|end| position < end)
    });
    let Some(line_index) = line_index else {
        return empty();
    };
    let line = document.lines[line_index].clone();
    let word_index = line
        .words
        .iter()
        .position(|word| position >= word.start_ms && position < word.end_ms);
    let word = word_index.and_then(|index| line.words.get(index).cloned());
    CurrentLyricState {
        song_id,
        session_id: core.session_id,
        position_ms: core.position_ms,
        line_index: Some(line_index),
        word_index,
        line: Some(line),
        word,
    }
}

fn engine_matches_core(engine: &crate::audio::AudioEngineSnapshot, core: &PlayerCore) -> bool {
    engine.loaded
        && core.source_generation != 0
        && engine.source_generation == core.source_generation
}

const TIMELINE_END_SLACK_MS: u64 = 80;
const STALL_EOS_MS: u64 = 750;

fn at_timeline_end(position_ms: u64, duration_ms: Option<u64>) -> bool {
    duration_ms.is_some_and(|duration| {
        duration > 0 && position_ms.saturating_add(TIMELINE_END_SLACK_MS) >= duration
    })
}

fn remaining_ms(position_ms: u64, duration_ms: Option<u64>) -> Option<u64> {
    duration_ms.map(|duration| duration.saturating_sub(position_ms))
}

fn progressive_source_exhausted(engine: &crate::audio::AudioEngineSnapshot) -> bool {
    match (
        engine.progressive_downloaded_bytes,
        engine.progressive_total_bytes,
    ) {
        (Some(downloaded), Some(total)) => total > 0 && downloaded >= total,
        _ => false,
    }
}

fn natural_end_of_stream(
    engine: &crate::audio::AudioEngineSnapshot,
    core: &PlayerCore,
    previous_state: PlaybackState,
    stalled: bool,
) -> bool {
    if engine.paused
        || !matches!(
            previous_state,
            PlaybackState::Playing | PlaybackState::Buffering
        )
    {
        return false;
    }
    let matches = engine_matches_core(engine, core);
    if matches
        && engine.source_error.is_none()
        && !engine.buffering
        && (engine.ended || at_timeline_end(core.position_ms, core.playback_duration_ms))
    {
        return true;
    }
    if !stalled || core.position_ms == 0 {
        return false;
    }
    let remaining = remaining_ms(core.position_ms, core.playback_duration_ms);
    // Preview audio can stop several seconds before the official duration, and
    // rodio may keep buffering/waiting at that point. Live: 138s / 143s.
    // Do not treat a mid-track pause or a quiet !buffering sample as EOS.
    engine.ended
        || remaining.is_some_and(|left| left <= 15_000)
        || progressive_source_exhausted(engine)
}

fn engine_requires_reload_for_seek(
    engine: &crate::audio::AudioEngineSnapshot,
    core: &PlayerCore,
) -> bool {
    if !engine_matches_core(engine, core) {
        return false;
    }
    if engine.ended {
        return true;
    }
    let engine_pos = core.timeline_offset_ms.saturating_add(engine.position_ms);
    let duration = core.playback_duration_ms.or_else(|| {
        engine
            .duration_ms
            .map(|duration| core.timeline_offset_ms.saturating_add(duration))
    });
    at_timeline_end(engine_pos, duration) && !engine.buffering
}

fn unix_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

fn new_queue_entry_id() -> String {
    format!("queue:{:032x}", rand::random::<u128>())
}

fn deterministic_shuffle(values: &mut [String], generation: u64) {
    let mut state = generation ^ 0x9e37_79b9_7f4a_7c15;
    for value in values.iter() {
        for byte in value.as_bytes() {
            state ^= u64::from(*byte);
            state = state.wrapping_mul(0x100_0000_01b3);
        }
    }
    for index in (1..values.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let target = (state as usize) % (index + 1);
        values.swap(index, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        media::PlaybackEpochClock,
        playback_types::{AudioQualityPreference, PlaybackEpoch, PlaybackFallbackReason},
    };
    use async_trait::async_trait;
    use std::sync::{atomic::AtomicUsize, Condvar, Mutex as StdMutex};
    use tokio_util::sync::CancellationToken;

    fn song(id: &str, duration_ms: u64) -> Song {
        Song {
            id: id.to_owned(),
            title: id.to_owned(),
            subtitle: None,
            is_original: false,
            artists: vec![ArtistSummary {
                id: "artist".to_owned(),
                name: "Artist".to_owned(),
            }],
            album: AlbumSummary {
                id: "album".to_owned(),
                title: "Album".to_owned(),
            },
            artwork: Artwork {
                src: "/cover.svg".to_owned(),
                alt: "Cover".to_owned(),
                dominant_color: "#000000".to_owned(),
                variants: Vec::new(),
            },
            duration_ms,
            track_number: 1,
            is_favorite: false,
            quality: AudioQuality::Lossless,
            availability: SongAvailability::Available,
            audio_formats: Vec::new(),
            unavailable_qualities: Vec::new(),
            playback_capability: None,
            provider: None,
        }
    }

    #[tokio::test]
    async fn remote_resume_does_not_replace_a_changed_local_player() {
        let player = PlayerService::new();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("local", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .unwrap();
        for change in 0..4 {
            let before = player.snapshot().await;
            match change {
                0 => {
                    player.add_to_queue(song("queued", 10_000)).await;
                }
                1 => {
                    player.pause().await.unwrap();
                }
                2 => {
                    player.seek(500).await.unwrap();
                }
                _ => {
                    player
                        .play_tracks(PlayTracksRequest {
                            tracks: vec![song("new-choice", 10_000)],
                            start_at_id: None,
                            shuffle: None,
                        })
                        .await
                        .unwrap();
                }
            }
            let changed = player.snapshot().await;
            let result = player
                .play_tracks_if_unchanged(
                    PlayTracksRequest {
                        tracks: vec![song("remote", 10_000)],
                        start_at_id: None,
                        shuffle: Some(false),
                    },
                    "device-takeover",
                    Some(&before),
                )
                .await;
            assert!(result.is_err());
            let after = player.snapshot().await;
            assert_eq!(after.queue_entries, changed.queue_entries);
            assert_eq!(after.session_id, changed.session_id);
            assert_eq!(after.playback_state, changed.playback_state);
        }
        let before = player.snapshot().await;
        player
            .play_tracks_if_unchanged(
                PlayTracksRequest {
                    tracks: vec![song("remote", 10_000)],
                    start_at_id: None,
                    shuffle: Some(false),
                },
                "device-takeover",
                Some(&before),
            )
            .await
            .unwrap();
        assert_eq!(player.snapshot().await.queue[0].id, "remote");
    }

    fn lyric_document() -> LyricDocument {
        LyricDocument {
            comments: Vec::new(),
            song_id: "one".to_owned(),
            sync_mode: LyricSyncMode::Word,
            metadata: LyricMetadata {
                source_label: "fixture".to_owned(),
                language: Some("en".to_owned()),
                translated_language: None,
                offset_ms: 0,
            },
            vocalists: vec![],
            lines: vec![
                LyricLine {
                    id: "line-1".to_owned(),
                    start_ms: Some(1_000),
                    end_ms: Some(3_000),
                    text: "one two".to_owned(),
                    translation: None,
                    romanization: None,
                    vocalist_id: None,
                    words: vec![
                        LyricWord {
                            start_ms: 1_000,
                            end_ms: 2_000,
                            text: "one ".to_owned(),
                        },
                        LyricWord {
                            start_ms: 2_000,
                            end_ms: 3_000,
                            text: "two".to_owned(),
                        },
                    ],
                },
                LyricLine {
                    id: "line-2".to_owned(),
                    start_ms: Some(4_000),
                    end_ms: Some(5_000),
                    text: "after gap".to_owned(),
                    translation: None,
                    romanization: None,
                    vocalist_id: None,
                    words: vec![],
                },
            ],
        }
    }

    fn resolved(song: &Song) -> crate::media::ResolvedPlaybackSource {
        crate::media::ResolvedPlaybackSource {
            cache_key: format!("test:{}", song.id),
            location: crate::media::PlaybackLocation::Local("test.wav".into()),
            format: crate::audio::AudioFormat::Wav,
            mime_type: Some("audio/wav".to_owned()),
            quality_label: "test".to_owned(),
            bitrate_kbps: None,
            sample_rate_hz: Some(16_000),
            bit_depth: Some(16),
            content_length: None,
            supports_range: true,
            expires_at_ms: None,
            timeline_offset_ms: 0,
            timeline_end_ms: Some(song.duration_ms),
            is_preview: false,
            selection: PlaybackSourceSelection {
                requested_quality: AudioQualityPreference::Automatic,
                resolved_quality: song.quality,
                fallback_reason: None,
                preview: false,
                quality_capabilities: Vec::new(),
            },
            epoch_guard: PlaybackEpochGuard::unrestricted(),
        }
    }

    struct CountingResolver {
        calls: Arc<AtomicUsize>,
    }

    struct ProviderAwareResolver {
        calls: Arc<Mutex<Vec<String>>>,
    }

    struct ClientFallbackResolver {
        requested_quality: AudioQualityPreference,
        fallback_calls: Arc<AtomicUsize>,
    }

    struct FailFirstEncryptedLoadAudioEngine {
        inner: crate::audio::TestAudioEngine,
        remaining_failures: AtomicUsize,
    }

    struct SnapshotBarrierAudioEngine {
        inner: crate::audio::TestAudioEngine,
        gate: StdMutex<SnapshotBarrierState>,
        gate_changed: Condvar,
    }

    struct PlaybackStateSignal {
        states: StdMutex<Vec<String>>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct SnapshotBarrierState {
        stale_armed: bool,
        stale_entered: bool,
        stale_released: bool,
        next_armed: bool,
        next_entered: bool,
    }

    impl SnapshotBarrierAudioEngine {
        fn new() -> Self {
            Self {
                inner: crate::audio::TestAudioEngine::default(),
                gate: StdMutex::new(SnapshotBarrierState::default()),
                gate_changed: Condvar::new(),
            }
        }

        fn arm_stale_snapshot(&self) {
            let mut gate = self.gate.lock().expect("snapshot gate lock");
            gate.stale_armed = true;
            gate.stale_entered = false;
            gate.stale_released = false;
            gate.next_armed = false;
            gate.next_entered = false;
        }

        fn wait_stale_snapshot(&self) {
            let mut gate = self.gate.lock().expect("snapshot gate lock");
            let deadline = Instant::now() + Duration::from_secs(3);
            while !gate.stale_entered {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    gate.stale_released = true;
                    self.gate_changed.notify_all();
                    panic!("clock did not reach stale snapshot barrier");
                }
                let (next, result) = self
                    .gate_changed
                    .wait_timeout(gate, remaining)
                    .expect("snapshot gate wait");
                gate = next;
                if result.timed_out() && !gate.stale_entered {
                    gate.stale_released = true;
                    self.gate_changed.notify_all();
                    panic!("clock did not reach stale snapshot barrier");
                }
            }
        }

        fn arm_next_snapshot(&self) {
            let mut gate = self.gate.lock().expect("snapshot gate lock");
            gate.next_armed = true;
            gate.next_entered = false;
        }

        fn wait_next_snapshot(&self) {
            let mut gate = self.gate.lock().expect("snapshot gate lock");
            let deadline = Instant::now() + Duration::from_secs(3);
            while !gate.next_entered {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    panic!("clock did not reach next snapshot barrier");
                }
                let (next, result) = self
                    .gate_changed
                    .wait_timeout(gate, remaining)
                    .expect("snapshot gate wait");
                gate = next;
                if result.timed_out() && !gate.next_entered {
                    panic!("clock did not reach next snapshot barrier");
                }
            }
        }

        fn release_stale_snapshot(&self) {
            let mut gate = self
                .gate
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            gate.stale_released = true;
            self.gate_changed.notify_all();
        }
    }

    impl PlaybackStateSignal {
        fn new() -> Self {
            Self {
                states: StdMutex::new(Vec::new()),
                changed: Condvar::new(),
            }
        }

        fn mark(&self) -> usize {
            self.states.lock().expect("playback signal lock").len()
        }

        fn wait_for_state_after(&self, expected: &str, after: usize) {
            let mut states = self.states.lock().expect("playback signal lock");
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                if states.iter().skip(after).any(|state| state == expected) {
                    return;
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    panic!("playback state {expected} was not published");
                }
                let (next, result) = self
                    .changed
                    .wait_timeout(states, remaining)
                    .expect("playback signal wait");
                states = next;
                if result.timed_out() && !states.iter().skip(after).any(|state| state == expected) {
                    panic!("playback state {expected} was not published");
                }
            }
        }
    }

    impl PlayerEventObserver for PlaybackStateSignal {
        fn observe(&self, event: &ApiEvent) -> Option<ObserverFollowupEvent> {
            if event.event_type == "player.playback" {
                if let Some(state) = event.data.get("playbackState").and_then(Value::as_str) {
                    self.states
                        .lock()
                        .expect("playback signal lock")
                        .push(state.to_owned());
                    self.changed.notify_all();
                }
            }
            None
        }
    }

    struct SnapshotReleaseGuard<'a>(&'a SnapshotBarrierAudioEngine);

    impl Drop for SnapshotReleaseGuard<'_> {
        fn drop(&mut self) {
            self.0.release_stale_snapshot();
        }
    }

    struct ClockStopGuard<'a>(&'a PlayerService);

    impl Drop for ClockStopGuard<'_> {
        fn drop(&mut self) {
            self.0.stop_clock();
        }
    }

    impl AudioEngine for SnapshotBarrierAudioEngine {
        fn load(
            &self,
            source: &crate::audio::PreparedPlaybackSource,
        ) -> Result<crate::audio::AudioLoadMetadata, AudioEngineError> {
            self.inner.load(source)
        }

        fn play(&self) -> Result<(), AudioEngineError> {
            self.inner.play()
        }

        fn pause(&self) -> Result<(), AudioEngineError> {
            self.inner.pause()
        }

        fn stop(&self) -> Result<(), AudioEngineError> {
            self.inner.stop()
        }

        fn seek(&self, position: Duration) -> Result<(), AudioEngineError> {
            self.inner.seek(position)
        }

        fn set_volume(&self, volume: f32) -> Result<(), AudioEngineError> {
            self.inner.set_volume(volume)
        }

        fn set_output_device(&self, device_id: &str) -> Result<(), AudioEngineError> {
            self.inner.set_output_device(device_id)
        }

        fn snapshot(&self) -> crate::audio::AudioEngineSnapshot {
            // Capture before waiting so the clock owns a deliberately stale
            // `playing=true` sample while pause/stop commits its Core state.
            let snapshot = self.inner.snapshot();
            let mut gate = self.gate.lock().expect("snapshot gate lock");
            if gate.stale_armed && !gate.stale_entered {
                gate.stale_entered = true;
                self.gate_changed.notify_all();
                while !gate.stale_released {
                    let (next, result) = self
                        .gate_changed
                        .wait_timeout(gate, Duration::from_secs(3))
                        .expect("snapshot gate wait");
                    gate = next;
                    if result.timed_out() {
                        gate.stale_released = true;
                    }
                }
                gate.stale_armed = false;
            } else if gate.next_armed && !gate.next_entered {
                gate.next_entered = true;
                self.gate_changed.notify_all();
            }
            snapshot
        }

        fn output_devices(&self) -> Result<Vec<AudioOutputDevice>, AudioEngineError> {
            self.inner.output_devices()
        }
    }

    struct FailFirstEncryptedPrepare {
        remaining_failures: AtomicUsize,
    }

    impl FailFirstEncryptedPrepare {
        fn new() -> Self {
            Self {
                remaining_failures: AtomicUsize::new(1),
            }
        }
    }

    #[async_trait]
    impl MediaPreparer for FailFirstEncryptedPrepare {
        async fn prepare(
            &self,
            source: crate::media::ResolvedPlaybackSource,
        ) -> Result<crate::audio::PreparedPlaybackSource, PlaybackSourceError> {
            if self
                .remaining_failures
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |remaining| {
                    remaining.checked_sub(1)
                })
                .is_ok()
            {
                return Err(PlaybackSourceError::DecryptionFailed);
            }
            crate::media::PassthroughMediaPreparer.prepare(source).await
        }
    }

    impl FailFirstEncryptedLoadAudioEngine {
        fn new() -> Self {
            Self {
                inner: crate::audio::TestAudioEngine::default(),
                remaining_failures: AtomicUsize::new(1),
            }
        }
    }

    impl AudioEngine for FailFirstEncryptedLoadAudioEngine {
        fn load(
            &self,
            source: &crate::audio::PreparedPlaybackSource,
        ) -> Result<crate::audio::AudioLoadMetadata, AudioEngineError> {
            if self
                .remaining_failures
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |remaining| {
                    remaining.checked_sub(1)
                })
                .is_ok()
            {
                return Err(AudioEngineError::DecryptionFailed);
            }
            self.inner.load(source)
        }

        fn play(&self) -> Result<(), AudioEngineError> {
            self.inner.play()
        }

        fn pause(&self) -> Result<(), AudioEngineError> {
            self.inner.pause()
        }

        fn stop(&self) -> Result<(), AudioEngineError> {
            self.inner.stop()
        }

        fn seek(&self, position: Duration) -> Result<(), AudioEngineError> {
            self.inner.seek(position)
        }

        fn set_volume(&self, volume: f32) -> Result<(), AudioEngineError> {
            self.inner.set_volume(volume)
        }

        fn set_output_device(&self, device_id: &str) -> Result<(), AudioEngineError> {
            self.inner.set_output_device(device_id)
        }

        fn snapshot(&self) -> crate::audio::AudioEngineSnapshot {
            self.inner.snapshot()
        }

        fn output_devices(&self) -> Result<Vec<crate::audio::AudioOutputDevice>, AudioEngineError> {
            self.inner.output_devices()
        }
    }

    struct GuardedResolver {
        guard: PlaybackEpochGuard,
    }

    #[async_trait]
    impl PlaybackSourceResolver for GuardedResolver {
        async fn resolve(
            &self,
            song: &Song,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            let mut source = resolved(song);
            source.epoch_guard = self.guard.clone();
            source.selection = PlaybackSourceSelection {
                requested_quality: AudioQualityPreference::High,
                resolved_quality: AudioQuality::Standard,
                fallback_reason: None,
                preview: false,
                quality_capabilities: Vec::new(),
            };
            Ok(source)
        }
    }

    #[async_trait]
    impl PlaybackSourceResolver for CountingResolver {
        async fn resolve(
            &self,
            song: &Song,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            Ok(resolved(song))
        }
    }

    #[async_trait]
    impl PlaybackSourceResolver for ProviderAwareResolver {
        async fn resolve(
            &self,
            song: &Song,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            self.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(song.id.clone());
            if song
                .provider
                .as_ref()
                .is_some_and(|provider| provider.provider_id == "plugin.disabled")
            {
                Err(PlaybackSourceError::TrackUnavailable)
            } else {
                Ok(resolved(song))
            }
        }
    }

    #[async_trait]
    impl PlaybackSourceResolver for ClientFallbackResolver {
        async fn resolve(
            &self,
            song: &Song,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            let mut source = resolved(song);
            source.selection.requested_quality = self.requested_quality;
            source.selection.resolved_quality = AudioQuality::Lossless;
            Ok(source)
        }

        async fn resolve_client_fallback(
            &self,
            song: &Song,
            _failed: &PlaybackSourceSelection,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            self.fallback_calls.fetch_add(1, Ordering::AcqRel);
            let mut source = resolved(song);
            source.selection.requested_quality = AudioQualityPreference::Automatic;
            source.selection.resolved_quality = AudioQuality::High;
            source.selection.fallback_reason = Some(PlaybackFallbackReason::ClientUnsupported);
            Ok(source)
        }
    }

    struct ExpireOncePreparer {
        calls: Arc<AtomicUsize>,
    }

    type QualityCalls = Arc<Mutex<Vec<AudioQuality>>>;

    struct UnavailableFallbackResolver {
        requested: AudioQualityPreference,
        calls: Arc<Mutex<Vec<AudioQuality>>>,
        repeat_quality: bool,
    }

    #[async_trait]
    impl PlaybackSourceResolver for UnavailableFallbackResolver {
        async fn resolve(
            &self,
            song: &Song,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            self.calls.lock().unwrap().push(song.quality);
            let mut source = resolved(song);
            source.selection.requested_quality = self.requested;
            Ok(source)
        }

        async fn resolve_unavailable_fallback(
            &self,
            song: &Song,
            failed: &PlaybackSourceSelection,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            let quality = if self.repeat_quality {
                failed.resolved_quality
            } else {
                match failed.resolved_quality {
                    AudioQuality::Master => AudioQuality::HiRes,
                    AudioQuality::HiRes => AudioQuality::Lossless,
                    AudioQuality::Lossless => AudioQuality::High,
                    AudioQuality::High => AudioQuality::Standard,
                    AudioQuality::Standard => return Err(PlaybackSourceError::UrlExpired),
                }
            };
            self.calls.lock().unwrap().push(quality);
            if song.id == "slow-fallback" {
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
            let mut source = resolved(song);
            source.selection.requested_quality = failed.requested_quality;
            source.selection.resolved_quality = quality;
            source.selection.fallback_reason = Some(PlaybackFallbackReason::SourceUnavailable);
            Ok(source)
        }
    }

    struct UnavailableQualityPreparer {
        playable: Option<AudioQuality>,
        error: PlaybackSourceError,
        calls: Arc<Mutex<Vec<AudioQuality>>>,
    }

    struct CancelExpiredPreparer;

    #[async_trait]
    impl MediaPreparer for CancelExpiredPreparer {
        async fn prepare(
            &self,
            source: crate::media::ResolvedPlaybackSource,
        ) -> Result<crate::audio::PreparedPlaybackSource, PlaybackSourceError> {
            source.epoch_guard.cancellation_token().cancel();
            Err(PlaybackSourceError::UrlExpired)
        }
    }

    #[async_trait]
    impl MediaPreparer for UnavailableQualityPreparer {
        async fn prepare(
            &self,
            source: crate::media::ResolvedPlaybackSource,
        ) -> Result<crate::audio::PreparedPlaybackSource, PlaybackSourceError> {
            self.calls
                .lock()
                .unwrap()
                .push(source.selection.resolved_quality);
            if Some(source.selection.resolved_quality) != self.playable {
                return Err(self.error.clone());
            }
            crate::media::PassthroughMediaPreparer.prepare(source).await
        }
    }

    fn unavailable_quality_runtime(
        requested: AudioQualityPreference,
        playable: Option<AudioQuality>,
        error: PlaybackSourceError,
        repeat_quality: bool,
    ) -> (PlayerService, QualityCalls, QualityCalls) {
        let resolver_calls = Arc::new(Mutex::new(Vec::new()));
        let preparer_calls = Arc::new(Mutex::new(Vec::new()));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(UnavailableFallbackResolver {
                requested,
                calls: Arc::clone(&resolver_calls),
                repeat_quality,
            }),
            Arc::new(UnavailableQualityPreparer {
                playable,
                error,
                calls: Arc::clone(&preparer_calls),
            }),
        );
        (player, resolver_calls, preparer_calls)
    }

    #[async_trait]
    impl MediaPreparer for ExpireOncePreparer {
        async fn prepare(
            &self,
            source: crate::media::ResolvedPlaybackSource,
        ) -> Result<crate::audio::PreparedPlaybackSource, PlaybackSourceError> {
            if self.calls.fetch_add(1, Ordering::AcqRel) == 0 {
                return Err(PlaybackSourceError::UrlExpired);
            }
            Ok(crate::audio::PreparedPlaybackSource {
                location: crate::audio::PreparedPlaybackLocation::Local("test.wav".into()),
                format: source.format,
                timeline_offset_ms: source.timeline_offset_ms,
                timeline_end_ms: source.timeline_end_ms,
                is_preview: source.is_preview,
                cache_key: source.cache_key,
                selection: source.selection,
                epoch_guard: source.epoch_guard,
                load_generation: 0,
            })
        }
    }

    struct DelayedResolver;

    #[async_trait]
    impl PlaybackSourceResolver for DelayedResolver {
        async fn resolve(
            &self,
            song: &Song,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            if song.id == "slow" {
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
            Ok(resolved(song))
        }
    }

    #[tokio::test]
    async fn controls_share_one_authoritative_snapshot() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 8_000)])
            .await;
        let playing = player.play().await.expect("queue is playable");
        assert!(playing.is_playing);
        assert_eq!(playing.current_index, Some(0));
        let next = player.next().await.expect("next succeeds");
        assert_eq!(next.current_index, Some(1));
        let mut live = player.snapshot().await;
        let mut expected = next;
        live.sampled_at_ms = 0;
        expected.sampled_at_ms = 0;
        assert_eq!(live, expected);
    }

    #[tokio::test]
    async fn account_gated_tracks_reach_the_source_resolver() {
        let resolver_calls = Arc::new(AtomicUsize::new(0));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(CountingResolver {
                calls: Arc::clone(&resolver_calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        let mut gated = song("vip-track", 10_000);
        gated.availability = SongAvailability::EntitlementRequired {
            required_tier: "QQ Music VIP".to_owned(),
        };

        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![gated],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("the resolver, not queue admission, decides account rights");

        assert_eq!(resolver_calls.load(Ordering::Acquire), 1);
    }

    #[tokio::test]
    async fn automatic_quality_falls_back_once_after_encrypted_probe_failure() {
        let fallback_calls = Arc::new(AtomicUsize::new(0));
        let player = PlayerService::with_runtime(
            Arc::new(FailFirstEncryptedLoadAudioEngine::new()),
            Arc::new(ClientFallbackResolver {
                requested_quality: AudioQualityPreference::Automatic,
                fallback_calls: Arc::clone(&fallback_calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );

        let snapshot = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("automatic-encrypted", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("automatic playback uses its clear fallback");

        assert!(snapshot.is_playing);
        assert_eq!(fallback_calls.load(Ordering::Acquire), 1);
        assert_eq!(
            snapshot
                .source_selection
                .as_ref()
                .map(|selection| selection.resolved_quality),
            Some(AudioQuality::High)
        );
        assert_eq!(
            snapshot
                .source_selection
                .as_ref()
                .and_then(|selection| selection.fallback_reason),
            Some(PlaybackFallbackReason::ClientUnsupported)
        );
    }

    #[tokio::test]
    async fn automatic_quality_falls_back_after_async_decoder_failure() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let fallback_calls = Arc::new(AtomicUsize::new(0));
        let player = Arc::new(PlayerService::with_runtime(
            Arc::clone(&engine) as Arc<dyn AudioEngine>,
            Arc::new(ClientFallbackResolver {
                requested_quality: AudioQualityPreference::Automatic,
                fallback_calls: Arc::clone(&fallback_calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));

        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("automatic-async-decoder", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("automatic playback starts before the async decoder report");
        player.start_clock();

        engine.force_snapshot(|snapshot| {
            snapshot.decoder_error = Some("Media3 decoder rejected the source".to_owned());
            snapshot.source_error = snapshot.decoder_error.clone();
            snapshot.playing = false;
            snapshot.paused = false;
            snapshot.buffering = false;
        });
        player.wake_clock();

        tokio::time::timeout(Duration::from_secs(2), async {
            while fallback_calls.load(Ordering::Acquire) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("async decoder failure should trigger the clear fallback");
        player.stop_clock();

        let snapshot = player.snapshot().await;
        assert_eq!(fallback_calls.load(Ordering::Acquire), 1);
        assert!(snapshot.is_playing);
        assert_eq!(
            snapshot
                .source_selection
                .as_ref()
                .map(|selection| selection.resolved_quality),
            Some(AudioQuality::High)
        );
        assert_eq!(
            snapshot
                .source_selection
                .as_ref()
                .and_then(|selection| selection.fallback_reason),
            Some(PlaybackFallbackReason::ClientUnsupported)
        );
    }

    #[tokio::test]
    async fn automatic_quality_falls_back_once_after_encrypted_prepare_failure() {
        let fallback_calls = Arc::new(AtomicUsize::new(0));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(ClientFallbackResolver {
                requested_quality: AudioQualityPreference::Automatic,
                fallback_calls: Arc::clone(&fallback_calls),
            }),
            Arc::new(FailFirstEncryptedPrepare::new()),
        );

        let snapshot = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("automatic-encrypted-prepare", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("automatic playback uses its clear fallback");

        assert!(snapshot.is_playing);
        assert_eq!(fallback_calls.load(Ordering::Acquire), 1);
        assert_eq!(
            snapshot
                .source_selection
                .as_ref()
                .map(|selection| selection.resolved_quality),
            Some(AudioQuality::High)
        );
        assert_eq!(
            snapshot
                .source_selection
                .as_ref()
                .and_then(|selection| selection.fallback_reason),
            Some(PlaybackFallbackReason::ClientUnsupported)
        );
    }

    #[tokio::test]
    async fn explicit_lossless_does_not_hide_an_encrypted_prepare_failure() {
        let fallback_calls = Arc::new(AtomicUsize::new(0));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(ClientFallbackResolver {
                requested_quality: AudioQualityPreference::Lossless,
                fallback_calls: Arc::clone(&fallback_calls),
            }),
            Arc::new(FailFirstEncryptedPrepare::new()),
        );

        let result = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("explicit-encrypted-prepare", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await;

        assert!(result.is_err());
        assert_eq!(fallback_calls.load(Ordering::Acquire), 0);
        assert_eq!(
            player
                .snapshot()
                .await
                .playback_error
                .as_ref()
                .map(|failure| failure.code.as_str()),
            Some("media-decryption-failed")
        );
    }

    #[tokio::test]
    async fn explicit_lossless_does_not_hide_an_encrypted_probe_failure() {
        let fallback_calls = Arc::new(AtomicUsize::new(0));
        let player = PlayerService::with_runtime(
            Arc::new(FailFirstEncryptedLoadAudioEngine::new()),
            Arc::new(ClientFallbackResolver {
                requested_quality: AudioQualityPreference::Lossless,
                fallback_calls: Arc::clone(&fallback_calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );

        let result = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("explicit-encrypted", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await;

        assert!(result.is_err());
        assert_eq!(fallback_calls.load(Ordering::Acquire), 0);
        assert_eq!(
            player
                .snapshot()
                .await
                .playback_error
                .as_ref()
                .map(|failure| failure.code.as_str()),
            Some("media-decryption-failed")
        );
    }

    #[tokio::test]
    async fn explicitly_unavailable_tracks_are_rejected_before_source_resolution() {
        let resolver_calls = Arc::new(AtomicUsize::new(0));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(CountingResolver {
                calls: Arc::clone(&resolver_calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        let mut unavailable = song("removed-track", 10_000);
        unavailable.availability = SongAvailability::Unavailable {
            reason: "copyright".to_owned(),
        };

        assert!(matches!(
            player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![unavailable],
                    start_at_id: None,
                    shuffle: None,
                })
                .await,
            Err(PlayerError::NoPlayableTracks)
        ));
        assert_eq!(resolver_calls.load(Ordering::Acquire), 0);
    }

    #[tokio::test]
    async fn restricted_tracks_publish_specific_failures_after_account_scoped_resolution() {
        struct RestrictedResolver(PlaybackSourceError);
        #[async_trait]
        impl PlaybackSourceResolver for RestrictedResolver {
            async fn resolve(
                &self,
                _song: &Song,
            ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
                Err(self.0.clone())
            }
        }
        for (error, expected) in [
            (
                PlaybackSourceError::MembershipRequired,
                "membership-required",
            ),
            (
                PlaybackSourceError::CopyrightRestricted,
                "copyright-restricted",
            ),
            (
                PlaybackSourceError::ProviderUnsupported,
                "provider-playback-unsupported",
            ),
            (
                PlaybackSourceError::ProviderFailure,
                "provider-playback-failed",
            ),
            (PlaybackSourceError::UrlUnavailable, "media-url-unavailable"),
        ] {
            let player = PlayerService::with_runtime(
                Arc::new(crate::audio::TestAudioEngine::default()),
                Arc::new(RestrictedResolver(error)),
                Arc::new(crate::media::PassthroughMediaPreparer),
            );
            let mut track = song("membership-track", 10_000);
            track.availability = SongAvailability::EntitlementRequired {
                required_tier: "music-vip".to_owned(),
            };
            assert!(player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![track],
                    start_at_id: None,
                    shuffle: None
                })
                .await
                .is_err());
            let snapshot = player.snapshot().await;
            assert_eq!(snapshot.playback_error.unwrap().code, expected);
        }
    }

    #[tokio::test]
    async fn next_skips_a_track_whose_provider_became_unavailable() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(ProviderAwareResolver {
                calls: Arc::clone(&calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        let mut first = song("qq-first", 10_000);
        first.provider = Some(ProviderTrackReference {
            provider_id: "qqmusic".to_owned(),
            origin_provider_id: None,
            profile_id: yaqmc_provider_api::DEFAULT_PROFILE_ID.to_owned(),
            track_id: first.id.clone(),
            numeric_id: None,
            album_id: None,
            media_id: None,
        });
        let mut disabled = song("plugin-disabled", 10_000);
        disabled.provider = Some(ProviderTrackReference {
            provider_id: "plugin.disabled".to_owned(),
            origin_provider_id: None,
            profile_id: yaqmc_provider_api::DEFAULT_PROFILE_ID.to_owned(),
            track_id: disabled.id.clone(),
            numeric_id: None,
            album_id: None,
            media_id: None,
        });
        let mut last = song("qq-last", 10_000);
        last.provider = Some(ProviderTrackReference {
            provider_id: "qqmusic".to_owned(),
            origin_provider_id: None,
            profile_id: yaqmc_provider_api::DEFAULT_PROFILE_ID.to_owned(),
            track_id: last.id.clone(),
            numeric_id: None,
            album_id: None,
            media_id: None,
        });
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![first, disabled, last],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("first provider track plays");

        let advanced = player
            .next()
            .await
            .expect("available provider track is found");

        assert_eq!(advanced.current_index, Some(2));
        assert_eq!(advanced.queue[2].id, "qq-last");
        assert_eq!(advanced.playback_state, PlaybackState::Playing);
        assert!(advanced.playback_error.is_none());
        assert_eq!(
            *calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            vec!["qq-first", "plugin-disabled", "qq-last"]
        );
    }

    #[tokio::test]
    async fn explicit_play_reloads_a_failed_session_but_resumes_a_healthy_pause() {
        let resolver_calls = Arc::new(AtomicUsize::new(0));
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = PlayerService::with_runtime(
            engine.clone(),
            Arc::new(CountingResolver {
                calls: Arc::clone(&resolver_calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .unwrap();
        player.seek(4_200).await.unwrap();
        player.pause().await.unwrap();
        player.play().await.unwrap();
        assert_eq!(resolver_calls.load(Ordering::Acquire), 1);
        assert_eq!(engine.load_count(), 1);

        engine.force_snapshot(|state| {
            state.playing = false;
            state.paused = false;
            state.source_error = Some("license request rejected".to_owned());
        });
        let previous_generation = engine.snapshot().source_generation;
        let retried = player.play().await.unwrap();

        assert_eq!(resolver_calls.load(Ordering::Acquire), 2);
        assert_eq!(engine.load_count(), 2);
        assert!(engine.snapshot().source_generation > previous_generation);
        assert!(engine.snapshot().source_error.is_none());
        assert_eq!(retried.queue[retried.current_index.unwrap()].id, "one");
        assert_eq!(retried.position_ms, 4_200);
        assert_eq!(retried.playback_state, PlaybackState::Playing);
    }

    #[tokio::test]
    async fn reload_current_resolves_again_and_preserves_position_and_play_state() {
        let resolver_calls = Arc::new(AtomicUsize::new(0));
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = PlayerService::with_runtime(
            engine.clone(),
            Arc::new(CountingResolver {
                calls: Arc::clone(&resolver_calls),
            }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("initial source plays");
        player.seek(4_200).await.expect("seek succeeds");

        let reloaded = player.reload_current().await.expect("reload succeeds");

        assert_eq!(resolver_calls.load(Ordering::Acquire), 2);
        assert_eq!(reloaded.position_ms, 4_200);
        assert_eq!(reloaded.playback_state, PlaybackState::Playing);
        assert_eq!(engine.snapshot().position_ms, 4_200);

        player.pause().await.expect("pause succeeds");
        let paused = player
            .reload_current()
            .await
            .expect("paused reload succeeds");
        assert_eq!(resolver_calls.load(Ordering::Acquire), 3);
        assert_eq!(paused.position_ms, 4_200);
        assert_eq!(paused.playback_state, PlaybackState::Paused);
        assert!(engine.snapshot().paused);
    }

    #[tokio::test]
    async fn play_tracks_applies_shuffle_atomically_and_bulk_queue_append_preserves_order() {
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        let first = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 1_000), song("two", 1_000)],
                start_at_id: None,
                shuffle: Some(true),
            })
            .await
            .expect("shuffle playback starts");
        assert!(first.shuffle);
        assert_eq!(
            first
                .queue
                .iter()
                .map(|track| track.id.as_str())
                .collect::<Vec<_>>(),
            ["one", "two"]
        );

        let appended = player
            .add_tracks_to_queue(vec![song("three", 1_000), song("four", 1_000)])
            .await;
        assert_eq!(
            appended
                .queue
                .iter()
                .map(|track| track.id.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "three", "four"]
        );
        assert!(appended.shuffle);
    }

    #[tokio::test]
    async fn queue_entries_are_unique_for_duplicates_and_reorder_preserves_active_playback() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = PlayerService::with_runtime(
            engine.clone(),
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        let playing = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![
                    song("duplicate", 10_000),
                    song("middle", 10_000),
                    song("duplicate", 10_000),
                    song("last", 10_000),
                ],
                start_at_id: Some("middle".to_owned()),
                shuffle: None,
            })
            .await
            .expect("queue starts");
        player.seek(3_400).await.expect("position advances");
        let current_id = playing.current_queue_entry_id.expect("current identity");
        let duplicate_ids = playing
            .queue_entries
            .iter()
            .filter(|entry| entry.track.id == "duplicate")
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        assert_eq!(duplicate_ids.len(), 2);
        assert_ne!(duplicate_ids[0], duplicate_ids[1]);

        let mut events = player.subscribe();
        let reordered = player
            .reorder_queue_entry(&duplicate_ids[1], 0)
            .await
            .expect("identity reorder succeeds");

        assert_eq!(
            reordered.current_queue_entry_id.as_deref(),
            Some(current_id.as_str())
        );
        assert_eq!(reordered.current_index, Some(2));
        assert_eq!(reordered.position_ms, 3_400);
        assert!(engine.snapshot().playing);
        assert_eq!(engine.snapshot().position_ms, 3_400);
        assert_eq!(reordered.queue_entries[0].id, duplicate_ids[1]);
        let event = events
            .recv()
            .await
            .expect("SSE source receives queue event");
        assert_eq!(event.event_type, "queue.changed");
        assert_eq!(
            event.data["queueEntries"][0]["id"],
            serde_json::Value::String(duplicate_ids[1].clone())
        );
    }

    #[tokio::test]
    async fn reorder_moves_both_directions_and_rejects_unknown_identity() {
        let player = PlayerService::new();
        let initial = player
            .hydrate_queue(vec![
                song("a", 10_000),
                song("b", 10_000),
                song("c", 10_000),
            ])
            .await;
        let a = initial.queue_entries[0].id.clone();
        let c = initial.queue_entries[2].id.clone();

        let later = player
            .reorder_queue_entry(&a, 2)
            .await
            .expect("earlier moves later");
        assert_eq!(
            later
                .queue
                .iter()
                .map(|track| track.id.as_str())
                .collect::<Vec<_>>(),
            ["b", "c", "a"]
        );
        let earlier = player
            .reorder_queue_entry(&c, 0)
            .await
            .expect("later moves earlier");
        assert_eq!(
            earlier
                .queue
                .iter()
                .map(|track| track.id.as_str())
                .collect::<Vec<_>>(),
            ["c", "b", "a"]
        );
        assert!(matches!(
            player.reorder_queue_entry("missing-entry", 0).await,
            Err(PlayerError::QueueEntryNotFound(id)) if id == "missing-entry"
        ));
    }

    #[tokio::test]
    async fn shuffle_toggle_is_reversible_stable_and_next_becomes_canonical() {
        let player = PlayerService::new();
        let playing = player
            .play_tracks(PlayTracksRequest {
                tracks: ["a", "b", "c", "d", "e", "f"]
                    .into_iter()
                    .map(|id| song(id, 10_000))
                    .collect(),
                start_at_id: Some("b".to_owned()),
                shuffle: None,
            })
            .await
            .expect("ordered queue starts");
        player.seek(2_750).await.expect("position set");
        let current_id = playing.current_queue_entry_id.expect("current identity");

        let shuffled = player.toggle_shuffle().await;
        assert_eq!(shuffled.playback_order, PlaybackOrder::Shuffle);
        assert_eq!(
            shuffled.current_queue_entry_id.as_deref(),
            Some(current_id.as_str())
        );
        assert_eq!(shuffled.position_ms, 2_750);
        assert_eq!(shuffled.shuffle_traversal.first(), Some(&current_id));
        assert_eq!(shuffled.shuffle_traversal.len(), 6);
        assert_eq!(
            shuffled
                .shuffle_traversal
                .iter()
                .collect::<std::collections::HashSet<_>>(),
            shuffled
                .queue_entries
                .iter()
                .map(|entry| &entry.id)
                .collect::<std::collections::HashSet<_>>()
        );
        let stable_traversal = shuffled.shuffle_traversal.clone();
        assert_eq!(player.snapshot().await.shuffle_traversal, stable_traversal);

        let next = player.next().await.expect("shuffled next succeeds");
        let shuffled_next_id = next.current_queue_entry_id.clone().expect("next identity");
        assert_ne!(shuffled_next_id, current_id);
        let previous = player.previous().await.expect("history previous succeeds");
        assert_eq!(
            previous.current_queue_entry_id.as_deref(),
            Some(current_id.as_str())
        );
        let next_again = player.next().await.expect("history forward succeeds");
        assert_eq!(
            next_again.current_queue_entry_id.as_deref(),
            Some(shuffled_next_id.as_str())
        );

        let current_before_disable = player
            .previous()
            .await
            .expect("history returns to a canonical entry with a successor");
        assert_eq!(
            current_before_disable.current_queue_entry_id.as_deref(),
            Some(current_id.as_str())
        );

        player.seek(1_900).await.expect("position before disable");
        let sequential = player.toggle_shuffle().await;
        assert_eq!(sequential.playback_order, PlaybackOrder::Sequential);
        assert!(!sequential.shuffle);
        assert_eq!(sequential.position_ms, 1_900);
        assert_eq!(
            sequential.current_queue_entry_id.as_deref(),
            Some(current_id.as_str())
        );
        let canonical_index = sequential.current_index.expect("canonical position");
        let canonical_next = player.next().await.expect("sequential next succeeds");
        assert_eq!(canonical_next.current_index, Some(canonical_index + 1));
    }

    #[tokio::test]
    async fn previous_uses_preview_local_time_before_traversing_shuffle_history() {
        let player = PlayerService::new();
        let started = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("a", 120_000), song("b", 120_000), song("c", 120_000)],
                start_at_id: Some("a".to_owned()),
                shuffle: Some(true),
            })
            .await
            .expect("preview-like queue starts");
        let initial_id = started
            .current_queue_entry_id
            .expect("initial queue identity");
        let advanced = player.next().await.expect("shuffle advances");
        let advanced_id = advanced
            .current_queue_entry_id
            .clone()
            .expect("advanced queue identity");
        {
            let mut core = player.core.write().await;
            core.timeline_offset_ms = 60_000;
            core.position_ms = 61_500;
            core.playback_duration_ms = Some(90_000);
        }

        let previous = player
            .previous()
            .await
            .expect("preview-local position permits history traversal");

        assert_eq!(
            previous.current_queue_entry_id.as_deref(),
            Some(initial_id.as_str())
        );
        assert_ne!(
            previous.current_queue_entry_id.as_deref(),
            Some(advanced_id.as_str())
        );
    }

    #[tokio::test]
    async fn playback_order_and_repeat_modes_remain_independent() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![
                song("a", 10_000),
                song("b", 10_000),
                song("c", 10_000),
            ])
            .await;
        for order in [PlaybackOrder::Sequential, PlaybackOrder::Shuffle] {
            player.set_shuffle(order == PlaybackOrder::Shuffle).await;
            for repeat in [RepeatMode::Off, RepeatMode::All, RepeatMode::One] {
                let snapshot = player.set_repeat(repeat).await;
                assert_eq!(snapshot.playback_order, order);
                assert_eq!(snapshot.repeat, repeat);
                assert_eq!(snapshot.shuffle, order == PlaybackOrder::Shuffle);
            }
        }
    }

    #[tokio::test]
    async fn end_of_stream_respects_all_playback_order_and_repeat_combinations() {
        for order in [PlaybackOrder::Sequential, PlaybackOrder::Shuffle] {
            for repeat in [RepeatMode::Off, RepeatMode::All, RepeatMode::One] {
                let player = Arc::new(PlayerService::new());
                let initial = player
                    .play_tracks(PlayTracksRequest {
                        tracks: vec![song("a", 1_000), song("b", 1_000), song("c", 1_000)],
                        start_at_id: Some("a".to_owned()),
                        shuffle: Some(order == PlaybackOrder::Shuffle),
                    })
                    .await
                    .expect("matrix queue starts");
                if order == PlaybackOrder::Sequential {
                    let last_id = initial.queue_entries[2].id.clone();
                    player
                        .play_queue_entry(&last_id)
                        .await
                        .expect("sequential traversal reaches its end");
                } else {
                    while !player.snapshot().await.upcoming_queue_entry_ids.is_empty() {
                        player.next().await.expect("shuffle traversal advances");
                    }
                }
                player.set_repeat(repeat).await;
                let ending = player.snapshot().await;
                let ending_id = ending
                    .current_queue_entry_id
                    .clone()
                    .expect("ending entry identity");

                Arc::clone(&player).handle_end(ending.session_id).await;
                let after = player.snapshot().await;

                assert_eq!(after.playback_order, order);
                assert_eq!(after.repeat, repeat);
                match repeat {
                    RepeatMode::Off => {
                        assert_eq!(after.playback_state, PlaybackState::Ended);
                        assert_eq!(
                            after.current_queue_entry_id.as_deref(),
                            Some(ending_id.as_str())
                        );
                    }
                    RepeatMode::One => {
                        assert_eq!(after.playback_state, PlaybackState::Playing);
                        assert_eq!(
                            after.current_queue_entry_id.as_deref(),
                            Some(ending_id.as_str())
                        );
                        assert_eq!(after.position_ms, 0);
                    }
                    RepeatMode::All => {
                        assert_eq!(after.playback_state, PlaybackState::Playing);
                        assert_ne!(
                            after.current_queue_entry_id.as_deref(),
                            Some(ending_id.as_str())
                        );
                        assert_eq!(after.position_ms, 0);
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn persisted_shuffle_restores_entry_identity_traversal_and_history() {
        let source = PlayerService::new();
        source
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("a", 10_000), song("b", 10_000), song("c", 10_000)],
                start_at_id: Some("b".to_owned()),
                shuffle: Some(true),
            })
            .await
            .expect("shuffle queue starts");
        source.next().await.expect("history contains next entry");
        source
            .previous()
            .await
            .expect("history cursor moves backward");
        source.seek(2_300).await.expect("position persists");
        let persisted = source.snapshot().await;

        let restored = PlayerService::new().restore(persisted.clone()).await;

        assert_eq!(restored.queue_entries, persisted.queue_entries);
        assert_eq!(
            restored.current_queue_entry_id,
            persisted.current_queue_entry_id
        );
        assert_eq!(restored.playback_order, PlaybackOrder::Shuffle);
        assert_eq!(restored.shuffle_traversal, persisted.shuffle_traversal);
        assert_eq!(restored.shuffle_cursor, persisted.shuffle_cursor);
        assert_eq!(restored.playback_history, persisted.playback_history);
        assert_eq!(restored.history_cursor, persisted.history_cursor);
        assert_eq!(restored.position_ms, 2_300);
        assert_eq!(restored.playback_state, PlaybackState::Paused);
    }

    #[tokio::test]
    async fn shuffle_repeat_one_keeps_current_and_repeat_all_starts_a_new_cycle() {
        let player = PlayerService::new();
        let initial = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("a", 10_000), song("b", 10_000), song("c", 10_000)],
                start_at_id: Some("a".to_owned()),
                shuffle: Some(true),
            })
            .await
            .expect("shuffle queue starts");
        let active = initial
            .current_queue_entry_id
            .clone()
            .expect("active identity");
        player.set_repeat(RepeatMode::One).await;
        player
            .load_index(initial.current_index.expect("active index"), true, 0)
            .await
            .expect("repeat-one reloads active entry");
        assert_eq!(
            player.snapshot().await.current_queue_entry_id.as_deref(),
            Some(active.as_str())
        );

        player.set_repeat(RepeatMode::All).await;
        while !player.snapshot().await.upcoming_queue_entry_ids.is_empty() {
            player.next().await.expect("advance within traversal");
        }
        let before_cycle = player.snapshot().await;
        let after_cycle = player
            .next()
            .await
            .expect("repeat-all starts new traversal");
        assert_eq!(after_cycle.playback_order, PlaybackOrder::Shuffle);
        assert_ne!(
            after_cycle.current_queue_entry_id,
            before_cycle.current_queue_entry_id
        );
        assert_eq!(after_cycle.shuffle_traversal.len(), 3);
    }

    #[tokio::test]
    async fn primary_playback_mode_preserves_previous_order_around_repeat_one() {
        let player = PlayerService::new();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("a", 10_000), song("b", 10_000), song("c", 10_000)],
                start_at_id: Some("a".to_owned()),
                shuffle: Some(true),
            })
            .await
            .expect("shuffle queue starts");
        let shuffled = player
            .set_primary_playback_mode(PrimaryPlaybackMode::Shuffle)
            .await;
        assert_eq!(shuffled.primary_playback_mode, PrimaryPlaybackMode::Shuffle);
        assert_eq!(shuffled.playback_order, PlaybackOrder::Shuffle);
        assert_eq!(shuffled.repeat, RepeatMode::Off);
        let position = shuffled.position_ms;
        let current = shuffled.current_queue_entry_id.clone();

        let one = player
            .set_primary_playback_mode(PrimaryPlaybackMode::RepeatOne)
            .await;
        assert_eq!(one.primary_playback_mode, PrimaryPlaybackMode::RepeatOne);
        assert_eq!(one.playback_order, PlaybackOrder::Shuffle);
        assert_eq!(one.repeat, RepeatMode::One);
        assert_eq!(one.position_ms, position);
        assert_eq!(one.current_queue_entry_id, current);

        let restored = player
            .set_primary_playback_mode(PrimaryPlaybackMode::Shuffle)
            .await;
        assert_eq!(restored.primary_playback_mode, PrimaryPlaybackMode::Shuffle);
        assert_eq!(restored.playback_order, PlaybackOrder::Shuffle);
        assert_eq!(restored.repeat, RepeatMode::Off);
        assert_eq!(restored.current_queue_entry_id, current);

        let sequential = player
            .set_primary_playback_mode(PrimaryPlaybackMode::Sequential)
            .await;
        assert_eq!(
            sequential.primary_playback_mode,
            PrimaryPlaybackMode::Sequential
        );
        assert_eq!(sequential.playback_order, PlaybackOrder::Sequential);
        assert_eq!(sequential.repeat, RepeatMode::Off);
        let again = player
            .set_primary_playback_mode(PrimaryPlaybackMode::RepeatOne)
            .await;
        assert_eq!(again.playback_order, PlaybackOrder::Sequential);
        let back = player
            .set_primary_playback_mode(PrimaryPlaybackMode::Sequential)
            .await;
        assert_eq!(back.playback_order, PlaybackOrder::Sequential);
        assert_eq!(back.repeat, RepeatMode::Off);
    }

    #[tokio::test]
    async fn repeat_one_eos_keeps_identity_and_does_not_grow_shuffle_history() {
        let player = Arc::new(PlayerService::new());
        let initial = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("a", 1_000), song("b", 1_000), song("c", 1_000)],
                start_at_id: Some("a".to_owned()),
                shuffle: Some(true),
            })
            .await
            .expect("shuffle queue starts");
        player.set_repeat(RepeatMode::One).await;
        let active = initial
            .current_queue_entry_id
            .clone()
            .expect("active identity");
        let history_len = player.snapshot().await.playback_history.len();
        for _ in 0..3 {
            Arc::clone(&player)
                .handle_end(player.snapshot().await.session_id)
                .await;
            let after = player.snapshot().await;
            assert_eq!(
                after.current_queue_entry_id.as_deref(),
                Some(active.as_str())
            );
            assert_eq!(after.position_ms, 0);
            assert_eq!(after.playback_state, PlaybackState::Playing);
            assert_eq!(after.repeat, RepeatMode::One);
            assert_eq!(after.playback_order, PlaybackOrder::Shuffle);
            assert_eq!(after.queue_entries.len(), 3);
            assert_eq!(after.playback_history.len(), history_len);
        }
        let next = player.next().await.expect("explicit next leaves the track");
        assert_ne!(
            next.current_queue_entry_id.as_deref(),
            Some(active.as_str())
        );
        assert_eq!(next.repeat, RepeatMode::One);
        assert_eq!(next.primary_playback_mode, PrimaryPlaybackMode::RepeatOne);
    }

    #[tokio::test]
    async fn play_next_replaces_stale_forward_history_while_shuffle_is_active() {
        let player = PlayerService::new();
        let initial = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![
                    song("a", 10_000),
                    song("b", 10_000),
                    song("c", 10_000),
                    song("d", 10_000),
                ],
                start_at_id: Some("a".to_owned()),
                shuffle: Some(true),
            })
            .await
            .expect("shuffle queue starts");
        let first_next = player.next().await.expect("shuffle advances");
        player
            .previous()
            .await
            .expect("shuffle history moves backward");
        let chosen = initial
            .queue_entries
            .iter()
            .find(|entry| {
                Some(entry.id.as_str()) != initial.current_queue_entry_id.as_deref()
                    && Some(entry.id.as_str()) != first_next.current_queue_entry_id.as_deref()
            })
            .expect("a third entry exists")
            .id
            .clone();

        let scheduled = player
            .play_next_queue_entry(&chosen)
            .await
            .expect("play next is scheduled");
        assert_eq!(scheduled.upcoming_queue_entry_ids.first(), Some(&chosen));
        let next = player.next().await.expect("scheduled item plays next");
        assert_eq!(
            next.current_queue_entry_id.as_deref(),
            Some(chosen.as_str())
        );
    }

    #[tokio::test]
    async fn actual_engine_end_event_advances_the_authoritative_queue() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = Arc::new(PlayerService::with_runtime(
            engine.clone(),
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 1_000), song("two", 1_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.set_lyrics(Some(lyric_document())).await;
        engine.finish();
        tokio::time::sleep(Duration::from_millis(180)).await;
        let snapshot = player.snapshot().await;
        assert_eq!(snapshot.current_index, Some(1));
        assert_eq!(snapshot.playback_state, PlaybackState::Playing);
        assert!(player.lyrics().await.is_none());
        assert_eq!(
            player.current_lyric_state().await.song_id.as_deref(),
            Some("two")
        );
        assert!(player.current_lyric_state().await.line_index.is_none());
        player.stop_clock();
    }

    fn test_runtime_player(engine: Arc<crate::audio::TestAudioEngine>) -> Arc<PlayerService> {
        Arc::new(PlayerService::with_runtime(
            engine,
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ))
    }

    fn live_clock_player() -> (Arc<PlayerService>, Arc<crate::audio::TestAudioEngine>) {
        let engine = Arc::new(crate::audio::TestAudioEngine::with_live_clock());
        let player = test_runtime_player(Arc::clone(&engine));
        player.start_clock();
        (player, engine)
    }

    async fn assert_stale_clock_snapshot_does_not_revive(target: PlaybackState) {
        let engine = Arc::new(SnapshotBarrierAudioEngine::new());
        let player = Arc::new(PlayerService::with_runtime(
            Arc::clone(&engine) as Arc<dyn AudioEngine>,
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("stale-clock", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");

        engine.arm_stale_snapshot();
        let _release_guard = SnapshotReleaseGuard(&engine);
        player.start_clock();
        let _clock_guard = ClockStopGuard(&player);
        engine.wait_stale_snapshot();

        match target {
            PlaybackState::Paused => player.pause().await.expect("pause"),
            PlaybackState::Stopped => player.stop().await.expect("stop"),
            _ => panic!("test only covers terminal user commands"),
        };
        assert_eq!(player.snapshot().await.playback_state, target);

        engine.arm_next_snapshot();
        engine.release_stale_snapshot();
        player.wake_clock();
        engine.wait_next_snapshot();

        assert_eq!(player.snapshot().await.playback_state, target);
        assert!(!player.lyric_surface_projection().await.is_playing);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stale_clock_snapshot_cannot_revive_pause() {
        assert_stale_clock_snapshot_does_not_revive(PlaybackState::Paused).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stale_clock_snapshot_cannot_revive_stop() {
        assert_stale_clock_snapshot_does_not_revive(PlaybackState::Stopped).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn matching_buffering_state_recovers_to_playing() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = Arc::new(PlayerService::with_runtime(
            Arc::clone(&engine) as Arc<dyn AudioEngine>,
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));
        let signal = Arc::new(PlaybackStateSignal::new());
        player.set_event_observer(signal.clone());
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("buffering-recovery", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.start_clock();
        let _clock_guard = ClockStopGuard(&player);

        let before_buffering = signal.mark();
        engine.force_snapshot(|snapshot| {
            snapshot.buffering = true;
            snapshot.playing = true;
            snapshot.paused = false;
        });
        player.wake_clock();
        signal.wait_for_state_after("buffering", before_buffering);
        assert_eq!(
            player.snapshot().await.playback_state,
            PlaybackState::Buffering
        );

        let before_playing = signal.mark();
        engine.force_snapshot(|snapshot| {
            snapshot.buffering = false;
            snapshot.playing = true;
            snapshot.paused = false;
        });
        player.wake_clock();
        signal.wait_for_state_after("playing", before_playing);
        assert_eq!(
            player.snapshot().await.playback_state,
            PlaybackState::Playing
        );
        player.stop_clock();
    }

    fn qq_song(id: &str, duration_ms: u64) -> Song {
        let mut track = song(id, duration_ms);
        track.provider = Some(ProviderTrackReference {
            provider_id: "qqmusic".to_owned(),
            origin_provider_id: None,
            profile_id: yaqmc_provider_api::DEFAULT_PROFILE_ID.to_owned(),
            track_id: id.to_owned(),
            numeric_id: None,
            album_id: None,
            media_id: None,
        });
        track
    }

    struct QqLocalResolver;

    #[async_trait]
    impl PlaybackSourceResolver for QqLocalResolver {
        async fn resolve(
            &self,
            track: &Song,
        ) -> Result<crate::media::ResolvedPlaybackSource, PlaybackSourceError> {
            assert_eq!(
                track
                    .provider
                    .as_ref()
                    .map(|provider| provider.provider_id.as_str()),
                Some("qqmusic"),
                "QQ resolver must see a qqmusic provider reference"
            );
            crate::media::TestPlaybackSourceResolver
                .resolve(track)
                .await
        }
    }

    async fn wait_player_until(
        player: &PlayerService,
        timeout: Duration,
        predicate: impl Fn(&PlayerSnapshot) -> bool,
    ) -> PlayerSnapshot {
        let deadline = Instant::now() + timeout;
        loop {
            let snapshot = player.snapshot().await;
            if predicate(&snapshot) || Instant::now() >= deadline {
                return snapshot;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }

    async fn assert_playing_clock_advances(player: &PlayerService, label: &str) -> PlayerSnapshot {
        let first = wait_player_until(player, Duration::from_millis(800), |snapshot| {
            snapshot.is_playing && snapshot.playback_state != PlaybackState::Buffering
        })
        .await;
        assert!(
            first.is_playing,
            "{label} should be playing: state={:?} pos={}",
            first.playback_state, first.position_ms
        );
        assert_ne!(
            first.playback_state,
            PlaybackState::Buffering,
            "{label} is intentionally stalled; clock advance is not required"
        );
        let start = first.position_ms;
        let mut last = start;
        let mut unchanged_ticks = 0_u32;
        let deadline = Instant::now() + Duration::from_millis(900);
        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let snapshot = player.snapshot().await;
            assert!(
                snapshot.is_playing,
                "{label} stopped while waiting for the playhead: state={:?} pos={}",
                snapshot.playback_state, snapshot.position_ms
            );
            if snapshot.playback_state == PlaybackState::Buffering {
                unchanged_ticks = 0;
                last = snapshot.position_ms;
                continue;
            }
            if snapshot.position_ms.abs_diff(last) <= 15 {
                unchanged_ticks += 1;
            } else {
                unchanged_ticks = 0;
                last = snapshot.position_ms;
            }
            assert!(
                unchanged_ticks < 5,
                "{label}: isPlaying=true but positionMs stayed at {last} for {unchanged_ticks} clock intervals (start {start})"
            );
            if last >= start.saturating_add(120) {
                return snapshot;
            }
        }
        panic!("{label}: isPlaying=true but positionMs did not advance from {start} (last {last})");
    }

    #[tokio::test]
    async fn sleep_timer_finishes_before_repeating_or_advancing() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 1_000), song("two", 1_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .unwrap();
        player.set_repeat(RepeatMode::One).await;
        player.core.write().await.sleep_timer = Some((Instant::now(), true));
        player.start_clock();
        engine.finish();
        tokio::time::timeout(Duration::from_secs(3), async {
            while player.snapshot().await.playback_state != PlaybackState::Ended {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("timer consumed EOS");
        assert_eq!(player.snapshot().await.current_index, Some(0));
        assert!(player.sleep_timer().await.is_none());
        player.stop_clock();
    }

    #[tokio::test]
    async fn clock_end_of_stream_honors_repeat_one_all_and_off() {
        for repeat in [RepeatMode::Off, RepeatMode::All, RepeatMode::One] {
            let engine = Arc::new(crate::audio::TestAudioEngine::default());
            let player = test_runtime_player(Arc::clone(&engine));
            player.start_clock();
            player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![song("one", 1_000), song("two", 1_000)],
                    start_at_id: None,
                    shuffle: None,
                })
                .await
                .expect("playback starts");
            player.set_repeat(repeat).await;
            if repeat == RepeatMode::Off {
                player
                    .play_from_queue(1)
                    .await
                    .expect("no-repeat EOS is observed on the last track");
            }
            engine.finish();
            tokio::time::sleep(Duration::from_millis(220)).await;
            let after = player.snapshot().await;
            match repeat {
                RepeatMode::Off => {
                    assert_eq!(after.playback_state, PlaybackState::Ended);
                    assert_eq!(after.current_index, Some(1));
                }
                RepeatMode::One => {
                    assert_eq!(after.playback_state, PlaybackState::Playing);
                    assert_eq!(after.current_index, Some(0));
                    assert_eq!(after.position_ms, 0);
                }
                RepeatMode::All => {
                    assert_eq!(after.playback_state, PlaybackState::Playing);
                    assert_eq!(after.current_index, Some(1));
                    assert_eq!(after.position_ms, 0);
                }
            }
            player.stop_clock();
        }
    }

    #[tokio::test]
    async fn clock_idle_at_timeline_end_without_ended_flag_still_repeats_one() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 1_000), song("two", 1_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.set_repeat(RepeatMode::One).await;
        engine.force_snapshot(|snapshot| {
            snapshot.playing = false;
            snapshot.paused = false;
            snapshot.ended = false;
            snapshot.buffering = false;
            snapshot.position_ms = snapshot.duration_ms.unwrap_or(1_000);
        });
        tokio::time::sleep(Duration::from_millis(220)).await;
        let after = player.snapshot().await;
        assert_eq!(after.playback_state, PlaybackState::Playing);
        assert_eq!(after.current_index, Some(0));
        assert_eq!(after.position_ms, 0);
        player.stop_clock();
    }

    #[tokio::test]
    async fn clock_playing_flag_stuck_at_timeline_end_still_repeats_one() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 1_000), song("two", 1_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.set_repeat(RepeatMode::One).await;
        // Rodio progressive streams keep Player::empty() false, so playing stays true.
        engine.force_snapshot(|snapshot| {
            snapshot.playing = true;
            snapshot.paused = false;
            snapshot.ended = false;
            snapshot.buffering = false;
            snapshot.position_ms = snapshot.duration_ms.unwrap_or(1_000);
        });
        tokio::time::sleep(Duration::from_millis(220)).await;
        let after = player.snapshot().await;
        assert_eq!(after.playback_state, PlaybackState::Playing);
        assert_eq!(after.current_index, Some(0));
        assert_eq!(after.position_ms, 0);
        player.stop_clock();
    }

    #[tokio::test]
    async fn clock_stalled_exhausted_preview_still_repeats_one() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 5_000), song("two", 5_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.set_repeat(RepeatMode::One).await;
        engine.force_snapshot(|snapshot| {
            snapshot.playing = true;
            snapshot.paused = false;
            snapshot.ended = false;
            snapshot.buffering = false;
            snapshot.position_ms = 840;
            snapshot.duration_ms = Some(5_000);
            snapshot.progressive_downloaded_bytes = Some(960_887);
            snapshot.progressive_total_bytes = Some(960_887);
        });
        tokio::time::sleep(Duration::from_millis(STALL_EOS_MS + 220)).await;
        let after = player.snapshot().await;
        assert_eq!(after.playback_state, PlaybackState::Playing);
        assert_eq!(after.current_index, Some(0));
        assert_eq!(after.position_ms, 0);
        player.stop_clock();
    }

    #[tokio::test]
    async fn clock_mid_track_stall_does_not_advance() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 90_000), song("two", 90_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        engine.force_snapshot(|snapshot| {
            snapshot.playing = true;
            snapshot.paused = false;
            snapshot.ended = false;
            snapshot.buffering = false;
            snapshot.position_ms = 42_000;
            snapshot.duration_ms = Some(90_000);
        });
        tokio::time::sleep(Duration::from_millis(STALL_EOS_MS + 220)).await;
        let after = player.snapshot().await;
        assert_eq!(after.current_index, Some(0));
        assert!(after.position_ms.abs_diff(42_000) <= 200);
        assert_ne!(after.position_ms, 0);
        player.stop_clock();
    }

    #[tokio::test]
    async fn playing_clock_must_advance_unless_intentionally_stalled() {
        let (player, engine) = live_clock_player();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        assert_playing_clock_advances(&player, "fixture play from idle").await;

        engine.force_snapshot(|snapshot| {
            snapshot.playing = true;
            snapshot.paused = false;
            snapshot.ended = false;
            snapshot.buffering = true;
        });
        let stalled = player.snapshot().await;
        let frozen = stalled.position_ms;
        tokio::time::sleep(Duration::from_millis(280)).await;
        let still = player.snapshot().await;
        assert!(
            still.playback_state == PlaybackState::Buffering || !still.is_playing,
            "buffering must not look like a running playhead: {still:?}"
        );
        assert!(
            still.position_ms.abs_diff(frozen) <= 80,
            "intentional stall may keep positionMs unchanged"
        );
        player.stop_clock();
    }

    #[tokio::test]
    async fn live_clock_pause_resume_seek_next_previous_and_repeat_eos() {
        let (player, _engine) = live_clock_player();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 12_000), song("two", 12_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        assert_playing_clock_advances(&player, "play from idle").await;

        player.pause().await.expect("pause");
        let paused = wait_player_until(&player, Duration::from_millis(400), |snapshot| {
            !snapshot.is_playing
        })
        .await;
        assert!(!paused.is_playing);
        let paused_at = paused.position_ms;
        tokio::time::sleep(Duration::from_millis(280)).await;
        let still_paused = player.snapshot().await;
        assert!(!still_paused.is_playing);
        assert!(
            still_paused.position_ms.abs_diff(paused_at) <= 80,
            "pause must stop the playhead: {paused_at} -> {}",
            still_paused.position_ms
        );

        player.play().await.expect("resume");
        let resumed = assert_playing_clock_advances(&player, "resume").await;
        assert!(
            resumed.position_ms + 80 >= paused_at,
            "resume must continue from the paused position: paused={paused_at} resumed={}",
            resumed.position_ms
        );

        player.seek(1_600).await.expect("seek while playing");
        let after_seek = wait_player_until(&player, Duration::from_millis(800), |snapshot| {
            snapshot.is_playing && snapshot.position_ms >= 1_680
        })
        .await;
        assert!(
            after_seek.is_playing && after_seek.position_ms >= 1_500,
            "seek should continue from the target: {}",
            after_seek.position_ms
        );
        assert_playing_clock_advances(&player, "seek while playing").await;

        player.next().await.expect("next");
        let next = wait_player_until(&player, Duration::from_millis(800), |snapshot| {
            snapshot.current_index == Some(1) && snapshot.is_playing
        })
        .await;
        assert_eq!(next.current_index, Some(1));
        assert!(next.position_ms < 400, "next should start near zero");
        assert_playing_clock_advances(&player, "next").await;

        player.previous().await.expect("previous");
        let previous = wait_player_until(&player, Duration::from_millis(800), |snapshot| {
            snapshot.current_index == Some(0) && snapshot.is_playing
        })
        .await;
        assert_eq!(previous.current_index, Some(0));
        assert_playing_clock_advances(&player, "previous").await;
        player.stop_clock();
    }

    #[tokio::test]
    async fn live_clock_repeat_one_eos_replays_from_zero() {
        let (player, engine) = live_clock_player();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 12_000), song("two", 12_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.set_repeat(RepeatMode::One).await;
        assert_playing_clock_advances(&player, "Repeat One before EOS").await;
        engine.finish();
        let replayed = wait_player_until(&player, Duration::from_millis(800), |snapshot| {
            snapshot.current_index == Some(0) && snapshot.is_playing && snapshot.position_ms < 80
        })
        .await;
        assert_eq!(replayed.current_index, Some(0));
        assert_eq!(replayed.playback_state, PlaybackState::Playing);
        assert_playing_clock_advances(&player, "Repeat One EOS").await;
        player.stop_clock();
    }

    #[tokio::test]
    async fn live_clock_repeat_all_eos_advances_to_next_track() {
        let (player, engine) = live_clock_player();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 400), song("two", 12_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.set_repeat(RepeatMode::All).await;
        engine.finish();
        let next = wait_player_until(&player, Duration::from_millis(800), |snapshot| {
            snapshot.current_index == Some(1) && snapshot.is_playing
        })
        .await;
        assert_eq!(next.current_index, Some(1));
        assert_playing_clock_advances(&player, "Repeat All EOS").await;
        player.stop_clock();
    }

    #[tokio::test]
    async fn live_clock_repeat_off_eos_stops() {
        let (player, engine) = live_clock_player();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 400), song("two", 400)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.set_repeat(RepeatMode::Off).await;
        player
            .play_from_queue(1)
            .await
            .expect("no-repeat EOS is observed on the last track");
        engine.finish();
        let ended = wait_player_until(&player, Duration::from_millis(800), |snapshot| {
            snapshot.playback_state == PlaybackState::Ended
        })
        .await;
        assert_eq!(ended.playback_state, PlaybackState::Ended);
        assert_eq!(ended.current_index, Some(1));
        assert!(!ended.is_playing);
        player.stop_clock();
    }

    #[tokio::test]
    async fn live_clock_qq_provider_path_advances() {
        let engine = Arc::new(crate::audio::TestAudioEngine::with_live_clock());
        let player = Arc::new(PlayerService::with_runtime(
            engine,
            Arc::new(QqLocalResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![qq_song("qq-one", 10_000), qq_song("qq-two", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("QQ-tagged playback starts");
        assert_playing_clock_advances(&player, "QQ provider play").await;
        player.next().await.expect("QQ next");
        let next = wait_player_until(&player, Duration::from_millis(800), |snapshot| {
            snapshot.current_index == Some(1) && snapshot.is_playing
        })
        .await;
        assert_eq!(next.current_index, Some(1));
        assert_playing_clock_advances(&player, "QQ provider next").await;
        player.stop_clock();
    }

    #[tokio::test]
    async fn seek_after_silent_end_reloads_without_waiting_for_ended_state() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 5_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        let loads = engine.load_count();
        engine.force_snapshot(|snapshot| {
            snapshot.playing = false;
            snapshot.paused = false;
            snapshot.ended = false;
            snapshot.buffering = false;
            snapshot.position_ms = snapshot.duration_ms.unwrap_or(5_000);
        });
        let after = player.seek(400).await.expect("post-EOS seek reloads");
        assert!(engine.load_count() > loads);
        assert_eq!(after.position_ms, 400);
        assert_ne!(after.playback_state, PlaybackState::Ended);
    }

    #[tokio::test]
    async fn seek_after_playing_flag_stuck_at_end_reloads() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 5_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        let loads = engine.load_count();
        engine.force_snapshot(|snapshot| {
            snapshot.playing = true;
            snapshot.paused = false;
            snapshot.ended = false;
            snapshot.buffering = false;
            snapshot.position_ms = snapshot.duration_ms.unwrap_or(5_000);
        });
        let after = player.seek(400).await.expect("post-EOS seek reloads");
        assert!(engine.load_count() > loads);
        assert_eq!(after.position_ms, 400);
        assert_ne!(after.playback_state, PlaybackState::Ended);
    }

    #[tokio::test]
    async fn seek_after_end_of_stream_reloads_and_does_not_snap_back_to_the_end() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 5_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        engine.finish();
        tokio::time::sleep(Duration::from_millis(220)).await;
        assert_eq!(player.snapshot().await.playback_state, PlaybackState::Ended);
        player.seek(800).await.expect("seek after EOS");
        tokio::time::sleep(Duration::from_millis(220)).await;
        let after = player.snapshot().await;
        assert!(after.position_ms.abs_diff(800) <= 80);
        assert_ne!(
            after.position_ms,
            after.playback_duration_ms.unwrap_or(5_000)
        );
        player.stop_clock();
    }

    #[tokio::test]
    async fn stale_eos_cannot_overwrite_a_newer_seek() {
        let player = Arc::new(PlayerService::new());
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 10_000), song("two", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("track A starts");
        let session_a = player.snapshot().await.session_id;
        player.play_from_queue(1).await.expect("track B starts");
        player.seek(2_500).await.expect("newer seek");
        let before = player.snapshot().await;
        Arc::clone(&player).handle_end(session_a).await;
        let after = player.snapshot().await;
        assert_eq!(after.session_id, before.session_id);
        assert_eq!(after.current_index, Some(1));
        assert_eq!(after.position_ms, 2_500);
        assert_eq!(after.last_seek_revision, before.last_seek_revision);
    }

    #[tokio::test]
    async fn published_snapshots_keep_seek_revision_and_sample_timestamp() {
        let player = Arc::new(PlayerService::new());
        let mut events = player.subscribe();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.seek(1_200).await.expect("seek");
        let snapshot = player.snapshot().await;
        assert!(snapshot.last_seek_revision > 0);
        assert!(snapshot.sampled_at_ms > 1_000_000_000_000);
        assert_eq!(snapshot.position_ms, 1_200);
        let mut saw_stamped_seek = false;
        while let Ok(event) = events.try_recv() {
            if event.event_type == "player.seeked" {
                let revision = event.data["lastSeekRevision"].as_u64().unwrap_or(0);
                let sampled = event.data["sampledAtMs"].as_u64().unwrap_or(0);
                saw_stamped_seek = revision > 0 && sampled > 1_000_000_000_000;
            }
        }
        assert!(saw_stamped_seek);
    }

    #[tokio::test]
    async fn late_lyrics_for_the_previous_track_cannot_replace_the_current_document() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play_from_queue(1).await.expect("second track loads");

        player.set_lyrics(Some(lyric_document())).await;

        assert!(player.lyrics().await.is_none());
        assert_eq!(
            player.current_lyric_state().await.song_id.as_deref(),
            Some("two")
        );
    }

    #[tokio::test]
    async fn expired_media_url_is_resolved_again_once_then_played() {
        let resolver_calls = Arc::new(AtomicUsize::new(0));
        let preparer_calls = Arc::new(AtomicUsize::new(0));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(CountingResolver {
                calls: Arc::clone(&resolver_calls),
            }),
            Arc::new(ExpireOncePreparer {
                calls: Arc::clone(&preparer_calls),
            }),
        );
        let snapshot = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("one", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("bounded refresh succeeds");
        assert_eq!(snapshot.playback_state, PlaybackState::Playing);
        assert_eq!(resolver_calls.load(Ordering::Acquire), 2);
        assert_eq!(preparer_calls.load(Ordering::Acquire), 2);
    }

    #[tokio::test]
    async fn automatic_hires_url_rejection_falls_back_to_lossless_after_one_refresh() {
        let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
            AudioQualityPreference::Automatic,
            Some(AudioQuality::Lossless),
            PlaybackSourceError::UrlExpired,
            false,
        );
        let mut track = song("hires-cdn-rejected", 10_000);
        track.quality = AudioQuality::HiRes;
        let snapshot = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![track],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("automatic recovers with lossless");

        assert_eq!(snapshot.playback_state, PlaybackState::Playing);
        assert!(snapshot.playback_error.is_none());
        let selection = snapshot.source_selection.expect("actual selection");
        assert_eq!(
            selection.requested_quality,
            AudioQualityPreference::Automatic
        );
        assert_eq!(selection.resolved_quality, AudioQuality::Lossless);
        assert_eq!(
            selection.fallback_reason,
            Some(PlaybackFallbackReason::SourceUnavailable)
        );
        let expected = vec![
            AudioQuality::HiRes,
            AudioQuality::HiRes,
            AudioQuality::Lossless,
        ];
        assert_eq!(*resolver_calls.lock().unwrap(), expected);
        assert_eq!(*preparer_calls.lock().unwrap(), expected);
    }

    #[tokio::test]
    async fn automatic_unavailable_quality_recovery_descends_once_per_quality_and_stops() {
        for playable in [Some(AudioQuality::Standard), None] {
            let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
                AudioQualityPreference::Automatic,
                playable,
                PlaybackSourceError::UrlExpired,
                false,
            );
            let mut track = song("unavailable-ladder", 10_000);
            track.quality = AudioQuality::Master;
            let result = player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![track],
                    start_at_id: None,
                    shuffle: None,
                })
                .await;
            assert_eq!(result.is_ok(), playable.is_some());
            let snapshot = player.snapshot().await;
            if playable.is_some() {
                assert_eq!(snapshot.playback_state, PlaybackState::Playing);
                assert_eq!(
                    snapshot.source_selection.unwrap().resolved_quality,
                    AudioQuality::Standard
                );
            } else {
                assert_eq!(snapshot.playback_error.unwrap().code, "media-url-expired");
            }
            let expected = vec![
                AudioQuality::Master,
                AudioQuality::Master,
                AudioQuality::HiRes,
                AudioQuality::Lossless,
                AudioQuality::High,
                AudioQuality::Standard,
            ];
            assert_eq!(*resolver_calls.lock().unwrap(), expected);
            assert_eq!(*preparer_calls.lock().unwrap(), expected);
        }
    }

    #[tokio::test]
    async fn explicit_hires_url_rejection_falls_back_to_lossless() {
        let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
            AudioQualityPreference::HiRes,
            Some(AudioQuality::Lossless),
            PlaybackSourceError::UrlExpired,
            false,
        );
        let mut track = song("explicit-hires", 10_000);
        track.quality = AudioQuality::HiRes;
        let snapshot = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![track],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("explicit Hi-Res recovers with Lossless");

        assert_eq!(snapshot.playback_state, PlaybackState::Playing);
        let selection = snapshot.source_selection.expect("actual selection");
        assert_eq!(selection.requested_quality, AudioQualityPreference::HiRes);
        assert_eq!(selection.resolved_quality, AudioQuality::Lossless);
        assert_eq!(
            selection.fallback_reason,
            Some(PlaybackFallbackReason::SourceUnavailable)
        );
        let expected = vec![
            AudioQuality::HiRes,
            AudioQuality::HiRes,
            AudioQuality::Lossless,
        ];
        assert_eq!(*resolver_calls.lock().unwrap(), expected);
        assert_eq!(*preparer_calls.lock().unwrap(), expected);
    }

    #[tokio::test]
    async fn automatic_media_network_failure_descends_to_high_quality_and_stops_when_offline() {
        for playable in [Some(AudioQuality::High), None] {
            let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
                AudioQualityPreference::Automatic,
                playable,
                PlaybackSourceError::Network,
                false,
            );
            let mut track = song("quality-specific-network-error", 10_000);
            track.quality = AudioQuality::HiRes;
            let result = player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![track],
                    start_at_id: None,
                    shuffle: None,
                })
                .await;
            assert_eq!(result.is_ok(), playable.is_some());
            let snapshot = player.snapshot().await;
            if playable.is_some() {
                let selection = snapshot.source_selection.unwrap();
                assert_eq!(selection.resolved_quality, AudioQuality::High);
                assert_eq!(
                    selection.requested_quality,
                    AudioQualityPreference::Automatic
                );
                assert_eq!(
                    selection.fallback_reason,
                    Some(PlaybackFallbackReason::SourceUnavailable)
                );
            } else {
                assert_eq!(snapshot.playback_error.unwrap().code, "network-failure");
            }
            let mut expected = vec![
                AudioQuality::HiRes,
                AudioQuality::Lossless,
                AudioQuality::High,
            ];
            if playable.is_none() {
                expected.push(AudioQuality::Standard);
            }
            assert_eq!(*resolver_calls.lock().unwrap(), expected);
            assert_eq!(*preparer_calls.lock().unwrap(), expected);
        }
    }

    #[tokio::test]
    async fn explicit_quality_network_failure_falls_back_to_high() {
        let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
            AudioQualityPreference::HiRes,
            Some(AudioQuality::High),
            PlaybackSourceError::Network,
            false,
        );
        let mut track = song("explicit-quality-network-error", 10_000);
        track.quality = AudioQuality::HiRes;
        let snapshot = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![track],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("explicit Hi-Res recovers from a quality-specific network failure");

        assert_eq!(snapshot.playback_state, PlaybackState::Playing);
        let selection = snapshot.source_selection.expect("actual selection");
        assert_eq!(selection.requested_quality, AudioQualityPreference::HiRes);
        assert_eq!(selection.resolved_quality, AudioQuality::High);
        assert_eq!(
            selection.fallback_reason,
            Some(PlaybackFallbackReason::SourceUnavailable)
        );
        let expected = vec![
            AudioQuality::HiRes,
            AudioQuality::Lossless,
            AudioQuality::High,
        ];
        assert_eq!(*resolver_calls.lock().unwrap(), expected);
        assert_eq!(*preparer_calls.lock().unwrap(), expected);
    }

    #[tokio::test]
    async fn automatic_unavailable_quality_recovery_does_not_mask_other_errors() {
        for error in [
            PlaybackSourceError::AuthenticationExpired,
            PlaybackSourceError::Cancelled,
            PlaybackSourceError::CacheFailure,
        ] {
            let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
                AudioQualityPreference::Automatic,
                Some(AudioQuality::Lossless),
                error,
                false,
            );
            let mut track = song("other-source-error", 10_000);
            track.quality = AudioQuality::HiRes;
            let _ = player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![track],
                    start_at_id: None,
                    shuffle: None,
                })
                .await;
            assert!(!player.snapshot().await.is_playing);
            assert_eq!(*resolver_calls.lock().unwrap(), vec![AudioQuality::HiRes]);
            assert_eq!(*preparer_calls.lock().unwrap(), vec![AudioQuality::HiRes]);
        }
    }

    #[tokio::test]
    async fn automatic_unavailable_quality_recovery_rejects_a_non_descending_provider() {
        let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
            AudioQualityPreference::Automatic,
            None,
            PlaybackSourceError::UrlExpired,
            true,
        );
        let mut track = song("repeated-hires", 10_000);
        track.quality = AudioQuality::HiRes;
        assert!(player
            .play_tracks(PlayTracksRequest {
                tracks: vec![track],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .is_err());
        assert_eq!(
            *resolver_calls.lock().unwrap(),
            vec![AudioQuality::HiRes; 3]
        );
        assert_eq!(
            *preparer_calls.lock().unwrap(),
            vec![AudioQuality::HiRes; 2]
        );
    }

    #[tokio::test]
    async fn cancelled_source_does_not_refresh_or_try_lower_quality() {
        let resolver_calls = Arc::new(Mutex::new(Vec::new()));
        let player = PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(UnavailableFallbackResolver {
                requested: AudioQualityPreference::Automatic,
                calls: Arc::clone(&resolver_calls),
                repeat_quality: false,
            }),
            Arc::new(CancelExpiredPreparer),
        );
        let mut track = song("cancelled-expired-source", 10_000);
        track.quality = AudioQuality::HiRes;
        let _ = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![track],
                start_at_id: None,
                shuffle: None,
            })
            .await;
        let snapshot = player.snapshot().await;
        assert!(!snapshot.is_playing);
        assert!(snapshot.playback_error.is_none());
        assert_eq!(*resolver_calls.lock().unwrap(), vec![AudioQuality::HiRes]);
    }

    #[tokio::test]
    async fn unavailable_quality_recovery_cannot_restore_a_previous_track() {
        let (player, resolver_calls, preparer_calls) = unavailable_quality_runtime(
            AudioQualityPreference::Automatic,
            Some(AudioQuality::Standard),
            PlaybackSourceError::UrlExpired,
            false,
        );
        let player = Arc::new(player);
        let loading_player = Arc::clone(&player);
        let mut slow = song("slow-fallback", 10_000);
        slow.quality = AudioQuality::HiRes;
        let loading = tokio::spawn(async move {
            loading_player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![slow],
                    start_at_id: None,
                    shuffle: None,
                })
                .await
        });
        tokio::time::timeout(Duration::from_secs(1), async {
            while !resolver_calls
                .lock()
                .unwrap()
                .contains(&AudioQuality::Lossless)
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("fallback starts");
        let mut next = song("next-track", 10_000);
        next.quality = AudioQuality::Standard;
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![next],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("new track plays");
        loading.await.unwrap().expect("stale fallback is discarded");
        let snapshot = player.snapshot().await;
        assert_eq!(
            snapshot.queue[snapshot.current_index.unwrap()].id,
            "next-track"
        );
        assert!(snapshot.is_playing);
        assert_eq!(
            *preparer_calls.lock().unwrap(),
            vec![
                AudioQuality::HiRes,
                AudioQuality::HiRes,
                AudioQuality::Standard
            ]
        );
    }

    #[tokio::test]
    async fn account_epoch_cancellation_stops_audio_and_clears_sanitized_selection() {
        let clock = Arc::new(PlaybackEpochClock::default());
        let epoch = PlaybackEpoch::new(23, "test-account-23");
        clock.replace(Some(epoch.clone()));
        let cancellation = CancellationToken::new();
        let guard = PlaybackEpochGuard::account_bound(epoch, cancellation.clone(), clock);
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = PlayerService::with_runtime(
            engine.clone(),
            Arc::new(GuardedResolver { guard }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );

        let playing = player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("guarded", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("current account source plays");
        assert!(playing.source_selection.is_some());
        let serialized = serde_json::to_string(&playing).expect("serialize snapshot");
        assert!(!serialized.contains("account_bound"));
        assert!(!serialized.contains("generation"));
        assert!(!serialized.contains("scope"));

        player.pause().await.expect("pause guarded source");
        cancellation.cancel();
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if player.snapshot().await.source_selection.is_none() {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("cancellation watcher completed");

        let cancelled = player.snapshot().await;
        assert_eq!(cancelled.playback_state, PlaybackState::Stopped);
        assert!(cancelled.playback_error.is_none());
        assert!(cancelled.source_selection.is_none());
        assert!(!engine.snapshot().loaded);
    }

    #[tokio::test]
    async fn cancellation_between_guarded_resume_and_core_commit_cannot_publish_playing() {
        let clock = Arc::new(PlaybackEpochClock::default());
        let epoch = PlaybackEpoch::new(29, "test-account-29");
        clock.replace(Some(epoch.clone()));
        let cancellation = CancellationToken::new();
        let guard =
            PlaybackEpochGuard::account_bound(epoch, cancellation.clone(), Arc::clone(&clock));
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = PlayerService::with_runtime(
            engine.clone(),
            Arc::new(GuardedResolver { guard }),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );

        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("guarded-resume", 10_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("guarded source plays");
        player.pause().await.expect("guarded source pauses");
        engine.cancel_after_next_play(cancellation);

        assert!(player.play().await.is_err());
        let snapshot = player.snapshot().await;
        assert_eq!(snapshot.playback_state, PlaybackState::Stopped);
        assert!(snapshot.playback_error.is_none());
        assert!(snapshot.source_selection.is_none());
        assert!(!engine.snapshot().loaded);
    }

    #[tokio::test]
    async fn stale_slow_track_resolution_cannot_replace_a_newer_track() {
        let player = Arc::new(PlayerService::with_runtime(
            Arc::new(crate::audio::TestAudioEngine::default()),
            Arc::new(DelayedResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));
        player
            .hydrate_queue(vec![song("slow", 10_000), song("fast", 10_000)])
            .await;
        let slow_player = Arc::clone(&player);
        let slow = tokio::spawn(async move { slow_player.play_from_queue(0).await });
        tokio::time::sleep(Duration::from_millis(10)).await;
        player.play_from_queue(1).await.expect("fast track loads");
        slow.await
            .expect("slow task joins")
            .expect("superseded request resolves safely");
        let snapshot = player.snapshot().await;
        assert_eq!(snapshot.current_index, Some(1));
        assert_eq!(snapshot.queue[1].id, "fast");
        assert_eq!(snapshot.playback_state, PlaybackState::Playing);
    }

    fn slow_runtime_player() -> (Arc<PlayerService>, Arc<crate::audio::TestAudioEngine>) {
        let engine = Arc::new(crate::audio::TestAudioEngine::with_live_clock());
        let player = Arc::new(PlayerService::with_runtime(
            Arc::clone(&engine) as Arc<dyn AudioEngine>,
            Arc::new(DelayedResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));
        player.start_clock();
        (player, engine)
    }

    /// Issue #26: seeking an unplayed (still resolving/buffering) track must start playback at
    /// the requested position instead of jumping there and then restarting from the beginning.
    #[tokio::test]
    async fn seek_while_track_is_still_loading_starts_playback_there() {
        let (player, engine) = slow_runtime_player();
        player.hydrate_queue(vec![song("slow", 120_000)]).await;
        let loading = Arc::clone(&player);
        let load = tokio::spawn(async move { loading.play_from_queue(0).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(
            !engine.snapshot().loaded,
            "the seek must land before the source is loaded"
        );
        let during = player.seek(42_000).await.expect("seek while loading");
        assert_eq!(during.position_ms, 42_000);
        let loaded = load.await.expect("load joins").expect("load succeeds");
        assert!(
            loaded.position_ms.abs_diff(42_000) <= 100,
            "{}",
            loaded.position_ms
        );
        assert!(engine.snapshot().position_ms.abs_diff(42_000) <= 100);
        tokio::time::sleep(Duration::from_millis(250)).await;
        let later = player.snapshot().await;
        assert!(later.is_playing);
        assert!(
            later.position_ms >= 42_000 && later.position_ms < 43_000,
            "playback must continue from the seek, got {}",
            later.position_ms
        );
        player.stop_clock();
    }

    /// Issue #26, desktop engine: while a cold range downloads the engine still reports the
    /// pre-seek playhead. The timeline must hold the target until the engine finishes seeking,
    /// and only fall back to the real playhead if the seek did not take effect.
    #[tokio::test]
    async fn timeline_holds_the_seek_until_the_engine_reports_it_applied() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = test_runtime_player(Arc::clone(&engine));
        player.start_clock();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![song("cold", 120_000)],
                start_at_id: None,
                shuffle: None,
            })
            .await
            .expect("playback starts");
        player.seek(60_000).await.expect("seek queued");
        engine.force_snapshot(|snapshot| {
            snapshot.position_ms = 1_200;
            snapshot.seeking = true;
        });
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(player.snapshot().await.position_ms, 60_000);
        engine.force_snapshot(|snapshot| {
            snapshot.position_ms = 60_050;
            snapshot.seeking = false;
        });
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(player.snapshot().await.position_ms.abs_diff(60_050) <= 80);
        // A seek the engine finished without moving (failed range) reports the real playhead.
        player.seek(90_000).await.expect("seek queued");
        engine.force_snapshot(|snapshot| {
            snapshot.position_ms = 61_000;
            snapshot.seeking = false;
        });
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert!(player.snapshot().await.position_ms.abs_diff(61_000) <= 80);
        player.stop_clock();
    }

    #[tokio::test]
    async fn rapid_seeks_while_loading_resume_at_the_latest_one() {
        let (player, engine) = slow_runtime_player();
        player.hydrate_queue(vec![song("slow", 120_000)]).await;
        let loading = Arc::clone(&player);
        let load = tokio::spawn(async move { loading.play_from_queue(0).await });
        tokio::time::sleep(Duration::from_millis(10)).await;
        for target in [90_000, 15_000, 60_000, 30_000] {
            player.seek(target).await.expect("seek while loading");
        }
        let loaded = load.await.expect("load joins").expect("load succeeds");
        assert!(
            loaded.position_ms.abs_diff(30_000) <= 100,
            "{}",
            loaded.position_ms
        );
        assert!(engine.snapshot().position_ms.abs_diff(30_000) <= 100);
        player.stop_clock();
    }

    #[tokio::test]
    async fn seek_for_a_superseded_loading_track_does_not_move_the_next_track() {
        let (player, engine) = slow_runtime_player();
        player
            .hydrate_queue(vec![song("slow", 120_000), song("fast", 120_000)])
            .await;
        let loading = Arc::clone(&player);
        let slow = tokio::spawn(async move { loading.play_from_queue(0).await });
        tokio::time::sleep(Duration::from_millis(10)).await;
        player.seek(50_000).await.expect("seek while loading");
        player.play_from_queue(1).await.expect("fast track loads");
        slow.await
            .expect("slow joins")
            .expect("superseded load resolves");
        let snapshot = player.snapshot().await;
        assert_eq!(snapshot.queue[snapshot.current_index.unwrap()].id, "fast");
        assert!(snapshot.position_ms < 1_000, "{}", snapshot.position_ms);
        assert!(engine.snapshot().position_ms < 1_000);
        player.stop_clock();
    }

    #[tokio::test]
    async fn rapid_alternating_seeks_keep_only_the_latest_intent() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play().await.expect("track A starts");
        let session = player.snapshot().await.session_id;
        let mut last = 0;
        for index in 0..100 {
            last = if index % 2 == 0 { 1_000 } else { 8_000 };
            player.seek(last).await.expect("seek applies");
        }
        let snapshot = player.snapshot().await;
        assert_eq!(snapshot.current_index, Some(0));
        assert_eq!(snapshot.queue[0].id, "one");
        assert_eq!(snapshot.session_id, session);
        assert_eq!(snapshot.position_ms, last);
        assert!(snapshot.last_seek_revision >= 100);
    }

    #[tokio::test]
    async fn late_seeks_from_track_a_cannot_replace_track_b() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play_from_queue(0).await.expect("track A starts");
        let a = player.snapshot().await;
        player.seek(1_200).await.expect("A1");
        player.seek(8_800).await.expect("A2");
        let stale_a1 = crate::playback_session::SeekIntent {
            session_id: a.session_id,
            revision: 1,
            position_ms: 1_200,
        };
        let stale_a2 = crate::playback_session::SeekIntent {
            session_id: a.session_id,
            revision: 2,
            position_ms: 8_800,
        };
        player.play_from_queue(1).await.expect("track B starts");
        let b = player.snapshot().await;
        player
            .apply_seek_intent_for_test(stale_a1)
            .await
            .expect("stale A1 ignored");
        player
            .apply_seek_intent_for_test(stale_a2)
            .await
            .expect("stale A2 ignored");
        let after = player.snapshot().await;
        assert_eq!(after.current_index, Some(1));
        assert_eq!(after.queue[1].id, "two");
        assert_eq!(after.current_queue_entry_id, b.current_queue_entry_id);
        assert_eq!(after.session_id, b.session_id);
        assert_ne!(after.position_ms, 1_200);
        assert_ne!(after.position_ms, 8_800);
    }

    #[tokio::test]
    async fn stale_eos_from_track_a_cannot_advance_or_repeat_after_track_b() {
        let player = Arc::new(PlayerService::new());
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play_from_queue(0).await.expect("track A starts");
        let session_a = player.snapshot().await.session_id;
        player.play_from_queue(1).await.expect("track B starts");
        let session_b = player.snapshot().await.session_id;
        Arc::clone(&player).handle_end(session_a).await;
        let after = player.snapshot().await;
        assert_eq!(after.current_index, Some(1));
        assert_eq!(after.queue[1].id, "two");
        assert_eq!(after.session_id, session_b);
    }

    #[tokio::test]
    async fn stale_engine_position_from_track_a_cannot_project_into_track_b() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = Arc::new(PlayerService::with_runtime(
            Arc::clone(&engine) as Arc<dyn AudioEngine>,
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        ));
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play_from_queue(0).await.expect("track A starts");
        let generation_a = engine.snapshot().source_generation;
        player.play_from_queue(1).await.expect("track B starts");
        player.start_clock();
        engine.force_snapshot(|snapshot| {
            snapshot.source_generation = generation_a;
            snapshot.loaded = true;
            snapshot.playing = true;
            snapshot.ended = true;
            snapshot.position_ms = 9_500;
        });
        tokio::time::sleep(Duration::from_millis(80)).await;
        let after = player.snapshot().await;
        player.stop_clock();
        assert_eq!(after.current_index, Some(1));
        assert_eq!(after.queue[1].id, "two");
        assert_ne!(after.position_ms, 9_500);
        assert_ne!(after.playback_state, PlaybackState::Ended);
    }

    #[tokio::test]
    async fn stale_lyrics_from_track_a_cannot_replace_track_b() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play_from_queue(0).await.expect("track A starts");
        player.set_lyrics(Some(lyric_document())).await;
        player.play_from_queue(1).await.expect("track B starts");
        player.set_lyrics(Some(lyric_document())).await;
        let lyrics = player.lyrics().await;
        assert!(lyrics.is_none());
        let projection = player.lyric_surface_projection().await;
        assert_eq!(
            projection
                .current_track
                .as_ref()
                .map(|song| song.id.as_str()),
            Some("two")
        );
        assert_eq!(projection.session_id, player.snapshot().await.session_id);
    }

    #[tokio::test]
    async fn track_change_replaces_the_active_source_instead_of_overlapping() {
        let engine = Arc::new(crate::audio::TestAudioEngine::default());
        let player = PlayerService::with_runtime(
            Arc::clone(&engine) as Arc<dyn AudioEngine>,
            Arc::new(crate::media::TestPlaybackSourceResolver),
            Arc::new(crate::media::PassthroughMediaPreparer),
        );
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play_from_queue(0).await.expect("track A starts");
        player.play_from_queue(1).await.expect("track B starts");
        assert!(engine.load_count() >= 2);
        assert_eq!(engine.overlap_count(), 0);
        assert!(engine.snapshot().loaded);
    }

    #[tokio::test]
    async fn repeat_one_ignores_stale_eos_and_still_repeats_the_current_entry() {
        let player = Arc::new(PlayerService::new());
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play().await.expect("track A starts");
        player.set_repeat(RepeatMode::One).await;
        for index in 0..20 {
            player
                .seek(if index % 2 == 0 { 500 } else { 9_000 })
                .await
                .expect("seek");
        }
        let before = player.snapshot().await;
        Arc::clone(&player)
            .handle_end(before.session_id.saturating_sub(1))
            .await;
        assert_eq!(
            player.snapshot().await.current_queue_entry_id,
            before.current_queue_entry_id
        );
        Arc::clone(&player).handle_end(before.session_id).await;
        let after = player.snapshot().await;
        assert_eq!(after.current_queue_entry_id, before.current_queue_entry_id);
        assert_eq!(after.repeat, RepeatMode::One);
        assert_eq!(after.position_ms, 0);
    }

    #[tokio::test]
    async fn shuffle_rapid_seek_does_not_change_the_current_queue_entry() {
        let player = PlayerService::new();
        player
            .play_tracks(PlayTracksRequest {
                tracks: vec![
                    song("one", 10_000),
                    song("two", 10_000),
                    song("three", 10_000),
                ],
                start_at_id: Some("one".to_owned()),
                shuffle: Some(true),
            })
            .await
            .expect("shuffle starts");
        let before = player.snapshot().await;
        for index in 0..40 {
            player
                .seek(if index % 2 == 0 { 250 } else { 4_000 })
                .await
                .expect("seek");
        }
        let after = player.snapshot().await;
        assert_eq!(after.playback_order, PlaybackOrder::Shuffle);
        assert_eq!(after.current_queue_entry_id, before.current_queue_entry_id);
        assert_eq!(after.shuffle_traversal, before.shuffle_traversal);
    }

    #[tokio::test]
    async fn rapid_seek_then_explicit_next_keeps_the_next_track() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play().await.expect("track A starts");
        for index in 0..30 {
            player
                .seek(if index % 2 == 0 { 100 } else { 9_000 })
                .await
                .expect("seek");
        }
        player.next().await.expect("next");
        let snapshot = player.snapshot().await;
        assert_eq!(snapshot.current_index, Some(1));
        assert_eq!(snapshot.queue[1].id, "two");
    }

    #[tokio::test]
    async fn rapid_seek_then_album_selection_keeps_the_selected_track() {
        let player = PlayerService::new();
        player
            .hydrate_queue(vec![
                song("one", 10_000),
                song("two", 10_000),
                song("three", 10_000),
            ])
            .await;
        player.play().await.expect("track A starts");
        for index in 0..30 {
            player
                .seek(if index % 2 == 0 { 100 } else { 8_500 })
                .await
                .expect("seek");
        }
        player.play_from_queue(2).await.expect("album track C");
        let snapshot = player.snapshot().await;
        assert_eq!(snapshot.current_index, Some(2));
        assert_eq!(snapshot.queue[2].id, "three");
        assert_ne!(snapshot.playback_state, PlaybackState::Ended);
    }

    #[tokio::test]
    async fn expired_url_recovery_cannot_restore_a_previous_track() {
        let player = Arc::new(PlayerService::new());
        player
            .hydrate_queue(vec![song("one", 10_000), song("two", 10_000)])
            .await;
        player.play_from_queue(0).await.expect("track A starts");
        let session_a = player.snapshot().await.session_id;
        player.play_from_queue(1).await.expect("track B starts");
        let recovered = player
            .load_index_with_policy(0, true, 1_500, false, Some(session_a))
            .await
            .expect("stale recovery is ignored");
        assert_eq!(recovered.current_index, Some(1));
        assert_eq!(recovered.queue[1].id, "two");
    }

    #[tokio::test]
    async fn lyric_cursor_uses_exclusive_boundaries_and_preserves_gaps() {
        let player = PlayerService::new();
        player.hydrate_queue(vec![song("one", 10_000)]).await;
        player.set_lyrics(Some(lyric_document())).await;

        player.seek(1_999).await.expect("seek succeeds");
        let first = player.current_lyric_state().await;
        assert_eq!(first.line_index, Some(0));
        assert_eq!(first.word_index, Some(0));

        player.seek(2_000).await.expect("seek succeeds");
        assert_eq!(player.current_lyric_state().await.word_index, Some(1));

        player.seek(3_000).await.expect("seek succeeds");
        assert_eq!(player.current_lyric_state().await.line_index, None);

        player.seek(4_000).await.expect("seek succeeds");
        assert_eq!(player.current_lyric_state().await.line_index, Some(1));
    }

    #[tokio::test]
    async fn lyric_surface_projection_uses_the_authoritative_track_clock() {
        let player = PlayerService::new();
        player.hydrate_queue(vec![song("one", 10_000)]).await;
        player.set_lyrics(Some(lyric_document())).await;
        player.seek(2_100).await.expect("seek succeeds");

        let projection = player.lyric_surface_projection().await;
        assert_eq!(
            projection
                .current_track
                .as_ref()
                .map(|song| song.id.as_str()),
            Some("one")
        );
        assert_eq!(projection.position_ms, 2_100);
        assert_eq!(projection.line_index, Some(0));
        assert_eq!(projection.word_index, Some(1));
        assert!(projection.current_line.is_some());
        assert!(projection.next_line.is_some());
    }

    #[test]
    fn source_failures_do_not_misidentify_external_platforms_as_qqmusic() {
        for (error, code, retryable) in [
            (
                PlaybackSourceError::MembershipRequired,
                "membership-required",
                false,
            ),
            (
                PlaybackSourceError::PurchaseRequired,
                "purchase-required",
                false,
            ),
            (
                PlaybackSourceError::CopyrightRestricted,
                "copyright-restricted",
                false,
            ),
            (
                PlaybackSourceError::ProviderUnsupported,
                "provider-playback-unsupported",
                false,
            ),
            (
                PlaybackSourceError::ProviderUnavailable,
                "provider-unavailable",
                false,
            ),
            (
                PlaybackSourceError::ProviderFailure,
                "provider-playback-failed",
                false,
            ),
            (
                PlaybackSourceError::EntitlementInsufficient,
                "entitlement-insufficient",
                false,
            ),
            (
                PlaybackSourceError::EntitlementUnknown,
                "entitlement-unknown",
                true,
            ),
            (
                PlaybackSourceError::AuthenticationExpired,
                "authentication-expired",
                false,
            ),
            (
                PlaybackSourceError::DecryptionFailed,
                "media-decryption-failed",
                true,
            ),
        ] {
            let failure = source_failure(&error);
            assert_eq!(failure.code, code);
            assert_eq!(failure.retryable, retryable);
            assert!(!failure.message.contains("QQ Music"));
        }
    }

    #[test]
    fn event_contract_is_versioned_and_uses_stable_field_names() {
        let event = ApiEvent {
            version: 1,
            event_type: "player.position".to_owned(),
            timestamp_ms: 42,
            data: json!({ "positionMs": 10 }),
        };
        let value = serde_json::to_value(event).expect("event serializes");
        assert_eq!(value["version"], 1);
        assert_eq!(value["type"], "player.position");
        assert_eq!(value["timestampMs"], 42);
    }

    #[test]
    fn clock_can_start_from_sync_host_context_on_the_supplied_runtime() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        let player = Arc::new(PlayerService::new());
        let mut events = player.subscribe();

        player.start_clock_on_runtime(runtime.handle());
        runtime.block_on(async {
            player
                .play_tracks(PlayTracksRequest {
                    tracks: vec![song("clock-runtime", 10_000)],
                    start_at_id: None,
                    shuffle: None,
                })
                .await
                .expect("test source starts");
            tokio::time::sleep(Duration::from_millis(300)).await;

            let position_event = tokio::time::timeout(Duration::from_millis(300), async {
                loop {
                    let event = events
                        .recv()
                        .await
                        .expect("clock event channel remains open");
                    if event.event_type == "player.position" {
                        return event;
                    }
                }
            })
            .await
            .expect("the supplied runtime polls the clock task");
            assert_eq!(position_event.event_type, "player.position");
        });
        player.stop_clock();
        runtime.block_on(async { tokio::task::yield_now().await });
    }

    #[tokio::test]
    async fn background_mode_adapts_effective_clock_delay() {
        let (player, _engine) = live_clock_player();
        assert_eq!(
            player.effective_clock_delay(true),
            Duration::from_millis(50)
        );
        assert_eq!(
            player.effective_clock_delay(false),
            Duration::from_millis(250)
        );

        player.set_background_mode(true);
        assert_eq!(
            player.effective_clock_delay(true),
            Duration::from_millis(1_000)
        );
        assert_eq!(
            player.effective_clock_delay(false),
            Duration::from_millis(1_000)
        );

        player.set_background_mode(false);
        assert_eq!(
            player.effective_clock_delay(true),
            Duration::from_millis(50)
        );
        player.stop_clock();
    }
}
