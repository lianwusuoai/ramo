# 第一版发布范围

2026-12-18 · 基线 `codex/p1-batch1-fixes` · 状态：**已确认，档位已落地**（命令表 `crates/session/src/tiers.rs`）

## 第一版承诺

**Mac 用户可以安全地打开、编辑、保存自己的 `.xmind` 文件，导出常用格式，并让任意 AI Agent 通过 MCP 直接操作导图。** 免费、离线、不需要登录。Windows 版同时提供，但标为「预览版」，直到在 Windows 真机上验收。

不追求功能数量。界面上出现的功能必须真的能用；做不到的不显示，或明确标「实验」。

## 三档划分

| 档位 | 桌面界面 | Agent（MCP / CLI） | 命令数 |
|---|---|---|---:|
| **正式** | 可以有入口 | 正常列出、正常执行 | 353 |
| **实验** | 不放入口 | 列出时标注「实验」与原因；可执行，返回值带 `experimental` 说明 | 69 + 69 |
| **隐藏** | 不放入口 | 不列出；调用时拒绝并说明「第一版不提供」 | 46 |

合计 537 条命令。档位只影响显示与说明，不删除任何代码和测试；以后转正只需改档位表。

实现方式：档位表在 `crates/session/src/tiers.rs`，会话层本身不拦截任何命令（已有行为测试照常覆盖全部命令）。`mindmap_commands` 和 `mm commands` 不列隐藏命令，非正式命令带 `tier`、`tierNote`；`mindmap_run` 和 `mm run` 对隐藏命令返回 `unavailable-in-v1`，其余非正式命令的结果带 `tier`、`tierNote`。开发者调试可设 `MINDMAP_DEV_ALL_COMMANDS=1` 让 `mm` 放行全部命令（MCP 不受此开关影响）。测试 `v1_desktop_entries_use_only_stable_commands` 守住桌面入口只引用正式命令。

## 正式（353 条）

除下面列出的实验和隐藏命令以外的全部命令。按用户能做的事归纳：

- **文件**：新建、打开、保存、另存、最近文件、文件属性、旧版只读提示、附件打开。保存走「写出—读回—比对」的安全保存。
- **编辑**：主题增删改、拖动改父级、复制粘贴、撤销重做、查找替换、多选。
- **主题上的内容**：笔记、标签、标记、超链接、图片、附件、任务与待办、编号、概要、标注、外框、关系线、专区。
- **结构与画布**：28 种结构变体、多画布、主题与配色、文字和主题样式中已经接通的部分。
- **视图**：缩放、折叠、大纲、ZEN 模式、画布概览、演说（放映）。
- **导出**：PNG、JPEG、SVG、PDF、Markdown、OPML、TextBundle，以及分支导出和专区导出。
- **导入**：Markdown、OPML、FreeMind、TextBundle，拖入文件和文件夹。
- **Agent**：`mm mcp`、`mm mcp --attach`、`mm run`，以及 `doc.*` 查询命令；`ai.agent.review` 用于审阅和撤回 Agent 的改动，作为 Agent 控制的安全阀归入正式档。

## 实验（69 条：可以用，但没验证到位）

| 类别 | 命令 | 原因 |
|---|---|---|
| 文件加密 | `file.setPassword` `file.openEncrypted` | 按原版 27.01 规则实现，但没有和原版真机互相打开过 |
| 恢复与版本 | `file.fileCache` `file.repairOpen` `file.versionHistory` | 有真实实现，没有在真实崩溃和损坏文件上验证过 |
| 主动调用 AI | `ai.*` 中除 `ai.agent.review`、`ai.credits` 外的 21 条 | 需要用户自己配置模型或网关；未配置时如实报不可用；没有连真实服务验收 |
| 打印 | `print.*` 11 条 | 能出 PDF；系统打印机只在 macOS/Unix 经 `lp` 提交，Windows 报不支持 |
| 甘特图 | `gantt.*` 11 条 | 引擎和导出可用，桌面没有独立甘特窗口 |
| Office 与其他格式 | `export.word` `export.excel` `export.powerpoint` `export.taskExcel` `export.taskCalendar` `export.customTheme` `import.word` `import.otherMindMap` `import.template` `import.customTheme` | 没在 Office 或原版软件里打开验收 |
| 联网与媒体 | `link.open` `link.refresh` `link.webDisplayMode` `link.resetEmbedSize` `audio.play` `audio.remove` `pitch.video` | 抓取网页要联网；声音播放没有接系统音频；视频只验证过文件结构 |
| 工具 | `tools.mergeFiles` `tools.dataMasking` `tools.mapShot` `tools.quickEntry` | 有实现，规则覆盖面有限 |

### 实验 · 只写文件字段（69 条）

这些命令会把原版认识的字段写进文件（原版打开能看到效果），但**本软件自己还不显示效果**。保留给 Agent 用，说明里写清楚。

- 画布：`map.*` 中 15 条（纹理、水印、全局字体、线宽、渐细线、紧凑、等长、自由分支、浮动、重叠、自动配色、手绘风等）
- 附属对象样式：`style.boundary.*` `style.summary.*` `style.callout.shape` `style.rel.*` `style.zone.*` `style.grid.*` `style.matrix.borders`，以及 `style.branchColored` `style.branchEndArrow`
- 文字：`text.fontFamily` `text.align` `text.transform` `text.cjkFont` `text.colorFollowBranch`
- 演说设置：`pitch.theme` `pitch.aspectRatio` `pitch.imagePosition` `pitch.listSlide` `pitch.delivery` `pitch.layout` `pitch.branding`
- 偏好与窗口：`pref.*` 中 10 条、`app.hide` `app.hideOthers` `app.showAll` `app.openQuickEntry` `app.quitKeepWindows` `window.tile`
- 其他：`theme.defaultForNew` `theme.themeEditor.preview` `view.formatPanel.pitch` `view.formatPanel.skeleton` `view.stickerPanel` `view.illustrationPanel`

## 隐藏（46 条：第一版不提供）

没有真实的服务端，或者与「免费、离线、开源」的定位冲突。代码保留，以后决定去留。

| 类别 | 命令 | 原因 |
|---|---|---|
| 云 | `cloud.*` 11 条、`file.saveLocation` | 只有本机持久化与自托管端点，没有可用的云服务 |
| 分享与协作 | `share.*` 13 条 | 同上；协作房间只在本机多会话间有效 |
| 账号 | `account.*` 5 条 | 免费离线软件不需要账号 |
| 授权与订阅 | `app.enterLicense` `app.licenseInfo` `app.subscriptionInfo` `app.upgrade` `app.rateUs` `ai.credits` | 与免费开源定位冲突 |
| 更新与统计 | `app.checkForUpdates` `pref.autoUpdate` `pref.usageStats` `pref.shareItems` | 还没有更新服务器；不收集使用数据 |
| 帮助 | `help.*` 5 条 | 反馈、新闻、社区等依赖外部服务；用户指南还没写 |
| 窗口 | `window.mergeAll` | 结果是模拟的 |

## 发布前必须完成（阻断项）

### 我来做

1. ~~**档位落地**~~：已完成。
2. ~~**桌面画布显示文件里已有的内容**~~：已完成，**待 Mac 真机确认**。笔记卡片、任务行、编号、富文本分段、表格格线、粗体斜体下划线删除线由 `crates/desktop/src/topic_text.rs` 画出；标记图例的几何挪到布局层（`crates/layout/src/legend.rs`），导出和桌面共用。分支线样式 `style.branchPattern` 已补上并转为正式。以上只在 macOS、Windows 目标上通过编译和静态检查，没有在真机窗口里看过。
3. ~~**macOS 双击 `.xmind` 打开**~~：已接上，**待 Mac 真机确认**。老板 2026-12-18 决定放宽 unsafe 规矩：新建平台适配 crate `crates/platform`（唯一允许 unsafe），用 NSAppleEventManager 接住「打开文档」Apple 事件（不替换 winit 的应用委托），冷启动和运行中再双击都交给桌面端的 OpenPath。`cargo xtask unsafe` 守住边界。Windows 的文件关联把路径作为参数传入（有测试，未在真机确认）。拖进窗口、「文件 → 打开」仍可作为替代。
4. ~~**已知遗留问题**~~：已全部修复（提交 3167154、07a3172）。
   - `marker.legend` 往文件写了格式规范之外的 `entries` 字段；
   - 标签拖到最末尾时落点差一位（`sheet_move_drag_target`）；
   - 深层嵌套在 debug 模式下栈溢出；
   - 没有指定字体时栅格化没有中文字体回退。
5. **自动构建**：配置已写好（`.github/workflows/ci.yml`，产物为 `Ramo-macos.zip`、`Ramo.exe`），**还没有在 GitHub 上跑过**，要等分支推送后看第一次结果。
6. ~~**发布说明**~~：已完成，见 [release-notes-v1.md](release-notes-v1.md)。
7. ~~**用户可见的改名**~~：已完成。应用包 `Ramo.app`（包标识 `io.github.wang5333.ramo`）、窗口标题、关于对话框、README、CI 产物名；`mm`、MCP 服务名和工具名不变。

### 需要老板决定或亲自做

1. **产品名已定：千枝 · Ramo**（2026-12-18）。网页搜索未发现同名导图软件，但 App Store 上有一款名字相近的导图编辑器 Rama；正式发布前还要查中美商标（第 9 类）、GitHub 组织名和域名。**开源许可证已定：MIT 与 Apache-2.0 双许可**（2026-12-18），已加入 `LICENSE-MIT`、`LICENSE-APACHE` 并在全部 crate 声明。
2. 是否开启 GitHub Actions：配置已写好，推送到 GitHub 后自动运行；公开仓库用标准机器不收费。
3. ~~是否购买苹果开发者证书签名~~：第一版不买，首次打开方法已写进发布说明。
4. **Mac 真机冒烟验收**：用自己的几份真实文件过下面 10 项，有问题交给我修。
5. ~~是否为 macOS 双击打开新增 objc2 依赖并放开 `unsafe`~~：老板 2026-12-18 先决定不加，随后改为「改规矩并接上」：只在 `crates/platform` 允许 unsafe，objc2、objc2-foundation（MIT）只在 macOS 上引入。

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

完整的 94 × 2 项双机验收；P2/P3 剩余 138 项；云、分享、协作、账号；独立甘特窗口；嵌入网页与视频画面；录音与放音。这些在第一版之后按优先级推进。
