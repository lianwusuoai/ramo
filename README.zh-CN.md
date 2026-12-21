<div align="center">
  <img src="crates/desktop/assets/icon-128.png" alt="" width="92">
  <h1>千枝 · Ramo</h1>
  <p><strong>把已有的 .xmind 笔记带回来，在本地接着画。</strong></p>
  <p>免费开源 · 离线编辑 · 15 种界面语言 · Rust 桌面应用</p>
  <p><a href="README.md">English</a>　·　<strong>简体中文</strong></p>
  <p><a href="https://github.com/wang5333/ramo/releases/tag/0.16"><strong>下载 0.16</strong></a>　·　<a href="#切换界面语言">切换语言</a>　·　<a href="#千枝与-xmind-对比">与 Xmind 对比</a>　·　<a href="#开始使用">开始使用</a>　·　<a href="docs/interop-desktop.md">文件兼容性</a>　·　<a href="docs/agents.md">连接 AI 助手</a>　·　<a href="https://github.com/wang5333/ramo/issues">反馈问题</a></p>
</div>

[![千枝导出的观星计划导图，从中心向两侧展开时间、目的地、观测目标和装备四个分支](docs/examples/stargazing-zh.svg)](docs/examples/stargazing-zh.xmind)

<p align="center"><a href="docs/examples/stargazing-zh.xmind">打开可编辑示例</a>　·　上图由千枝的命令行工具从同一份文件导出</p>

## 千枝与 Xmind 对比

如果你平时把导图存在电脑上，千枝可以免登录离线编辑，免费导出不带产品水印的图，还能批量处理文件。[源代码](LICENSE-MIT)公开，可以自行检查和修改。

| 日常场景 | 千枝 Ramo | Xmind |
| --- | --- | --- |
| 打开笔记查资料 | 实测首次看到导图的中位数为 **0.31 秒** | 同一组文件为 **2.56 秒** |
| 导出图片或文档 | 免费导出 PNG、SVG、PDF，不加千枝水印 | [官方方案页将去水印列在 Pro 权益中](https://xmind.com/pricing) |
| 自动整理导图 | 用本地 `mm` 批量操作文件，也可以让 MCP 客户端连接当前窗口 | [官方托管 MCP](https://xmind.com/integrations/mcp) 通过 OAuth 连接工作区 |
| 团队审阅复杂导图 | 通过本地文件交换，部分内嵌表格会展开为分支 | 需要[实时协作](https://xmind.com/pricing)或核对原始排版时，建议使用 Xmind |

[查看样本与测试方法](https://github.com/wang5333/ramo/issues/1) · 同一台 M1 Pro Mac，7 份公开文件，100% 缩放，每份测一次。应用均已启动，千枝 [`c428d8d`](https://github.com/wang5333/ramo/commit/c428d8dac163142716f0c5d86fff2b4420c25aa9)（原 `f420850`） 复用窗口，Xmind 27.01.05089 新开窗口。计时含窗口准备和截图采样等待，只反映首次看到导图的时间，不能推算可编辑或图片全部载入的时间。这组数据采集于 0.16 发布前。

## 开始使用

千枝直接读写现代 `.xmind` 文件。日常编辑无需账号或网络。你可以在画布上拖动整条分支，切到大纲整理顺序，再把结果导出为图片、PDF 或 Markdown。

**首次使用**　主要在 Apple 芯片 Mac 上验证，Windows 版以自动化测试为主。首次试用请打开副本，重要文件保留独立备份。

**[下载 0.16](https://github.com/wang5333/ramo/releases/tag/0.16)** · Apple 芯片 Mac [DMG](https://github.com/wang5333/ramo/releases/download/0.16/Ramo-0.16-macos-arm64.dmg) 或 [ZIP](https://github.com/wang5333/ramo/releases/download/0.16/Ramo-0.16-macos-arm64.zip) · Windows x64 [免安装 EXE](https://github.com/wang5333/ramo/releases/download/0.16/Ramo-0.16-windows-x64.exe) · [SHA-256 校验表](https://github.com/wang5333/ramo/releases/download/0.16/SHA256SUMS.txt)

[Mac 版](docs/install-unsigned.md)使用本机临时签名，未经 Apple 公证。Windows 版未签名。打开前请先核对校验值。可选的 `mm` 命令行工具需按下文单独构建。

## 切换界面语言

千枝 0.16 首次启动时跟随系统语言，暂不支持的语言会回退到英语。在首页选择**界面语言**，也可在 Mac 的「Ramo → 偏好设置」或 Windows 的「文件 → 偏好设置」中切换，立即生效，重启后仍会保留。新建画布和主题的默认名称会使用所选语言，已有导图的内容保持原样。

**支持 15 种语言** · 简体中文 · 繁体中文 · 英语 · 日语 · 韩语 · 德语 · 法语 · 西班牙语 · 葡萄牙语 · 俄语 · 意大利语 · 荷兰语 · 泰语 · 越南语 · 印尼语

部分模板内容、快捷键说明和错误提示仍为中文。部分译文由机器辅助生成。欢迎[提交翻译建议](https://github.com/wang5333/ramo/issues/new)，请写明所选语言、出现位置和建议用词。

## 从源码运行

先安装 [Rustup](https://rustup.rs/) 和系统编译工具。仓库已固定 Rust 工具链，首次构建需要联网下载依赖。

```bash
git clone https://github.com/wang5333/ramo.git
cd ramo
cargo run --release -p mm-desktop -- docs/examples/stargazing-zh.xmind
```

在 Mac 上执行 `cargo xtask bundle` 可生成 `target/release/macos/Ramo.app`。

## 用自己的文件试一试

| 想做什么 | 在千枝里怎么做 |
| --- | --- |
| 复习读书笔记 | 折叠读完的分支，用查找跳到关键词，切换画布对照不同章节。 |
| 整理项目计划 | 在大纲中调整层级，在画布上添加任务、图片、概要和关系线。 |
| 交给同事继续编辑 | 另存为 `.xmind`，保留可编辑的导图。只需要阅读时，可以导出 PDF 或 PNG。 |
| 批量整理资料 | 用 `mm` 打印大纲、检查文件或导出 SVG，也可以让支持 MCP 的助手操作当前窗口。 |

### 兼容范围

现代 JSON 格式支持编辑。项目已用 Xmind 27.01.05089 和千枝对 [15 份现代样本做双向编辑验证](docs/interop-desktop.md)。字体、自由主题、复杂连线和内嵌表格仍可能与原图有差异。旧版纯 XML 文件仅支持原样另存。详见[版本说明](docs/release-notes-v1.md)和[已知排版问题](https://github.com/wang5333/ramo/issues/1)。

### 命令行与 AI 助手

```bash
cargo build --release -p mm-cli
./target/release/mm outline docs/examples/stargazing-zh.xmind
./target/release/mm render docs/examples/stargazing-zh.xmind plan.svg
```

运行 `mm mcp` 可在无窗口模式处理文件，用 `mm mcp --attach` 连接已打开的千枝。助手和桌面编辑器使用同一套命令。建议先让助手列出修改计划，确认后再应用。使用外部助手前，请了解它如何处理导图内容。[接入与审阅指南](docs/agents.md)

## 参与开发

提交前运行 `cargo xtask gate`。报告排版问题时，请附上应用版本、操作系统、缩放比例和复现步骤，示例文件请先脱敏。

[工程约定](AGENTS.md) · [架构](docs/architecture.md) · [功能清单](docs/parity-checklist.md) · [原版行为对照](docs/conformance.md) · [样本库](corpus/README.md) · [早期开发记录](https://github.com/wang5333/ramo/blob/c428d8dac163142716f0c5d86fff2b4420c25aa9/README.md)

## 社区

千枝（Ramo）认可并分享于 [LINUX DO](https://linux.do/) 社区，欢迎各位佬友试用与反馈。

千枝是独立的开源项目，与 Xmind 无隶属关系。代码可按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可使用。
