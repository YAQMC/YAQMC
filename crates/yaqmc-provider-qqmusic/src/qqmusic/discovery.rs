//! Application mapping for typed web discovery. No upstream protocol lives here.

use super::*;
use crate::qmapi::cgi::map_qmapi_error;
use qqmusic_api::models::discovery::{FeedCard, FeedCardKind, FeedCardTarget as QmFeedCardTarget};
use yaqmc_provider_api::FeaturedCardTarget;

fn cover(value: &str) -> String {
    artwork::normalize_provider_artwork_url(value).unwrap_or_default()
}

fn featured_card_target(target: Option<QmFeedCardTarget>) -> Option<FeaturedCardTarget> {
    target.map(|target| match target {
        QmFeedCardTarget::Album { id } => FeaturedCardTarget::Album { id },
        QmFeedCardTarget::Playlist { id } => FeaturedCardTarget::Playlist { id },
        QmFeedCardTarget::Artist { id } => FeaturedCardTarget::Artist { id },
        QmFeedCardTarget::Song { id } => FeaturedCardTarget::Song { id },
        QmFeedCardTarget::Mv { id } => FeaturedCardTarget::Mv { id },
        QmFeedCardTarget::Url { url } => FeaturedCardTarget::Url { url },
    })
}

pub(super) fn playlist_card(card: FeedCard) -> Option<Playlist> {
    let title = clean_text(&card.title);
    if card.id.is_empty() || title.is_empty() {
        return None;
    }
    // 推荐楼层只下发播放量, 不携带歌单作者; 卡片副标题于是显示播放量 (官方客户端的卡片也是
    // 这么展示的), 打开歌单后再显示真实作者. 早先硬编码 "QQ Music" 会让整排歌单看起来
    // 都是官方账号的作品.
    let owner_label = clean_text(&card.play_count);
    Some(Playlist {
        id: playlist_id(&card.id),
        artwork: artwork_from_provider_url(&card.cover_url, &title, color_for(&card.id)),
        title,
        description: clean_text(&card.subtitle),
        owner: PlaylistOwner {
            id: "qqmusic".into(),
            display_name: if owner_label.is_empty() {
                "QQ Music".to_owned()
            } else {
                owner_label
            },
        },
        updated_label: String::new(),
        tracks: Vec::new(),
    })
}

/// 官方 feed 第一排里我们已经在首页单独成卡的入口 (猜你喜欢 / 每日30首 / 新歌推荐).
/// 这些入口的 disstid 与独立卡片来自不同 feed, 未必对得上, 所以按服务端下发的标题兜底去重.
const OFFICIAL_ENTRY_TITLES: [&str; 3] = ["猜你喜欢", "每日30首", "新歌推荐"];

fn is_duplicated_entry(title: &str) -> bool {
    OFFICIAL_ENTRY_TITLES
        .iter()
        .any(|known| title.contains(known))
}

/// 首页第一排的补充入口卡: 官方 feed 会下发 `每日30首 / 新歌推荐 / 百万收藏 / 歌手漫游`
/// 这类能打开的官方歌单入口, 也有大量游戏/活动入口 (已在 qm-api-rs 侧过滤).
/// 这里把已经是独立卡片的歌单 (每日30首、新歌推荐、猜你喜欢) 去掉, 剩下的按 feed 顺序补充.
pub(super) fn shortcut_cards(
    cards: Vec<qqmusic_api::models::recommend::HomeModuleCard>,
    already_shown: &[String],
) -> Vec<Playlist> {
    let mut seen = HashSet::new();
    cards
        .into_iter()
        .filter_map(shortcut_card)
        .filter(|playlist| !already_shown.contains(&playlist.id))
        .filter(|playlist| !is_duplicated_entry(&playlist.title))
        .filter(|playlist| seen.insert(playlist.id.clone()))
        .take(HOME_SHORTCUT_LIMIT)
        .collect()
}

fn shortcut_card(card: qqmusic_api::models::recommend::HomeModuleCard) -> Option<Playlist> {
    let title = clean_text(&card.title);
    let disstid = card.id.trim().parse::<i64>().ok().filter(|id| *id > 0)?;
    if title.is_empty() {
        return None;
    }
    let id = playlist_id(&disstid.to_string());
    Some(Playlist {
        id,
        artwork: artwork_from_provider_url(
            &card.cover_url,
            &title,
            color_for(&disstid.to_string()),
        ),
        title,
        description: clean_text(&card.subtitle),
        // 入口卡没有作者信息; 卡片副标题留空, 打开歌单后才显示真实作者.
        owner: PlaylistOwner {
            id: "qqmusic".into(),
            display_name: String::new(),
        },
        updated_label: String::new(),
        tracks: Vec::new(),
    })
}

impl QQMusicClient {
    pub(super) async fn toplist(&self, top_id: u64, limit: u32) -> Result<Playlist, QQMusicError> {
        let response = self
            .catalog
            .top
            .get_web_detail(top_id, 0, limit, "")
            .await
            .map_err(map_qmapi_error)?;
        let details = response.info;
        let title = clean_text(&details.title);
        let artwork_url = non_empty(details.head_artwork)
            .or_else(|| non_empty(details.front_artwork))
            .or_else(|| non_empty(details.artwork))
            .unwrap_or_default();
        let artwork_color = details
            .magic_color
            .map(|color| format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b))
            .unwrap_or_else(|| color_for(&top_id.to_string()));
        Ok(Playlist {
            id: format!("qqmusic:toplist:{top_id}"),
            artwork: artwork_from_provider_url(&artwork_url, &title, artwork_color),
            title,
            description: clean_text(&details.intro),
            owner: PlaylistOwner {
                id: "qqmusic".into(),
                display_name: "QQ Music".into(),
            },
            updated_label: non_empty(details.update_time)
                .map(|value| format!("Updated {value}"))
                .unwrap_or_else(|| "Updated daily".into()),
            tracks: response
                .songs
                .into_iter()
                .enumerate()
                .filter_map(|(index, song)| normalize_qm_song(song, index as u32 + 1))
                .collect(),
        })
    }

    pub(super) async fn categories(&self) -> Result<Vec<Category>, QQMusicError> {
        Ok(self
            .catalog
            .discovery
            .categories()
            .await
            .map_err(map_qmapi_error)?
            .into_iter()
            .filter_map(|card| {
                let title = clean_text(&card.title);
                (!title.is_empty()).then(|| Category {
                    enc_area: card.area_key,
                    title,
                    cover: cover(&card.cover_url),
                })
            })
            .collect())
    }

    pub(super) async fn podcasts(&self) -> Result<Vec<Podcast>, QQMusicError> {
        Ok(self
            .catalog
            .discovery
            .podcasts()
            .await
            .map_err(map_qmapi_error)?
            .into_iter()
            .filter_map(|card| {
                let title = clean_text(&card.title);
                (!title.is_empty()).then(|| Podcast {
                    id: card.id,
                    title,
                    subtitle: clean_text(&card.subtitle),
                    cover: cover(&card.cover_url),
                })
            })
            .collect())
    }

    pub(super) async fn new_mvs(&self) -> Result<Vec<NewMv>, QQMusicError> {
        Ok(self
            .catalog
            .discovery
            .new_mvs(0, 8)
            .await
            .map_err(map_qmapi_error)?
            .into_iter()
            .filter_map(|card| {
                let title = clean_text(&card.title);
                (!title.is_empty()).then(|| NewMv {
                    id: music_video_id(&card.id),
                    title,
                    cover: cover(&card.cover_url),
                    artist: clean_text(&card.artist),
                    duration_ms: card.duration_seconds.saturating_mul(1000),
                })
            })
            .collect())
    }

    pub(super) async fn featured_cards(&self) -> Result<Vec<FeaturedCard>, QQMusicError> {
        Ok(self
            .catalog
            .discovery
            .featured()
            .await
            .map_err(map_qmapi_error)?
            .into_iter()
            .filter_map(|card| {
                let title = clean_text(&card.title);
                (!title.is_empty()).then(|| FeaturedCard {
                    id: card.id,
                    title,
                    subtitle: clean_text(&card.subtitle),
                    cover: cover(&card.cover_url),
                    target: featured_card_target(card.target),
                })
            })
            .collect())
    }

    pub(super) async fn area_home(&self, enc_area: &str) -> Result<AreaFeed, QQMusicError> {
        let response = self
            .catalog
            .discovery
            .area(enc_area)
            .await
            .map_err(map_qmapi_error)?;
        let mut result = AreaFeed {
            title: clean_text(&response.title),
            songlists: vec![],
            playlists: vec![],
            artists: vec![],
        };
        for card in response.shelves.into_iter().flat_map(|shelf| shelf.cards) {
            match card.kind {
                FeedCardKind::Playlist | FeedCardKind::NewSongs => {
                    if let Some(playlist) = playlist_card(card) {
                        result.playlists.push(playlist);
                    }
                }
                FeedCardKind::Songlist => {
                    if let Some(playlist) = playlist_card(card) {
                        result.songlists.push(playlist);
                    }
                }
                FeedCardKind::Artist => {
                    let name = clean_text(&card.title);
                    if !name.is_empty() {
                        result.artists.push(AreaArtist {
                            id: card.id,
                            name,
                            cover: cover(&card.cover_url),
                        });
                    }
                }
                FeedCardKind::DailySonglist | FeedCardKind::Other => {}
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;
    use qqmusic_api::models::recommend::HomeModuleCard;

    fn card(id: &str, title: &str) -> HomeModuleCard {
        HomeModuleCard {
            id: id.to_string(),
            title: title.to_string(),
            subtitle: String::new(),
            cover_url: String::new(),
            jump_type: 0,
            subtype: 0,
            card_type: 500,
            temp_vkey: String::new(),
            shelf_type: String::new(),
        }
    }

    fn titles(shortcuts: &[Playlist]) -> Vec<&str> {
        shortcuts
            .iter()
            .map(|playlist| playlist.title.as_str())
            .collect()
    }

    #[test]
    fn drops_entries_that_already_have_their_own_card() {
        let cards = vec![
            card("3011001", "每日30首"),
            card("3011002", "新歌推荐"),
            card("211111", "百万收藏"),
            card("211192", "歌手漫游｜专享歌手Mix"),
        ];

        let shortcuts = shortcut_cards(cards, &[]);

        assert_eq!(
            titles(&shortcuts),
            vec!["百万收藏", "歌手漫游｜专享歌手Mix"]
        );
    }

    #[test]
    fn keeps_feed_order_dedups_and_respects_the_limit() {
        let cards = vec![
            card("211111", "百万收藏"),
            card("211111", "百万收藏"),
            card("211192", "歌手漫游"),
            card("211193", "在听"),
            card("211194", "快听"),
            card("211195", "某入口"),
        ];

        let shortcuts = shortcut_cards(cards, &[]);

        assert_eq!(
            titles(&shortcuts),
            vec!["百万收藏", "歌手漫游", "在听", "快听"]
        );
    }
}
