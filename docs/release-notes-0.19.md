## Ramo 0.19

Find what matters in a large map, bring in your spreadsheets, and lock the branch you want to keep private.

### What changed

- **Filter and organize.** Combine text, labels, markers and custom properties, then save the filter for next time. Select every match and edit them together. Keep the same map open in several views, each with its own zoom and filter.
- **Bring in tables.** Import Excel and CSV files with one topic per row, and check the columns before you import. Put a small table inside a topic. Pasting from web pages and Word keeps headings, lists, links and bold text.
- **Protect and recover.** Set a password on one branch and leave only its title visible. Try to repair damaged files (preview feature), reopen tabs you closed, and save to network drives that reject permission changes.
- **Stay on schedule.** Add reminders to topics, find the critical path, and pull tasks from several open maps into one overview.
- **Style faster.** Named styles update everywhere at once. Choose from 100 color schemes, crop images, use a picture as the canvas background, and draw Venn, funnel and pyramid diagrams.
- **Present and share.** Record a presentation as a video. Web and topic links in exported PDFs now work. The Gantt chart exports as an interactive web page.
- **Faster on large maps.** In our 100,000-topic test without a window, opening to the first frame took a median of 492 ms on Linux, down from 543 ms earlier in this release's development. SVG export went from about 890 ms to 610 ms.

The Mac app now includes the `mm` command-line tool.

### Downloads

| Platform | Choose one |
| --- | --- |
| macOS 12+, Apple silicon and Intel | `Ramo-0.19-macos-universal.dmg` or `Ramo-0.19-macos-universal.zip` |
| Windows x64 | `Ramo-0.19-windows-x64-setup.exe` or the portable `Ramo-0.19-windows-x64.exe` |
| Linux x64 | `Ramo-0.19-linux-amd64.deb` or `Ramo-0.19-linux-amd64.tar.gz` |

Save your maps and quit Ramo before upgrading. Check your download against `SHA256SUMS.txt`. The Mac build has an ad hoc signature and no Apple notarization. The Windows build is unsigned. We have not manually tested this release on Intel Macs, Windows or Linux desktops, or verified interoperability in Microsoft Office or Xmind.

[Previous release](https://github.com/wang5333/ramo/releases/tag/0.18) · [Report an issue](https://github.com/wang5333/ramo/issues/new)

### Before you start

- Keep your password. A locked branch cannot be recovered without it, and versions or backups saved earlier still contain the unlocked content.
- Reminders only appear while the map is open in Ramo.
- Recorded videos use H.264 when ffmpeg is installed. Without it, the video may not play on phones.
- Small tables, background images and some other new features are stored as Ramo data. Xmind does not show them, and we have not confirmed that they survive saving in Xmind.
- Keep your original files. Many new features have only been tested automatically.

---

## 千枝 0.19

在大图里更快找到要看的内容，把表格直接变成导图，还能只锁住不想公开的那个分支。

### 这次更新了什么

- **过滤和整理。** 把文字、标签、标记和自定义属性组合起来过滤，条件可以存下来反复用。符合的主题能一次全选、批量修改。同一份导图可以同时开几个视图，各自缩放和过滤。
- **导入表格。** Excel 和 CSV 一行变成一个主题，导入前可以核对每一列。主题里也能放小表格。从网页和 Word 粘贴时，保留标题、列表、链接和加粗。
- **保护和找回。** 可以只给一个分支加密码，外面只看得到标题。损坏的文件可以尝试修复（试用），关掉的标签页能找回，不允许改权限的网络盘也能正常保存。
- **跟进任务。** 给主题设提醒，查看关键路径，把几份打开的导图汇总成一张项目总览。
- **更快调样式。** 命名样式改一次，用到的地方都跟着变。内置 100 套配色，图片可以裁剪，也能当画布背景，还能画维恩图、漏斗图和金字塔。
- **演示和分享。** 演说可以录成视频。导出的 PDF 里，网址和主题链接可以点。甘特图能导出成可交互的网页。
- **大图更快。** 十万主题的无窗口测试里（Linux，中位数），打开到首帧为 492 毫秒，本版开发前期为 543 毫秒。整图导出 SVG 从约 890 毫秒降到 610 毫秒。

Mac 版现在自带命令行工具 `mm`。

### 下载与升级

按上表为你的系统选一个包，升级前请保存导图并退出千枝。可以用 `SHA256SUMS.txt` 核对下载文件。Mac 通用版只有临时签名，未经 Apple 公证。Windows 版未签名。尚未在 Intel Mac、Windows 和 Linux 桌面上手动试用，也未在 Microsoft Office 和 Xmind 中验证文件兼容性。

[下载 0.18](https://github.com/wang5333/ramo/releases/tag/0.18) · [报告问题](https://github.com/wang5333/ramo/issues/new)

### 使用前请留意

- 记好分支密码，忘了找不回来。以前保存的版本和备份里，仍有没加密的内容。
- 提醒只在千枝里打开这份导图时出现。
- 电脑上装了 ffmpeg，录出的视频才是 H.264 格式。没有装时，手机上可能放不了。
- 小表格、背景图等部分新功能存在千枝自己的数据里，Xmind 里看不到。在 Xmind 里另存后是否还在，尚未确认。
- 请保留原文件。不少新功能只做过自动测试。
