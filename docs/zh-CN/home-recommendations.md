# 首页推荐

> **简体中文** | [English](../home-recommendations.md)

首页是一个基于 QQ 音乐登录会话的个性化发现界面。各区段只在数据可用时渲染。公共区段可降级为通用内容；
仅账号可用的区段在没有已认证数据源时隐藏。

## 区段布局

第一行是一个三列 hero 网格。点击即播放的**猜你喜欢**卡片在最左侧，后面是两张可点开歌单的卡片：

- **猜你喜欢**（`guessSonglist`）——电台式个性化精选，用独特的 hero 样式渲染。点击立即开始播放，并开启
  连续猜你喜欢会话（见下文）。
- **每日精选**（`dailySonglist`）——个性化歌单，以宽卡片呈现，点击进入歌单页。标题、描述、封面、创建者和歌曲
  均来自 qm-api-rs 的类型化歌单响应；YAQMC 不会再用固定的“每日30首”覆盖供应商标题，数量显示以实际返回的
  歌曲数为准。
- **新歌推荐**（`newSongSonglist`）——官方客户端“为你打造”楼层里的“新歌推荐”卡片；其 feed `500/511`
  disstid 通过 `CgiGetDiss` 解析为三十首近期新发行。以宽卡片呈现，点击进入歌单页。

hero 行下方，在有数据时展示两个区段：

- **根据你的收听**（`radarSongs`）——手机端首页推荐楼层，完全按官方客户端的做法读取首页 feed
  （`music.recommend.RecommendFeed/get_recommend_feed`，Android comm，带 `client_time`/`v_uniq`/
  `ext{has_login,bluetooth}`）：楼层 `extra_info.moduleID` 决定展示哪个推荐模块（`minister@1@<种子歌曲>`、
  `minister@5@liked_songs`、`minister@24@new_user_songs` …），标题随模块一起下发。三十六张卡片一次批量补全为
  完整曲目；“换一批”仍用同一个 moduleID 走 `refresh_info`（硬编码的 `minister@5@liked_songs` 只在 feed 里找不到
  该楼层时兜底）。
- 标题按官方规则拼装：`title_template.replaceFirst("{String}", title_content)`，因此文案跟着模块走，例如
  “听「某歌曲」也会喜欢💗”“听「某歌手」的也在听”“「某歌手」唱给女孩的温柔改编”“从你的红心歌曲开始探索”
  “热歌补课时间到📚”。`title_content` 常是账号昵称，官方客户端会把它当问候语原样展示
  （“「昵称」，这是你的惊喜好歌✨”），YAQMC 同样保留全文；只有当整条标题就是一个昵称时才回退到本地
  “听过的也会喜欢”文案，避免栏目标题只剩用户名。
- **推荐歌单**（`recommendedSonglists`）——只取个性化 feed 里的公共推荐楼层（shelf `203`；每页 6 张
  dissid 卡片，共取 12 张以对齐官方客户端“两排 × 6”的排版，跨页按歌单去重）。同一响应里的账号自有楼层会被跳过：`201` `为你打造`
  （每日30首/新歌推荐/听歌排行）与 `202` `最近常听`（账号自己的歌单），因此用户自建或收藏的歌单
  不会被当成推荐展示。

卡片标题与副标题通过 `i18n` 本地化（`home.trackCount`、`home.playImmediately` 等），绝不在后端载荷里硬编码。

## 数据源

每个区段在可用时使用登录会话，否则使用通用降级：

| 区段         | 登录态数据源                                                                                                                      | 未登录降级                                       |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| 猜你喜欢     | `music.radioProxy.MbTrackRadioSvr/get_radio_track`                                                                                | `newsong.NewSongServer/get_new_song_info`        |
| 每日精选     | qm-api-rs 先解析当前账号的 `data-rid`，再调用类型化 `songlist.get_detail`                                                         | 隐藏                                             |
| 新歌推荐     | feed `500/511` disstid，然后 `CgiGetDiss`                                                                                         | `newsong.NewSongServer/get_new_song_info`        |
| 推荐歌单     | 个性化 feed 的 shelf `203` 歌单卡（翻页、跨页去重；`201`/`202`/`204` 跳过）                                                       | `music.playlist.PlaylistSquare/GetRecommendFeed` |
| 根据你的收听 | 手机端 feed `music.recommend.RecommendFeed/get_recommend_feed`，shelf `207` 及其 `extra_info.moduleID`（36 首，标题由服务端下发） | 同一匿名公共池                                   |

feed 可能返回一页没有任何歌单卡片的内容；加载器会继续翻页，并且若个性化 feed 没有结果，则回退到通用歌单
读取，保证区段永不为空。

## 连续推荐

播放**猜你喜欢**卡片或**听过的也会喜欢**区段会开启由 Rust Core 持有的推荐会话。点击雷达列表中的歌曲时，
会话从该歌曲开始，并保留它之后的区段歌曲。React 只发送一次类型化启动意图，不监听 EOS，也不请求推荐分页。

当当前曲目之后最多只剩两首可播放推荐时，`ContinuationService` 会预取五首歌曲。响应在原子追加前必须同时匹配
会话、请求、提供器和账号代次；会话内按“提供器 + 歌曲 ID”去重，并把已见歌曲限制在 500 首以内。网络和限流
错误采用有上限且带抖动的重试，已有队列继续播放。明确停止、替换队列/提供器/账号、提供器返回结束、连续三批
去重后为空或重试耗尽时，会话才结束。暂停、Seek、队列重排、手动追加、随机播放和列表循环不结束会话；单曲
循环只会暂时禁止预取。

QQ 推荐分页只通过固定版本的 `qm-api-rs` 类型化接口进入 YAQMC。上游请求路由、凭据、cursor 和原始响应结构
不会进入 React 或 Electron Main。

## 缓存与刷新

首页 feed 缓存 15 分钟：访客使用 `qqmusic:home:v11:guest`，已登录会话使用按账号隔离的不透明 key。账号缓存
key 不包含 QQ 标识，并在账号重新校验或退出时清除，因此不会把一个账号的个性化首页提供给另一个账号。
首页构建在异步互斥锁下串行执行，避免并发首次加载触发 QQ 音乐限流（`req_code 700000`）。启动时前端先读取
适用于当前会话的缓存以便快速首屏，然后主动发一次强制刷新（`qqmusic_home` 带 `refresh=true`）。账号快照
发生变化时也会立即强制刷新；之后继续每 15 分钟定时刷新。
