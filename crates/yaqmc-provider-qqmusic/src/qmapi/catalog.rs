//! Typed qm-api-rs catalog boundary.
//!
//! Protocol construction and compatibility decoding live in qm-api-rs. This
//! adapter aggregates bounded pages and validates identities for application use.

use qqmusic_api::{models::base::Singer, Client};

use crate::qmapi::cgi::map_qmapi_error;
use crate::qqmusic::QQMusicError;
use yaqmc_provider_api::ArtistCatalogKind;

const TOP_ENTITY_LIMIT: i64 = 20;
const ALBUM_TRACK_PAGE_SIZE: i64 = 100;
const MAX_ALBUM_TRACK_PAGES: u32 = 100;
// Podcasts and audiobooks are returned as `人声音频` albums with thousands of
// episodes. Their detail page only needs a bounded first page instead of an
// eager full album crawl.
const AUDIO_ALBUM_TRACK_LIMIT: usize = ALBUM_TRACK_PAGE_SIZE as usize;
const SONGLIST_TRACK_PAGE_SIZE: i64 = 100;
const MAX_SONGLIST_TRACK_PAGES: u32 = 100;

pub(crate) struct AlbumCatalog {
    pub detail: qqmusic_api::models::album::AlbumDetail,
    pub singers: Vec<Singer>,
    pub tracks: Vec<qqmusic_api::Song>,
}

pub(crate) struct ArtistCatalog {
    pub info: qqmusic_api::models::singer::HomepageHeaderResponse,
    pub description: qqmusic_api::models::singer::SingerDetailResponse,
    pub top_songs: Vec<qqmusic_api::Song>,
    pub albums: Vec<qqmusic_api::models::singer::AlbumBrief>,
}

pub(crate) enum ArtistCatalogPage {
    Songs {
        total: i64,
        items: Vec<qqmusic_api::Song>,
    },
    Albums {
        total: i64,
        items: Vec<qqmusic_api::models::singer::AlbumBrief>,
    },
    Mvs {
        total: i64,
        items: Vec<qqmusic_api::models::singer::VideoBrief>,
    },
}

pub(crate) use qqmusic_api::models::search::{
    SonglistSearchItem as PlaylistSearchItem, SonglistSearchPage as PlaylistSearchPage,
};

async fn artist_album_list(
    client: &Client,
    mid: &str,
    number: i64,
    page: i64,
) -> Result<qqmusic_api::models::singer::SingerAlbumListResponse, QQMusicError> {
    client
        .singer
        .get_album_list(mid, number, page)
        .await
        .map_err(map_qmapi_error)
}

pub(crate) async fn playlist_search(
    client: &Client,
    query: &str,
    page: u32,
    limit: u32,
) -> Result<PlaylistSearchPage, QQMusicError> {
    let response = client
        .search
        .search_songlists(query, i64::from(limit), i64::from(page))
        .await
        .map_err(map_qmapi_error)?;
    if page == 1 && response.total > 0 && response.items.is_empty() {
        return Err(QQMusicError::SchemaChanged);
    }
    Ok(response)
}

pub(crate) async fn songlist(
    client: &Client,
    id: i64,
) -> Result<qqmusic_api::models::songlist::GetSonglistDetailResponse, QQMusicError> {
    if id <= 0 {
        return Err(QQMusicError::InvalidRequest);
    }
    let mut response = client
        .songlist
        .get_detail(id, 0, SONGLIST_TRACK_PAGE_SIZE, 1, false, true, true)
        .await
        .map_err(map_qmapi_error)?;
    validate_songlist_page(&response, id)?;
    let mut page = 1_u32;

    loop {
        // 服务端会按版权/下架过滤条目, `total` 往往大于实际能翻到的曲目数, 因此
        // `hasmore` 也是完成信号 —— 只按 `songs.len() >= total` 判断会让大歌单
        // (实测 654 首只翻得到 598 首) 一直翻到空页并误报 schema 变更.
        let total = usize::try_from(response.total.max(0)).unwrap_or(usize::MAX);
        let complete =
            response.hasmore <= 0 || (response.total > 0 && response.songs.len() >= total);
        if complete {
            return Ok(response);
        }
        if page >= MAX_SONGLIST_TRACK_PAGES {
            return Err(QQMusicError::SchemaChanged);
        }

        page = page.saturating_add(1);
        let next = client
            .songlist
            .get_detail(
                id,
                0,
                SONGLIST_TRACK_PAGE_SIZE,
                i64::from(page),
                false,
                true,
                true,
            )
            .await
            .map_err(map_qmapi_error)?;
        validate_songlist_page(&next, id)?;
        if next.songs.is_empty() {
            // 服务端过滤后窗口为空 = 已经走到列表末尾, 交付已收集到的部分,
            // 而不是把整张歌单判成不可用.
            response.hasmore = 0;
            return Ok(response);
        }
        response.total = response.total.max(next.total);
        response.hasmore = next.hasmore;
        response.songs.extend(next.songs);
    }
}

fn validate_songlist_page(
    page: &qqmusic_api::models::songlist::GetSonglistDetailResponse,
    requested_id: i64,
) -> Result<(), QQMusicError> {
    if page.code != 0
        || page.subcode != 0
        || page.total < 0
        || page.hasmore < 0
        || (page.info.base.id > 0 && page.info.base.id != requested_id)
    {
        return Err(QQMusicError::SchemaChanged);
    }
    Ok(())
}

pub(crate) async fn artist_catalog_page(
    client: &Client,
    mid: &str,
    kind: ArtistCatalogKind,
    page: u32,
    limit: u32,
) -> Result<ArtistCatalogPage, QQMusicError> {
    let number = i64::from(limit);
    let page = i64::from(page);
    if number <= 0 || page <= 0 {
        return Err(QQMusicError::InvalidRequest);
    }
    match kind {
        ArtistCatalogKind::Song => {
            let response = client
                .singer
                .get_songs_list(mid, number, page)
                .await
                .map_err(map_qmapi_error)?;
            if response.singer_mid.trim() != mid {
                return Err(QQMusicError::SchemaChanged);
            }
            Ok(ArtistCatalogPage::Songs {
                total: response.total_num,
                items: response.song_list,
            })
        }
        ArtistCatalogKind::Album => {
            let response = artist_album_list(client, mid, number, page).await?;
            if response.singer_mid.trim() != mid {
                return Err(QQMusicError::SchemaChanged);
            }
            Ok(ArtistCatalogPage::Albums {
                total: response.total,
                items: response.album_list,
            })
        }
        ArtistCatalogKind::Mv => {
            let response = client
                .singer
                .get_mv_list(mid, number, page)
                .await
                .map_err(map_qmapi_error)?;
            if response.total < 0
                || (response.total > 0
                    && page <= response.total.saturating_add(number - 1) / number
                    && response.mv_list.is_empty())
            {
                return Err(QQMusicError::SchemaChanged);
            }
            Ok(ArtistCatalogPage::Mvs {
                total: response.total,
                items: response.mv_list,
            })
        }
    }
}

pub(crate) async fn song(client: &Client, mid: &str) -> Result<qqmusic_api::Song, QQMusicError> {
    let response = client.song.get_detail(mid).await.map_err(map_qmapi_error)?;
    if response.track.mid.trim().is_empty()
        || (response.track.name.trim().is_empty() && response.track.title.trim().is_empty())
    {
        return Err(QQMusicError::NotFound);
    }
    Ok(response.track)
}

pub(crate) async fn album(client: &Client, mid: &str) -> Result<AlbumCatalog, QQMusicError> {
    let response = client
        .album
        .get_detail(mid)
        .await
        .map_err(map_qmapi_error)?;
    let detail = response.album;
    let singers = response.singers;
    if detail.base.mid.trim().is_empty()
        && detail.base.id <= 0
        && detail.base.name.trim().is_empty()
        && detail.base.title.trim().is_empty()
    {
        return Err(QQMusicError::NotFound);
    }

    let audio_album = detail.album_type.trim() == "人声音频";
    let mut tracks = Vec::new();
    let mut page = 1_u32;
    loop {
        if page > MAX_ALBUM_TRACK_PAGES {
            return Err(QQMusicError::SchemaChanged);
        }
        let response = client
            .album
            .get_song(mid, ALBUM_TRACK_PAGE_SIZE, i64::from(page))
            .await
            .map_err(map_qmapi_error)?;
        let total = response.total_num.max(0) as usize;
        let target_tracks = if audio_album {
            total.min(AUDIO_ALBUM_TRACK_LIMIT)
        } else {
            total
        };
        let page_len = response.song_list.len();
        tracks.extend(response.song_list);

        if target_tracks == 0 || tracks.len() >= target_tracks {
            break;
        }
        if page_len == 0 {
            return Err(QQMusicError::SchemaChanged);
        }
        page = page.saturating_add(1);
    }

    Ok(AlbumCatalog {
        detail,
        singers,
        tracks,
    })
}

pub(crate) async fn artist(client: &Client, mid: &str) -> Result<ArtistCatalog, QQMusicError> {
    let info = client.singer.get_info(mid).await.map_err(map_qmapi_error)?;
    if info.singer.mid.trim().is_empty()
        && info.singer.id <= 0
        && info.singer.name.trim().is_empty()
    {
        return Err(QQMusicError::NotFound);
    }

    let mids = vec![mid.to_owned()];
    let description = client
        .singer
        .get_desc(&mids, true, true, true, true, false)
        .await
        .map_err(map_qmapi_error)?;
    let songs = client
        .singer
        .get_songs_list(mid, TOP_ENTITY_LIMIT, 1)
        .await
        .map_err(map_qmapi_error)?;
    let albums = artist_album_list(client, mid, TOP_ENTITY_LIMIT, 1).await?;

    Ok(ArtistCatalog {
        info,
        description,
        top_songs: songs.song_list,
        albums: albums.album_list,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use qqmusic_api::{ApiTransport, Client, Platform, TransportRequest, TransportResponse};
    use yaqmc_provider_api::ArtistCatalogKind;

    const SYNTHETIC_SONGLIST_ID: i64 = 7_654_321;

    #[derive(Default)]
    struct FixtureTransport {
        calls: Mutex<Vec<usize>>,
        requests: Mutex<Vec<serde_json::Value>>,
    }

    impl FixtureTransport {
        fn calls(&self) -> Vec<usize> {
            self.calls.lock().expect("fixture call lock").clone()
        }

        fn requests(&self) -> Vec<serde_json::Value> {
            self.requests.lock().expect("fixture request lock").clone()
        }
    }

    #[async_trait]
    impl ApiTransport for FixtureTransport {
        async fn execute(
            &self,
            request: TransportRequest,
        ) -> qqmusic_api::Result<TransportResponse> {
            let call_index = {
                let mut calls = self.calls.lock().expect("fixture call lock");
                let index = calls.len();
                calls.push(index);
                index
            };
            let qqmusic_api::HttpBody::Json(payload) = request.body else {
                panic!("typed catalog request must use JSON body");
            };
            self.requests
                .lock()
                .expect("fixture request lock")
                .push(payload.clone());

            let fixture = if payload.get("qimeiParams").is_some() {
                assert_eq!(call_index, 4, "qimei request must follow album pages");
                &include_bytes!("../../tests/fixtures/qqmusic/catalog/artist-qimei.json")[..]
            } else {
                assert_eq!(request.url, "https://u.y.qq.com/cgi-bin/musicu.fcg");
                let req = &payload["req_0"];
                let module = req["module"].as_str().unwrap_or_default();
                let method = req["method"].as_str().unwrap_or_default();
                match (module, method) {
                    ("music.pf_song_detail_svr", "get_song_detail_yqq") => {
                        assert_eq!(req["param"]["song_mid"], "SONG_MID");
                        &include_bytes!("../../tests/fixtures/qqmusic/catalog/song-detail.json")[..]
                    }
                    ("music.musichallAlbum.AlbumInfoServer", "GetAlbumDetail") => {
                        assert_eq!(req["param"]["albumMId"], "ALBUM_MID");
                        &include_bytes!("../../tests/fixtures/qqmusic/catalog/album-detail.json")[..]
                    }
                    ("music.musichallAlbum.AlbumSongList", "GetAlbumSongList") => {
                        assert_eq!(req["param"]["albumMid"], "ALBUM_MID");
                        assert_eq!(req["param"]["num"], 100);
                        assert!(matches!(req["param"]["begin"].as_i64(), Some(0 | 100)));
                        if req["param"]["begin"] == 0 {
                            &include_bytes!(
                                "../../tests/fixtures/qqmusic/catalog/album-songs-page-1.json"
                            )[..]
                        } else {
                            &include_bytes!(
                                "../../tests/fixtures/qqmusic/catalog/album-songs-page-2.json"
                            )[..]
                        }
                    }
                    ("music.getSession.session", "GetSession") => {
                        assert_eq!(call_index, 5);
                        &include_bytes!("../../tests/fixtures/qqmusic/catalog/artist-session.json")
                            [..]
                    }
                    ("music.UnifiedHomepage.UnifiedHomepageSrv", "GetHomepageHeader") => {
                        assert_eq!(req["param"]["SingerMid"], "ARTIST_MID");
                        &include_bytes!("../../tests/fixtures/qqmusic/catalog/artist-info.json")[..]
                    }
                    ("music.musichallSinger.SingerInfoInter", "GetSingerDetail") => {
                        assert_eq!(
                            req["param"]["singer_mids"],
                            serde_json::json!(["ARTIST_MID"])
                        );
                        &include_bytes!(
                            "../../tests/fixtures/qqmusic/catalog/artist-description.json"
                        )[..]
                    }
                    ("musichall.song_list_server", "GetSingerSongList") => {
                        assert_eq!(req["param"]["singerMid"], "ARTIST_MID");
                        assert!(matches!(
                            (
                                req["param"]["number"].as_i64(),
                                req["param"]["begin"].as_i64()
                            ),
                            (Some(20), Some(0)) | (Some(8), Some(8))
                        ));
                        &include_bytes!("../../tests/fixtures/qqmusic/catalog/artist-songs.json")[..]
                    }
                    ("music.musichallAlbum.AlbumListServer", "GetAlbumList") => {
                        assert_eq!(req["param"]["singerMid"], "ARTIST_MID");
                        assert!(matches!(
                            (
                                req["param"]["number"].as_i64(),
                                req["param"]["begin"].as_i64()
                            ),
                            (Some(20), Some(0)) | (Some(8), Some(8))
                        ));
                        &include_bytes!("../../tests/fixtures/qqmusic/catalog/artist-albums.json")[..]
                    }
                    ("MvService.MvInfoProServer", "GetSingerMvList") => {
                        assert_eq!(req["param"]["singermid"], "ARTIST_MID");
                        assert_eq!(req["param"]["order"], 1);
                        assert!(matches!(
                            (
                                req["param"]["count"].as_i64(),
                                req["param"]["start"].as_i64()
                            ),
                            (Some(20), Some(0)) | (Some(8), Some(8))
                        ));
                        &br#"{"code":0,"req_0":{"code":0,"data":{"total":1,"list":[{"mvid":9001,"vid":"ARTIST_MV_VID","name":"Artist MV","picurl":"https://y.gtimg.cn/artist-mv.jpg","duration":245}]}}}"#[..]
                    }
                    ("music.srfDissInfo.DissInfo", "CgiGetDiss") => {
                        assert_eq!(req["param"]["disstid"], SYNTHETIC_SONGLIST_ID);
                        assert_eq!(req["param"]["song_num"], super::SONGLIST_TRACK_PAGE_SIZE);
                        match req["param"]["song_begin"].as_i64() {
                            Some(0) => &br#"{"code":0,"req_0":{"code":0,"subcode":0,"data":{"code":0,"subcode":0,"dirinfo":{"tid":7654321,"dirName":"Provider daily title","picUrl":"https://y.gtimg.cn/provider-daily.jpg","desc":"Provider daily description","creator":{"musicid":10001,"nick":"Provider curator","encrypt_uin":"PUBLIC_CREATOR_ID"}},"songlist":[{"id":1,"mid":"DAILY_TRACK_1","title":"Daily track 1"}],"total_song_num":2,"hasmore":1}}}"#[..],
                            Some(100) => &br#"{"code":0,"req_0":{"code":0,"data":{"code":0,"subcode":0,"songlist":[{"id":2,"mid":"DAILY_TRACK_2","title":"Daily track 2"}],"total_song_num":2,"hasmore":0}}}"#[..],
                            begin => panic!("unexpected songlist page offset {begin:?}"),
                        }
                    }
                    _ => panic!("unexpected typed catalog request {module}/{method}"),
                }
            };
            Ok(TransportResponse {
                status: 200,
                final_url: request.url,
                headers: Vec::new(),
                body: fixture.to_vec(),
            })
        }
    }

    #[tokio::test]
    async fn typed_catalog_calls_normalize_song_artist_and_bounded_album_pages() {
        let transport = Arc::new(FixtureTransport::default());
        let client = Client::new_with_transport(None, Some(Platform::Web), transport.clone());

        let song = super::song(&client, "SONG_MID").await.expect("song detail");
        assert_eq!(song.mid, "SONG_MID");

        let album = super::album(&client, "ALBUM_MID")
            .await
            .expect("album detail");
        assert_eq!(album.detail.base.mid, "ALBUM_MID");
        assert_eq!(album.tracks.len(), 2);
        assert_eq!(album.tracks[1].mid, "SONG_MID_2");

        let artist = super::artist(&client, "ARTIST_MID")
            .await
            .expect("artist detail");
        assert_eq!(artist.info.singer.mid, "ARTIST_MID");
        assert_eq!(artist.description.singer_list.len(), 1);
        assert_eq!(artist.top_songs.len(), 1);
        assert_eq!(artist.albums.len(), 1);

        let songs =
            super::artist_catalog_page(&client, "ARTIST_MID", ArtistCatalogKind::Song, 2, 8)
                .await
                .expect("artist song page");
        assert!(matches!(
            songs,
            super::ArtistCatalogPage::Songs { total: 1, items } if items.len() == 1
        ));
        let albums =
            super::artist_catalog_page(&client, "ARTIST_MID", ArtistCatalogKind::Album, 2, 8)
                .await
                .expect("artist album page");
        assert!(matches!(
            albums,
            super::ArtistCatalogPage::Albums { total: 1, items } if items.len() == 1
        ));
        let mvs = super::artist_catalog_page(&client, "ARTIST_MID", ArtistCatalogKind::Mv, 2, 8)
            .await
            .expect("artist MV page");
        assert!(matches!(
            mvs,
            super::ArtistCatalogPage::Mvs { total: 1, items }
                if items.len() == 1
                    && items[0].base.vid == "ARTIST_MV_VID"
                    && items[0].duration == 245
        ));
        let daily = super::songlist(&client, SYNTHETIC_SONGLIST_ID)
            .await
            .expect("daily songlist");
        assert_eq!(daily.info.base.title, "Provider daily title");
        assert_eq!(daily.info.creator.nick, "Provider curator");
        assert_eq!(daily.songs.len(), 2);

        let calls = transport.calls();
        assert_eq!(calls, (0..15).collect::<Vec<_>>());

        let requests = transport.requests();
        assert_eq!(requests.len(), 15);
        assert_eq!(requests[0]["req_0"]["module"], "music.pf_song_detail_svr");
        assert_eq!(requests[0]["req_0"]["method"], "get_song_detail_yqq");
        assert_eq!(requests[0]["req_0"]["param"]["song_mid"], "SONG_MID");
        assert_eq!(
            requests[1]["req_0"]["module"],
            "music.musichallAlbum.AlbumInfoServer"
        );
        assert_eq!(requests[1]["req_0"]["method"], "GetAlbumDetail");
        assert_eq!(requests[1]["req_0"]["param"]["albumMId"], "ALBUM_MID");
        for (index, begin) in [(2, 0), (3, 100)] {
            assert_eq!(
                requests[index]["req_0"]["module"],
                "music.musichallAlbum.AlbumSongList"
            );
            assert_eq!(requests[index]["req_0"]["method"], "GetAlbumSongList");
            assert_eq!(requests[index]["req_0"]["param"]["albumMid"], "ALBUM_MID");
            assert_eq!(requests[index]["req_0"]["param"]["num"], 100);
            assert_eq!(requests[index]["req_0"]["param"]["begin"], begin);
        }
        assert!(requests[4].get("qimeiParams").is_some());
        assert_eq!(requests[5]["req_0"]["module"], "music.getSession.session");
        assert_eq!(requests[5]["req_0"]["method"], "GetSession");
        assert_eq!(
            requests[6]["req_0"]["module"],
            "music.UnifiedHomepage.UnifiedHomepageSrv"
        );
        assert_eq!(requests[6]["req_0"]["method"], "GetHomepageHeader");
        assert_eq!(requests[6]["req_0"]["param"]["SingerMid"], "ARTIST_MID");
        assert_eq!(
            requests[7]["req_0"]["module"],
            "music.musichallSinger.SingerInfoInter"
        );
        assert_eq!(requests[7]["req_0"]["method"], "GetSingerDetail");
        assert_eq!(
            requests[7]["req_0"]["param"]["singer_mids"],
            serde_json::json!(["ARTIST_MID"])
        );
        assert_eq!(requests[8]["req_0"]["module"], "musichall.song_list_server");
        assert_eq!(requests[8]["req_0"]["method"], "GetSingerSongList");
        assert_eq!(requests[8]["req_0"]["param"]["singerMid"], "ARTIST_MID");
        assert_eq!(requests[8]["req_0"]["param"]["number"], 20);
        assert_eq!(requests[8]["req_0"]["param"]["begin"], 0);
        assert_eq!(
            requests[9]["req_0"]["module"],
            "music.musichallAlbum.AlbumListServer"
        );
        assert_eq!(requests[9]["req_0"]["method"], "GetAlbumList");
        assert_eq!(requests[9]["req_0"]["param"]["singerMid"], "ARTIST_MID");
        assert_eq!(requests[9]["req_0"]["param"]["number"], 20);
        assert_eq!(requests[9]["req_0"]["param"]["begin"], 0);
        assert_eq!(requests[10]["req_0"]["method"], "GetSingerSongList");
        assert_eq!(requests[10]["req_0"]["param"]["number"], 8);
        assert_eq!(requests[10]["req_0"]["param"]["begin"], 8);
        assert_eq!(requests[11]["req_0"]["method"], "GetAlbumList");
        assert_eq!(requests[11]["req_0"]["param"]["number"], 8);
        assert_eq!(requests[11]["req_0"]["param"]["begin"], 8);
        assert_eq!(requests[12]["req_0"]["module"], "MvService.MvInfoProServer");
        assert_eq!(requests[12]["req_0"]["method"], "GetSingerMvList");
        assert_eq!(requests[12]["req_0"]["param"]["singermid"], "ARTIST_MID");
        assert_eq!(requests[12]["req_0"]["param"]["count"], 8);
        assert_eq!(requests[12]["req_0"]["param"]["start"], 8);
        assert_eq!(
            requests[13]["req_0"]["module"],
            "music.srfDissInfo.DissInfo"
        );
        assert_eq!(requests[13]["req_0"]["method"], "CgiGetDiss");
        assert_eq!(
            requests[13]["req_0"]["param"]["song_num"],
            super::SONGLIST_TRACK_PAGE_SIZE
        );
        assert_eq!(requests[13]["req_0"]["param"]["song_begin"], 0);
        assert_eq!(requests[14]["req_0"]["param"]["song_begin"], 100);
    }

    struct PodcastAlbumTransport {
        requests: Mutex<Vec<serde_json::Value>>,
    }

    #[async_trait]
    impl ApiTransport for PodcastAlbumTransport {
        async fn execute(
            &self,
            request: TransportRequest,
        ) -> qqmusic_api::Result<TransportResponse> {
            let qqmusic_api::HttpBody::Json(payload) = request.body else {
                panic!("podcast album request must use JSON body");
            };
            let req = &payload["req_0"];
            let data = match (
                req["module"].as_str().unwrap_or_default(),
                req["method"].as_str().unwrap_or_default(),
            ) {
                ("music.musichallAlbum.AlbumInfoServer", "GetAlbumDetail") => serde_json::json!({
                    "basicInfo": {
                        "albumID": 28_857_504,
                        "albumMid": "000098i824SH2s",
                        "albumName": "Long audio podcast",
                        "albumType": "人声音频",
                        "publishDate": "2022-07-05"
                    },
                    "singer": {
                        "singerList": [{"singerMid": "ANCHOR_MID", "singerName": "Anchor"}]
                    }
                }),
                ("music.musichallAlbum.AlbumSongList", "GetAlbumSongList") => {
                    assert_eq!(req["param"]["begin"], 0);
                    serde_json::json!({
                        "albumMid": "000098i824SH2s",
                        "totalNum": 23_194,
                        "songList": (0..100).map(|index| serde_json::json!({
                            "songInfo": {
                                "id": index + 1,
                                "mid": format!("EPISODE_{index}"),
                                "name": format!("Episode {index}"),
                                "interval": 60,
                                "singer": [{"mid": "ANCHOR_MID", "name": "Anchor"}],
                                "album": {"mid": "000098i824SH2s", "name": "Long audio podcast"},
                                "file": {"media_mid": format!("MEDIA_{index}")}
                            }
                        })).collect::<Vec<_>>()
                    })
                }
                (module, method) => panic!("unexpected podcast album request {module}/{method}"),
            };
            self.requests
                .lock()
                .expect("podcast request lock")
                .push(payload);
            Ok(TransportResponse {
                status: 200,
                final_url: request.url,
                headers: Vec::new(),
                body: serde_json::to_vec(&serde_json::json!({
                    "code": 0,
                    "req_0": {"code": 0, "data": data}
                }))
                .expect("podcast album fixture encodes"),
            })
        }
    }

    #[tokio::test]
    async fn audio_albums_load_a_bounded_first_page_instead_of_failing_on_large_totals() {
        let transport = Arc::new(PodcastAlbumTransport {
            requests: Mutex::new(Vec::new()),
        });
        let client = Client::new_with_transport(None, Some(Platform::Web), transport.clone());

        let album = super::album(&client, "28857504")
            .await
            .expect("podcast album detail");

        assert_eq!(album.detail.base.mid, "000098i824SH2s");
        assert_eq!(album.tracks.len(), super::AUDIO_ALBUM_TRACK_LIMIT);
        let requests = transport.requests.lock().expect("podcast request lock");
        assert_eq!(
            requests.len(),
            2,
            "long audio must stop after the first page"
        );
        assert_eq!(requests[0]["req_0"]["param"]["albumId"], 28_857_504);
        assert_eq!(requests[1]["req_0"]["param"]["albumId"], 28_857_504);
        assert_eq!(requests[1]["req_0"]["param"]["begin"], 0);
    }
}
