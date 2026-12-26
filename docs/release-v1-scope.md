# 第一版发布范围

0.17 后的本地开发版 · Mac、Windows x64 和 Linux x64（命令表 `crates/session/src/tiers.rs`）

## 第一版承诺

**Mac 用户可以安全地打开、编辑、保存自己的 `.xmind` 文件，导出常用格式，并让任意 AI Agent 通过 MCP 直接操作导图。** 免费、离线、不需要登录。Windows x64 提供安装程序和免安装版，Linux x64 提供 DEB 和压缩包。

不追求功能数量。界面上出现的功能必须真的能用；做不到的不显示，或明确标「实验」。

## 命令档位

0.17 新增 `app.checkForUpdates`（默认每天最多访问一次 GitHub 发布页，不带用户信息，偏好设置里可关）和 `app.setDefaultApp`，并把有了窗口入口的命令转正：`file.setPassword` `file.openEncrypted` `print.map` `print.printer` `print.pageSize` `print.background` `print.monochrome` `print.branch` `print.gantt` `print.scale` `print.split` `print.watermark` `print.zone` `gantt.*` `tools.mapShot` `link.refresh`；八条 `pitch.*` 设置、`app.openQuickEntry` `pref.quickEntryAtLogin` `pref.spellCheck` `tools.quickEntry` 也已转正。转正只表示能用：加密文件仍没有和原版真机互相打开过，设置窗口里写明了这一点；直接打印在 macOS 和 Linux 上经 `lp` 提交，Windows 上先生成 PDF，再用系统的 PDF 程序打印。

公开版及后续开发分支还新增了原版没有的命令：跨导图搜索、`export.webPage`、`review.*`、`numbers.*`、`rules.*`、`sync.*`、`kanban.*`、`export.growth`（生长回放视频）、`decide.*`（帮我选）、`variant.*`（平行方案）、`insert.mapLink` `link.mentions`（导图互联）、`topic.sort`（排序子主题）、`topic.splitToMap`（拆成新导图）、`branch.*`（常用分支）、`bookmark.*`（书签）、`tools.duplicates` `topic.merge`（找重复并合并）、`home.tasks` `task.setDue`（所有导图的待办和任务月历）、`tools.compareMaps` `tools.takeChanges`（对比两份导图并挑着采用）、`formula.*`（主题公式）、`home.quickNote`、`edit.learnWord` `edit.fixSpelling`、`pref.quickHotkey`，以及原版有、现已接上系统词典的 `edit.spellCheck`。合计、条件变色、同步主题、帮我选、平行方案、导图互联、书签和公式的数据写在文件的 `ramo.*` 扩展里，原版会不会原样保留未经确认。录音、系统拼写和全局快捷键只做过静态检查，没有在 Mac 和 Windows 真机上运行过；Linux 上拼写要装 hunspell 或 aspell，录音要有 arecord、parecord 或 pw-record，不支持全局快捷键。

0.16 将 `pref.language` 从只写字段调整为正式命令。桌面界面和连接窗口的 Agent 现在可以即时切换语言。

| 档位 | 桌面界面 | Agent（MCP / CLI） | 命令数 |
|---|---|---|---:|
| **正式** | 可以有入口 | 正常列出、正常执行 | 487 |
| **实验** | 写明「试用」的才放入口 | 提供实验原因及 `experimental` 标记 | 59 |
| **只写字段** | 不放入口 | 标记 `fieldOnly`，不保证本机能呈现 | 18 |
| **冻结** | 不放入口 | 不列出；调用时拒绝并说明「不提供」 | 21 |

合计 585 条命令。档位只影响显示与说明；以后转正只需改档位表。0.17 起，没有服务端的 48 条命令（云、分享、账号、授权等）连同实现一起删除，内置 AI 改为冻结。

实现方式：档位表在 `crates/session/src/tiers.rs`，会话层本身不拦截任何命令（已有行为测试照常覆盖全部命令）。`mindmap_commands` 和 `mm commands` 不列冻结的命令，非正式命令带 `tier`、`tierNote`；`mindmap_run` 和 `mm run` 对冻结的命令返回 `unavailable-in-v1`，其余非正式命令的结果带 `tier`、`tierNote`。开发者调试可设 `MINDMAP_DEV_ALL_COMMANDS=1` 让 `mm` 放行全部命令（MCP 不受此开关影响）。测试 `v1_desktop_entries_use_only_stable_commands` 守住桌面入口只引用正式命令和点名的试用命令。0.17 起，老板要求把做好的功能放进窗口：Office 等导入导出、合并文件在文件菜单的「更多导入/导出（试用）」里，联系、外框、专区、概要括号的样式面板写明「试用」。

## 正式（487 条）

本地开发版新增 [知识管理、任务与阅读](workspace.md)、[`assist.*` 分支协作](agents.md#在选中分支上协作)、`topic.path`（主题路径）、`topic.previewAffixes` 和 `topic.applyAffixes`（批量添加标题前后缀的预览与应用）、`view.focusBranch`（分支聚焦）和 `link.checkMaps`（检查跨图链接）。`view.fitMap` 可按选中分支适应窗口。详见[本地验收与用法](review-0.18.md)。

除下面列出的实验和冻结命令以外的全部命令。按用户能做的事归纳：

- **文件**：新建、打开、保存、另存、最近文件、文件属性、旧版只读提示、附件打开。保存走「写出—读回—比对」的安全保存。桌面端可通过 `file.localHistory` 比较主题变化，恢复为新标签副本。覆盖保存时按文件路径保留最近 10 份不超过 32 MiB 的普通原包，受保护文件不新建快照。给文件加密时，设置密码的窗口会说明本机还有几份没加密的旧快照，可以勾选一并删除，默认不删。
- **编辑**：主题增删改、拖动改父级、复制粘贴、撤销重做、查找替换、多选。
- **主题上的内容**：笔记、标签、标记、超链接、图片、附件、任务与待办、编号、概要、标注、外框、关系线、专区。
- **结构与画布**：28 种结构变体、多画布、主题与配色、文字和主题样式中已经接通的部分。
- **界面语言** 支持简体中文、繁体中文、英语、日语、韩语、德语、法语、西班牙语、葡萄牙语、俄语、意大利语、荷兰语、泰语、越南语和印尼语。在主页或偏好设置中选择，也可以用 `pref.language` 切换。首次启动跟随系统，不支持的地区回退英语。切换不改导图内容。系统对话框使用操作系统语言，部分引擎提示、快捷键参考和模板内容仍为中文。部分译文由机器辅助生成，尚未逐语种完成母语审校。
- **视图**：缩放、折叠、大纲、ZEN 模式、画布概览、演说（放映）。
- **导出**：PNG、JPEG、SVG、PDF、Markdown、OPML、TextBundle，以及分支导出和专区导出。
- **导入**：Markdown、OPML、FreeMind、TextBundle，拖入文件和文件夹。
- **Agent**：`mm mcp`、`mm mcp --attach`、`mm run`，以及 `doc.*` 查询命令；`ai.agent.review` 用于审阅和撤回 Agent 的改动，作为 Agent 控制的安全阀归入正式档。

## 实验（59 条：可以用，但没验证到位）

| 类别 | 命令 | 原因 |
|---|---|---|
| 恢复与版本 | `file.fileCache` `file.repairOpen` `file.versionHistory` | 自动草稿已实测强制退出和恢复，手动修复及历史版本仍需更多真实样本 |
| Office 与其他格式 | `export.word` `export.excel` `export.powerpoint` `export.taskExcel` `export.taskCalendar` `export.customTheme` `import.word` `import.otherMindMap` `import.template` `import.customTheme` | 没在 Office 或原版软件里打开验收 |
| 联网与媒体 | `link.webDisplayMode` `link.resetEmbedSize` `audio.play` `audio.remove` `pitch.video` | 抓取网页要联网；声音用系统播放器播放，视频只验证过文件结构 |
| 工具 | `tools.mergeFiles` `tools.dataMasking` | 有实现，规则覆盖面有限 |
| 画布与附属对象样式（2026-12-20 从「只写字段」转来） | `map.*` 中 13 条（手绘风格、同级主题一样长、纹理、水印、线宽、渐细线、紧凑、自由分支、重叠、自由主题跟随配色、联系跟随主题色、显示外框/联系标题），`style.boundary.*` `style.summary.*` `style.callout.shape` `style.rel.*` `style.zone.*` `style.grid.*` `style.matrix.borders` `style.branchColored` `style.branchEndArrow`，`text.align` `text.transform` `text.colorFollowBranch` | 画布和导出都画出了效果，画法按 docs/format 实现，还没和原版画面逐项对照。`map.uniformLength` 用的字段是千枝自己定的，原版的字段没有查到 |
| 字体 | `text.fontFamily` `text.cjkFont` `map.globalFont` | 画布和导出都用指定字体（系统装有时），没装就换成默认字体；画面还没和原版逐项对照 |

### 实验 · 只写文件字段（18 条）

这些命令会把原版认识的字段写进文件（原版打开能看到效果），但**本软件自己还不显示效果**。保留给 Agent 用，说明里写清楚。

- 画布：`map.flexibleFloating`（原版对布局的影响未查明）
- 偏好与窗口：`pref.*` 中 7 条、`app.hide` `app.hideOthers` `app.showAll` `app.quitKeepWindows` `window.tile`
- 其他：`theme.defaultForNew` `theme.themeEditor.preview` `view.formatPanel.skeleton` `view.stickerPanel` `view.illustrationPanel`

## 冻结（21 条：内置 AI）

`ai.*` 中除 `ai.agent.review` 外的命令。没有连真实服务验收过，而 MCP 已经能接任意 AI。代码和测试保留，不对外提供，也不再扩展。审阅和撤回 Agent 改动的 `ai.agent.review` 仍是正式命令。

## 不做（47 条，0.17 已删除）

没有真实的服务端，或者与「免费、离线、开源」的定位冲突。以前的实现只在本机模拟，已经删除，要找回可以看 git 历史。清单里标「不做」，原因登记在 `crates/catalog` 的 `DROPPED` 表。

| 类别 | 命令 | 原因 |
|---|---|---|
| 云 | `cloud.*` 11 条、`file.saveLocation` | 只有本机持久化与自托管端点，没有可用的云服务 |
| 分享与协作 | `share.*` 13 条 | 同上；协作房间只在本机多会话间有效 |
| 账号 | `account.*` 5 条 | 免费离线软件不需要账号 |
| 授权与订阅 | `app.enterLicense` `app.licenseInfo` `app.subscriptionInfo` `app.upgrade` `app.rateUs` `ai.credits` | 与免费开源定位冲突 |
| 更新与统计 | `pref.autoUpdate` `pref.usageStats` `pref.shareItems` | 只提供手动检查更新，不自动下载安装；不收集使用数据 |
| 帮助 | `help.*` 5 条 | 反馈、新闻、社区等依赖外部服务；用户指南还没写 |
| 窗口 | `window.mergeAll` | 结果是模拟的 |
| 系统编辑服务 | `edit.dictation` `edit.writingTools` | 尚未完整接入系统服务 |

## 发布准备

- [本轮验收](release-beta2-validation.md)记录实际运行环境、样本、通过项和待确认项。[版本说明](release-notes-v1.md)随安装镜像提供。
- Mac 的「打开文档」事件由 `crates/platform` 接收。应用声明为备选打开方式，安装时不改变默认关联，用户可从「文件 → 默认用千枝打开 .xmind」按提示设置。原生平台代码的边界由 `cargo xtask unsafe` 检查。
- 产品名为千枝 · Ramo，包标识为 `io.github.wang5333.ramo`。采用 MIT 或 Apache-2.0 双许可。商标、域名与公开发布安排仍需单独确认。
- 本地打包使用临时签名，第一版暂不购买开发者证书。GitHub Actions 配置在 `.github/workflows/ci.yml`，本地验收不代表远程构建结果。

## 第一版冒烟验收（Mac，约 10 项）

从 [双端功能验收表](acceptance.md) 中挑出最关键的部分，不替代完整验收。

| # | 动作 | 通过标准 |
|---|---|---|
| 1 | 打开一份原版保存的多画布文件 | 画布、标题、层级、笔记、标记、图片都在 |
| 2 | 改标题、增删主题、拖动分支、撤销重做 | 行为符合预期，没有崩溃 |
| 3 | 保存后用原版 Xmind 重开 | 原版能打开，改动都在，没有丢内容 |
| 4 | 没有改动时直接保存 | 文件字节不变 |
| 5 | 插入本地图片和附件后另存，删掉原图再重开 | 图片和附件仍在 |
| 6 | 导出 PNG、PDF、Markdown | 内容正确，中文正常 |
| 7 | 大纲视图编辑后切回导图 | 两边一致 |
| 8 | 让 Agent 通过 `mm mcp --attach` 新增和修改主题 | 窗口里立刻看到变化，能撤销 |
| 9 | Agent 改完后用 `ai.agent.review` 撤回 | 只撤回 Agent 的改动，人工改动保留 |
| 10 | 打开一份 1 万主题以上的大文件 | 能打开、能滚动和编辑，没有明显卡顿 |

## 第一版明确不做

完整的 94 × 2 项双机验收；P2/P3 剩余 138 项；云、分享、协作、账号；在画布里直接播放网页和视频（只显示预览图，点开用浏览器）；录音。这些在第一版之后按优先级推进。
