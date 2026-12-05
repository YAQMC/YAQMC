# 更新记录

> **简体中文** | [English](CHANGELOG-EN.md)

本文件记录用户可见变化。项目仍处于 `0.1.x` 测试阶段；未通过真实账号或 Linux 真机验收的能力会明确
标为待验收，不会用自动化测试替代真实结论。

## 未发布（Electron `main`）

- 插件商店和插件更新兼容系统 HTTP(S) 代理，避免目标域名预解析干扰代理的远程 DNS；
- 修复归档解包与 Cookie 依赖的已披露漏洞，并兼容原生构建的头文件下载流；
- 桌面宿主迁移到 Electron，播放事实源仍由独立 Rust Core 持有；
- 下一版 Windows 目标为 x64/ARM64 的 NSIS 与 portable EXE，Linux 目标为 x64/ARM64 多格式包；
- 加固 Core 完整性、OAuth 回调校验、Windows 签名门禁与 GitHub Actions 依赖固定；
- 公开文档明确区分当前 Electron 源码与迁移前的 `v0.1.0-beta.6` 安装包，并修正 AMLL 依赖许可说明。

## 0.1.0-beta.6 — 2026-08-13

### 公开仓库准备

- 中文 `README.md` 保持默认入口，英文入口为 `README-EN.md`；20 份公开技术文档均提供中文对应页；
- 新增中英文贡献、安全、行为准则、支持、更新记录和独立鸣谢；
- 新增中文 Issue Forms、Pull Request 模板以及文档/断链/占位符 CI 校验；
- 新增无跟踪器、无 CDN、无 Cookie 的双语 GitHub Pages 站点和可版本化 Wiki 源；
- 从公开分支的完整历史中移除旧的内部生成说明文件路径。

### 本版包含的功能与修复

### 新增

- 内嵌腾讯 QQ / 微信 OAuth、系统安全存储和账号资料投影；
- 收藏、账号歌单、最近播放与自有歌单写操作框架；
- 当前歌曲音质菜单、账号权益选择和授权 mflac 本地流式解密；
- 桌面歌词、歌词岛及锁定状态下独立悬浮解锁按钮；
- Windows x86_64/i686/ARM64 与 Linux x86_64/ARM64 多格式构建产物。

### 修复

- 账号原生恢复成功但前端停留在“正在恢复”；
- QQ 头像域名过滤、访客首页与认证目录失败耦合；
- 随机播放切换/自动下一首、歌词 timeline revision 和进度时间轴；
- 关闭设置开关后歌词窗口仍显示、锁定后难以解锁、歌词控件垂直偏移；
- 歌单读取/收藏解析、最近播放不兼容响应和当前歌曲音质布局重叠。

### 验收状态

- Windows 本机自动化、原生播放和视觉检查通过；
- QMC/mflac 外部样本解密与随机 seek 通过；
- 收藏/歌单真实写回、线上臻品取源和最终 Arch/Wayland AppImage 仍需所有者/真机证据。

完整产物与 SHA-256 见 [GitHub Release](https://github.com/YAQMC/YAQMC/releases/tag/v0.1.0-beta.6)。
