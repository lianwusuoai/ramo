## Ramo 0.18

Start with a project topic. In **Edit → AI collaboration**, type `add Design, Testing` or paste your meeting notes. Review the proposed branches, accept the ones you want and undo the batch in one step.

### What changed

- **Work offline.** Create outlines from DOCX, Markdown and TXT, or use short commands to add and rename topics. For more complex requests, connect an MCP assistant. Ask questions about one branch and follow citations back to the map.
- **Connect ideas across files.** Choose a folder and search for “budget” to find related terms such as “cost”. Check why a topic matched before you link it. Search uses local rules and an optional word vector file.
- **Read and compare.** Focus on one branch, view two maps side by side, sync zoom and repair broken links. Map comparison now catches reordered siblings and changed attachments with the same name. Outdated previews cannot be applied.
- **Track your work.** See overdue tasks, set up recurring tasks and check dependencies in the Gantt chart. Import and export Mermaid mind map outlines.

### Downloads

| Platform | Choose one |
| --- | --- |
| macOS 12+, Apple silicon and Intel | `Ramo-0.18-macos-universal.dmg` or `Ramo-0.18-macos-universal.zip` |
| Windows x64 | `Ramo-0.18-windows-x64-setup.exe` or the portable `Ramo-0.18-windows-x64.exe` |
| Linux x64 | `Ramo-0.18-linux-amd64.deb` or `Ramo-0.18-linux-amd64.tar.gz` |

Save your work and quit Ramo before updating. Check the download against `SHA256SUMS.txt`. The Mac app has an ad hoc signature and no Apple notarization. The Windows binaries are unsigned. You may see a warning on first launch.

### Before you start

- Ramo includes no language model. Offline edits support common additions and renames. A connected assistant can receive shared content. Branch permissions only govern the current attached window.
- Keep your original files. Mermaid transfers titles and hierarchy only. Some new features have only been tested automatically. The installers and Intel Mac build still need hands-on testing.

[Report a problem](https://github.com/wang5333/ramo/issues/new) · [Previous release](https://github.com/wang5333/ramo/releases/tag/0.17)

---

## 千枝 0.18

选中项目主题，打开「编辑 → AI 协作」，输入「添加设计、测试」，或直接粘贴会议纪要。预览后勾选想保留的分支，整批修改可以一次撤销。

### 这次更新了什么

- **离线整理导图。** 从 DOCX、Markdown、TXT 提取大纲，用短句新增主题或改名。复杂请求可以交给已连接的 MCP 助手。针对分支提问后，点击回答中的引用就能回到原文。
- **跨图查找和关联。** 选定文件夹后，搜「预算」也能找到「经费上限」。先看匹配依据，再决定是否建链。默认用本地规则匹配，也可以加载自己的词向量文件。
- **阅读和对比。** 聚焦一条分支，分屏对照两份导图，同步缩放，修复失效链接。导图对比现在能识别同级主题换序、同名附件变化，并阻止采用过期预览。
- **跟进任务。** 在今日工作台查看逾期待办，设置重复任务，在甘特图检查依赖。支持导入和导出 Mermaid 思维导图大纲。

### 下载与升级

上表每个平台任选一个包。Mac 通用版支持 macOS 12 及以上，Windows 有安装版和免安装版，Linux 有 DEB 和 tar.gz。升级前保存导图并退出旧版，可用 `SHA256SUMS.txt` 核对下载文件。Mac 版只有临时签名，未经过 Apple 公证，Windows 版未签名，首次打开可能出现系统提示。

千枝没有内置大模型，离线指令支持常用新增和改名。连接外部助手前请检查分享内容，分支权限只约束当前窗口的助手接口。Mermaid 只交换标题和层级，请保留原文件。部分新功能仅做了自动化测试，安装流程与 Intel Mac 仍待真机验证。

[使用示例](https://github.com/wang5333/ramo/blob/0.18/docs/review-0.18.md) · [报告问题](https://github.com/wang5333/ramo/issues/new) · [下载 0.17](https://github.com/wang5333/ramo/releases/tag/0.17)
