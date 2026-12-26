# 账号音乐库

> **简体中文** | [English](../account-library.md)

QQ 音乐账号页面和写操作已经实现，但真实账号验收仍待完成。公开首页、搜索和发现始终可以在访客模式
使用，不依赖账号子系统。

## 界面与状态

主窗口提供收藏、账号歌单、服务端声明支持时的最近播放，以及自有歌单详情。侧边栏的“音乐库”入口已移除，
因为它与“歌单”页面重复（两者渲染同一个账号歌单网格），只保留“歌单”。账号接口
`AccountMusicProvider` 与公开目录 `MusicProvider` 分离，桌面歌词和歌词岛没有账号权限。

每个列表都显式区分 idle、loading、ready、empty、stale、需要账号、需要重新认证和 error。加载下一页
不会清空已有一致数据。网络/协议错误可以显示明确标记 stale 的合格缓存；认证错误绝不回退旧账号数据。
React generation 与 AbortSignal 防止旧路由、旧分页或旧会话覆盖当前页面。

## 分页与投影

播放、随机播放或将账号歌单加入队列时，应用先读取剩余分页，再更新队列。页面保留独立的加载进度。若读取失败，原队列保持不变。

原生层把提供器 cursor 转成随机 outward cursor，并放在有大小上限、绑定 generation/resource 的内存
注册表。原始 cursor 和身份字段不会进入 React/SQLite。收藏缓存 2 分钟，歌单和最近播放 5 分钟；键只
含随机账号 scope 和 cursor 摘要。

首页刷新会开启投影 epoch，后续页只累积不丢前页，抵达终页后才原子替换完整投影。重启后若缓存首页
还有下一页，先重新请求首页再发新 cursor；离线 stale 回退必须是终页，不能暴露已经失效的 cursor。

## 歌单详情规范化

`CgiGetDiss` 要求 `disstid` 为数字 JSON 值并携带完整参数集
（`dirid`/`tag`/`userinfo`/`orderlist`/`onlysonglist`）；字符串 `disstid` 会让 QQ 音乐返回
`req.code 10004`（“不可访问”），前端将其显示为独立的 `unavailable` 音乐库错误，而不是笼统的协议错误。

自建与收藏歌单的详情 `dirinfo` 可能返回空的标题、创建者和时间戳。因此 `playlist_tracks` 会回退到列表
接口已有的元数据来填充标题、描述、所有者和更新时间；自建歌单的空创建者则回退到当前登录账号昵称，
避免渲染出 “QQ 音乐” 和 1970 年份。

## 歌单列表规范化

自建歌单读取（`GetPlaylistByUin`）在单次响应中返回全部自建歌单，**不能**携带 `sin`/`ein` 分页参数，
否则会截断结果。只有 `dirId 201` 表示收藏歌曲文件夹；`dirId 1` 是普通自建歌单，按 `Owned` 规范化
（此前把 `dirId 1` 也当作收藏歌曲，会把真实歌单与收藏歌曲合并成同一 id 而丢失）。收藏歌曲与自建歌单
都属于当前登录账号，因此 `creator`/`nick` 为空时回退到账号昵称。

前端会自动翻完歌单列表的所有页（`autoLoadAll`），网格默认展开显示全部歌单，无需点击“加载更多”。
某个歌单若规范化失败，会被单独丢弃并在 `qqmusic.playlist` 输出 warn（含脱敏的 `tid`/`dirId`/`name`
与错误），而不是让整页静默失败。

规范化失败会在 `qqmusic.playlist` 输出 warn，包含请求上下文、CGI `code`/`req_code`/`subcode`、脱敏后的
响应预览，以及 `req.data` 对象的结构化 `shape` 摘要（键集合、`songlist`/`cdlist` 数量、`dirinfo` 字段），
便于从日志判断 schema 漂移或路由变化。

## 写操作结果

收藏和歌单写操作带不透明 client operation ID，仅返回：

- `applied`：响应明确确认成功；
- `rejected`：提供器明确拒绝；
- `reconciled`：响应不确定，但安全回读证明目标状态；
- `outcome-unknown`：有限回读仍无法证明结果。

写操作不自动重试。同一实体串行写；并发重复 operation ID 在网络前拒绝；有限的已完成缓存让重复 ID
直接返回旧结果而不重复写入。只有自建歌单可修改；收藏的歌单不能重命名、编辑或删除。重命名只有在
详情含有无损保留描述、图片和标签所需全部字段时才启用。

投影与受影响页面缓存通过一个 SQLite batch 更新，失败整体回滚。网络、回读和提交前后均复查 auth
generation 与账号 scope，所以注销/换号后旧结果不能重新写入音乐库。

## 真实验收安全

真实测试只能创建一个名字唯一的临时歌单，验证增删改后移除测试歌曲并删除歌单。收藏测试先记录原始
状态，切换一次、回读，再恢复原状态。只有认证能力快照明确不提供最近播放时，才能记为“不支持”。
记录器不能保存任意备注、URL、资料值、歌单名、Cookie 或响应体。

相关文档：[登录](authentication.md)、[缓存](caching.md)、[权益](entitlement.md)和
[QQ 音乐协议记录](qqmusic-provider.md)。
