# 登录与秘密存储

> **简体中文** | [English](../authentication.md)

## 当前状态

应用默认以访客模式启动。内置 QQ 音乐提供器支持桌面 PC 扫码、QQ/微信 OAuth 和手机号验证码登录：

- 桌面扫码使用 Desktop profile 创建 PC 会话（`QRLoginType::Pc`）；旧移动端 QR 辅助路径仅保留为内部兼容
  能力，不是桌面端当前 UI 路径。
- QQ 和微信登录打开受限制、无痕的腾讯 OAuth Electron `BrowserWindow`。Rust 在跳转前拦截已注册 QQ 音乐
  回调，校验 provider 类型、return URL、唯一 CSRF state 和有界 code，再交换为规范化会话。
- 手机号登录通过 QQ 音乐 Android profile 的 CGI 边界发送验证码，并使用同一 profile 校验手机号和验证码。
  单次尝试最长五分钟，重发间隔 60 秒，限流响应使用 30 秒冷却；验证码输错等可恢复错误会保留当前尝试。

需要安全验证时，提供器只返回有界、无内嵌凭据的 HTTPS URL。桌面宿主在临时隔离的 `BrowserWindow` 中打开：
使用独立非持久化分区、无 preload/Node 集成、拒绝 popup，并只允许 HTTPS 主框架导航。窗口只识别官方完成桥接并
返回 `verified`、`rejected` 或 `cancelled`；只有验证成功后才继续原手机号登录尝试。

YAQMC 不渲染自己的密码表单、不读取用户在腾讯页面输入的凭据、不要求粘贴会话，也不导入浏览器 Cookie 或会话。
该集成属于兼容接口，不是腾讯公开支持的第三方 QQ 音乐 SDK；真实账号路径与自动化测试分别记录证据。

规范化状态机包括 `guest`、`restoring-session`、`starting-login`、`waiting-for-scan`、
`waiting-for-confirmation`、`authenticated`、`session-expired`、`reauthentication-required`、
`secure-store-unavailable`、`cancelled`、`expired`、`rejected`、`network-error` 与 `protocol-error`。
React 只收到不透明 attempt/lease ID、节奏/过期时间、脱敏资料、规范化权益、能力和 revision。

## 安全存储

`CredentialStore` 是秘密唯一持久化接口。`PlatformCredentialStore` 通过 Rust `keyring` 使用操作系统
凭据服务，服务名为 `org.yaqmc.desktop`，并一次性迁移旧的 `dev.music-client.desktop` 数据。不存在
明文文件、SQLite、浏览器存储、环境变量或日志回退。

QQ 音乐凭据按提供器 profile 隔离。提供器把逻辑槽 `qqmusic-session`、`qqmusic-session-staging` 与
`qqmusic-credential-v2` 映射为以下物理记录：

- `qqmusic:session:v3:<profile_id>:active`：当前提供器会话；
- `qqmusic:session:v3:<profile_id>:staging`：事务候选槽；
- `qqmusic:credential:v3:<profile_id>`：`qmapi` 构建的主库凭据封装。

每条物理记录都带版本和 provider/profile 身份的封装。只有 `default` profile 可以迁移超旧全局记录；迁移会先
写入并回读隔离槽，再尽力删除旧槽。`local-api-bearer-token` 仍是同一 `org.yaqmc.desktop` 服务中的独立随机
32 字节本地 API token，不是第二套 keyring 客户端。

若旧配置含明文本地 API token，启动会尝试迁入系统凭据服务并无条件移除明文字段。安全存储不可用时
监听器 fail closed，绝不把秘密写回文件。

## OAuth 所有权和会话提升

只有主渲染器能通过 Electron Main IPC ACL 访问 `qqmusic-account`，Core 命令还会再次检查调用者角色。
歌词窗口和远程 OAuth 窗口无法调用账号命令。OAuth 只允许所需 HTTPS 域名，禁止 popup、自动填充和
devtools，并验证回调 origin/path、登录类型、return URL、唯一 state 和 code 长度。主窗口对话框用不透明
lease 保持所有权；所有者关闭/重载、OAuth 窗口丢失或 lease 超时会取消，单次最长五分钟。
桌面端启动内置 QQ 音乐 OAuth 时，会在弹窗完成前返回当前配置的等待快照，让主窗口续约。Component 提供器的登录调用仍返回最终授权结果。

QR 和手机号登录共用不透明 attempt ID 与 owner lease 生命周期。取消或替换尝试会使 generation 失效并取消在途
网络工作。手机号安全验证窗口同样没有账号命令权限，不能访问主渲染器或音乐凭据。

QR、OAuth 或手机号登录确认后的事务顺序是：验证候选；读取旧凭据槽；写入并回读 staging；验证 staging；
写入并回读 profile 隔离的 active；在 `qmapi` 构建中写入并回读 profile 隔离凭据；删除 staging/旧账号缓存；
发布脱敏资料。promotion、restore、logout 由同一生命周期互斥锁串行，并在每个异步存储/网络边界复查
generation/scope。激活前失败清 staging；激活后失败逐字节恢复两个 profile 隔离凭据槽。`qmapi` 恢复优先校验
凭据封装，在可行时刷新，失败后才读取有效的 active session；任一有效路径都会同步另一个回滚记录。登出和强制
重新认证会删除两个 profile 隔离槽，并传播安全存储错误。

## 网络与威胁边界

账号流量使用禁用系统代理、精确 host/path 白名单、显式取消且不自动重定向的专用客户端。最多手动跟随
三次审核后的重定向；跨源移除秘密 header，带认证 body 的跨源保留方法重定向直接拒绝。账号写不重试，
日志只保留脱敏结构。

生产 `qmapi` 构建中的收藏和歌单原始写请求走库 CGI 客户端，使用写请求重试分类和取消信号；YAQMC
继续负责 `client_operation_id`、结果未知后的读取对账、账号 epoch、缓存投影和类型化结果。

操作系统安全存储可以防止普通文件检查和误上传，不抵御以同一用户权限运行、能访问凭据服务或进程内存
的恶意软件。确定性测试不会把 OAuth code、资料、Cookie、token、歌单名或响应体提交为证据。
