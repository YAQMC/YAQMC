# Home recommendations

> [简体中文](zh-CN/home-recommendations.md) | **English**

The home page is a personalized discovery surface backed by the QQ Music account session. Sections resolve only when
their data is available. Public sections can degrade to non-personalized data; account-only sections remain hidden
when no authenticated source is available.

## Section layout

The "为你推荐" section opens with a three-column hero grid rendered as mobile-style poster cards (blurred
colour-extracted band on top, the square cover pinned to the bottom, the first track scrolling underneath): it holds
the play-on-tap **Guess you like** card and two tappable playlist cards, and the shelf's official entry cards
(百万收藏 / 歌手漫游 …) then flow into the grid's previously empty second row:

- **Guess you like** (`guessSonglist`) — a radio-style personalized pick rendered with a distinct hero style. Tapping
  it starts playback immediately and opens a continuous guess session (see below).
- **Daily mix** (`dailySonglist`) — a personalized playlist presented as a poster card that opens the playlist page.
  Its artwork, creator, and tracks come from the typed qm-api-rs songlist response; the card wears the official
  client's two-tier label instead of the raw provider title (`For You` / `Daily 3O` / `New Songs` as the English brand
  headline, the Chinese name underneath — see [Card labels](#card-labels)).
- **New song picks** (`newSongSonglist`) — the "新歌推荐" card from the official client's "为你打造" shelf; its feed
  `500/511` disstid resolves to thirty recent releases via `CgiGetDiss`. Presented as a poster card that opens the
  playlist page.
- **Official entry cards** (`homeShortcuts`) — the remaining openable official playlist entries on the same mobile
  "为你打造" shelf (百万收藏 / 歌手漫游｜专享歌手Mix …). They share the mobile recommendation feed; only `type=500` cards
  with a positive numeric disstid are kept, the daily-mix and new-song cards already shown above are removed (deduped
  by disstid and, because those entries come from a different feed whose ids don't line up, by the server-supplied
  title too), and the `type=900` game/activity slots (星光农场, 宠物消消乐 …) are dropped. They render as poster cards
  labelled with the official brand headline (`Top Fav` / `Star Mix`); an entry YAQMC does not recognise keeps the
  server-supplied title and subtitle. The caption under an entry card comes from a single-track playlist preview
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

## Card labels

The hero cards mirror the official clients rather than the raw feed text: `.media-card--spotlight` prints the English
brand headline as the card title and the Chinese playlist name as its subtitle, and those strings are localized
through `i18n` (`home.cardForYouTitle` / `home.cardTopFavSubtitle`, …), never hard-coded in the backend payloads.

| Card           | Title       | Subtitle          | Recognition                                 |
| -------------- | ----------- | ----------------- | ------------------------------------------- |
| Guess you like | `For You`   | 猜你喜欢-沉浸刷歌 | fixed card (`guessSonglist`)                |
| Daily mix      | `Daily 3O`  | 每日30首          | fixed card (`dailySonglist`)                |
| New song picks | `New Songs` | 新歌推荐          | fixed card (`newSongSonglist`)              |
| Artist roam    | `Star Mix`  | 歌手漫游          | entry card whose title starts with 歌手漫游 |
| Million picks  | `Top Fav`   | 百万收藏          | entry card whose title starts with 百万收藏 |

The `home.trackCount` / `home.playImmediately` copy from the wide-card era went away with the redesign; the track
count now lives on the playlist page.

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

The feed can return a page without any songlist card; the loader keeps paging and fills any remaining slots from
the general playlist read, so the two-row section stays populated.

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

The home feed is cached for 15 minutes under `qqmusic:home:v17:guest` for guests or an account-scoped opaque key for an
authenticated session. Account cache keys contain no QQ identifier and are cleared on account revalidation or
sign-out, so one account's personalized feed cannot be served to another account. The home build is serialized under
an async mutex so concurrent first loads cannot trip QQ Music rate limiting (`req_code 700000`); inside a build the
independent sections run in up to three concurrent streams and entry-card previews run two at a time, cutting
cold-start and manual-refresh latency while bounding instantaneous request concurrency.

On startup the provider waits for the account session restore to settle (sharing one restore with Core's startup
task) before choosing the cache key by the real session, so it no longer builds a guest feed first and rebuilds the
authenticated one afterwards. The renderer issues a single `getHome(false)` for the first paint, served from cache
or built once as needed, and no longer fires a forced refresh immediately after the first paint lands. Intermediate
restore states and the restore result do not trigger a second build.

The renderer keys refreshes on the account's _content_ — signed-in state, masked identity, nickname, membership —
and never on the snapshot `revision`, which is a monotonic publish counter that a heartbeat or the five-minute
credential revalidation also increments; keying on it rebuilt the whole feed every few minutes. Rebuilds are also
coalesced: the renderer runs only one forced refresh at a time and queues an overlapping request once; on the
provider side, a forced refresh that waited on the build lock while another build completed reuses that freshly
written cache. The periodic refresh every 15 minutes is skipped while the window is hidden and caught up when it
becomes visible again (only if the feed really is older than 15 minutes), so switching windows does not rebuild the
page. The hero heading also carries a manual refresh chip that runs the same coalesced refresh and spins while it is
in flight.
