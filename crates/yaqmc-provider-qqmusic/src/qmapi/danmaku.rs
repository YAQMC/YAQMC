//! Read-only QQ Music danmaku through the pinned client's CGI boundary.
use qqmusic_api::Client;
use yaqmc_provider_api::{SongDanmaku, SongDanmakuRequest, SongDanmakuWindow};

use super::cgi::map_qmapi_error;
use crate::qqmusic::QQMusicError;

pub(crate) async fn song_danmaku_with_cancellation(
    client: &Client,
    request: &SongDanmakuRequest,
    cancellation: tokio_util::sync::CancellationToken,
) -> Result<SongDanmakuWindow, QQMusicError> {
    request
        .validate()
        .map_err(|_| QQMusicError::InvalidRequest)?;
    let data = client
        .song
        .get_bullets_with_cancellation(&request.song_id, request.start_time_sec, cancellation)
        .await
        .map_err(map_qmapi_error)?;
    decode_window(data)
}

fn decode_window(
    data: qqmusic_api::models::song::GetFeedBulletsResponse,
) -> Result<SongDanmakuWindow, QQMusicError> {
    let items = data
        .normal
        .into_iter()
        .filter(|bullet| !bullet.content.trim().is_empty())
        .map(|bullet| SongDanmaku {
            id: bullet.id,
            content: bullet.content,
            offset_sec: u32::try_from(bullet.offset).unwrap_or(0),
            author: bullet.usr.nick,
            hot: u32::try_from(bullet.hot).unwrap_or(0),
        })
        .collect();
    SongDanmakuWindow {
        items,
        start_time_sec: u32::try_from(data.start_time).unwrap_or(0),
        end_time_sec: u32::try_from(data.end_time).unwrap_or(0),
        total: u64::try_from(data.total).unwrap_or(0),
        has_more: data.has_more != 0,
    }
    .bounded()
    .map_err(|_| QQMusicError::SchemaChanged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qqmusic_api::{ApiTransport, HttpBody, Platform, TransportRequest, TransportResponse};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn maps_bullets_windows_and_tolerates_null_items() {
        let transport = Arc::new(FixtureTransport::default());
        let client = Client::new_with_transport(None, Some(Platform::Web), transport);
        let request = SongDanmakuRequest {
            song_id: "002OKIox28ad9a".to_owned(),
            start_time_sec: 0,
        };
        let window = song_danmaku_with_cancellation(
            &client,
            &request,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("danmaku window should decode");
        assert_eq!(window.start_time_sec, 0);
        assert_eq!(window.end_time_sec, 299);
        assert_eq!(window.items.len(), 1);
        assert_eq!(window.items[0].content, "hello");
        assert_eq!(window.items[0].offset_sec, 12);
        assert_eq!(window.items[0].author, "Listener");

        let empty_request = SongDanmakuRequest {
            song_id: "002OKIox28ad9a".to_owned(),
            start_time_sec: 300,
        };
        let empty = song_danmaku_with_cancellation(
            &client,
            &empty_request,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .expect("null normal should decode as an empty window");
        assert!(empty.items.is_empty());
    }

    #[tokio::test]
    async fn cancelled_danmaku_reads_never_reach_the_transport() {
        let transport = Arc::new(FixtureTransport::default());
        let client = Client::new_with_transport(None, Some(Platform::Web), transport.clone());
        let cancellation = tokio_util::sync::CancellationToken::new();
        cancellation.cancel();
        assert!(matches!(
            song_danmaku_with_cancellation(
                &client,
                &SongDanmakuRequest {
                    song_id: "002OKIox28ad9a".to_owned(),
                    start_time_sec: 0,
                },
                cancellation
            )
            .await,
            Err(QQMusicError::Cancelled)
        ));
        assert!(transport.calls.lock().unwrap().is_empty());
    }

    #[derive(Default)]
    struct FixtureTransport {
        calls: Mutex<Vec<serde_json::Value>>,
    }

    #[async_trait::async_trait]
    impl ApiTransport for FixtureTransport {
        async fn execute(
            &self,
            request: TransportRequest,
        ) -> qqmusic_api::Result<TransportResponse> {
            let HttpBody::Json(payload) = request.body else {
                panic!("JSON CGI request expected");
            };
            self.calls.lock().unwrap().push(payload.clone());
            let p = &payload["req_0"]["param"];
            let start = p["startTime"].as_u64().unwrap_or(0);
            let data = if start >= 300 {
                json!({
                    "subjectId": "002OKIox28ad9a",
                    "subjectType": 0,
                    "startTime": 300,
                    "endTime": 599,
                    "total": 0,
                    "hasMore": 1,
                    "normal": null,
                    "vip": null
                })
            } else {
                json!({
                    "subjectId": "002OKIox28ad9a",
                    "subjectType": 0,
                    "startTime": 0,
                    "endTime": 299,
                    "total": 2,
                    "hasMore": 1,
                    "normal": [
                        {"id": "a", "content": "hello", "offset": 12, "hot": 0, "usr": {"nick": "Listener"}},
                        {"id": "b", "content": "   ", "offset": 13, "hot": 0, "usr": {"nick": "Empty"}}
                    ],
                    "vip": null
                })
            };
            Ok(TransportResponse {
                status: 200,
                final_url: request.url,
                headers: Vec::new(),
                body: serde_json::to_vec(&json!({
                    "code": 0,
                    "req_0": {"code": 0, "data": data}
                }))
                .unwrap(),
            })
        }
    }
}
