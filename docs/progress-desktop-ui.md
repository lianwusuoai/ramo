# 桌面端改版进度与交接（分支 claude/ramo-ui-hig-85517c）

接手前先读 [CLAUDE.md](../CLAUDE.md) 和 [功能对照清单](parity-checklist.md)。本文只记录桌面端这两批改版做了什么、哪些没做完。

## Beta 4（2026 年 12 月 20 日）

- [验收与复测](release-beta4-validation.md)涵盖十万主题逐步对照、实窗长帧、复杂导图几何扫描、公开样本和打包。历史基准见 [Beta 3](release-beta3-validation.md)。
- 大图改动入口在 `App::refresh_layout`、`Dimensions` 和 `SheetLayout::refresh_edit`。连续版本且修改类型可确认时才可复用，换文档、画布或量字环境后重新计算。调试时将 `RAMO_VERIFY=1` 与性能测量分开运行。
- 仍须关注实窗长帧、手调联系线穿框、导出量字和复杂样式差异。嵌在分支里的矩阵已按行列画出；树型表格、网格嵌在分支里仍按继承结构展开，只影响显示。

## Mac 上的后续改动（2026 年 12 月 19 日）

- 首页改为自适应的模板预览、图库、最近文件和搜索。已用 Mac 显卡离屏检查 480×320、1200×800 和两倍像素密度下的标记面板。打开单向导图时按整图范围居中。
- 自定义快捷键变化时重建原生菜单并同步显示。自动测试覆盖菜单数据和快捷键分派，系统是否截获组合键仍需实测。
- 桌面与导出共用关系线布局。标记、标签、编号和笔记预留空间，增加自由分支、标注引线和嵌套主题的碰撞检查。原版升级的 XML 副本也参与了抽检。
- 已在 Mac 跑通完整门禁和显卡截图测试，并通过 Windows 目标的 cargo check。样本详情及复现命令见[文件往返验收](interop-desktop.md)。

## 已做（在 Linux 上验证过）

- 所有「正式」命令都有桌面入口。测试 `v1_every_stable_command_has_a_desktop_entry`（`crates/session/tests/it/v1_release.rs`）守住，新增正式命令时必须同时加入口。
- 菜单、工具栏、右键菜单、快捷键共用 `crates/desktop/src/menu.rs` 里的 `App::menus()`；macOS 原生菜单由 `native_menu.rs` 从同一份数据生成。
- 默认快捷键和原版一致：联系 ⇧⌘R、笔记 ⇧⌘N、标签 ⇧⌘L、本地图片 ⇧⌘I、待办 ⌥⌘T、创建专区 ⌥⌘Z、优先级 ⌘1–7、显示到第 N 级 ⌥⌘1–9、快速样式 ⇧⌥1/2/3/0、移到最前/最后 ⌥⌘↑/↓、关闭所有窗口 ⇧⌘W。大纲视图里 Tab 缩进、⇧Tab 减少缩进。
- 自定义快捷键（`pref.shortcuts`）生效，被改掉的默认键不再执行。
- 命令表单（`command_ui.rs`）：任务日期按「年-月-日」填写；下拉候选从文档里取（模板、颜色主题、外框、标记等）；查询类命令弹出结果窗口。
- 本地主页（`home.rs`）：新建、图库、最近三栏。不带文件启动时先显示它。
- 标记面板改成图标网格。97 个内置标记的图形是原创的，在 `crates/layout/src/marker_set.rs`。
- 画布上画出标注引线，画法和导出一致。
- 右键菜单按原版分组：插入、标记、编号、快速样式、结构、排列。
- 测试：`crates/desktop/tests/it/entries.rs`、`entries_bc.rs`。

## 没做完或只是模拟实现

- 写作工具（`edit.writingTools`）只按本地规则改写，不是 AI 改写。拼写检查在 Linux 上没有词典；听写输入没有接系统服务。
- 嵌入网页、网页视频要联网才能抓到内容。
- 选中、缩放、平移这类只在窗口里的交互还没登记成命令。
- 和原版对照的实测是 0 项：[验收表](acceptance.md) 里 Mac、Windows 两列都是「待测」。

## 需要在 Mac 真机上确认

- 原生菜单里 ⌥⌘数字、⇧⌥数字这类快捷键显示是否正确，菜单文字切换时会不会更新。
- ⌥⌘↑/↓ 会不会被系统先拦截。
- 在内建 Retina 屏上核对 97 个图标和主页在系统缩放、不同外观下的实际观感。

## 在 Linux 上跑检查

rfd 在 Linux 上需要在命令行加 `--features rfd/xdg-portal`（不要改 Cargo.toml）：

    cargo test -p mm-desktop --features rfd/xdg-portal
    cargo clippy -p mm-desktop --all-targets --target aarch64-apple-darwin -- -D warnings
