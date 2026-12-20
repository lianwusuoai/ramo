# Ramo · 千枝 0.1.0-beta.5

## Beta 5 · Public preview

Ramo now restores the saved positions of floating notes near the central topic and handles branch direction more accurately on imported Xmind maps. The status bar shows visible and total topics. Reopen a map in the same window to resume your view. Large images load in the background and may sharpen after zooming in.

Download the DMG or ZIP for Apple silicon Macs, or the portable EXE for Windows x64. Compare your file with the SHA-256 list on the [release page](https://github.com/wang5333/ramo/releases/tag/v0.1.0-beta.5). Drag Ramo.app to Applications from the mounted DMG or extracted ZIP. The Mac app has an ad hoc signature and no Apple notarization. The Windows app is unsigned. Your system may block launch.

Start with a copy. Modern JSON maps are editable. Older XML maps are read-only. Check complex layouts in Xmind, especially embedded tables, which may appear as branches.

## Beta 5 · 公开预览版

- 修复部分导图中自由主题远离中心、主分支左右换侧的问题。右向图打开时给右侧分支留出更多空间。
- 同时显示可见主题数和总数。遇到内嵌表格按分支显示时，可从提示定位到对应位置。
- 同一窗口内重新打开文件时，按画布恢复缩放与位置。大图在后台加载，放大后可能需要稍等片刻才变清晰。

首次使用请编辑副本，重要文件请保留独立备份。

## Beta 4 更新

- 在大型导图上修改普通标题、增删子主题、移动分支和撤销时，复用已量好的文字尺寸。标题变宽时，符合条件的水平导图只更新横向位置和连线。复杂结构仍会完整排版。Mac 保持垂直同步，允许提前提交下一帧。高负载下仍可能卡顿。
- 修正左侧概要的子分支方向、无对应范围的概要与标注子树遮挡。内嵌表格暂按父级结构展开，保留文件里的结构设置。自动联系线可绕过交错障碍，显式横纵控制点保持不变。密集区域仍可能穿线。
- 「本机保存历史」新增画布变化、同一父主题下普通子主题重排和资源内容比较。每版资源解压总量超过 64 MiB 时显示未比较。
- 修正审阅记录写入失败后仍改变接受或撤回状态的问题。自由主题对齐按窗口里避让后的实际位置计算。

## Beta 3 更新

- 大图只绘制视口附近的主题和连线。自动联系线会尝试绕开文字和已有联系线。思维导图的「画布格式 → 一键美化」可以平衡两侧分支并应用配色，支持一步撤销。
- 「文件 → 本机保存历史」支持比较主题和恢复为新副本。按路径滚动保留最多 10 份不超过 32 MiB 的普通原包。加密不会清除加密前留存的版本。
- 按 ⌥⌘R 审阅 Agent 改动。可保留或撤回最近的修改，其他主题上互不影响的简单改名也可单独撤回。涉及后续结构修改、富文本或同主题改动时会阻止单独撤回。
- 支持拖动调整格式栏宽度。启动时读取 Mac 的「减少动态效果」，平移与捏合在收到输入的当帧更新画布。

## Beta 2 修复

修复部分原版文件的内嵌 SVG 在导图上显示为空框的问题。画布和图片预览现在可显示简单的静态 SVG，保存时保留原始资源。预览限 2 MiB，最长边 1,024 像素，不支持外部引用、嵌套图片、滤镜或脚本。

## 本轮其他更新

- 优化复杂导图的主题间距、连线和关系标题，改进首页、模板、原生菜单与快捷键。支持多画布、分支拖拽、撤销重做、大纲编辑和中文标题。
- 修复浅色模式下大纲背景过暗，以及深色主题的白字在标题输入框里看不清的问题。
- 保存前检查磁盘文件变化，拦截未经确认的覆盖。普通导图可在异常退出后恢复为未命名副本，检查内容后再另存。
- 图片和附件可随文件保存。支持 PNG、PDF、Markdown 等常用导出。可选的命令行工具 mm 支持 MCP 和本机窗口连接。
- 桌面端隐藏尚未接通的听写、拼写检查、写作工具，以及云同步、分享、协作、账号和自动更新入口。

## 安装与校验

Windows x64 请下载免安装 EXE，用 PowerShell 的 `Get-FileHash .\Ramo-0.1.0-beta.5-windows-x64.exe -Algorithm SHA256` 核对校验表。程序未签名，系统可能提示风险。

Mac 包适用于 Apple 芯片，声明最低 macOS 12。本轮使用 macOS 27.2.1，未验证所有旧系统。

1. 将下载文件和 SHA256SUMS.txt 放在同一个目录。用终端执行 `shasum -a 256 Ramo-0.1.0-beta.5-macos-arm64.dmg`，与校验表对应行核对。如果下载了所有文件，可以执行 `shasum -a 256 -c SHA256SUMS.txt`。
2. 打开 DMG，把 Ramo.app 拖到「应用程序」。也可以解压 ZIP 安装。两种方式任选其一。命令行工具需从源码单独构建。
3. 首次打开导图可选「打开方式 → Ramo」。安装不会主动更改 .xmind 默认关联。

应用使用本地临时签名，未使用 Developer ID 签名，也未经 Apple 公证。macOS 可能阻止打开。来源或校验有疑问时请停止安装。

## 文件兼容边界

- 现代 JSON 格式可编辑。原版 Xmind 27 的双向测试覆盖 15 份现代样本，尚未逐版本、逐样式验证。复杂排版、字体、图例和部分对象的显示可能有差异。
- 纯 XML 旧格式只读，可原样另存。某份旧版样本由原版 Xmind 升级时少了 3 个主题，建议只升级副本。未解锁的加密包仅验证原样另存。
- 普通导图有修改时约两秒后尝试写入本地恢复副本。刚完成的操作、输入法正在组合的文字、尚未确认的编辑或磁盘已满时的改动可能无法恢复。受保护文档不写明文草稿。请正常保存。
- 不提供云服务、协作、独立甘特窗口、嵌入网页或影音播放。命令行和 MCP 中标为 experimental 的命令仍需验证，fieldOnly 只写入字段，本应用可能不显示效果。

Ramo 采用 MIT 或 Apache-2.0 双许可。免登录，本地编辑无需联网。
