//! 安装包里的 `mm` 是指向桌面程序的链接：用这个名字启动就是完整的命令行工具。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// 按安装包的样子摆一个目录：`program` 是桌面程序，`mm` 是指向它的相对链接。
struct Package(PathBuf);

impl Package {
    fn new(name: &str, program: &str, mm: &str, target: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ramo-link-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for path in [program, mm] {
            std::fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        let built = env!("CARGO_BIN_EXE_Ramo");
        // 硬链接省去复制几百 MB；跨磁盘时再复制。
        if std::fs::hard_link(built, dir.join(program)).is_err() {
            std::fs::copy(built, dir.join(program)).unwrap();
        }
        std::os::unix::fs::symlink(target, dir.join(mm)).unwrap();
        Self(dir)
    }

    fn mac(name: &str) -> Self {
        Self::new(name, "MacOS/Ramo", "MacOS/mm", "Ramo")
    }

    fn linux(name: &str) -> Self {
        Self::new(name, "usr/bin/ramo", "usr/lib/ramo/mm", "../../bin/ramo")
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mm(path: &Path, args: &[&str]) -> Output {
    Command::new(path)
        .args(args)
        // 没有屏幕也要能用。
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap()
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_mm_link_is_the_command_line_tool_with_its_exit_codes() {
    let package = Package::mac("codes");
    let link = package.0.join("MacOS/mm");
    let version = mm(&link, &["--version"]);
    assert_eq!(
        text(&version).trim(),
        format!("mm {}", mm_session::display_version())
    );
    assert!(version.status.success());
    // 不带参数是看用法，不是开窗口。
    assert!(text(&mm(&link, &[])).contains("mm run"));
    assert_eq!(mm(&link, &["没有这个命令"]).status.code(), Some(2));

    let file = package.0.join("新图.xmind");
    let file = file.to_str().unwrap();
    let made = mm(&link, &["run", "-c", "doc.stats", "--out", file]);
    assert!(made.status.success(), "{made:?}");
    assert!(mm(&link, &["roundtrip", file]).status.success());
}

/// 写进 AI 助手配置的必须是 `mm` 的路径。写成桌面程序的话，`mcp` 只会去连窗口，
/// 不能直接读写文件。
#[test]
fn agent_setup_records_the_link_not_the_desktop_program() {
    let mac = Package::mac("setup-mac");
    let linux = Package::linux("setup-linux");
    for (package, link) in [(&mac, "MacOS/mm"), (&linux, "usr/lib/ramo/mm")] {
        let link = package.0.join(link);
        // 用户自己在 PATH 里放的链接，也要追到安装包里的那一个。
        let own = package.0.join("own/mm");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&link, &own).unwrap();
        for called in [&link, &own] {
            let out = mm(called, &["agent", "setup", "cursor"]);
            let config: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            let command = &config["mcpServers"]["mindmap"]["command"];
            assert_eq!(command.as_str(), link.to_str(), "{config}");
        }
    }
}

/// `mm mcp` 不开窗口就能读写文件；`Ramo mcp` 仍是连窗口的那一种。
#[test]
fn mcp_through_the_link_works_without_a_window() {
    let package = Package::linux("mcp");
    let mut child = Command::new(package.0.join("usr/lib/ramo/mm"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "mindmap_run", "arguments": {"commands": [{"id": "doc.stats"}]}}});
    writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
    let out = child.wait_with_output().unwrap();
    let reply: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(reply["result"]["isError"] != true, "{reply}");
    assert!(reply.to_string().contains("rootTopic"), "{reply}");
}
