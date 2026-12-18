//! Native platform profiles and one persistent installation/profile device identity.
//! Time values still use the library’s modeled millisecond report contract.
use super::*;
use qqmusic_api::{
    models::device_playback::{ListeningDevice, ListeningMusicReportRequest},
    modules::song::SongQueryInfo,
};
use yaqmc_provider_api::{PlaybackReport, RemotePlaybackSnapshot};

pub(crate) fn native_platform() -> qqmusic_api::Platform {
    if cfg!(target_os = "android") {
        qqmusic_api::Platform::Android
    } else {
        qqmusic_api::Platform::Desktop
    }
}

// Official clients group the snapshot `ct` markers as 1/11 phone, 6 Mac,
// 19 PC and 26 car. Treat markers that identify our own logical platform as
// local state rather than a resume source.
fn same_platform_marker(ct: i32, local: qqmusic_api::Platform) -> bool {
    match local {
        qqmusic_api::Platform::Android => matches!(ct, 1 | 11),
        qqmusic_api::Platform::Desktop => ct == 19,
        qqmusic_api::Platform::Web => ct == 24,
    }
}

fn device_key(profile: &ProviderProfileKey, platform: qqmusic_api::Platform) -> String {
    format!(
        "qqmusic:playback-device:{}:{}",
        profile.profile_id,
        platform.as_str()
    )
}

// The server assigns one opaque device uid per platform/installation entry.
// Remember our own uid so a same-platform snapshot from a different physical
// device is no longer mistaken for our own state.
fn self_device_key(profile: &ProviderProfileKey, platform: qqmusic_api::Platform) -> String {
    format!(
        "qqmusic:playback-device-self:{}:{}",
        profile.profile_id,
        platform.as_str()
    )
}

fn match_source_device(
    devices: &[ListeningDevice],
    ct: i32,
    update_timestamp_sec: i64,
) -> Option<&ListeningDevice> {
    if let Some(exact) = devices
        .iter()
        .find(|device| device.ct == ct && device.update_timestamp_sec == update_timestamp_sec)
    {
        return Some(exact);
    }
    // The snapshot and the device list are read by separate requests; allow a
    // small skew when the exact second does not line up.
    devices
        .iter()
        .filter(|device| {
            device.ct == ct
                && device
                    .update_timestamp_sec
                    .saturating_sub(update_timestamp_sec)
                    .abs()
                    <= 5
        })
        .min_by_key(|device| {
            device
                .update_timestamp_sec
                .saturating_sub(update_timestamp_sec)
                .abs()
        })
}

pub(super) fn new_client(
    profile: &ProviderProfileKey,
    storage: &Arc<dyn ProviderStorage>,
    transport: Arc<dyn QqTransport>,
) -> Result<qqmusic_api::Client, QQMusicError> {
    client_for_platform(profile, storage, transport, native_platform())
}

fn client_for_platform(
    profile: &ProviderProfileKey,
    storage: &Arc<dyn ProviderStorage>,
    transport: Arc<dyn QqTransport>,
    platform: qqmusic_api::Platform,
) -> Result<qqmusic_api::Client, QQMusicError> {
    let client = qqmusic_api::Client::new_with_transport(
        None,
        Some(platform),
        Arc::new(transport::qmapi_bridge::HostTransport {
            inner: transport,
            operation: "device-playback",
            response_shape: "device-playback",
        }),
    );
    let key = device_key(profile, platform);
    let device = storage
        .get_setting(&key)
        .map_err(|_| QQMusicError::Storage)?
        .and_then(|json| serde_json::from_str::<qqmusic_api::Device>(&json).ok());
    if let Some(device) = device {
        client.context().set_device(device);
    }
    let json =
        serde_json::to_string(&client.context().device()).map_err(|_| QQMusicError::Storage)?;
    storage
        .set_setting(&key, &json)
        .map_err(|_| QQMusicError::Storage)?;
    Ok(client)
}

impl QQMusicService {
    pub(super) fn prepare_playback_session(&self, generation: u64) {
        let mut previous = self
            .device_playback_generation
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if previous.is_some_and(|value| value != generation) {
            let context = self.device_playback_client.context();
            // Retain installation identity/QIMEI, invalidate cached Android sessions.
            context.set_device(context.device());
            // The learned device uid belongs to the previous account.
            let _ = self
                .storage
                .set_setting(&self_device_key(&self.profile, context.platform), "");
        }
        *previous = Some(generation);
    }

    fn self_device_uid(&self) -> Option<String> {
        self.storage
            .get_setting(&self_device_key(
                &self.profile,
                self.device_playback_client.context().platform,
            ))
            .ok()
            .flatten()
            .map(|uid| uid.trim().to_owned())
            .filter(|uid| !uid.is_empty())
    }

    pub(super) fn persist_playback_device(&self) -> Result<(), QQMusicError> {
        let json = serde_json::to_string(&self.device_playback_client.context().device())
            .map_err(|_| QQMusicError::Storage)?;
        self.storage
            .set_setting(
                &device_key(
                    &self.profile,
                    self.device_playback_client.context().platform,
                ),
                &json,
            )
            .map_err(|_| QQMusicError::Storage)
    }

    pub(crate) async fn remote_playback_snapshot(
        &self,
    ) -> Result<Option<RemotePlaybackSnapshot>, QQMusicError> {
        let context = self.auth.capture_account_context().await?;
        self.prepare_playback_session(context.epoch.generation);
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let client = &self.device_playback_client;
        let read = client
            .device_playback
            .get_other_platform_current_playlist_with_cancellation(
                Some(&credential),
                context.cancellation.clone(),
            );
        let remote = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            result = read => result.map_err(crate::qmapi::cgi::map_qmapi_error)?,
        };
        self.auth.ensure_current(&context.epoch).await?;
        self.persist_playback_device()?;
        if !remote.has_current_song() {
            return Ok(None);
        }
        let local_platform = self.device_playback_client.context().platform;
        let now_sec = self.clock.now_ms() / 1000;
        let updated = u64::try_from(remote.update_timestamp_sec)
            .map_err(|_| QQMusicError::MalformedResponse)?;
        let lifetime = if remote.keep_sec > 0 {
            (remote.keep_sec as u64).min(300)
        } else {
            300
        };
        if updated == 0
            || updated > now_sec.saturating_add(30)
            || now_sec.saturating_sub(updated) > lifetime
        {
            return Ok(None);
        }
        // The snapshot itself only carries `ct`, not a device identity. The
        // companion device list exposes server-assigned device uids; correlate
        // by the exact platform marker and update second. Best effort: if the
        // list is unavailable, fall back to the platform marker heuristic so a
        // device never offers its own state for resume.
        let devices = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            result = client.device_playback.get_listening_device_list_for(&credential) => result.unwrap_or_default(),
        };
        self.auth.ensure_current(&context.epoch).await?;
        let source_device = match_source_device(&devices, remote.ct, remote.update_timestamp_sec);
        let own_uid = self.self_device_uid();
        let is_self = match (&source_device, own_uid.as_deref()) {
            (Some(device), Some(uid)) => device.uid == uid,
            _ => same_platform_marker(remote.ct, local_platform),
        };
        if is_self {
            return Ok(None);
        }
        let source_device = source_device.map(|device| yaqmc_provider_api::RemoteSourceDevice {
            uid: device.uid.clone(),
            name: device.text.clone(),
            ct: device.ct,
        });
        let mut ids: Vec<_> = remote
            .play_list
            .iter()
            .copied()
            .filter(|id| *id > 0)
            .take(100)
            .collect();
        if !ids.contains(&remote.listening_song_id) {
            ids.insert(0, remote.listening_song_id);
            ids.truncate(100);
        }
        let query: Vec<_> = ids.iter().copied().map(SongQueryInfo::by_id).collect();
        let metadata = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            result = client.song.query_song(&query) => result.map_err(crate::qmapi::cgi::map_qmapi_error)?,
        };
        self.auth.ensure_current(&context.epoch).await?;
        // `CgiGetTrackInfo` reports a platform-dependent `type` for the same
        // song (desktop 0, Android 1); it is not a kind filter. Keep every
        // track the normalizer accepts.
        let by_id: HashMap<_, _> = metadata
            .tracks
            .into_iter()
            .filter_map(|raw| {
                let id = raw.id;
                normalize_qm_song(raw, 1).map(|song| (id, song))
            })
            .collect();
        let current = by_id
            .get(&remote.listening_song_id)
            .ok_or(QQMusicError::Unavailable)?;
        let tracks: Vec<_> = ids.iter().filter_map(|id| by_id.get(id).cloned()).collect();
        Ok(Some(RemotePlaybackSnapshot {
            current_song_id: current.id.clone(),
            queue_truncated: remote.play_list.len() > 100 || tracks.len() < ids.len(),
            tracks,
            updated_at_ms: updated.saturating_mul(1000),
            source_device,
            account_generation: context.epoch.generation,
        }))
    }

    pub(crate) async fn publish_remote_playback(
        &self,
        report: &PlaybackReport,
    ) -> Result<(), QQMusicError> {
        let context = self.auth.capture_account_context().await?;
        self.prepare_playback_session(context.epoch.generation);
        let song = report
            .tracks
            .iter()
            .find(|song| song.id == report.current_song_id)
            .ok_or(QQMusicError::InvalidRequest)?;
        if context.epoch.generation != report.account_generation
            || !song_matches_profile(song, &self.profile)
            || report
                .tracks
                .iter()
                .any(|track| !song_matches_profile(track, &self.profile))
        {
            return Err(QQMusicError::Cancelled);
        }
        let reference = song.provider.as_ref().ok_or(QQMusicError::InvalidRequest)?;
        let song_id = reference
            .numeric_id
            .and_then(|id| i64::try_from(id).ok())
            .filter(|id| *id > 0)
            .ok_or(QQMusicError::InvalidRequest)?;
        let play_list = report
            .tracks
            .iter()
            .filter_map(|track| {
                track
                    .provider
                    .as_ref()?
                    .numeric_id
                    .and_then(|id| i64::try_from(id).ok())
            })
            .take(100)
            .collect();
        let request = ListeningMusicReportRequest {
            song_mid: reference.track_id.clone(),
            song_type: 0,
            pause_flag: !report.is_playing,
            remaining_time_ms: song.duration_ms.saturating_sub(report.position_ms),
            song_play_time_ms: song.duration_ms,
            song_id,
            speed: 1.0,
            icon2: 0,
            play_list: Some(play_list),
        };
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let client = &self.device_playback_client;
        self.auth.ensure_current(&context.epoch).await?;
        let write = client.device_playback.report_listening_music(
            &request,
            &credential,
            context.cancellation.clone(),
        );
        // Cancellation also covers Android's QIMEI/session bootstrap.
        let receipt = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(QQMusicError::OutcomeUnknown),
            result = write => result.map_err(|_| QQMusicError::OutcomeUnknown)?,
        };
        self.auth
            .ensure_current(&context.epoch)
            .await
            .map_err(|_| QQMusicError::OutcomeUnknown)?;
        // `need_play_list` is the mobile client's "include the play list in
        // later reports" hint; the server returns 1 even for successful
        // reports that already carried a play list.
        if receipt.code != 0 {
            return Err(QQMusicError::OutcomeUnknown);
        }
        self.persist_playback_device()?;
        // Learn this installation's server-assigned device uid once, right after
        // a successful report: the device list entry for our platform should
        // carry the report's update second.
        if self.self_device_uid().is_none() {
            let now_sec = (self.clock.now_ms() / 1000) as i64;
            let local_platform = self.device_playback_client.context().platform;
            let list = tokio::select! {
                biased;
                _ = context.cancellation.cancelled() => None,
                result = client.device_playback.get_listening_device_list_for(&credential) => result.ok(),
            };
            if let Some(devices) = list {
                if let Some(device) = devices
                    .iter()
                    .filter(|device| {
                        same_platform_marker(device.ct, local_platform)
                            && device.update_timestamp_sec.saturating_sub(now_sec).abs() <= 15
                    })
                    .min_by_key(|device| device.update_timestamp_sec.saturating_sub(now_sec).abs())
                {
                    let _ = self
                        .storage
                        .set_setting(&self_device_key(&self.profile, local_platform), &device.uid);
                }
            }
        }
        // The SDK's receipt decoder is permissive. This only means the report call
        // returned; it is not evidence of remote pause or an authoritative takeover.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        auth::{AuthChallenge, AuthPollResult, QQMusicAuthProtocol, ValidatedAccount},
        clock::ManualClock,
        transport::{RetryClass, TransportRequest, TransportResponse},
    };
    use super::*;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicI64, AtomicUsize};
    use yaqmc_core::{credentials::MemoryCredentialStore, storage::StorageService};
    use yaqmc_provider_api::MusicProvider;

    struct Auth;
    #[async_trait]
    impl QQMusicAuthProtocol for Auth {
        async fn create_challenge(
            &self,
            _: CancellationToken,
        ) -> Result<AuthChallenge, QQMusicError> {
            Err(QQMusicError::UnsupportedOperation)
        }
        async fn poll_challenge(
            &self,
            _: &AuthChallenge,
            _: CancellationToken,
        ) -> Result<AuthPollResult, QQMusicError> {
            Err(QQMusicError::UnsupportedOperation)
        }
        async fn exchange_oauth_code(
            &self,
            _: OAuthLoginProvider,
            _: &str,
            _: CancellationToken,
        ) -> Result<SessionRecord, QQMusicError> {
            Err(QQMusicError::UnsupportedOperation)
        }
        async fn validate_session(
            &self,
            _: &SessionRecord,
            _: CancellationToken,
        ) -> Result<ValidatedAccount, QQMusicError> {
            Ok(ValidatedAccount {
                profile: account::AccountProfile {
                    avatar_url: None,
                    nickname: "Fixture".into(),
                    masked_identity: "1***1".into(),
                },
                entitlement: AccountEntitlement {
                    tier: EntitlementTier::Free,
                    membership: MembershipState::Active,
                    expires_at_ms: None,
                    secondary_entitlements: vec![],
                    permitted_qualities: vec![AudioQuality::Standard],
                    observed_maximum_quality: None,
                    restrictions: vec![],
                },
                encrypted_uin: None,
            })
        }
    }

    struct Wire {
        requests: std::sync::Mutex<Vec<(Value, RetryClass)>>,
        fail_report: AtomicBool,
        report_calls: AtomicUsize,
        timestamp: std::sync::atomic::AtomicI64,
        snapshot_override: std::sync::Mutex<Option<Value>>,
        pending_read: AtomicBool,
        pending_session: AtomicBool,
        reject_login: AtomicBool,
        track_type: AtomicI64,
        snapshot_ct: AtomicI64,
        device_list_override: std::sync::Mutex<Option<Value>>,
        fail_device_list: AtomicBool,
    }
    #[async_trait]
    impl QqTransport for Wire {
        async fn execute(
            &self,
            request: TransportRequest,
        ) -> Result<TransportResponse, QQMusicError> {
            let body: Value =
                serde_json::from_slice(request.body.as_deref().unwrap_or_default()).unwrap();
            if request.url.host_str() == Some("api.tencentmusic.com") {
                self.requests
                    .lock()
                    .unwrap()
                    .push((json!({"req_0": {"method": "QIMEI"}}), request.retry));
                return Ok(TransportResponse { status: reqwest::StatusCode::OK, final_url: request.url,
                    headers: reqwest::header::HeaderMap::new(),
                    body: serde_json::to_vec(&json!({"data": json!({"data": {"q16": "fixture-q16", "q36": "fixture-q36"}}).to_string()})).unwrap() });
            }
            let query = body
                .as_object()
                .unwrap()
                .values()
                .find(|value| value.get("method").is_some())
                .expect("CGI query");
            self.requests
                .lock()
                .unwrap()
                .push((json!({"comm": body["comm"], "req_0": query}), request.retry));
            let method = query["method"].as_str().unwrap();
            let data = match method {
                "GetSession" => {
                    if self.pending_session.load(Ordering::SeqCst) {
                        std::future::pending::<()>().await;
                    }
                    json!({"session": {"uid": "fixture-uid", "sid": "fixture-sid"}})
                }
                "GetOtherPlatCurrentPlaylist" => {
                    if self.pending_read.load(Ordering::SeqCst) {
                        std::future::pending::<()>().await;
                    }
                    self.snapshot_override.lock().unwrap().clone().unwrap_or_else(|| {
                        json!({"ct": self.snapshot_ct.load(Ordering::SeqCst), "listeningSongID": 2, "playList": [1,2,1], "updateTimestampSec": self.timestamp.load(Ordering::SeqCst), "keepSec": 60})
                    })
                }
                "GetListeningDeviceList" => {
                    if self.fail_device_list.load(Ordering::SeqCst) {
                        return Err(QQMusicError::Timeout);
                    }
                    self.device_list_override
                        .lock()
                        .unwrap()
                        .clone()
                        .unwrap_or_else(|| {
                            json!({"itemList": [{
                                "uid": "fixture-device",
                                "ct": self.snapshot_ct.load(Ordering::SeqCst),
                                "text": "PC端 PC",
                                "updateTimestampSec": self.timestamp.load(Ordering::SeqCst),
                                "closeSync": 0
                            }]})
                        })
                }
                "CgiGetTrackInfo" => json!({"tracks": ([1,2].into_iter().map(|id| json!({
                    "id": id, "mid": format!("FIXTURE{id}"), "title": format!("Song {id}"), "type": self.track_type.load(Ordering::SeqCst), "interval": 180,
                    "album": {"mid": "FIXTUREALBUM", "name": "Album"}, "singer": [{"mid": "FIXTUREARTIST", "name": "Artist"}],
                    "file": {"size_128mp3": 1000}, "pay": {"pay_play": 0}
                })).collect::<Vec<_>>()) }),
                "ListeningMusicReport" => {
                    self.report_calls.fetch_add(1, Ordering::SeqCst);
                    if self.fail_report.load(Ordering::SeqCst) {
                        return Err(QQMusicError::Timeout);
                    }
                    if self.reject_login.load(Ordering::SeqCst) {
                        return Ok(TransportResponse { status: reqwest::StatusCode::OK, final_url: request.url,
                            headers: reqwest::header::HeaderMap::new(),
                            body: serde_json::to_vec(&json!({"code":0,"req_0":{"code":0,"data":{"code":405,"errmsg":"wx login","needPlayList":1}}})).unwrap() });
                    }
                    // The server returns needPlayList=1 even for a successful report that
                    // already carried a play list; it is a hint, not a failure.
                    json!({"code": 0, "needPlayList": 1})
                }
                other => panic!("unexpected fixture method {other}"),
            };
            Ok(TransportResponse {
                status: reqwest::StatusCode::OK,
                final_url: request.url,
                headers: reqwest::header::HeaderMap::new(),
                body: serde_json::to_vec(&json!({"code": 0, "req_0": {"code": 0, "data": data}}))
                    .unwrap(),
            })
        }
    }

    async fn fixture() -> (Arc<QQMusicService>, Arc<Wire>) {
        fixture_for(native_platform()).await
    }

    async fn fixture_for(platform: qqmusic_api::Platform) -> (Arc<QQMusicService>, Arc<Wire>) {
        let storage = Arc::new(StorageService::temporary());
        let credentials = Arc::new(MemoryCredentialStore::default());
        let clock = Arc::new(ManualClock::new(1_800_000_000_000));
        let wire = Arc::new(Wire {
            requests: Default::default(),
            fail_report: AtomicBool::new(false),
            report_calls: AtomicUsize::new(0),
            timestamp: std::sync::atomic::AtomicI64::new(1_800_000_000),
            snapshot_override: Default::default(),
            pending_read: AtomicBool::new(false),
            pending_session: AtomicBool::new(false),
            reject_login: AtomicBool::new(false),
            track_type: AtomicI64::new(if platform == qqmusic_api::Platform::Android {
                1
            } else {
                0
            }),
            snapshot_ct: AtomicI64::new(if platform == qqmusic_api::Platform::Android {
                19
            } else {
                11
            }),
            device_list_override: Default::default(),
            fail_device_list: AtomicBool::new(false),
        });
        let mut service = QQMusicService::new_with_runtime_for_profile(
            storage.clone(),
            credentials.clone(),
            PathBuf::new(),
            wire.clone(),
            clock.clone(),
            ProviderProfileKey::new("qqmusic", "work").unwrap(),
        )
        .unwrap();
        service.device_playback_client =
            client_for_platform(&service.profile, &service.storage, wire.clone(), platform)
                .unwrap();
        // Only authentication is synthetic; device requests exercise the real SDK and host bridge.
        service.auth = Arc::new(QQMusicAuthService::new(
            Arc::new(Auth),
            SpawnBlockingCredentialStore::new(credentials),
            clock,
            storage,
        ));
        service
            .auth
            .complete_confirmation(SessionRecord {
                version: 1,
                uin: "1000000001".into(),
                encrypted_uin: None,
                cookie_header: "uin=1000000001; qm_keyst=SYNTHETIC_KEY".into(),
                expires_at_ms: 1_800_000_600_000,
                account_cache_scope: OpaqueAccountScope::parse("a".repeat(32)).unwrap(),
                login_credential: None,
            })
            .await
            .unwrap();
        (Arc::new(service), wire)
    }

    fn report(
        remote: &RemotePlaybackSnapshot,
        position_ms: u64,
        is_playing: bool,
    ) -> PlaybackReport {
        PlaybackReport {
            current_song_id: remote.current_song_id.clone(),
            tracks: remote.tracks.clone(),
            account_generation: remote.account_generation,
            position_ms,
            is_playing,
        }
    }

    #[tokio::test]
    async fn accepts_null_snapshot_queue_but_rejects_other_malformed_types() {
        let (service, wire) = fixture_for(qqmusic_api::Platform::Desktop).await;
        *wire.snapshot_override.lock().unwrap() = Some(json!({"playList": null}));
        assert!(service.remote_playback().await.unwrap().is_none());
        *wire.snapshot_override.lock().unwrap() = Some(json!({"playList": "invalid"}));
        assert!(service.remote_playback().await.is_err());
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn reads_profile_scoped_queue_then_reports_duration_remaining_and_write_class_once() {
        let (service, wire) = fixture().await;
        let remote = service.remote_playback().await.unwrap().unwrap();
        assert_eq!(remote.current_song_id, "qqmusic:track:FIXTURE2");
        assert_eq!(
            remote
                .tracks
                .iter()
                .map(|s| s.provider.as_ref().unwrap().numeric_id.unwrap())
                .collect::<Vec<_>>(),
            vec![1, 2, 1]
        );
        assert!(remote
            .tracks
            .iter()
            .all(|s| s.provider.as_ref().unwrap().profile_id == "work"));
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 0);
        service
            .report_remote_playback(&report(&remote, 10_000, true))
            .await
            .unwrap();
        let requests = wire.requests.lock().unwrap();
        let (request, retry) = requests
            .iter()
            .find(|(r, _)| r["req_0"]["method"] == "ListeningMusicReport")
            .unwrap();
        assert_eq!(*retry, RetryClass::Write);
        assert_eq!(request["req_0"]["param"]["remainingTime"], 170_000);
        assert_eq!(request["req_0"]["param"]["songPlayTime"], 180_000);
        assert_eq!(request["req_0"]["param"]["playList"], json!([1, 2, 1]));
        assert_eq!(request["req_0"]["param"]["pauseFlag"], false);
        assert_eq!(request["comm"]["ct"], "19");
        assert_eq!(request["comm"]["cv"], "2201");
        assert_eq!(request["comm"]["platform"], "yqq");
        assert_eq!(request["comm"]["chid"], "0");
        assert!(!request["comm"]["OpenUDID"].as_str().unwrap().is_empty());
        assert!(!request["comm"]["QIMEI36"].as_str().unwrap().is_empty());
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn stale_snapshots_are_ignored_and_ambiguous_writes_are_not_retried() {
        let (service, wire) = fixture().await;
        wire.timestamp.store(1_799_999_900, Ordering::SeqCst);
        assert!(service.remote_playback().await.unwrap().is_none());
        assert_eq!(
            wire.requests.lock().unwrap().len(),
            1,
            "stale reads never request metadata or report"
        );
        wire.timestamp.store(1_800_000_000, Ordering::SeqCst);
        let mut remote = service.remote_playback().await.unwrap().unwrap();
        remote.account_generation += 1;
        assert!(service
            .report_remote_playback(&report(&remote, 0, true))
            .await
            .is_err());
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 0);
        remote.account_generation -= 1;
        wire.fail_report.store(true, Ordering::SeqCst);
        assert_eq!(
            service
                .report_remote_playback(&report(&remote, 0, true))
                .await
                .unwrap_err()
                .code,
            "provider-failure"
        );
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn restricted_wechat_receipt_is_uncertain_and_does_not_replay_the_report() {
        let (service, wire) = fixture().await;
        let remote = service.remote_playback().await.unwrap().unwrap();
        wire.reject_login.store(true, Ordering::SeqCst);
        let error = service
            .report_remote_playback(&report(&remote, 0, true))
            .await
            .unwrap_err();
        assert_eq!(error.code, "provider-failure");
        assert!(!error.retryable);
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn device_identity_survives_recreation_and_is_profile_and_platform_scoped() {
        let (service, wire) = fixture().await;
        let scope = &service.profile;
        let storage = &service.storage;
        let first =
            client_for_platform(scope, storage, wire.clone(), qqmusic_api::Platform::Desktop)
                .unwrap();
        let again =
            client_for_platform(scope, storage, wire.clone(), qqmusic_api::Platform::Desktop)
                .unwrap();
        assert_eq!(
            first.context().device().open_udid,
            again.context().device().open_udid
        );
        let mobile =
            client_for_platform(scope, storage, wire.clone(), qqmusic_api::Platform::Android)
                .unwrap();
        assert_ne!(
            first.context().device().open_udid,
            mobile.context().device().open_udid
        );
        let other = client_for_platform(
            &ProviderProfileKey::new("qqmusic", "other").unwrap(),
            storage,
            wire,
            qqmusic_api::Platform::Desktop,
        )
        .unwrap();
        assert_ne!(
            first.context().device().open_udid,
            other.context().device().open_udid
        );
    }

    #[tokio::test]
    async fn android_reuses_native_sessions_and_reports_pause() {
        let (service, wire) = fixture_for(qqmusic_api::Platform::Android).await;
        let remote = service.remote_playback().await.unwrap().unwrap();
        service
            .report_remote_playback(&report(&remote, 20_000, false))
            .await
            .unwrap();
        service.remote_playback().await.unwrap();
        let requests = wire.requests.lock().unwrap();
        let count = |method| {
            requests
                .iter()
                .filter(|(r, _)| r["req_0"]["method"] == method)
                .count()
        };
        assert_eq!(count("QIMEI"), 1);
        assert_eq!(count("GetSession"), 2, "one authenticated session and one anonymous catalog session; repeated reads reuse both");
        let (read, _) = requests
            .iter()
            .find(|(r, _)| r["req_0"]["method"] == "GetOtherPlatCurrentPlaylist")
            .unwrap();
        assert_eq!(read["comm"]["ct"], "11");
        assert_eq!(read["comm"]["uid"], "fixture-uid");
        assert_eq!(read["comm"]["sid"], "fixture-sid");
        assert_eq!(read["comm"]["QIMEI36"], "fixture-q36");
        assert!(!read["comm"]["OpenUDID"].as_str().unwrap().is_empty());
        let (write, retry) = requests
            .iter()
            .find(|(r, _)| r["req_0"]["method"] == "ListeningMusicReport")
            .unwrap();
        assert_eq!(*retry, RetryClass::Write);
        assert_eq!(write["req_0"]["param"]["pauseFlag"], true);
        assert_eq!(write["req_0"]["param"]["remainingTime"], 160_000);
        assert_eq!(write["comm"]["OpenUDID"], read["comm"]["OpenUDID"]);
    }

    #[tokio::test]
    async fn android_account_invalidation_also_cancels_session_bootstrap() {
        let (service, wire) = fixture_for(qqmusic_api::Platform::Android).await;
        wire.pending_session.store(true, Ordering::SeqCst);
        let read = tokio::spawn({
            let service = service.clone();
            async move { service.remote_playback().await }
        });
        tokio::time::timeout(Duration::from_secs(2), async {
            while !wire
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|(r, _)| r["req_0"]["method"] == "GetSession")
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        service.sign_out().await.unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(2), read)
            .await
            .unwrap()
            .unwrap()
            .is_err());
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn same_platform_snapshot_is_ignored() {
        let (service, wire) = fixture_for(qqmusic_api::Platform::Desktop).await;
        let timestamp = wire.timestamp.load(Ordering::SeqCst);
        *wire.snapshot_override.lock().unwrap() = Some(json!({
            "ct": 19, "listeningSongID": 2, "playList": [1, 2],
            "updateTimestampSec": timestamp, "keepSec": 60
        }));
        assert!(service.remote_playback().await.unwrap().is_none());
        *wire.snapshot_override.lock().unwrap() = Some(json!({
            "ct": 11, "listeningSongID": 2, "playList": [1, 2],
            "updateTimestampSec": timestamp, "keepSec": 60
        }));
        assert!(service.remote_playback().await.unwrap().is_some());

        let (android, wire) = fixture_for(qqmusic_api::Platform::Android).await;
        let timestamp = wire.timestamp.load(Ordering::SeqCst);
        for same in [1, 11] {
            *wire.snapshot_override.lock().unwrap() = Some(json!({
                "ct": same, "listeningSongID": 2, "playList": [1, 2],
                "updateTimestampSec": timestamp, "keepSec": 60
            }));
            assert!(android.remote_playback().await.unwrap().is_none());
        }
        *wire.snapshot_override.lock().unwrap() = Some(json!({
            "ct": 19, "listeningSongID": 2, "playList": [1, 2],
            "updateTimestampSec": timestamp, "keepSec": 60
        }));
        assert!(android.remote_playback().await.unwrap().is_some());
    }

    #[tokio::test]
    async fn track_info_type_marker_is_not_a_song_filter() {
        // Android's CgiGetTrackInfo marks the same songs as type 1; desktop as
        // type 0. Both must load the snapshot queue.
        let (service, wire) = fixture_for(qqmusic_api::Platform::Android).await;
        wire.track_type.store(1, Ordering::SeqCst);
        let remote = service.remote_playback().await.unwrap().unwrap();
        assert_eq!(remote.tracks.len(), 3);
        assert_eq!(
            remote
                .tracks
                .iter()
                .map(|s| s.provider.as_ref().unwrap().numeric_id.unwrap())
                .collect::<Vec<_>>(),
            vec![1, 2, 1]
        );
        assert_eq!(remote.current_song_id, "qqmusic:track:FIXTURE2");
        wire.track_type.store(0, Ordering::SeqCst);
        assert!(service.remote_playback().await.unwrap().is_some());
    }

    #[tokio::test]
    async fn account_invalidation_cancels_an_inflight_snapshot_read() {
        let (service, wire) = fixture().await;
        wire.pending_read.store(true, Ordering::SeqCst);
        let read = tokio::spawn({
            let service = service.clone();
            async move { service.remote_playback().await }
        });
        tokio::time::timeout(Duration::from_secs(2), async {
            while wire.requests.lock().unwrap().is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        service.sign_out().await.unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(2), read)
            .await
            .unwrap()
            .unwrap()
            .is_err());
        assert_eq!(wire.report_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn snapshot_exposes_matched_source_device() {
        let (service, wire) = fixture_for(qqmusic_api::Platform::Desktop).await;
        let timestamp = wire.timestamp.load(Ordering::SeqCst);
        *wire.device_list_override.lock().unwrap() = Some(json!({
            "itemList": [{
                "uid": "phone-a",
                "ct": 11,
                "text": "手机端 iQOO 13",
                "updateTimestampSec": timestamp,
                "closeSync": 0
            }]
        }));
        let remote = service.remote_playback().await.unwrap().unwrap();
        let source = remote
            .source_device
            .expect("device list entry should match");
        assert_eq!(source.uid, "phone-a");
        assert_eq!(source.name, "手机端 iQOO 13");
        assert_eq!(source.ct, 11);
    }

    #[tokio::test]
    async fn learned_own_uid_hides_self_but_allows_another_same_platform_device() {
        let (service, wire) = fixture_for(qqmusic_api::Platform::Desktop).await;
        let timestamp = wire.timestamp.load(Ordering::SeqCst);
        *wire.device_list_override.lock().unwrap() = Some(json!({
            "itemList": [{
                "uid": "own-pc",
                "ct": 19,
                "text": "PC端 PC",
                "updateTimestampSec": timestamp,
                "closeSync": 0
            }]
        }));
        // The first successful report learns this installation's device uid.
        let remote = service.remote_playback().await.unwrap().unwrap();
        service
            .report_remote_playback(&report(&remote, 0, true))
            .await
            .unwrap();
        assert_eq!(service.self_device_uid().as_deref(), Some("own-pc"));

        *wire.snapshot_override.lock().unwrap() = Some(json!({
            "ct": 19, "listeningSongID": 2, "playList": [1, 2],
            "updateTimestampSec": timestamp, "keepSec": 60
        }));
        assert!(service.remote_playback().await.unwrap().is_none());

        // A different PC account device remains a valid resume source.
        let older = timestamp - 10;
        *wire.device_list_override.lock().unwrap() = Some(json!({
            "itemList": [
                {"uid": "own-pc", "ct": 19, "text": "PC端 PC", "updateTimestampSec": timestamp, "closeSync": 0},
                {"uid": "other-pc", "ct": 19, "text": "PC端 DESKTOP", "updateTimestampSec": older, "closeSync": 0}
            ]
        }));
        *wire.snapshot_override.lock().unwrap() = Some(json!({
            "ct": 19, "listeningSongID": 2, "playList": [1, 2],
            "updateTimestampSec": older, "keepSec": 60
        }));
        let remote = service.remote_playback().await.unwrap().unwrap();
        assert_eq!(remote.source_device.unwrap().uid, "other-pc");
    }

    #[tokio::test]
    async fn device_list_failure_falls_back_to_platform_marker() {
        let (service, wire) = fixture_for(qqmusic_api::Platform::Desktop).await;
        let timestamp = wire.timestamp.load(Ordering::SeqCst);
        wire.fail_device_list.store(true, Ordering::SeqCst);
        *wire.snapshot_override.lock().unwrap() = Some(json!({
            "ct": 19, "listeningSongID": 2, "playList": [1, 2],
            "updateTimestampSec": timestamp, "keepSec": 60
        }));
        assert!(service.remote_playback().await.unwrap().is_none());
        *wire.snapshot_override.lock().unwrap() = Some(json!({
            "ct": 11, "listeningSongID": 2, "playList": [1, 2],
            "updateTimestampSec": timestamp, "keepSec": 60
        }));
        let remote = service.remote_playback().await.unwrap().unwrap();
        assert!(remote.source_device.is_none());
    }
}
