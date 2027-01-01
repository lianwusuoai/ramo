<div align="center">
  <img src="crates/desktop/assets/icon-128.png" alt="" width="96">
  <h1>千枝 · Ramo</h1>
  <h3>免费的思维导图软件，直接打开和编辑你的 .xmind 文件</h3>
  <p>不用登录 · 不用联网 · 导出不加水印 · 代码开源</p>
  <p>
    <a href="https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-macos-universal.dmg"><strong>下载 Mac 版</strong></a>　·　<a href="https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-windows-x64-setup.exe"><strong>下载 Windows 版</strong></a>　·　<a href="https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-linux-amd64.deb"><strong>下载 Linux 版</strong></a>
  </p>
  <p><strong>简体中文</strong>　·　<a href="README.md">English</a></p>
</div>

<p align="center"><a href="docs/examples/stargazing-zh.xmind"><img src="docs/examples/stargazing-zh.svg" alt="用千枝画的观星计划：中心是「周末看星星」，向两侧分出看什么、带什么、去哪儿、几点出发"></a></p>

<p align="center">这张图由千枝导出，<a href="docs/examples/stargazing-zh.xmind">下载原文件</a>可以接着改</p>

## [千枝 0.20.2](docs/release-notes-0.20.2.md) 新功能

- **Windows / Linux 菜单优化与检查更新入口直达。** 将「检查更新…」与「关于千枝 · Ramo」移至「帮助」菜单并在「更新说明」窗口中提供更新入口，同时让窗口内长菜单支持垂直滚动，小窗口或高缩放下底部不再被裁切。
- **应用内检查更新与在线升级。** 在应用菜单、「帮助」或「关于千枝」里点击「检查更新…」，即可查看更新内容并一键在线升级，下载后自动核对 `SHA256SUMS.txt` 并保护未保存导图；遇到 GitHub API 限流时自动回退到官方发布页备用源。
- **完善桌面标签栏。** 默认显示标签栏，带「+」「×」按钮、未保存圆点提示、右键批量关闭和新标签模板首页。
- **修复桌面端超链接打开。** 点击主题里的网页链接可直接调用系统默认浏览器打开。
- **优化 AI 审阅弹窗。** 长标题自动换行、小窗口支持滚动，操作按钮不再溢出遮挡。

Mac 安装包现在也自带命令行工具 `mm`。

## 能做什么

- **接着用以前的导图**：打开 `.xmind` 文件就能改，存回去还是 `.xmind`。
- **画导图**：拖动整条分支，加图片、笔记、标记、任务、概要和关系线。
- **换种方式看**：同一份内容可以切成大纲、逻辑图、时间轴、鱼骨图、组织结构图等。
- **导出分享**：PNG、SVG、PDF、Markdown，免费，不加水印。
- **改错能找回**：可以撤销，也会保留最近几次保存的版本。
- **让 AI 帮你改**：可以接上支持 MCP 的 AI 助手，改动直接显示在窗口里，可以审阅和撤回。

## 下载和打开

| 你的电脑 | 下载 | 第一次打开 |
| --- | --- | --- |
| Mac（macOS 12 及以上） | [DMG 安装包](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-macos-universal.dmg) | 也可下载 [ZIP](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-macos-universal.zip)。拖进「应用程序」。系统拦下时，到「系统设置 → 隐私与安全性」点「仍要打开」。[详细步骤](docs/install-unsigned.md) |
| Windows（64 位） | [安装程序](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-windows-x64-setup.exe) | 双击安装。出现蓝色提示时，点「更多信息 → 仍要运行」。也有[免安装版](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-windows-x64.exe) |
| Linux（64 位） | [DEB](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-linux-amd64.deb) · [tar.gz](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-linux-amd64.tar.gz) | Debian、Ubuntu 装 DEB，其他系统解压压缩包 |

系统会提醒，是因为千枝还没有购买开发者签名证书。请只从本项目的[发布页](https://github.com/wang5333/ramo/releases/tag/0.20.2)下载，介意的话可以先用[校验表](https://github.com/wang5333/ramo/releases/download/0.20.2/SHA256SUMS.txt)核对。Mac 安装包里也带了 Intel 版本，但还没有在 Intel Mac 上试过。

界面会跟随系统语言，也可以在首页切换，共支持 15 种。

从 0.17 起，千枝每天最多自动检查一次新版本，只访问本项目的 GitHub 发布页，不带导图内容（可在「偏好设置」里关掉）。从 0.20 起，发现新版本后可主动点击「立即在线升级」，软件会自动下载官方安装包并用 `SHA256SUMS.txt` 校验后再替换重启，未点击前绝不自动下载。

## 用之前要知道

- **先用副本试**，重要文件另外留一份备份。千枝还在快速更新。
- **画面和 Xmind 不完全一样。** 字体、自由摆放的主题、复杂连线和内嵌表格可能有差异。
- **很早的 Xmind 文件只能看，不能改**（XMind 8 及更早版本保存的）。
- **Mac 上测得最多**，Windows 和 Linux 版主要靠自动测试，0.19 的不少新功能也是。

用 Xmind 27 和千枝来回编辑过 15 份文件，内容都能接上，见[测试记录](docs/interop-desktop.md)。

## 千枝还是 Xmind

| 你更在意 | 建议 |
| --- | --- |
| 免费、离线、文件留在自己电脑上 | 千枝 |
| 免费导出不带水印的图 | 千枝，Xmind 把[去水印放在付费方案](https://xmind.com/pricing)里 |
| 打开文件快 | 千枝，实测 0.31 秒看到导图，Xmind 为 2.56 秒 |
| 多人同时编辑、云同步、手机上用 | Xmind，千枝没有这些功能 |
| 严格保持原来的排版 | Xmind |

<details>
<summary>打开速度是怎么测的</summary>

同一台 M1 Pro Mac，7 份公开文件，每份测一次，取中位数。两个软件都已启动，千枝在已有窗口里打开，Xmind 27.01.05089 新开窗口。计时到首次看到导图为止，含窗口准备和截图采样的时间，不代表图片全部载入。数据采集于 0.16 发布前。[样本与方法](https://github.com/wang5333/ramo/issues/1)

</details>

## 进阶用法

<details>
<summary><strong>接入 AI 助手</strong></summary>

想让助手改正在打开的导图，不需要命令行工具。打开千枝，点「帮助 → 接入 AI 助手…」，选你用的助手。接进去的是千枝桌面程序自己（相当于 `Ramo mcp --attach`），0.18 也能这样用。Mac 上请先把千枝拖进「应用程序」再接入。

想让助手不开窗口、直接处理文件，用下面的命令行工具 `mm`。MCP 配置里的 `command` 填 `mm` 的完整路径：

```json
{
  "mcpServers": {
    "mindmap": { "command": "/Applications/Ramo.app/Contents/MacOS/mm", "args": ["mcp"] }
  }
}
```

这是 Mac 的写法，其他系统换成下一节表里的路径（JSON 里 Windows 路径的 `\` 要写成 `\\`，`%LOCALAPPDATA%` 要换成实际目录）。`["mcp"]` 直接处理文件，`["mcp", "--attach"]` 控制打开的窗口。

可在「编辑 → AI 协作」限定助手能改的分支，并逐条审阅新增和改名建议。这些限制只对连到窗口的助手有效。参见[0.18 使用说明](docs/review-0.18.md)和[任务与阅读工具](docs/workspace.md)。

建议先让助手列出打算怎么改，确认后再动手。导图内容会交给你选用的助手处理，请先了解它的隐私规则。[接入指南](docs/agents.md)

</details>

<details>
<summary><strong>命令行工具 mm</strong></summary>

装好千枝后 `mm` 就在下面的位置，不用自己编译。

| 你装的是 | `mm` 在哪 |
| --- | --- |
| Mac（从 0.19 起） | `/Applications/Ramo.app/Contents/MacOS/mm` |
| Windows 安装版 | 默认是 `%LOCALAPPDATA%\Programs\Ramo\mm.exe` |
| Linux DEB | `/usr/lib/ramo/mm` |
| Linux tar.gz | 解压目录里的 `ramo/usr/lib/ramo/mm` |

Mac 和 Linux 上的 `mm` 是指向千枝主程序的链接，不另占空间。自己再建链接时，名字也要叫 `mm`，换成别的名字会打开窗口。

**0.18 的 Mac 安装包里没有 `mm`。** Windows 免安装版也不带。

在终端里直接用（把 `我的导图.xmind` 换成你的文件）：

```bash
# Mac
/Applications/Ramo.app/Contents/MacOS/mm outline 我的导图.xmind
# Linux（DEB）
/usr/lib/ramo/mm outline 我的导图.xmind
```

```powershell
# Windows（PowerShell）
& "$env:LOCALAPPDATA\Programs\Ramo\mm.exe" outline 我的导图.xmind
```

嫌路径长，可以加进 PATH，以后直接敲 `mm`（可选）：

- Mac：`sudo mkdir -p /usr/local/bin && sudo ln -s /Applications/Ramo.app/Contents/MacOS/mm /usr/local/bin/mm`
- Linux：`mkdir -p ~/.local/bin && ln -s /usr/lib/ramo/mm ~/.local/bin/mm`（`~/.local/bin` 要在 PATH 里，没有的话重新登录或自己添加）
- Windows：在「编辑账户的环境变量」里给 `Path` 添一项 `%LOCALAPPDATA%\Programs\Ramo`，再重开终端

Mac 终端里运行 `mm` 被系统拦下时，执行 `xattr -dr com.apple.quarantine /Applications/Ramo.app`。

`outline` 打印大纲，`render 我的导图.xmind 图.svg` 导出图片，`mm --help` 查看全部用法。

</details>

<details>
<summary><strong>从源码运行</strong></summary>

安装包已经带了程序和 `mm`（Windows 免安装版除外），想改代码或试最新版本才需要自己编译。先安装 [Rustup](https://rustup.rs/) 和系统的编译工具，首次构建需要联网。

```bash
git clone https://github.com/wang5333/ramo.git
cd ramo
cargo run --release -p mm-desktop -- docs/examples/stargazing-zh.xmind
```

在 Mac 上运行 `cargo xtask bundle` 可以打包成 `Ramo.app`，里面带着 `mm`。只想编译命令行工具时运行 `cargo build --release -p mm-cli`，得到 `target/release/mm`。

</details>

## 反馈和参与

遇到问题或想要新功能，[在这里告诉我们](https://github.com/wang5333/ramo/issues/new)。报告画面问题时，请写明版本、系统和操作步骤，附件先去掉隐私内容。界面译文有不通顺的地方，也欢迎指出。

想改代码，请先看[工程约定](AGENTS.md)和[架构说明](docs/architecture.md)，提交前运行 `cargo xtask gate`。完整进度见[功能清单](docs/parity-checklist.md)。

千枝认可并分享于 [LINUX DO](https://linux.do/) 社区，欢迎各位佬友试用与反馈。

---

千枝是独立的开源项目，与 Xmind 无隶属关系。代码可按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可使用。
