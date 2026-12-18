//! Read-only, provider-neutral song danmaku (bullet comments).
//!
//! A provider returns one time window at a time: callers ask again with the
//! previous window's end while playback approaches it. Offsets are whole
//! seconds from the start of the song, matching both QQ Music and the lyrics
//! timeline use case.
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::{ProviderCommandError, ProviderResult};

/// Maximum playback second accepted in a danmaku window request (24 hours).
const MAX_START_TIME_SEC: u32 = 86_400;
const MAX_CONTENT_CHARS: usize = 500;
const MAX_AUTHOR_CHARS: usize = 100;
const MAX_ITEMS_PER_WINDOW: usize = 2_000;
const MAX_TOTAL: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SongDanmakuRequest {
    pub song_id: String,
    /// Playback position in whole seconds. The provider returns the window
    /// that starts at or before this position.
    pub start_time_sec: u32,
}

impl SongDanmakuRequest {
    pub fn validate(&self) -> ProviderResult<()> {
        if self.song_id.trim().is_empty()
            || self.song_id.len() > 4096
            || self.start_time_sec > MAX_START_TIME_SEC
        {
            return Err(ProviderCommandError::invalid_request(
                "invalid danmaku request",
            ));
        }
        Ok(())
    }
}

/// One bullet comment in a window.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongDanmaku {
    pub id: String,
    pub content: String,
    /// Offset from the beginning of the song, in seconds.
    pub offset_sec: u32,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub hot: u32,
}

impl SongDanmaku {
    fn sanitize(&mut self) {
        self.content = self
            .content
            .trim()
            .chars()
            .take(MAX_CONTENT_CHARS)
            .collect();
        self.author = self.author.trim().chars().take(MAX_AUTHOR_CHARS).collect();
        self.offset_sec = self.offset_sec.min(MAX_START_TIME_SEC);
        self.hot = self.hot.min(99_999);
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongDanmakuWindow {
    pub items: Vec<SongDanmaku>,
    pub start_time_sec: u32,
    pub end_time_sec: u32,
    pub total: u64,
    pub has_more: bool,
}

impl SongDanmakuWindow {
    /// Validate identity and sanitize display fields. Callers use the returned
    /// `end_time_sec` to request the next window when playback approaches it.
    pub fn bounded(mut self) -> ProviderResult<Self> {
        if self.end_time_sec < self.start_time_sec || self.items.len() > MAX_ITEMS_PER_WINDOW {
            return Err(ProviderCommandError::adapter("invalid danmaku window"));
        }
        let mut ids = std::collections::HashSet::new();
        self.items.retain_mut(|item| {
            if item.content.trim().is_empty() {
                return false;
            }
            item.sanitize();
            if item.id.trim().is_empty() || item.id.len() > 256 || !ids.insert(item.id.clone()) {
                return false;
            }
            true
        });
        self.total = self.total.min(MAX_TOTAL);
        Ok(self)
    }
}

#[async_trait]
pub trait DanmakuProvider: Send + Sync {
    async fn song_danmaku(&self, request: SongDanmakuRequest) -> ProviderResult<SongDanmakuWindow>;

    async fn song_danmaku_with_cancellation(
        &self,
        request: SongDanmakuRequest,
        cancellation: tokio_util::sync::CancellationToken,
    ) -> ProviderResult<SongDanmakuWindow> {
        tokio::select! {
            biased;
            _ = cancellation.cancelled() => Err(ProviderCommandError::adapter("danmaku read cancelled")),
            result = self.song_danmaku(request) => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_request_bounds() {
        let mut request: SongDanmakuRequest = serde_json::from_value(json!({
            "songId": "002OKIox28ad9a", "startTimeSec": 0
        }))
        .unwrap();
        assert!(request.validate().is_ok());
        request.start_time_sec = MAX_START_TIME_SEC + 1;
        assert!(request.validate().is_err());
        request.start_time_sec = 0;
        request.song_id = "  ".to_owned();
        assert!(request.validate().is_err());
    }

    #[test]
    fn bounds_window_and_skips_empty_or_duplicate_rows() {
        let window: SongDanmakuWindow = serde_json::from_value(json!({
            "items": [
                {"id": "a", "content": " hello ", "offsetSec": 12, "author": "listener", "hot": 1},
                {"id": "a", "content": "duplicate", "offsetSec": 13},
                {"id": "b", "content": "   ", "offsetSec": 14}
            ],
            "startTimeSec": 0,
            "endTimeSec": 299,
            "total": u64::MAX,
            "hasMore": true
        }))
        .unwrap();
        let bounded = window.bounded().unwrap();
        assert_eq!(bounded.items.len(), 1);
        assert_eq!(bounded.items[0].content, "hello");
        assert_eq!(bounded.total, MAX_TOTAL);
    }

    #[test]
    fn rejects_reversed_windows() {
        let window: SongDanmakuWindow = serde_json::from_value(json!({
            "items": [], "startTimeSec": 300, "endTimeSec": 299, "total": 0, "hasMore": true
        }))
        .unwrap();
        assert!(window.bounded().is_err());
    }
}
