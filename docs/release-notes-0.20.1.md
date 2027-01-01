## Ramo 0.20.1

Patch release improving in-app update check reliability behind shared proxies and rate-limited networks.

### What changed

- **Resilient update check fallback.** When the GitHub Releases API returns HTTP `403`/`429` rate limits (common on shared proxy/NAT exit IPs) or is temporarily unavailable, Ramo automatically falls back to the official `github.com/wang5333/ramo/releases/latest` 302 redirect and resolves platform packages from the release’s official `SHA256SUMS.txt`. All downloads remain strictly restricted to `github.com/wang5333/ramo/releases/download/` and verified with pure-Rust SHA-256 before installation.
- Includes all features and fixes from [Ramo 0.20](release-notes-0.20.md): in-app online upgrade, default desktop tab bar, clickable web links, and AI Agent review dialog layout fix.

### Before you start

- macOS builds remain ad-hoc signed without Apple notarization, and Windows builds remain unsigned. Download only from this project’s [GitHub Releases](https://github.com/wang5333/ramo/releases/tag/0.20.1) and verify `SHA256SUMS.txt`.
- Save all open maps before running online upgrade; Ramo will ask you to save first if any tab has unsaved edits.

---

## 千枝 0.20.1

维护补丁版：提升代理网络与限流环境下的应用内检查更新与在线升级稳定性。

### 这次更新了什么

- **检查更新新增官方发布页备用源。** 当访问 GitHub Releases API 遇到 403/429 匿名限流（在共享代理或公共出口网络下较为常见）或临时不可用时，软件会自动回退到官方发布页 `github.com/wang5333/ramo/releases/latest` 的 302 跳转识别最新版本号，并通过对应版本的 `SHA256SUMS.txt` 匹配官方安装包；整个过程依然严格限定只从本项目官方发布页下载并强制校验 SHA-256。
- 包含 [千枝 0.20](release-notes-0.20.md) 的全部更新：应用内检查更新与在线升级、完善桌面标签栏、修复桌面端网页链接跳转、优化 AI 审阅弹窗布局。

### 使用前请留意

- Mac 版仍为临时签名（无 Apple 公证），Windows 版未签名；请仅从本项目的 [GitHub Releases](https://github.com/wang5333/ramo/releases/tag/0.20.1) 获取并核对 `SHA256SUMS.txt`。
- 执行在线升级前请保存正在编辑的导图；若有未保存修改，软件会主动拦截并提示先保存。
