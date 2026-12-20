<div align="center">
  <img src="crates/desktop/assets/icon-128.png" alt="" width="92">
  <h1>千枝 · Ramo</h1>
  <p><strong>把已有的 .xmind 笔记带回来，在本地接着画。</strong></p>
  <p>免费开源 · 离线编辑 · Rust 桌面应用 · 可选 MCP 接入</p>
  <p><strong>简体中文</strong>　·　<a href="README.en.md">English</a></p>
  <p><a href="#开始使用">开始使用</a>　·　<a href="docs/interop-desktop.md">文件兼容性</a>　·　<a href="docs/agents.md">连接 AI 助手</a>　·　<a href="https://github.com/wang5333/ramo/issues">反馈问题</a></p>
</div>

[![千枝导出的观星计划导图，从中心向两侧展开时间、目的地、观测目标和装备四个分支](docs/examples/stargazing-zh.svg)](docs/examples/stargazing-zh.xmind)

<p align="center"><a href="docs/examples/stargazing-zh.xmind">打开可编辑示例</a>　·　上图由千枝的命令行工具从同一份文件导出</p>

## 开始使用

千枝直接读写现代 `.xmind` 文件。日常编辑无需账号或网络。你可以在画布上拖动整条分支，切到大纲整理顺序，再把结果导出为图片、PDF 或 Markdown。

**目前为测试版。** 主要在 Apple 芯片 Mac 上验证，Windows 提供预览构建。首次试用请打开副本，重要文件保留独立备份。

- **试用构建**　进入 [GitHub Actions](https://github.com/wang5333/ramo/actions/workflows/ci.yml)，选择最近一次成功的运行，在 Artifacts 中下载对应系统的压缩包。需要登录 GitHub，构建保留 14 天。Mac 版未经 Apple 公证，Windows 版未签名。
- **从源码运行**　先安装 [Rustup](https://rustup.rs/) 和系统编译工具。仓库已固定 Rust 工具链，首次构建需要联网下载依赖。

```bash
git clone https://github.com/wang5333/ramo.git
cd ramo
cargo run --release -p mm-desktop -- docs/examples/stargazing-zh.xmind
```

在 Mac 上执行 `cargo xtask bundle` 可生成 `target/release/bundle/Ramo.app`。

## 用自己的文件试一试

| 想做什么 | 在千枝里怎么做 |
| --- | --- |
| 复习读书笔记 | 折叠读完的分支，用查找跳到关键词，切换画布对照不同章节。 |
| 整理项目计划 | 在大纲中调整层级，在画布上添加任务、图片、概要和关系线。 |
| 交给同事继续编辑 | 另存为 `.xmind`，保留可编辑的导图。只需要阅读时，可以导出 PDF 或 PNG。 |
| 批量整理资料 | 用 `mm` 打印大纲、检查文件或导出 SVG，也可以让支持 MCP 的助手操作当前窗口。 |

### 兼容范围

现代 JSON 格式支持编辑。项目已用 Xmind 27.01.05089 和千枝对 [15 份现代样本做双向编辑验证](docs/interop-desktop.md)。字体、自由主题、复杂连线和内嵌表格仍可能与原图有差异。旧版纯 XML 文件仅支持原样另存。详见[测试版说明](docs/release-notes-v1.md)和[已知排版问题](https://github.com/wang5333/ramo/issues/1)。

### 命令行与 AI 助手

```bash
cargo build --release -p mm-cli
./target/release/mm outline docs/examples/stargazing-zh.xmind
./target/release/mm render docs/examples/stargazing-zh.xmind plan.svg
```

运行 `mm mcp` 可在无窗口模式处理文件，用 `mm mcp --attach` 连接已打开的千枝。助手和桌面编辑器使用同一套命令。建议先让助手列出修改计划，确认后再应用。使用外部助手前，请了解它如何处理导图内容。[接入与审阅指南](docs/agents.md)

## 参与开发

提交前运行 `cargo xtask gate`。报告排版问题时，请附上应用版本、操作系统、缩放比例和复现步骤，示例文件请先脱敏。

[工程约定](AGENTS.md) · [架构](docs/architecture.md) · [功能清单](docs/parity-checklist.md) · [原版行为对照](docs/conformance.md) · [样本库](corpus/README.md) · [早期开发记录](https://github.com/wang5333/ramo/blob/f4208502e7a04cd228929844255f15a671a07eef/README.md)

千枝是独立的开源项目，与 Xmind 无隶属关系。代码可按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可使用。
