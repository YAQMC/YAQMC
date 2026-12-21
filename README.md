<p align="center">
  <img src="assets/yaqmc-logo.png" width="168" alt="YAQMC 标志">
</p>

<h1 align="center">YAQMC</h1>

<p align="center">
  <strong>Yet Another Q Music Client</strong><br>
  一个适用于 Windows、Linux 和 macOS 的非官方 QQ 音乐客户端，共享 Rust Core 驱动独立的原生 Android 客户端。
</p>

<p align="center">
  <strong>简体中文</strong> · <a href="README-EN.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/YAQMC/YAQMC/actions/workflows/ci.yml"><img src="https://github.com/YAQMC/YAQMC/actions/workflows/ci.yml/badge.svg" alt="CI 状态"></a>
  <a href="https://discord.gg/HJbqa3Rdn9"><img src="https://img.shields.io/discord/1566185302937178206?logo=discord&logoColor=white&label=Discord&color=5865F2" alt="Discord 社区"></a>
  <a href="https://aur.archlinux.org/packages/yaqmc-bin"><img src="https://img.shields.io/aur/version/yaqmc-bin?logo=archlinux&color=1793D1" alt="AUR 版本"></a>
  <img src="https://img.shields.io/badge/Electron-43-47848F?logo=electron&logoColor=white" alt="Electron 43">
  <img src="https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=111" alt="React 19">
  <img src="https://img.shields.io/badge/Rust-1.88%2B-000?logo=rust&logoColor=white" alt="Rust 1.88 或更高版本">
</p>

> [!IMPORTANT]
> YAQMC 与腾讯或 QQ 音乐没有从属或合作关系。项目不会绕过会员、地区限制或歌曲权限。对于服务端已按
> 当前账号权益下发 URL 与 ekey 的加密音频，YAQMC 只在本地内存中解密播放，不获取未授权内容。

## 发布状态

`v0.1.3` 是当前正式发布线。发布工作流会从同一个 Git commit 构建 Windows、Linux 和 macOS 产物，
并随发布物提供 SHA-256 校验；macOS 默认使用 ad-hoc 签名，除非 Release 说明另行注明 Developer ID 公证。
各平台的真机验收范围并不相同，下载前仍应阅读对应 Release 说明并确认架构与已验证范围。
原生 Android 客户端由独立的 [YAQMC-Android](https://github.com/YAQMC/YAQMC-Android) 仓库提供。

## 安装

如果你只是想安装软件，不需要阅读整份文档。

1. 打开 [Releases](https://github.com/YAQMC/YAQMC/releases)。
2. 按 Release 说明、操作系统和处理器架构选择安装包。
3. 安装后直接使用访客模式，或者在左下角登录 QQ 音乐账号。

### 我应该下载哪个文件？

Windows 用户：

- 大多数 Intel/AMD 电脑：选择名字中带 `windows-x64` 的 NSIS `.exe`。
- Windows ARM 电脑：选择 `windows-arm64`；该包仍需对应 ARM64 真机验收记录。
- 不想安装：选择对应架构的 portable `.exe`。
- 不再发布 Windows i686 / 32 位安装包。

Linux 用户：

- 大多数 Intel/AMD 电脑：选择 `linux-x64` 的 AppImage。
- ARM64 电脑：选择 `linux-arm64`。
- Debian、Ubuntu 可以使用 `.deb`；Fedora、openSUSE 等系统可以使用 `.rpm`。
- AppImage 不需要安装，添加可执行权限后即可运行。
- Arch Linux 用户可以直接通过 AUR 安装：
  - [`yaqmc-bin`](https://aur.archlinux.org/packages/yaqmc-bin)：官方发布的预编译二进制包（推荐，安装迅速）
  - [`yaqmc-git`](https://aur.archlinux.org/packages/yaqmc-git)：跟随主分支最新提交由源码自动构建
  ```bash
  paru -S yaqmc-bin
  # 或
  yay -S yaqmc-bin
  ```

macOS 用户（macOS 12 或更高版本）：

- Apple 芯片（M 系列）：选择 `macos-arm64` 的 `.dmg`；Intel Mac：选择 `macos-x64`。
- 除非 Release 说明写明已公证，否则 macOS 应用仅为临时签名，首次打开需在“系统设置 → 隐私与安全性”中选择“仍要打开”。
- macOS 暂不支持应用内更新与“正在播放”媒体键，实机验收尚未完成，详见 [macOS](docs/zh-CN/macos.md)。

Android 用户请前往 [YAQMC-Android](https://github.com/YAQMC/YAQMC-Android) 仓库获取原生 Android 客户端。

`AMD64`、`x86_64` 和发布名中的 `x64` 指同一种架构。

## 它能做什么？

### 听歌

- 浏览 QQ 音乐首页、发现页、搜索结果、专辑、歌手、歌单和 MV 页面。
- 搜索按歌曲、歌手、专辑、歌单和 MV 分类，歌曲条目显示副标题与“原唱”标签。
- MV 在独立播放页通过提供器与 Rust Core 的 MV 流代理播放。
- 使用原生音频引擎播放、暂停、拖动进度和管理队列。
- 根据访客或账号实际拥有的权限选择音质，不伪造会员能力。
- 可以在播放器右侧的音符菜单中临时切换当前歌曲音质；设置页仍负责之后歌曲的默认音质。
- 支持账号已获授权的 QQ Music `mflac` 流式解密、边下边播和随机拖动；磁盘缓存只保存密文。
- 支持媒体快捷键、系统媒体面板、托盘和可选的本地控制 API。

### 发现与推荐

- 首页使用移动端推荐源呈现海报式“为你推荐”、官方入口卡（百万收藏、歌手漫游等）、36 首个性化推荐和推荐歌单；推荐歌单会补齐为 12 张卡片。
- 支持手动刷新首页；启动刷新会合并重复请求，定时刷新不会叠加未完成的加载。
- 发现页独立提供排行榜、新歌、新专辑、分类专区、新 MV、播客、焦点与热门歌单，风格卡支持跳转到专辑、歌单、歌手、歌曲或 MV。

### 登录与账号

- 支持 QQ 音乐桌面端 PC 扫码登录、内嵌 QQ/微信 OAuth 登录，以及 QQ 音乐手机号验证码登录。
- 手机号登录需要安全验证时，会在隔离的临时 Electron 窗口中完成验证，再继续发送验证码。
- 显示 QQ 音乐昵称、头像和已确认的会员信息。
- 支持收藏、账号歌单和最近播放等账号页面。
- 登录凭据保存在操作系统安全存储中，不写入项目文件或普通配置文件。

### 评论与弹幕

- 支持歌曲评论的热门/最新排序、分页与向下滚动自动加载更多、发布评论、回复和点赞，并显示 IP 属地。
- 评论回复线程支持手动点击“查看更多回复”，不会自动展开全部回复。
- 歌词弹幕通过 QQ 音乐专用 `GetFeedBullets` 接口按时间窗口加载，可与歌词显示分别开关。

### 收听统计与跨设备续播

- 提供本地收听统计，以及来自 QQ 音乐账号的官方听歌档案、音响力与听歌报告。
- 可在“设置 → 播放”中开启默认关闭的听歌时长上报；只上报真实本地播放秒数，不上报试听片段或逐条播放历史。
- 支持实验性的跨设备续播预览与接管，并会结合设备列表识别来源设备；播放共享默认关闭。

### 歌词

- 支持逐行歌词、逐字歌词、翻译和罗马音。
- 支持全屏歌词、桌面歌词和顶部的 Lyrics Island。
- 桌面歌词与 Lyrics Island 锁定后，通过系统托盘或设置页的统一入口解锁，避免悬浮窗误触。
- 两句歌词之间或歌曲末尾没有新歌词时，会继续显示刚刚唱完的那一句。

### 外观

- 支持浅色、深色和跟随系统主题。
- 可以分别设置主色与副色，应用内标志会自动跟随这两种颜色。
- 托盘、任务栏和安装包使用固定的 YAQMC 原生标志。
- 支持自定义背景、界面字体、分语言字体和歌词样式，也可跟随系统语言切换界面。
- 支持睡眠定时、歌词片段筛选后复制和完整的键盘/媒体快捷键。
- 可从[示例插件](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/zh-CN/plugin-examples.md)安装本地 `*.yaqmc-plugin`：旧版样式/歌词场景/隔离脚本，以及受 Wasmtime
  能力沙箱约束的 API v3 音乐平台 Component。全部默认不启用，当前均为未验证发行方的本地旁加载包。
- 在「插件 → 插件管理」中，点已安装插件卡片上的「配置」即可调整它提供的选项；没有可配置项的插件只显示「详情」入口。

## 第一次使用

启动后会先以访客模式加载公开音乐目录。

需要账号内容时，点击左下角的用户区域，可选择 QQ 音乐 PC 扫码、QQ/微信 OAuth 或手机号验证码登录。
OAuth 发生在受限制的腾讯页面窗口中；手机号安全验证使用隔离的临时窗口；YAQMC 不读取浏览器 Cookie，
也不读取你输入到腾讯页面的密码。

登录成功后，左下角会显示 QQ 音乐昵称、头像和会员状态。如果网络暂时失败，应用不会擅自删除已经
保存在系统安全存储中的会话。

## 歌词锁定与解锁

锁定桌面歌词或 Lyrics Island 后，主歌词窗口会忽略鼠标点击，避免挡住桌面操作。

此时使用设置页或系统托盘中的“解锁全部歌词窗口”恢复交互；锁定后的悬浮窗本身不再显示解锁按钮，
避免误触。

## 常见问题

### 为什么显示“音乐暂时不可用”？

先确认网络能够访问 QQ 音乐。访客目录和账号恢复是两条独立路径：即使没有登录，公开目录也应该
能够加载。如果持续失败，推荐通过 **设置 → 关于 → 报告问题** 打开内置的 Issue Reporter：
应用会自动预填技术信息，并可选生成脱敏诊断包 ZIP，你只需在浏览器里核对并提交 GitHub Issue。
详细流程见 [GitHub Issue 报告文档](docs/zh-CN/issue-reporting.md)。不要公开上传 Cookie 或账号凭据。

### 为什么登录后没有头像或昵称？

当前版本已经修复账号恢复状态不同步与 QQ 头像域名过滤问题。若旧进程仍显示“正在恢复”，请完全
退出旧版本后再启动新版；不需要手动清除安全存储。

### Linux Wayland 下为什么有些功能受限？

Wayland 不允许普通应用随意控制其他窗口。全局快捷键、悬浮窗定位和点击穿透能力会受到桌面环境与
合成器限制。X11 / XWayland 的兼容性通常更完整，具体说明见
[Linux 使用与测试指南](docs/zh-CN/linux.md)。

### AppImage 打不开怎么办？

```bash
chmod +x YAQMC*.AppImage
./YAQMC*.AppImage
```

如果仍然失败，请另行下载与同一 commit 绑定的
`YAQMC-linux-x64-tester-<commit>` 测试产物，运行其中的
`collect-linux-diagnostics.sh`，再将生成的压缩包交给开发者分析。普通 AppImage
安装包不内含诊断脚本。

## 安全与隐私

- 账号命令只允许主窗口调用，歌词窗口没有账号权限。
- OAuth 与手机号安全验证窗口只允许经过审核的 HTTPS 地址和回调，并禁止弹窗与 Node/preload 权限。
- 跨域重定向会移除认证信息；写操作不会自动重试。
- 应用不向 YAQMC 上传分析 ID 或崩溃遥测。除音乐服务请求外，网络行为仅包括默认关闭的听歌时长上报、更新检查、插件商店或插件显式获准的请求，以及用户主动打开的外部链接。
- 日志与诊断包在写入磁盘前就会脱敏 Cookie、token、签名 URL 与账号秘密；导出诊断包时还会
  再扫一次。详见 [安全与隐私](docs/zh-CN/security.md)。
- 报告问题走内置 Reporter，仅在浏览器打开预填的 GitHub Issue；YAQMC 不索要令牌，也不会自动
  提交（[GitHub Issue 报告](docs/zh-CN/issue-reporting.md)）。
- 本地 API 默认关闭，并且只绑定 `127.0.0.1`。

## 项目状态

访客目录、原生播放、歌词窗口、账号恢复、用户资料和登录后的首页目录已经有自动化测试与 Windows
本地验证。

QMC/MFLAC 解密与随机拖动已经通过外部样本验证。线上“臻品”取源仍以 QQ 音乐实际按当前账号权益
返回 URL 与 ekey 为前提；本项目不实现或伪造 QQ 音乐客户端的 VMP 签名，因此不把未完成的会员线上
取源验收写成已验证。

收藏与歌单写操作虽然已经实现，但在合适账号完成真实写入、回读和恢复测试之前，发布说明会继续把
这部分标为“等待账号所有者验收”。Linux 原生 Wayland 验收也仍然是待完成项。

<details>
<summary><strong>开发者：本地运行、构建与验证</strong></summary>

### 环境

- 精确使用 Node.js 26.7.0 与其自带 npm
- Rust 1.88 或更高版本
- Windows：MSVC 构建工具
- macOS：Xcode Command Line Tools
- Debian / Ubuntu：Rust 原生音频所需的 ALSA 开发包；生成 `.rpm` 时还需 `rpm` 与 `fakeroot`

### 运行

所有公开贡献者都可以先运行使用确定性假数据的 renderer：

```powershell
npm ci
npm run dev
```

完整 Electron 桌面端会通过 Git 获取公开的 `qm-api-rs` 精确 pin：

```powershell
npm run dev:desktop
```

账号协议、缓存和播放状态由共享 Rust Core 负责；Electron 宿主提供操作系统安全存储、
音频和生命周期集成，原生 Android 客户端另行提供同类集成。依赖 pin 与完整说明见[开发环境](docs/zh-CN/development.md)。

### 构建

```powershell
# 先生成并暂存 release Core，再构建前端与 Electron 主进程/预加载脚本
cargo build -p yaqmc-core --release --locked
npm run stage-core -- --profile release
npm run ci:frontend-build
npm run build -w @yaqmc/desktop

# 生成当前平台的 Electron 包（不发布）
npm run package -w @yaqmc/desktop -- --publish never
```

### 验证

```powershell
npm run format:check
npm run check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
```

被忽略的 Rust 测试可能连接真实服务或播放声音，只应在合适的测试环境中主动运行：

```powershell
cargo test --workspace -- --ignored --nocapture
```

### 进一步阅读

- [中文文档总目录](docs/zh-CN/README.md)
- [Android 客户端（独立仓库）](https://github.com/YAQMC/YAQMC-Android)
- [开发环境](docs/zh-CN/development.md)
- [数据位置、升级与卸载](docs/zh-CN/data-locations.md)
- [应用内更新与 Release 提交概述](docs/zh-CN/app-updates.md)
- [架构](docs/zh-CN/architecture.md)
- [播放](docs/zh-CN/playback.md)
- [流式传输](docs/zh-CN/streaming.md)
- [平台集成](docs/zh-CN/platform-integration.md)
- [Linux 运行环境](docs/zh-CN/linux.md)
- [macOS](docs/zh-CN/macos.md)
- [QQ 音乐提供器](docs/zh-CN/qqmusic-provider.md)
- [登录与安全存储](docs/zh-CN/authentication.md)
- [账号资料库](docs/zh-CN/account-library.md)
- [首页推荐](docs/zh-CN/home-recommendations.md)
- [发现页](docs/zh-CN/discover.md)
- [评论与弹幕](docs/zh-CN/song-comments.md)
- [收听统计](docs/zh-CN/listening-statistics.md)
- [跨设备续播](docs/zh-CN/cross-device-playback.md)
- [歌词窗口](docs/zh-CN/lyrics-surfaces.md)
- [歌词预设](docs/zh-CN/lyrics-presets.md)
- [插件平台](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/zh-CN/plugin-platform.md)
- [示例插件下载](https://github.com/YAQMC/yaqmc-plugins/blob/main/docs/zh-CN/plugin-examples.md)
- [歌词编排器](docs/zh-CN/lyrics-composer.md)
- [本地 API](docs/zh-CN/local-api.md)
- [日志系统](docs/zh-CN/logging.md)与[诊断快照与诊断包](docs/zh-CN/diagnostics.md)
- [CI、缓存与可下载产物](docs/zh-CN/ci.md)
- [GitHub Issue 报告](docs/zh-CN/issue-reporting.md)
- [第三方许可证](THIRD_PARTY_NOTICES.md)与[鸣谢](ACKNOWLEDGEMENTS.md)
- [官方客户端互操作证据](docs/zh-CN/qqmusic-official-interoperability.md)、
  [音质分类](docs/zh-CN/audio-quality.md)与[外部 URI 安全](docs/zh-CN/deep-link.md)

</details>

## 参与、支持与鸣谢

- [参与贡献](CONTRIBUTING.md)
- [问题与使用支持](SUPPORT.md)
- [Discord 社区](https://discord.gg/HJbqa3Rdn9)：客户端使用、问题排查、插件发布和开发讨论
- [安全策略](SECURITY.md)
- [社区行为准则](CODE_OF_CONDUCT.md)
- [更新记录](CHANGELOG.md)
- [鸣谢](ACKNOWLEDGEMENTS.md)与[第三方许可证](THIRD_PARTY_NOTICES.md)

特别感谢 Flechazo 提供 QMC/MFLAC、臻品音质与流式解密链路的公开研究思路，也感谢
OpenAI Codex 在工程实现、测试、审查、文档和发布流程中的协助。精确研究来源、许可证
边界和“未复制无许可证源码”的说明均集中在[鸣谢](ACKNOWLEDGEMENTS.md)与
[QQ 音乐提供器文档](docs/zh-CN/qqmusic-provider.md)。

> [!NOTE]
> YAQMC 采用 [GPL-3.0-or-later](LICENSE) 许可证；二进制发布的对应源码按
> [对应源代码交付政策](CORRESPONDING_SOURCE_POLICY.md)提供。打包的 AMLL 组件采用
> `AGPL-3.0-only`，具体边界见[第三方许可证](THIRD_PARTY_NOTICES.md)。

## 相关仓库

- [插件、SDK 与开发文档](https://github.com/YAQMC/yaqmc-plugins)
- [官网源码与 Pages 部署](https://github.com/YAQMC/yaqmc.github.io) · [访问官网](https://yaqmc.github.io/)

## Star History

<picture>
  <source
    media="(prefers-color-scheme: dark)"
    srcset="https://api.star-history.com/svg?repos=YAQMC/YAQMC&type=Date&theme=dark"
  />
  <source
    media="(prefers-color-scheme: light)"
    srcset="https://api.star-history.com/svg?repos=YAQMC/YAQMC&type=Date"
  />
  <img
    alt="Star History Chart"
    src="https://api.star-history.com/svg?repos=YAQMC/YAQMC&type=Date"
    width="100%"
  />
</picture>
