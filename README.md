<div align="center">
  <img src="crates/desktop/assets/icon-128.png" alt="" width="92">
  <h1>Ramo · 千枝</h1>
  <p><strong>Open an existing .xmind file and keep mapping, offline.</strong></p>
  <p>Free and open source · 15 interface languages · Built in Rust</p>
  <p><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>
  <p><a href="https://github.com/wang5333/ramo/releases/tag/0.16"><strong>Download 0.16</strong></a> · <a href="#choose-your-language">Languages</a> · <a href="#ramo-vs-xmind">Ramo vs. Xmind</a> · <a href="#get-started">Get started</a> · <a href="#file-compatibility">File compatibility</a> · <a href="#cli-and-ai-assistants">CLI and AI assistants</a> · <a href="https://github.com/wang5333/ramo/issues">Report an issue</a></p>
</div>

[![An evening of stargazing planned in Ramo, with branches for the schedule, location, targets and gear](docs/examples/stargazing-en.svg)](docs/examples/stargazing-en.xmind)

<p align="center"><a href="docs/examples/stargazing-en.xmind">Open the editable example</a> · Exported from the same file with the Ramo CLI</p>

## Ramo vs. Xmind

If you keep your maps on disk, Ramo lets you edit them offline without an account, share clean exports for free and automate repetitive changes. Its [source code](LICENSE-MIT) is open for inspection and modification.

| When you want to… | Ramo | Xmind |
| --- | --- | --- |
| Look up a note | **0.31 s** median to first visible map in our test | **2.56 s** in the same test |
| Share a diagram | Export PNG, SVG and PDF for free without a Ramo watermark | [Xmind lists watermark removal under Pro](https://xmind.com/pricing) |
| Automate edits | Run the local `mm` CLI on files or attach an MCP client to the open window | [Xmind’s hosted MCP](https://xmind.com/integrations/mcp) connects to your workspace via OAuth |
| Review a complex map with a team | Exchange local files. Some embedded tables appear as branches | Prefer Xmind for [live collaboration](https://xmind.com/pricing) and checking the original layout |

[How we timed opening](https://github.com/wang5333/ramo/issues/1) · Seven public files at 100% zoom on one M1 Pro Mac, one run per file, both apps already open. Ramo [`c428d8d`](https://github.com/wang5333/ramo/commit/c428d8dac163142716f0c5d86fff2b4420c25aa9) (originally `f420850`) reused a window and Xmind 27.01.05089 opened a new one. Timing includes window setup and screenshot sampling. It measures when the map first appeared, before we tested editing or checked whether all images had loaded. This benchmark predates 0.16.

## Get started

Ramo reads and writes modern `.xmind` files directly. Edit without an account or a network connection. Drag a branch on the canvas, reorganize it in the outline, then share a PDF, image or Markdown document.

**Before you start** — Most testing takes place on Apple silicon Macs. The Windows build has passed automated checks but has had less hands-on testing. Start with a copy of your map and keep an independent backup of important files.

**[Download 0.16](https://github.com/wang5333/ramo/releases/tag/0.16)** · Apple silicon Mac [DMG](https://github.com/wang5333/ramo/releases/download/0.16/Ramo-0.16-macos-arm64.dmg) or [ZIP](https://github.com/wang5333/ramo/releases/download/0.16/Ramo-0.16-macos-arm64.zip) · Windows x64 [portable EXE](https://github.com/wang5333/ramo/releases/download/0.16/Ramo-0.16-windows-x64.exe) · [SHA-256](https://github.com/wang5333/ramo/releases/download/0.16/SHA256SUMS.txt)

The Mac app has an ad hoc signature and no Apple notarization, so macOS blocks it the first time: [how to allow it](docs/install-unsigned.md) (Chinese). The Windows app is unsigned. Verify your download before opening. The optional `mm` CLI is built separately below.

- **Build from source** — Install [Rustup](https://rustup.rs/) and your platform’s build tools. The repository pins the Rust toolchain. The first build needs internet access to download dependencies.

```bash
git clone https://github.com/wang5333/ramo.git
cd ramo
cargo run --release -p mm-desktop -- docs/examples/stargazing-en.xmind
```

On macOS, run `cargo xtask bundle` to create `target/release/macos/Ramo.app`.

## Choose your language

Ramo 0.16 follows your system language on first launch and uses English if it can’t find a match. Pick **Interface Language** on the home screen or in **Preferences** (**Ramo** on macOS, **File** on Windows). The change takes effect immediately and is remembered next time. New sheets and topics use the selected language for their default names. Your existing maps keep their original text.

**15 interface languages** · English · 简体中文 · 繁體中文 · 日本語 · 한국어 · Deutsch · Français · Español · Português · Русский · Italiano · Nederlands · ไทย · Tiếng Việt · Bahasa Indonesia

Some template content, shortcut descriptions and error messages still appear in Chinese. Some translations are machine-assisted. To [suggest a correction](https://github.com/wang5333/ramo/issues/new), include the language, where you saw the text and your suggested wording.

## Try it with your own map

| Task | What to try |
| --- | --- |
| Review study notes | Collapse finished sections, search for a keyword and switch sheets to compare chapters. |
| Plan a project | Reorder topics in the outline. Add tasks, images, summaries and relationships on the canvas. |
| Share your work | Save a new `.xmind` file for a collaborator to edit, or export a PDF or PNG for readers. |
| Process several maps | Print outlines, check files or render SVGs with `mm`. An MCP client can also work in the open window. |

### File compatibility

Modern JSON-based maps are editable. The project tested [round-trip editing on 15 modern files](docs/interop-desktop.md) with Xmind 27.01.05089. Fonts, floating topics, complex connectors and embedded tables can look different. Legacy XML-only files can only be saved as unchanged copies. See the [release notes](docs/release-notes-v1.md) and the [layout comparison in Chinese](https://github.com/wang5333/ramo/issues/1).

### CLI and AI assistants

```bash
cargo build --release -p mm-cli
./target/release/mm outline docs/examples/stargazing-en.xmind
./target/release/mm render docs/examples/stargazing-en.xmind plan.svg
```

Use `mm mcp` for headless editing or `mm mcp --attach` to connect your assistant to a running Ramo window. The assistant uses the same commands as the desktop editor. Ask it to propose changes before applying them. Check how your client handles map contents before connecting it to private files. [MCP setup and review guide (Chinese)](docs/agents.md)

## Contribute

Run `cargo xtask gate` before committing. For layout bugs, include the app version, operating system, zoom level and steps to reproduce. Remove private content from any sample files.

Project documentation is primarily in Chinese. Explore the [contributor guide](AGENTS.md), [architecture](docs/architecture.md), [feature checklist](docs/parity-checklist.md), [behavior comparisons](docs/conformance.md) and [test corpus](corpus/README.md).

## Community

Ramo acknowledges and is shared with the [LINUX DO](https://linux.do/) community.

Ramo is an independent open-source project unaffiliated with Xmind. The code is available under either the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) license.
