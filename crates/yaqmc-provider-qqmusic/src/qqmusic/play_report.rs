//! Android listening duration report (`imusic_tj`) from real local playback.
use super::*;
use qqmusic_api::models::play_report::PlayDurationReportRequest;
use yaqmc_provider_api::PlayDurationReport;

const PLAY_REPORT_VKEY_TTL_MS: u64 = 15 * 60 * 1_000;
const PLAY_REPORT_VKEY_CAPACITY: usize = 512;
const MAX_REPORTED_SECONDS: u64 = 86_400;

impl QQMusicClient {
    /// Remember the short-lived `vkey` from a resolved playback URL so a later
    /// listening report can attach it without resolving the source again.
    pub(super) fn remember_play_report_vkey(&self, track_id: &str, url: &str) {
        let Ok(parsed) = reqwest::Url::parse(url) else {
            return;
        };
        let Some(vkey) = parsed
            .query_pairs()
            .find(|(key, _)| key == "vkey")
            .map(|(_, value)| value.into_owned())
        else {
            return;
        };
        if vkey.is_empty() || vkey.len() > 4_096 {
            return;
        }
        let mut cache = self
            .play_report_vkeys
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if cache.len() >= PLAY_REPORT_VKEY_CAPACITY {
            cache.clear();
        }
        cache.insert(track_id.to_owned(), (vkey, unix_timestamp_ms()));
    }

    fn play_report_vkey(&self, track_id: &str) -> String {
        let mut cache = self
            .play_report_vkeys
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = unix_timestamp_ms();
        let value = cache.get(track_id).and_then(|(vkey, at)| {
            (now.saturating_sub(*at) <= PLAY_REPORT_VKEY_TTL_MS).then(|| vkey.clone())
        });
        if value.is_none() {
            cache.remove(track_id);
        }
        value.unwrap_or_default()
    }
}

impl QQMusicService {
    /// Publish one track's listened duration to the Android stat gateway.
    pub(crate) async fn publish_play_duration_report(
        &self,
        report: &PlayDurationReport,
    ) -> Result<(), QQMusicError> {
        let context = self.auth.capture_account_context().await?;
        self.prepare_playback_session(context.epoch.generation);
        if report.song_id == 0
            || report.played_seconds == 0
            || report.played_seconds > MAX_REPORTED_SECONDS
        {
            return Err(QQMusicError::InvalidRequest);
        }
        if context.epoch.generation != report.account_generation {
            return Err(QQMusicError::Cancelled);
        }
        let song_id = i64::try_from(report.song_id).map_err(|_| QQMusicError::InvalidRequest)?;
        let mut request = PlayDurationReportRequest::new(
            song_id,
            report.played_seconds,
            report.audio_duration_ms,
        );
        request.vkey = self.client.play_report_vkey(&report.track_id);
        request.co_singer = report.co_singer.clone();
        let credential = crate::qmapi::credential::credential_from_session(&context.session)?;
        let client = &self.device_playback_client;
        self.auth.ensure_current(&context.epoch).await?;
        let write = client.play_report.report_play_duration(
            &request,
            &credential,
            context.cancellation.clone(),
        );
        let receipt = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(QQMusicError::OutcomeUnknown),
            result = write => result.map_err(|_| QQMusicError::OutcomeUnknown)?,
        };
        self.auth
            .ensure_current(&context.epoch)
            .await
            .map_err(|_| QQMusicError::OutcomeUnknown)?;
        if !receipt.is_success() {
            return Err(QQMusicError::OutcomeUnknown);
        }
        self.persist_playback_device()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vkey_cache_reads_query_and_expires() {
        let client = QQMusicClient::new().expect("client");
        client.remember_play_report_vkey(
            "track",
            "https://cdn.example.invalid/song.flac?vkey=KEY123&guid=1",
        );
        assert_eq!(client.play_report_vkey("track"), "KEY123");
        assert_eq!(client.play_report_vkey("missing"), "");
        client
            .play_report_vkeys
            .lock()
            .unwrap()
            .insert("track".into(), ("OLD".into(), 0));
        assert_eq!(client.play_report_vkey("track"), "");
    }
}
