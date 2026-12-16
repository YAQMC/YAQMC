//! Opt-in listening duration reports (`imusic_tj`) from real local playback.
//!
//! The switch is persisted per QQ Music profile and defaults to off. While it
//! is on, the service samples the authoritative player and reports a track's
//! actually played time once playback moves on or stops. Failures never affect
//! local playback and are never retried automatically.
use crate::{
    bootstrap::CoreServices,
    player::{PlayReportSample, PlaybackState},
    storage::StorageService,
    CoreHandle,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::watch;
use yaqmc_provider_api::{
    MusicProvider, PlayDurationReport, ProviderCommandError, ProviderProfileKey, ProviderResult,
};

const SAMPLE_INTERVAL: Duration = Duration::from_secs(3);
const REPORT_TIMEOUT: Duration = Duration::from_secs(15);
/// Ignore shorter fragments (for example an accidental click-and-skip).
const MIN_REPORT_MS: u64 = 1_000;
/// A position jump larger than this is treated as a seek artifact, not listening.
const MAX_SAMPLE_DELTA_MS: u64 = 10_000;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlayReportStatus {
    enabled: bool,
    platform: &'static str,
    report_status: &'static str,
    last_error_code: Option<String>,
    last_reported_at_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingPlay {
    scope: ProviderProfileKey,
    generation: u64,
    revision: u64,
    track_id: String,
    song_id: u64,
    audio_duration_ms: u64,
    co_singer: String,
    session_id: u64,
    queue_entry_id: Option<String>,
    seek_revision: u64,
    last_position_ms: u64,
    played_ms: u64,
}

struct ActivePlay {
    scope: ProviderProfileKey,
    generation: u64,
    track_id: String,
    song_id: u64,
    audio_duration_ms: u64,
    co_singer: String,
    session_id: u64,
    queue_entry_id: Option<String>,
    seek_revision: u64,
    position_ms: u64,
    is_playing: bool,
}

impl PendingPlay {
    fn start(active: &ActivePlay, revision: u64) -> Self {
        Self {
            scope: active.scope.clone(),
            generation: active.generation,
            revision,
            track_id: active.track_id.clone(),
            song_id: active.song_id,
            audio_duration_ms: active.audio_duration_ms,
            co_singer: active.co_singer.clone(),
            session_id: active.session_id,
            queue_entry_id: active.queue_entry_id.clone(),
            seek_revision: active.seek_revision,
            last_position_ms: active.position_ms,
            played_ms: 0,
        }
    }

    fn matches(&self, active: &ActivePlay) -> bool {
        self.scope == active.scope
            && self.generation == active.generation
            && self.track_id == active.track_id
            && self.session_id == active.session_id
            && self.queue_entry_id == active.queue_entry_id
    }

    fn sample(&mut self, active: &ActivePlay) {
        if active.is_playing
            && active.seek_revision == self.seek_revision
            && active.position_ms >= self.last_position_ms
        {
            let delta = active.position_ms - self.last_position_ms;
            self.played_ms = self
                .played_ms
                .saturating_add(delta.min(MAX_SAMPLE_DELTA_MS));
        }
        self.last_position_ms = active.position_ms;
        self.seek_revision = active.seek_revision;
    }

    fn report(&self) -> Option<PlayDurationReport> {
        let played_seconds = self.played_ms.saturating_add(500) / 1_000;
        if played_seconds == 0 {
            return None;
        }
        Some(PlayDurationReport {
            track_id: self.track_id.clone(),
            song_id: self.song_id,
            played_seconds,
            audio_duration_ms: self.audio_duration_ms,
            co_singer: self.co_singer.clone(),
            account_generation: self.generation,
        })
    }
}

struct ReportState {
    status: PlayReportStatus,
    generation: u64,
    revision: u64,
}

#[derive(Default)]
struct Inner {
    states: HashMap<String, ReportState>,
    pending: Option<PendingPlay>,
}

impl Inner {
    fn enabled(&self, scope: &ProviderProfileKey) -> bool {
        self.states
            .get(&setting(scope))
            .is_some_and(|state| state.status.enabled)
    }

    fn revision(&self, scope: &ProviderProfileKey) -> Option<u64> {
        self.states.get(&setting(scope)).map(|state| state.revision)
    }
}

#[derive(Default)]
pub(crate) struct PlayReportService {
    inner: Mutex<Inner>,
    gate: Arc<tokio::sync::Mutex<()>>,
}

fn setting(scope: &ProviderProfileKey) -> String {
    format!("qqmusic:play-report:{}", scope.profile_id)
}

fn failure(code: &str) -> ProviderCommandError {
    ProviderCommandError {
        code: code.into(),
        message: "listening duration reporting is unavailable".into(),
        retryable: false,
    }
}

fn provider(
    core: &CoreHandle,
    scope: &ProviderProfileKey,
) -> ProviderResult<Arc<dyn MusicProvider>> {
    core.providers()
        .require_provider_profile(Some(&scope.provider_id), Some(&scope.profile_id))?
        .legacy_provider()
        .ok_or_else(|| failure("unsupported-operation"))
}

impl PlayReportService {
    pub(crate) fn configure(
        &self,
        core: &CoreHandle,
        scope: ProviderProfileKey,
        enabled: Option<bool>,
    ) -> ProviderResult<PlayReportStatus> {
        if scope.provider_id != "qqmusic" {
            return Err(failure("unsupported-operation"));
        }
        let generation = provider(core, &scope)?.account_generation();
        self.configure_storage(&core.storage(), scope, generation, enabled)
    }

    fn configure_storage(
        &self,
        storage: &StorageService,
        scope: ProviderProfileKey,
        generation: u64,
        enabled: Option<bool>,
    ) -> ProviderResult<PlayReportStatus> {
        let key = setting(&scope);
        if let Some(enabled) = enabled {
            storage
                .set_setting(&key, if enabled { "true" } else { "false" })
                .map_err(|_| failure("storage-failure"))?;
        }
        let persisted = storage
            .get_setting(&key)
            .map_err(|_| failure("storage-failure"))?
            .as_deref()
            == Some("true");
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        let (status, clear_pending) = {
            let state = inner.states.entry(key).or_insert_with(|| ReportState {
                status: PlayReportStatus {
                    enabled: persisted,
                    platform: if cfg!(target_os = "android") {
                        "android"
                    } else {
                        "desktop"
                    },
                    report_status: "not-sent",
                    last_error_code: None,
                    last_reported_at_ms: None,
                },
                generation,
                revision: 0,
            });
            let changed = state.status.enabled != persisted || state.generation != generation;
            if changed {
                state.generation = generation;
                state.revision = state.revision.wrapping_add(1);
                state.status.enabled = persisted;
                state.status.report_status = "not-sent";
                state.status.last_error_code = None;
                state.status.last_reported_at_ms = None;
            }
            (state.status.clone(), !persisted || changed)
        };
        if clear_pending
            && inner
                .pending
                .as_ref()
                .is_some_and(|pending| pending.scope == scope)
        {
            inner.pending = None;
        }
        Ok(status)
    }

    pub(crate) fn start(
        self: Arc<Self>,
        services: Arc<CoreServices>,
        mut shutdown: watch::Receiver<bool>,
        runtime: &tokio::runtime::Handle,
    ) {
        runtime.spawn(async move {
            let mut ticks = tokio::time::interval(SAMPLE_INTERVAL);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown.changed() => break,
                    _ = ticks.tick() => {
                        tokio::select! {
                            biased;
                            _ = shutdown.changed() => break,
                            _ = self.tick(&services) => {},
                        }
                    },
                }
            }
        });
    }

    async fn tick(&self, services: &CoreServices) {
        let Ok(_guard) = self.gate.try_lock() else {
            return;
        };
        let sample = services.player.play_report_sample().await;
        let active = active_play(&sample, services);

        if let Some(active) = &active {
            let Ok(status) = self.configure_storage(
                &services.storage,
                active.scope.clone(),
                active.generation,
                None,
            ) else {
                return;
            };
            if !status.enabled {
                let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
                if inner
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.scope == active.scope)
                {
                    inner.pending = None;
                }
                return;
            }
        }

        let pending_for_flush = {
            let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
            let take = match (&mut inner.pending, active.as_ref()) {
                (Some(pending), Some(active)) if pending.matches(active) => {
                    pending.sample(active);
                    None
                }
                (Some(_), _) => {
                    let old = inner.pending.take();
                    if let Some(active) = active.as_ref() {
                        if inner.enabled(&active.scope) {
                            if let Some(revision) = inner.revision(&active.scope) {
                                inner.pending = Some(PendingPlay::start(active, revision));
                            }
                        }
                    }
                    old
                }
                (None, Some(active)) => {
                    if inner.enabled(&active.scope) {
                        if let Some(revision) = inner.revision(&active.scope) {
                            inner.pending = Some(PendingPlay::start(active, revision));
                        }
                    }
                    None
                }
                (None, None) => None,
            };
            match take {
                Some(old) if old.played_ms >= MIN_REPORT_MS => {
                    let still_enabled =
                        inner.states.get(&setting(&old.scope)).is_some_and(|state| {
                            state.status.enabled
                                && state.generation == old.generation
                                && state.revision == old.revision
                        });
                    still_enabled.then_some(old)
                }
                _ => None,
            }
        };

        let Some(pending) = pending_for_flush else {
            return;
        };
        self.flush(services, pending).await;
    }

    async fn flush(&self, services: &CoreServices, pending: PendingPlay) {
        let Some(report) = pending.report() else {
            return;
        };
        let Ok(facade) = services.providers.require_provider_profile(
            Some(&pending.scope.provider_id),
            Some(&pending.scope.profile_id),
        ) else {
            return;
        };
        let Some(provider) = facade.legacy_provider() else {
            return;
        };
        if provider.account_generation() != pending.generation {
            return;
        }
        let result = tokio::time::timeout(REPORT_TIMEOUT, provider.report_play_duration(&report))
            .await
            .unwrap_or_else(|_| Err(failure("outcome-unknown")));
        tracing::debug!(
            song_id = pending.song_id,
            played_ms = pending.played_ms,
            ok = result.is_ok(),
            error = result
                .as_ref()
                .err()
                .map(|error| error.code.as_str())
                .unwrap_or(""),
            "listening duration report completed"
        );
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        let Some(state) = inner.states.get_mut(&setting(&pending.scope)) else {
            return;
        };
        if !state.status.enabled
            || state.generation != pending.generation
            || state.revision != pending.revision
        {
            return;
        }
        match result {
            Ok(()) => {
                state.status.report_status = "reported";
                state.status.last_error_code = None;
                state.status.last_reported_at_ms = Some(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64,
                );
            }
            Err(error) => {
                state.status.report_status = "unconfirmed";
                state.status.last_error_code = Some(error.code);
            }
        }
    }
}

fn active_play(sample: &PlayReportSample, services: &CoreServices) -> Option<ActivePlay> {
    if !matches!(
        sample.playback_state,
        PlaybackState::Playing | PlaybackState::Paused
    ) || !sample.reportable_source
    {
        return None;
    }
    let song = sample.current_song.as_ref()?;
    let reference = song
        .provider
        .as_ref()
        .filter(|reference| reference.provider_id == "qqmusic")?;
    let scope = ProviderProfileKey::new(&reference.provider_id, &reference.profile_id).ok()?;
    let facade = services
        .providers
        .require_provider_profile(Some(&scope.provider_id), Some(&scope.profile_id))
        .ok()?;
    let provider = facade.legacy_provider()?;
    Some(ActivePlay {
        scope,
        generation: provider.account_generation(),
        track_id: reference.track_id.clone(),
        song_id: reference.numeric_id?,
        audio_duration_ms: song.duration_ms,
        co_singer: song
            .artists
            .first()
            .map(|artist| artist.name.clone())
            .unwrap_or_default(),
        session_id: sample.session_id,
        queue_entry_id: sample.current_queue_entry_id.clone(),
        seek_revision: sample.last_seek_revision,
        position_ms: sample.position_ms,
        is_playing: sample.is_playing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active(position_ms: u64, is_playing: bool) -> ActivePlay {
        ActivePlay {
            scope: ProviderProfileKey::new("qqmusic", "work").unwrap(),
            generation: 7,
            track_id: "track".into(),
            song_id: 97_773,
            audio_duration_ms: 269_000,
            co_singer: "周杰伦".into(),
            session_id: 1,
            queue_entry_id: Some("entry".into()),
            seek_revision: 0,
            position_ms,
            is_playing,
        }
    }

    #[test]
    fn switch_is_opt_in_persisted_profile_scoped_and_clears_pending() {
        let storage = StorageService::temporary();
        let service = PlayReportService::default();
        let scope = ProviderProfileKey::new("qqmusic", "work").unwrap();
        assert!(
            !service
                .configure_storage(&storage, scope.clone(), 1, None)
                .unwrap()
                .enabled
        );
        service.inner.lock().unwrap().pending = Some(PendingPlay::start(&active(100, true), 0));
        assert!(
            service
                .configure_storage(&storage, scope.clone(), 1, Some(true))
                .unwrap()
                .enabled
        );
        assert!(
            !service
                .configure_storage(
                    &storage,
                    ProviderProfileKey::new("qqmusic", "default").unwrap(),
                    1,
                    None
                )
                .unwrap()
                .enabled
        );
        assert!(
            !service
                .configure_storage(&storage, scope.clone(), 1, Some(false))
                .unwrap()
                .enabled
        );
        assert!(service.inner.lock().unwrap().pending.is_none());
    }

    #[test]
    fn accumulates_position_delta_without_counting_pauses_or_seeks() {
        let mut pending = PendingPlay::start(&active(1_000, true), 1);
        pending.sample(&active(4_000, true));
        assert_eq!(pending.played_ms, 3_000);
        pending.sample(&active(7_000, true));
        assert_eq!(pending.played_ms, 6_000);
        pending.sample(&active(7_000, false));
        pending.sample(&active(10_000, false));
        assert_eq!(pending.played_ms, 6_000);
        let mut seek = active(90_000, true);
        seek.seek_revision = 1;
        pending.sample(&seek);
        assert_eq!(pending.played_ms, 6_000);
        let mut resumed = active(92_000, true);
        resumed.seek_revision = 1;
        pending.sample(&resumed);
        assert_eq!(pending.played_ms, 8_000);
        let report = pending.report().unwrap();
        assert_eq!(report.played_seconds, 8);
        assert_eq!(report.song_id, 97_773);
        assert_eq!(report.account_generation, 7);
    }

    #[test]
    fn caps_position_jumps() {
        let mut pending = PendingPlay::start(&active(1_000, true), 1);
        pending.sample(&active(900_000, true));
        assert_eq!(pending.played_ms, MAX_SAMPLE_DELTA_MS);
    }
}
