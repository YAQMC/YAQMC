# Home recommendations

> [简体中文](zh-CN/home-recommendations.md) | **English**

The home page is a personalized discovery surface backed by the QQ Music account session. Sections resolve only when
their data is available. Public sections can degrade to non-personalized data; account-only sections remain hidden
when no authenticated source is available.

## Section layout

The first row is a three-column hero grid: it holds the play-on-tap **Guess you like** card and two tappable playlist
cards, and the shelf's official entry cards (百万收藏 / 歌手漫游 …) then flow into the grid's previously empty second
row:

- **Guess you like** (`guessSonglist`) — a radio-style personalized pick rendered with a distinct hero style. Tapping
  it starts playback immediately and opens a continuous guess session (see below).
- **Daily mix** (`dailySonglist`) — a personalized playlist presented as a wide card that opens the playlist page.
  Its title, description, artwork, creator, and tracks come from the typed qm-api-rs songlist response. YAQMC does not
  replace the provider title with a fixed “Daily 30” label; the displayed count is the number of tracks actually
  returned.
- **New song picks** (`newSongSonglist`) — the "新歌推荐" card from the official client's "为你打造" shelf; its feed
  `500/511` disstid resolves to thirty recent releases via `CgiGetDiss`. Presented as a wide card that opens the
  playlist page.

- **Official entry cards** (`homeShortcuts`) — the remaining openable official playlist entries on the same mobile
  "为你打造" shelf (百万收藏 / 歌手漫游｜专享歌手Mix …). They share the mobile recommendation feed; only `type=500` cards
  with a positive numeric disstid are kept, the daily-mix and new-song cards already shown above are removed (deduped
  by disstid and, because those entries come from a different feed whose ids don't line up, by the server-supplied
  title too), and the `type=900` game/activity slots (星光农场, 宠物消消乐 …) are dropped. They render as wide cards
  with an empty subtitle. The caption under an entry card comes from a single-track playlist preview
  request (`CgiGetDiss`, `song_num=1`).
- **Playlist details and previews must carry the login credential.** 百万收藏 `211111`, 歌手漫游 `211192` and
  新歌推荐 `211207` are all official AI playlists (mobile feed `subtype=513`, playlist detail `disstype=3`) whose
  tracks the server arranges per account on the spot, so an anonymous request does not return that playlist's
  content: the Web profile is rejected outright with `code=80120` (“item unavailable” after tapping a card), and the
  Android profile does return 50 tracks but they are an account-agnostic stand-in list that has nothing to do with
  what the official clients show. The provider therefore builds a credential from the current session cookie and only
  falls back to the anonymous Android profile client when signed out; playlist caching is account-scoped for the same
  reason (`qqmusic:account:<scope>:playlist:<id>`).

Below the hero row, two further sections follow when populated:

- **Based on your listening** (`radarSongs`) — the mobile home recommendation shelf, read from the mobile feed
  (`music.recommend.RecommendFeed/get_recommend_feed`, Android comm with `client_time` / `v_uniq` /
  `ext{has_login,bluetooth}`) exactly like the official client: the shelf's `extra_info.moduleID` decides which
  recommendation module is shown (`minister@1@<seed song>`, `minister@5@liked_songs`,
  `minister@24@new_user_songs`, …), and the shelf title travels with it. The 36 cards are resolved into full tracks in
  one batch; "load another batch" reuses the same module through the `refresh_info` protocol (hardcoded
  `minister@5@liked_songs` remains only as a fallback when the feed has no such shelf).
- The heading is composed the way the official client does it:
  `title_template.replaceFirst("{String}", title_content)`, so the copy follows the module, e.g.
  “听「某歌曲」也会喜欢💗”, “听「某歌手」的也在听”, “「某歌手」唱给女孩的温柔改编”, “从你的红心歌曲开始探索”,
  “热歌补课时间到📚”. `title_content` is often the signed-in account nickname, which the official client shows as a
  greeting (“「昵称」，这是你的惊喜好歌✨”); YAQMC keeps it verbatim. Only a title that is nothing but the nickname falls
  back to the local “Because you listen to” string, so a bare username never becomes a section heading.
- **Recommended playlists** (`recommendedSonglists`) — the personalized feed's public recommendation shelf only
  (shelf `203`; six dissid cards per page, twelve in total to match the official client's two rows of six, deduplicated
  across pages). Account-owned shelves in the same response —
  `201` `为你打造` (daily 30 / new song / listening charts) and `202` `最近常听` (the account's own playlists) —
  are skipped, so a user's self-built or saved playlists can never be presented as recommendations.

Card titles and subtitles are localized through `i18n` (`home.trackCount`, `home.playImmediately`, …), never
hard-coded in the backend payloads.

## Data sources

Each section uses the signed-in session when available and a general fallback otherwise:

| Section                 | Authenticated source                                                                                                                       | Guest fallback                                   |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------ |
| Guess you like          | `music.radioProxy.MbTrackRadioSvr/get_radio_track`                                                                                         | `newsong.NewSongServer/get_new_song_info`        |
| Daily mix               | qm-api-rs resolves the current account's `data-rid`, then calls typed `songlist.get_detail`                                                | hidden                                           |
| New song picks          | feed `500/511` disstid, then `CgiGetDiss`                                                                                                  | `newsong.NewSongServer/get_new_song_info`        |
| Recommended playlists   | personalized feed shelf `203` playlist cards (paged, deduplicated; shelves `201`/`202`/`204` excluded)                                     | `music.playlist.PlaylistSquare/GetRecommendFeed` |
| Based on your listening | mobile feed `music.recommend.RecommendFeed/get_recommend_feed`, shelf `207` + its `extra_info.moduleID` (36 tracks, server-supplied title) | same anonymous server pool                       |
| Official entry cards    | mobile feed `music.recommend.RecommendFeed/get_recommend_feed`, shelf `301` `type=500` playlist cards (game/activity `type=900` dropped)   | same anonymous server pool                       |

The feed can return a page without any songlist card; the loader keeps paging and, if the personalized feed yields
nothing, falls back to the general playlist read so the section is never empty.

## Continuous recommendations

Playing the **Guess you like** card or the **Because you listen to** section starts a recommendation session owned by
Rust Core. Selecting a radar row starts at that song and keeps the rows that follow it. React sends one typed start
intent; it does not observe end-of-stream or fetch recommendation pages.

`ContinuationService` prefetches five songs when at most two playable recommendation entries remain after the current
track. It validates the session, request, provider, and account generations before atomically appending a response,
deduplicates by provider plus track ID, and bounds the session to 500 seen tracks. Network and rate-limit failures use
bounded jittered retries while the existing queue keeps playing. The session stops on explicit stop, queue/provider/
account replacement, provider completion, three deduplicated empty batches, or exhausted retries. Pause, seek, queue
reorder, manual append, Shuffle, and Repeat All preserve it; Repeat One suppresses prefetch until that mode is left.

QQ recommendation paging is exposed to YAQMC only through the pinned `qm-api-rs` typed API. Upstream request routes,
credentials, cursors, and raw response shapes do not cross into React or Electron Main.

## Caching and refresh

The home feed is cached for 15 minutes under `qqmusic:home:v16:guest` for guests or an account-scoped opaque key for an
authenticated session. Account cache keys contain no QQ identifier and are cleared on account revalidation or
sign-out, so one account's personalized feed cannot be served to another account. The home build is serialized under
an async mutex so concurrent first loads cannot trip QQ Music rate limiting (`req_code 700000`). On startup the
frontend loads the applicable cached feed first for a fast first paint, then issues one forced refresh
(`qqmusic_home` with `refresh=true`). Account snapshot changes trigger the same refresh immediately; the periodic
15-minute refresh continues afterwards.
