# 音乐提供器契约

> **简体中文** | [English](../provider-contract.md)

当前 `MusicProvider` 作为兼容契约保留；Core 逐步迁移到可组合能力视图：

- `CatalogProvider`：规范化目录、主页、发现页、封面和缓存；
- `PlaybackSourceProvider`：音源解析与音质选择；
- `RecommendationProvider`：推荐续播批次；
- `LyricsProvider`：规范化歌词；
- `AccountProvider`：对现有 `ProviderAccount` 的可选封装。

兼容 façade 把内置 QQ provider 投影到上述全部能力，不改变用户可见行为。后续仅提供目录的平台不再被迫实现
登录和账号写操作。只有 Core 消费方完成迁移后才删除旧 `MusicProvider`。

`MusicProvider` 只暴露规范化公开目录操作：主页/访客音乐库、分页搜索、专辑与歌单/榜单详情、歌词。
`ProviderAccount` 是原生提供器实现的账号契约，负责账号快照/OAuth 生命周期、收藏、账号歌单、
最近播放和类型化写操作。公开 Home/Search/Explore 只依赖 `MusicProvider`，账号功能失败不能拖垮访客目录。

`RecommendationProvider` 接收结构化推荐类型、受限批量、opaque cursor 和规范化 seed 歌曲引用，返回歌曲、
下一 cursor 与明确结束标记。Core 同时固定提供器的单调账号代次；登录、退出或换号后，所有飞行中的旧批次
都会失效。无账号能力的提供器使用稳定访客代次 `0`，不会因此失去推荐能力。上游路由名、请求 JSON、凭据和
提供器专用响应 DTO 保留在固定版本的适配器边界之后。

进入 React 的值统一使用 `src/domain/music.ts`：共享 DTO 从 `@yaqmc/client` 重新导出，前端专用类型和错误码保留在本地。QQ 的歌曲 MID、数字 song ID、album MID/ID 和 media MID
不是同一个标识，不能互换。

## Provider 标识与路由

`ProviderRegistry` 现在持有经过验证的运行时 ID，不再借用 `&'static str`。ID 长度为 1–64 字节，只允许
小写 ASCII 字母、数字、点、下划线和连字符；斜杠、冒号、空白、大写字母和控制字符在注册前即被拒绝。
因此配置或插件可以提供动态 ID，同时不能把路径形状的输入带进注册表。

没有 provider reference 的旧歌曲仍使用默认 provider。若歌曲明确指定未知或已停用 provider，则以
`TrackUnavailable` 失败；不能回退到默认 provider，也不能跨平台用同名歌曲替代。

## 播放元数据

歌曲可带：

- `audioFormats`：codec、名义音质/码率、采样率、位深和无损标记；
- `unavailableQualities`：可选，仅列出目录明确确认这首歌没有的音质。不从不完整的 `audioFormats` 推断，不填账号限制；播放解析结果可进一步更新菜单。
- `playbackCapability`：完整播放、有限官方试听或不可播放；
- `availability`：可用、不可用或需要权益；
- `provider`：稳定提供器 ID 和原生解析所需不透明 ID；
- `subtitle`：可选的提供器上下文标签（例如搜索歌曲的原曲信息），仅用于展示；
- `isOriginal`：可选，标记搜索歌曲为原唱版本，仅用于展示。

目录音质不是账号权益证明。原生解析器在播放时请求合法 URL，返回 full/preview/unavailable，URL 不进入
前端。

## 实现

默认 `QQMusicProvider` 是薄 Electron/Core 协议适配器；Rust 负责 HTTP、DTO 解析、封面缓存、歌词解密、音源签名、
秘密存储和错误映射。公开能力包含搜索、专辑/艺人、歌单/榜单、逐字歌词、流媒体和音质选择；账号扩展
只在主渲染器暴露 OAuth，自有/收藏写操作需要认证，最近播放只在能力快照声明时调用。状态仍是“已实现，
等待真实账号验收”。

`FakeMusicProvider` 永久保留，用于浏览器开发、单元测试、截图和离线 UI。它深拷贝 fixture、支持取消、
稳定缺失实体错误，并覆盖所有歌词状态。

## 插件提供的受保护网页播放器

API v3 的 `playback.resolve` 可在 `protected-hls` source 中增加
`browserPlayer: {"entry":"assets/player.html","scripts":["assets/hls.min.js"]}`。
插件负责 HLS/EME 播放实现和 DRM 请求描述；YAQMC 从当前插件包读取并保留资源快照，
仅提供隔离浏览器运行环境与媒体代理，不向页面开放 Node、应用 IPC、外部网络或文件系统。
HTML 上限 64 KiB，每个脚本上限 1 MiB，最多八个脚本，总计 2 MiB。
资源缺失、重复、越界或超限时明确报错，不切换为宿主播放器；未声明该字段的旧插件维持既有行为。

播放器位于 `/{session}/player`，相对 `assets/...` 只能读取所声明脚本。
同一 session 提供 `config`、`m3u8`、`cert`、`license`、`command?after=N` 和 `state`。
`config` 返回 `serverCertificate`；`command` 返回 `{seq,command}`，命令类型为
`play`、`pause`、`seek`（`positionMs`）和 `volume`（`volumeMillis`）。
页面向 `state` POST JSON：`kind` 为 `ready`、`manifest`、`playing`、`paused`、
`buffering`、`seeked`、`duration`、`ended`、`error` 或 `diagnostic`，并报告 `positionMs`
及可选 `durationMs`。错误可附带 `message`、`errorType`、`errorDetail`、`httpStatus`。
上述页面接口不含上游 URL 或凭据，许可证 challenge 和证书通过插件声明的同来源请求代理。

Android 继续使用系统 DRM/媒体原语执行插件的清单、证书和许可证请求；网页资源用于桌面播放。
宿主提供平台运行时，因此插件不能改变其编码器/CDM 能力或签名要求。
修改播放脚本只需更新插件，无需重新构建 YAQMC。

## Worker 插件下载当前歌曲

提供器确认自己有权提供独立副本后，可在内存音频的播放配方中声明 `source: { kind: "cache", key, downloadable: true }`。省略该字段表示只能播放，由提供器在声明前核验曲目授权。试听、内置 QQ 音乐流、HTTPS/本地文件配方和受保护的 HLS 均不开放下载字节；无需修改 WIT。

API v6 Worker 需单独申请 `track.download`，`track.read` 权限不包含下载权。先用 `ctx.track.read()` 取得并固定 `sessionId`，再从偏移 `0` 开始调用 `ctx.track.readDownloadChunk({ sessionId, offset, length })`，单次长度为 1–524288 字节。返回 `{ data, bytesRead, totalBytes, extension, eof }`，其中 `data` 是 base64，`extension` 不含前导点。下一块的偏移应加 `bytesRead`，而不是 base64 字符数。每个缓存条目目前最多 4 MiB。切歌后旧 ID 返回 `track-session-changed`；没有可导出音源、授权失效或正在试听时返回 `track-not-downloadable`。不要换用新会话 ID 续写。

在桌面或 Android 保存时，申请 `files.read` 和 `files.write`，调用 `ctx.files.pickDirectory({ writable: true })`，用户取消则停止。首块用 `ctx.files.writeFile(handle, { path, encoding: 'base64', data })` 新建 `.part` 文件；后续块用 `ctx.files.appendFile(handle, { path, offset, encoding: 'base64', data })` 追加。追加要求已有文件大小恰好等于 `offset`，Android 还要求文档提供器支持 seek。收到 `eof` 后才改成最终文件名；失败时提示文件未完成，不覆盖或冒充成品。宿主不提供媒体 URL、密钥或通用播放器内存访问。

## 错误与秘密边界

提供器错误含稳定 `code`、克制 message 和 `retryable`。断网、超时、限流可有限重试；认证过期、权益、
缺失实体、畸形数据和 schema 变化不能盲目重试。旧 query/route 结果必须丢弃，并尽量保留上一个一致页面。

Raw DTO、Cookie header、签名 URL、上游歌词语法和缓存路径不得穿过契约。账号写仅返回 `applied`、
`rejected`、`reconciled`、`outcome-unknown`；超时不能在安全回读前显示为成功。

继续阅读：[QQ 音乐提供器](qqmusic-provider.md)和[账号音乐库](account-library.md)。
