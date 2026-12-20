<div align="center">
  <img src="crates/desktop/assets/icon-128.png" alt="" width="92">
  <h1>Ramo · 千枝</h1>
  <p><strong>Open an existing .xmind file and keep mapping, offline.</strong></p>
  <p>Free and open source · Built in Rust · Optional MCP support</p>
  <p><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>
  <p><a href="#get-started">Get started</a> · <a href="#file-compatibility">File compatibility</a> · <a href="#cli-and-ai-assistants">CLI and AI assistants</a> · <a href="https://github.com/wang5333/ramo/issues">Report an issue</a></p>
</div>

[![An evening of stargazing planned in Ramo, with branches for the schedule, location, targets and gear](docs/examples/stargazing-en.svg)](docs/examples/stargazing-en.xmind)

<p align="center"><a href="docs/examples/stargazing-en.xmind">Open the editable example</a> · Exported from the same file with the Ramo CLI</p>

## Get started

Ramo reads and writes modern `.xmind` files directly. Edit without an account or a network connection. Drag a branch on the canvas, reorganize it in the outline, then share a PDF, image or Markdown document.

**Ramo is in beta.** Most testing takes place on Apple silicon Macs. Windows builds are available for preview. Start with a copy of your map and keep an independent backup of important files.

- **Try a build** — Open [GitHub Actions](https://github.com/wang5333/ramo/actions/workflows/ci.yml), choose a recent successful run and download the artifact for your operating system. Downloads require a GitHub account and expire after 14 days. The macOS app is not notarized. The Windows build is unsigned.
- **Build from source** — Install [Rustup](https://rustup.rs/) and your platform’s build tools. The repository pins the Rust toolchain. The first build needs internet access to download dependencies.

```bash
git clone https://github.com/wang5333/ramo.git
cd ramo
cargo run --release -p mm-desktop -- docs/examples/stargazing-en.xmind
```

On macOS, run `cargo xtask bundle` to create `target/release/bundle/Ramo.app`.

## Try it with your own map

| Task | What to try |
| --- | --- |
| Review study notes | Collapse finished sections, search for a keyword and switch sheets to compare chapters. |
| Plan a project | Reorder topics in the outline. Add tasks, images, summaries and relationships on the canvas. |
| Share your work | Save a new `.xmind` file for a collaborator to edit, or export a PDF or PNG for readers. |
| Process several maps | Print outlines, check files or render SVGs with `mm`. An MCP client can also work in the open window. |

### File compatibility

Modern JSON-based maps are editable. The project tested [round-trip editing on 15 modern files](docs/interop-desktop.md) with Xmind 27.01.05089. Fonts, floating topics, complex connectors and embedded tables can look different. Legacy XML-only files can only be saved as unchanged copies. See the [beta notes](docs/release-notes-v1.md) and [layout comparison](https://github.com/wang5333/ramo/issues/1) in Chinese.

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

Ramo is an independent open-source project unaffiliated with Xmind. The code is available under either the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) license.
