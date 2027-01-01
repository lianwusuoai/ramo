<div align="center">
  <img src="crates/desktop/assets/icon-128.png" alt="" width="96">
  <h1>Ramo · 千枝</h1>
  <h3>A free mind mapping app that opens and edits your .xmind files</h3>
  <p>No account · Works offline · No watermark · Open source</p>
  <p>
    <a href="https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-macos-universal.dmg"><strong>Download for Mac</strong></a> · <a href="https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-windows-x64-setup.exe"><strong>Download for Windows</strong></a> · <a href="https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-linux-amd64.deb"><strong>Download for Linux</strong></a>
  </p>
  <p><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>
</div>

<p align="center"><a href="docs/examples/stargazing-en.xmind"><img src="docs/examples/stargazing-en.svg" alt="A stargazing plan made in Ramo, with branches for the schedule, location, targets and gear"></a></p>

<p align="center">Exported from Ramo. <a href="docs/examples/stargazing-en.xmind">Get the original file</a> and keep editing.</p>

## New in [Ramo 0.20.2](docs/release-notes-0.20.2.md)

- **Easy-to-find update check and scrollable menus.** Moved **Check for Updates…** and **About Ramo** into the **Help** menu on Windows and Linux (and added a **Check for Updates…** button to **What’s New**), while keeping tall in-window menus scrollable on smaller screens and higher DPI scaling.
- **Resilient in-app online upgrade.** Upgrade in-app with automatic `SHA256SUMS.txt` verification, unsaved-map protection, and automatic fallback to the official Releases page when the GitHub API is rate-limited.
- **Complete desktop tab bar.** Always-visible tab bar with `+` and `×` buttons, right-click bulk close, unsaved dot markers, and template home for new tabs.
- **Reliable web link opening.** Clicking web links in desktop maps now opens the system default browser properly.
- **Cleaner AI Agent review dialog.** Long titles wrap cleanly and action buttons stay accessible in narrow windows.

The Mac app now includes [the `mm` command-line tool](#advanced-use).

## What you can do

- **Keep using your old maps.** Open an `.xmind` file, edit it and save it as `.xmind`.
- **Build a map.** Drag whole branches and add images, notes, markers, tasks, summaries and relationships.
- **See it another way.** Switch the same content to an outline, logic chart, timeline, fishbone or org chart.
- **Export and share.** Save PNG, SVG, PDF or Markdown for free, without a watermark.
- **Recover from mistakes.** Undo changes or go back to one of your recent saves.
- **Let an AI assistant help.** Connect any MCP client, watch its edits appear in the window, then review or revert them.

## Download and open

| Your computer | Download | First launch |
| --- | --- | --- |
| Mac (macOS 12 or later) | [DMG](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-macos-universal.dmg) | [ZIP](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-macos-universal.zip) also available. Drag Ramo to Applications. If macOS blocks it, go to **System Settings → Privacy & Security** and choose **Open Anyway**. |
| Windows (64-bit) | [Installer](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-windows-x64-setup.exe) | Run the installer. If a blue warning appears, choose **More info → Run anyway**. [Portable EXE](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-windows-x64.exe) also available. |
| Linux (64-bit) | [DEB](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-linux-amd64.deb) · [tar.gz](https://github.com/wang5333/ramo/releases/download/0.20.2/Ramo-0.20.2-linux-amd64.tar.gz) | Install the DEB on Debian or Ubuntu. On other systems, unpack the archive. |

You see these warnings because Ramo doesn’t have a paid developer certificate yet. Download it only from this project’s [release page](https://github.com/wang5333/ramo/releases/tag/0.20.2). You can check your file against the [SHA-256 list](https://github.com/wang5333/ramo/releases/download/0.20.2/SHA256SUMS.txt) first. The Mac download also includes an Intel version, but we haven’t tried it on an Intel Mac.

Ramo follows your system language. You can also choose from 15 languages on the home screen. Some templates and error messages appear in English when you use a language other than English or Chinese.

Starting with 0.17, Ramo checks this project’s GitHub release page for a new version at most once a day (you can turn this off in Preferences). Starting with 0.20, you can also click **Update Now** inside the update dialog to download, verify against `SHA256SUMS.txt`, and upgrade online; it never downloads anything without your explicit click.

## Before you start

- **Try it on a copy** and keep a backup of important files. Ramo is changing quickly.
- **Maps won’t look identical to Xmind.** Fonts, floating topics, complex connectors and embedded tables can differ.
- **Very old files are view-only.** This applies to maps saved by XMind 8 or earlier.
- **Mac gets the most hands-on testing.** The Windows and Linux versions rely mainly on automated tests, as do many new features in 0.19.

We edited 15 files back and forth between Xmind 27 and Ramo, and the content carried over each time. See the [test record (Chinese)](docs/interop-desktop.md).

## Ramo or Xmind?

| What matters to you | Suggestion |
| --- | --- |
| Free, offline, with files kept on your computer | Ramo |
| Free exports without a watermark | Ramo. Xmind lists [watermark removal in a paid plan](https://xmind.com/pricing) |
| Opening files quickly | Ramo. Maps appeared in 0.31 s in our test, compared with 2.56 s in Xmind |
| Live collaboration, cloud sync or mobile | Xmind. Ramo has none of these |
| Keeping the exact original layout | Xmind |

<details>
<summary>How we measured opening speed</summary>

We opened seven public files once each on the same M1 Pro Mac and took the median. Both apps were already running. Ramo reused its window and Xmind 27.01.05089 opened a new one. Timing stops when the map first appears and includes window setup and screenshot sampling, so images may still be loading. We ran this test before releasing 0.16. [Files and method](https://github.com/wang5333/ramo/issues/1)

</details>

## Advanced use

<details>
<summary><strong>Connect an AI assistant</strong></summary>

To let an assistant edit the map you have open, you don’t need the command-line tool. In Ramo, choose **Help → Connect an AI Assistant…** and pick your assistant. It connects to the desktop app itself (the same as `Ramo mcp --attach`), and this works in 0.18 too. On a Mac, drag Ramo to Applications first.

To let an assistant work on files without a window, use the `mm` command-line tool described in the next section. Put the full path to `mm` in the `command` field of your MCP settings:

```json
{
  "mcpServers": {
    "mindmap": { "command": "/Applications/Ramo.app/Contents/MacOS/mm", "args": ["mcp"] }
  }
}
```

This is the Mac path. On other systems, use the path from the table in the next section (in JSON, write each Windows `\` as `\\`, and replace `%LOCALAPPDATA%` with the real folder). `["mcp"]` works on files and `["mcp", "--attach"]` controls the open window.

In the open window, you can restrict access to one branch and ask for suggestions you can review. These controls apply only to the attached session. The assistant will process the contents of your map, so check its privacy terms first. [Setup guide (Chinese)](docs/agents.md)

</details>

<details>
<summary><strong>The mm command-line tool</strong></summary>

`mm` comes with the installed app, so you don’t need to build it.

| What you installed | Where `mm` is |
| --- | --- |
| Mac (from 0.19) | `/Applications/Ramo.app/Contents/MacOS/mm` |
| Windows installer | By default `%LOCALAPPDATA%\Programs\Ramo\mm.exe` |
| Linux DEB | `/usr/lib/ramo/mm` |
| Linux tar.gz | `ramo/usr/lib/ramo/mm` in the unpacked folder |

On Mac and Linux, `mm` is a link to the Ramo app itself, so it takes no extra space. If you make your own link, name it `mm` too; under any other name it opens the window.

**The 0.18 Mac download does not include `mm`.** Neither does the portable Windows EXE.

Run it from a terminal (replace `map.xmind` with your file):

```bash
# Mac
/Applications/Ramo.app/Contents/MacOS/mm outline map.xmind
# Linux (DEB)
/usr/lib/ramo/mm outline map.xmind
```

```powershell
# Windows (PowerShell)
& "$env:LOCALAPPDATA\Programs\Ramo\mm.exe" outline map.xmind
```

If you’d rather just type `mm`, you can add it to your PATH (optional):

- Mac: `sudo mkdir -p /usr/local/bin && sudo ln -s /Applications/Ramo.app/Contents/MacOS/mm /usr/local/bin/mm`
- Linux: `mkdir -p ~/.local/bin && ln -s /usr/lib/ramo/mm ~/.local/bin/mm` (`~/.local/bin` must be on your PATH; if it isn’t, sign in again or add it)
- Windows: in **Edit environment variables for your account**, add `%LOCALAPPDATA%\Programs\Ramo` to `Path`, then reopen the terminal

If macOS blocks `mm` in the terminal, run `xattr -dr com.apple.quarantine /Applications/Ramo.app`.

`outline` prints the outline and `render map.xmind map.svg` exports an image. Run `mm --help` for everything else.

</details>

<details>
<summary><strong>Run from source</strong></summary>

The downloads already include the app and `mm` (except the portable Windows EXE), so you only need to build if you want to change the code or try the latest version. Install [Rustup](https://rustup.rs/) and your platform’s build tools. The first build needs an internet connection.

```bash
git clone https://github.com/wang5333/ramo.git
cd ramo
cargo run --release -p mm-desktop -- docs/examples/stargazing-en.xmind
```

On a Mac, run `cargo xtask bundle` to create `Ramo.app` with `mm` inside. To build only the command-line tool, run `cargo build --release -p mm-cli`, which produces `target/release/mm`.

</details>

## Feedback and contributing

Found a problem or missing something? [Let us know](https://github.com/wang5333/ramo/issues/new). For display problems, include your version, system and steps, and remove private content from attachments. Translation corrections are welcome too.

To work on the code, start with the [contributor guide](AGENTS.md) and [architecture](docs/architecture.md), and run `cargo xtask gate` before committing. The [feature checklist](docs/parity-checklist.md) shows full progress. These documents are in Chinese.

Ramo acknowledges and is shared with the [LINUX DO](https://linux.do/) community.

---

Ramo is an independent open-source project unaffiliated with Xmind. The code is available under either the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) license.
