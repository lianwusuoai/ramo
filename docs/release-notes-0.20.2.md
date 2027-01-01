## Ramo 0.20.2

Patch release making **Check for Updates…** easy to find on Windows and Linux and preventing tall in-window menus from clipping off-screen.

### What changed

- **Moved Check for Updates… and About to the Help menu (#12).** On Windows and Linux, **Check for Updates…** now sits right below **What’s New** in the **Help** menu, alongside **About Ramo** at the bottom of **Help**. On macOS, both items continue to appear cleanly inside the top-level **Ramo** application menu without duplication.
- **Direct update button in What’s New.** The **What’s New** dialog now includes a **Check for Updates…** button next to **Got it**.
- **Scrollable in-window menus.** Dropdowns in the in-window menu bar (Windows / Linux) now scroll vertically within the window height so long menus such as **File** remain fully reachable on smaller screens or higher DPI scaling.
- Includes all features and fixes from [Ramo 0.20.1](release-notes-0.20.1.md) and [Ramo 0.20](release-notes-0.20.md).

### Before you start

- macOS builds remain ad-hoc signed without Apple notarization, and Windows builds remain unsigned. Download only from this project’s [GitHub Releases](https://github.com/wang5333/ramo/releases/tag/0.20.2) and verify `SHA256SUMS.txt`.
- Save all open maps before running online upgrade; Ramo will ask you to save first if any tab has unsaved edits.

---

## 千枝 0.20.2

维护补丁版：修复 Windows / Linux 端在「帮助」菜单找不到「检查更新…」以及长菜单底部容易被裁切的问题。

### 这次更新了什么

- **「检查更新…」与「关于千枝 · Ramo」移至「帮助」菜单（#12）。** 在 Windows 与 Linux 上，打开「帮助」菜单即可紧挨「更新说明」看到「检查更新…」，底部可查看「关于千枝 · Ramo」；macOS 顶部系统菜单栏仍保持归入 `Ramo` 应用菜单，不重复显示。
- **「更新说明」窗口新增检查更新按钮。** 打开「更新说明」弹窗时，底部可直接点击「检查更新…」。
- **窗口内菜单栏支持垂直滚动。** Windows / Linux 窗口内下拉菜单根据窗口高度自动支持垂直滚动，小窗口或高 DPI 缩放下长菜单（如「文件」）底部选项不再被裁切。
- 包含 [千枝 0.20.1](release-notes-0.20.1.md) 与 [千枝 0.20](release-notes-0.20.md) 的全部功能与修复。

### 使用前请留意

- Mac 版仍为临时签名（无 Apple 公证），Windows 版未签名；请仅从本项目的 [GitHub Releases](https://github.com/wang5333/ramo/releases/tag/0.20.2) 获取并核对 `SHA256SUMS.txt`。
- 执行在线升级前请保存正在编辑的导图；若有未保存修改，软件会主动拦截并提示先保存。
