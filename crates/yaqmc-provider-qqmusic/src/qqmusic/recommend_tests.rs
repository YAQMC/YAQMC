//! 首页推荐歌单的来源契约. 只注入本地 transport, 不触网.
//!
//! 回归背景: web 首页 feed 把“账号自己的歌单”(shelf 202 `最近常听`) 和
//! “广场推荐歌单”(shelf 203) 放在同一个响应里, 早先按 `type=500` 全收,
//! 于是用户自建/收藏的歌单排在了“推荐歌单”最前面.

use super::*;
use std::collections::VecDeque;
use std::sync::Mutex;

fn blocked_legacy_http() -> Client {
    // 这些用例必须走注入的 library transport, 历史直连请求要就地失败.
    Client::builder()
        .no_proxy()
        .proxy(reqwest::Proxy::all("http://127.0.0.1:0").unwrap())
        .build()
        .unwrap()
}

struct FeedTransport {
    feed_pages: Mutex<VecDeque<Value>>,
    square: Value,
    feed_requests: Mutex<Vec<Value>>,
    square_requests: Mutex<Vec<Value>>,
}

#[async_trait]
impl qqmusic_api::ApiTransport for FeedTransport {
    async fn execute(
        &self,
        request: qqmusic_api::TransportRequest,
    ) -> qqmusic_api::Result<qqmusic_api::TransportResponse> {
        assert_eq!(request.url, "https://u.y.qq.com/cgi-bin/musicu.fcg");
        let qqmusic_api::HttpBody::Json(payload) = request.body else {
            panic!("home recommendations must use the library CGI transport");
        };
        let module = payload["req_0"]["module"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let data = match module.as_str() {
            "music.recommend.RecommendFeed" => {
                assert_eq!(payload["req_0"]["method"], "get_recommend_feed");
                assert_eq!(payload["req_0"]["param"]["direction"], 0);
                self.feed_requests.lock().unwrap().push(payload.clone());
                self.feed_pages
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("unexpected extra feed page")
            }
            "music.playlist.PlaylistSquare" => {
                assert_eq!(payload["req_0"]["method"], "GetRecommendFeed");
                self.square_requests.lock().unwrap().push(payload.clone());
                self.square.clone()
            }
            other => panic!("unexpected module {other}"),
        };
        Ok(qqmusic_api::TransportResponse {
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

fn fixture(feed_pages: Vec<Value>) -> (QQMusicClient, Arc<FeedTransport>) {
    let transport = Arc::new(FeedTransport {
        feed_pages: Mutex::new(feed_pages.into()),
        square: json!({"retcode": 0, "List": [{"Playlist": {"basic": {
            "tid": 7000001,
            "dissname": "Square pick",
            "desc": "Public square recommendation",
            "cover": "https://y.gtimg.cn/square.jpg",
            "creator": "QQ Music"
        }}}]}),
        feed_requests: Mutex::new(Vec::new()),
        square_requests: Mutex::new(Vec::new()),
    });
    let catalog = qqmusic_api::Client::new_with_transport(
        None,
        Some(qqmusic_api::Platform::Web),
        transport.clone(),
    );
    (
        QQMusicClient {
            http: blocked_legacy_http(),
            songlist_catalog: catalog.clone(),
            songlist_transport: transport.clone(),
            catalog,
            play_report_vkeys: Default::default(),
        },
        transport,
    )
}

fn card(id: &str, type_code: i64, title: &str) -> Value {
    json!({
        "id": id,
        "type": type_code,
        "subtype": 0,
        "title": title,
        "subtitle": "",
        "cover": "https://y.gtimg.cn/card.jpg",
        // 推荐楼层只下发播放量, 没有作者.
        "miscellany": {"cnt_content": "9.8W 播放"}
    })
}

fn shelf(id: i64, cards: Vec<Value>) -> Value {
    json!({
        "id": id,
        "title_template": "",
        "title_content": "",
        "v_niche": [{"v_card": cards}]
    })
}

fn playlists(cards: &[(&str, &str)]) -> Vec<Value> {
    cards
        .iter()
        .map(|(id, title)| card(id, 500, title))
        .collect()
}

fn page(shelves: Vec<Value>) -> Value {
    json!({"retcode": 0, "v_shelf": shelves})
}

fn session() -> QQSession {
    QQSession {
        uin: "10001".to_owned(),
        cookie_header: "qm_keyst=W_Xsynthetic; uin=10001".to_owned(),
    }
}

#[tokio::test]
async fn recommended_songlists_ignore_account_owned_shelves() {
    // 真实页序: 201 为你打造(功能入口) -> 202 最近常听(账号自己的歌单) ->
    // 204 更多为你推荐(入口卡) -> 203 推荐歌单.
    let (client, transport) = fixture(vec![page(vec![
        shelf(
            201,
            playlists(&[("5505165762", "每日30首"), ("7437394226", "新歌推荐")]),
        ),
        shelf(
            202,
            playlists(&[
                ("9785237382", "baka"),
                ("9785237525", "besong"),
                ("9391634211", "纯音乐"),
            ]),
        ),
        shelf(204, vec![card("", -1, "更多为你推荐")]),
        shelf(
            203,
            playlists(&[
                ("7541483289", "学生时代，你是否有很多遗憾"),
                ("7662289690", "欧美小清新，藏不住的轻松快乐"),
            ]),
        ),
    ])]);

    let playlists = client
        .personalized_songlists(&session(), 2)
        .await
        .expect("personalized songlists");

    assert_eq!(
        playlists
            .iter()
            .map(|playlist| playlist.title.as_str())
            .collect::<Vec<_>>(),
        ["学生时代，你是否有很多遗憾", "欧美小清新，藏不住的轻松快乐"],
        "只有推荐歌单 shelf 的卡片能进推荐位"
    );
    assert!(
        playlists
            .iter()
            .all(|playlist| !["baka", "besong", "纯音乐", "更多为你推荐"]
                .contains(&playlist.title.as_str())),
        "账号自建歌单与入口卡不能出现在推荐歌单里"
    );
    assert!(
        playlists
            .iter()
            .all(|playlist| playlist.owner.display_name == "9.8W 播放"),
        "推荐卡片用服务端下发的播放量当副标题, 而不是伪造的作者名"
    );
    assert_eq!(transport.square_requests.lock().unwrap().len(), 0);
    assert_eq!(transport.feed_requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn recommended_songlists_dedupe_repeated_pages() {
    // 服务端在后续页会重复下发同一批 shelf, 歌单 id 必须去重.
    let (client, transport) = fixture(vec![
        page(vec![shelf(203, playlists(&[("1001", "First pick")]))]),
        page(vec![shelf(
            203,
            playlists(&[("1001", "First pick"), ("1002", "Second pick")]),
        )]),
    ]);

    let playlists = client
        .personalized_songlists(&session(), 2)
        .await
        .expect("personalized songlists");

    assert_eq!(
        playlists
            .iter()
            .map(|playlist| playlist.id.as_str())
            .collect::<Vec<_>>(),
        ["qqmusic:playlist:1001", "qqmusic:playlist:1002"]
    );
    assert_eq!(
        transport.feed_requests.lock().unwrap().len(),
        2,
        "第二页还有新歌单, 应该继续翻页直到拿满"
    );
}

#[tokio::test]
async fn recommended_songlists_continue_when_a_page_omits_recommend_shelves() {
    // 真实响应里中间页偶尔只有 201/202 等账号楼层, 没有 203 推荐歌单.
    // 这种页不能当成翻页终点, 否则整个“推荐歌单”只剩第一页的 6 张.
    let (client, transport) = fixture(vec![
        page(vec![shelf(203, playlists(&[("1001", "First pick")]))]),
        page(vec![shelf(201, playlists(&[("5505165762", "每日30首")]))]),
        page(vec![shelf(203, playlists(&[("1002", "Second pick")]))]),
    ]);

    let playlists = client
        .personalized_songlists(&session(), 2)
        .await
        .expect("personalized songlists");

    assert_eq!(
        playlists
            .iter()
            .map(|playlist| playlist.id.as_str())
            .collect::<Vec<_>>(),
        ["qqmusic:playlist:1001", "qqmusic:playlist:1002"]
    );
    assert_eq!(
        transport.feed_requests.lock().unwrap().len(),
        3,
        "中间页漏掉 203 时应继续翻到下一页"
    );
}

#[tokio::test]
async fn recommended_songlists_fill_partial_feed_from_square() {
    // 翻完页数上限仍不足目标数量时, 用公共广场推荐补齐, 避免区段只剩一行.
    let (client, transport) = fixture(vec![
        page(vec![shelf(203, playlists(&[("1001", "First pick")]))]),
        page(Vec::new()),
    ]);

    let playlists = client
        .personalized_songlists(&session(), 2)
        .await
        .expect("personalized songlists");

    assert_eq!(
        playlists
            .iter()
            .map(|playlist| playlist.title.as_str())
            .collect::<Vec<_>>(),
        ["First pick", "Square pick"]
    );
    assert_eq!(transport.feed_requests.lock().unwrap().len(), 2);
    assert_eq!(transport.square_requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn recommended_songlists_fall_back_to_the_square_without_recommend_shelves() {
    // feed 只有账号自有 shelf 时, 不能把用户自己的歌单当推荐, 直接回退广场推荐.
    let (client, transport) = fixture(vec![
        page(vec![
            shelf(201, playlists(&[("5505165762", "每日30首")])),
            shelf(202, playlists(&[("9785237382", "baka")])),
        ]),
        page(Vec::new()),
    ]);

    let playlists = client
        .personalized_songlists(&session(), 6)
        .await
        .expect("personalized songlists");

    assert_eq!(
        playlists
            .iter()
            .map(|playlist| playlist.title.as_str())
            .collect::<Vec<_>>(),
        ["Square pick"]
    );
    assert_eq!(transport.feed_requests.lock().unwrap().len(), 2);
    assert_eq!(transport.square_requests.lock().unwrap().len(), 1);
}
