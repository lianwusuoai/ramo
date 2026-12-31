## Ramo 0.20

Check for updates and upgrade directly inside Ramo, manage tabs smoothly, click web links reliably, and review AI Agent edits cleanly in compact windows.

### What changed

- **In-app update check and online upgrade (#11).** Open **Check for Updates…** from the macOS app menu, File menu, or the **About Ramo** dialog to view release notes and upgrade online. Ramo downloads the matching official package and `SHA256SUMS.txt`, verifies the SHA-256 digest before installing, refuses to restart while maps have unsaved changes, and swaps/restarts safely (or reveals the verified package when manual installation is required, such as Linux `.deb`).
- **Improved desktop tab bar (#6, #10).** The tab bar is now visible by default (still toggleable), with `+` and `×` buttons, horizontal scrolling, unsaved dot indicators, right-click **Close / Close Others / Close Tabs to the Right** with per-tab unsaved protection, and template home for new tabs. Thanks to `@wumou33`.
- **Clickable web links in desktop app (#5, #8).** Enabled `eframe/links` so clicking topic web links and external links reliably opens the system default browser, guarded by `cargo xtask layers`. Thanks to `@wumou33`.
- **AI Agent review dialog layout fix (#7, #9).** Long topic titles now wrap cleanly inside narrow windows, batch operations summarize cleanly without raw internal arguments, and action buttons stay accessible with vertical scrolling. Thanks to `@wumou33`.

### Before you start

- macOS builds remain ad-hoc signed without Apple notarization, and Windows builds remain unsigned. Download only from this project’s [GitHub Releases](https://github.com/wang5333/ramo/releases/tag/0.20) and verify `SHA256SUMS.txt`.
- Save all open maps before running online upgrade; Ramo will ask you to save first if any tab has unsaved edits.

---

## 千枝 0.20

支持软件内检查更新与一键在线升级，完善桌面标签栏交互，并修复网页链接跳转与 AI 审阅弹窗在窄窗口下的显示问题。

### 这次更新了什么

- **应用内检查更新与在线升级（#11）。** 在 macOS 顶部应用菜单、文件菜单或「关于千枝 · Ramo」窗口中点「检查更新…」，即可查看新版本说明并点击「立即在线升级」。升级前自动从官方发布页下载对应平台安装包与 `SHA256SUMS.txt` 并进行纯 Rust SHA-256 校验；有未保存导图时会先提醒保存；校验通过后安全替换并重启（Linux `.deb` 或未放入「应用程序」目录时保留已校验文件并支持打开所在目录）。
- **完善桌面标签栏（#6、#10）。** 默认显示标签栏（仍可手动隐藏），新增「+」新建按钮、「×」关闭按钮、横向滚动、未保存圆点提示、右键「关闭 / 关闭其他 / 关闭右侧标签页」逐页保存保护，以及新建标签默认进入模板首页。感谢社区贡献者 `@wumou33`。
- **修复桌面端网页链接无法跳转（#5、#8）。** 在桌面端显式启用 `eframe/links` 并在 `cargo xtask layers` 加入防回归门禁，点击主题超链接和外部链接均可正常调用系统默认浏览器打开。感谢 `@wumou33`。
- **修复 AI Agent 审阅弹窗布局溢出（#7、#9）。** 限制弹窗宽高并支持纵向滚动与长标题自动换行，精简批量操作描述，小窗口下操作按钮保持可见可用。感谢 `@wumou33`。

### 使用前请留意

- Mac 版仍为临时签名（无 Apple 公证），Windows 版未签名；请仅从本项目的 [GitHub Releases](https://github.com/wang5333/ramo/releases/tag/0.20) 获取并核对 `SHA256SUMS.txt`。
- 执行在线升级前请保存正在编辑的导图；若有未保存修改，软件会主动拦截并提示先保存。
