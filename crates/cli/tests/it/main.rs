#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_session::Session;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mm-cli-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(session: &mut Session, id: &str, args: Value) -> Value {
    let Value::Object(map) = args else {
        panic!("参数必须是 JSON 对象")
    };
    session
        .run(id, &map)
        .unwrap_or_else(|e| panic!("{id} 失败：{e}"))
}

fn write_document(path: &str, title: &str, child: &str) {
    let mut s = Session::blank_seeded(1);
    let root = run(&mut s, "doc.stats", json!({}))["sheets"][0]["rootTopic"]
        .as_str()
        .unwrap()
        .to_string();
    run(
        &mut s,
        "topic.setTitle",
        json!({"topic": root, "title": title}),
    );
    if !child.is_empty() {
        run(
            &mut s,
            "topic.addChild",
            json!({"parent": root, "title": child}),
        );
    }
    run(&mut s, "file.saveAs", json!({"path": path}));
}

fn mm(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mm"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn run_save_writes_every_dirty_tab() {
    let dir = TempDir::new("save-tabs");
    let a = dir.path("a.xmind");
    let b = dir.path("b.xmind");
    write_document(&a, "甲根", "待剪切");
    write_document(&b, "乙根", "");

    let cut = run(
        &mut Session::open(Path::new(&a)).unwrap(),
        "doc.search",
        json!({"text": "待剪切"}),
    )[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let b_root = run(
        &mut Session::open(Path::new(&b)).unwrap(),
        "doc.stats",
        json!({}),
    )["sheets"][0]["rootTopic"]
        .as_str()
        .unwrap()
        .to_string();
    let cut_cmd = format!("edit.cut {}", json!({"topic": cut}));
    let open_cmd = format!("file.open {}", json!({"path": b}));
    let paste_cmd = format!("edit.paste {}", json!({"topic": b_root}));

    let out = mm(&[
        "run",
        &a,
        "--save",
        "-c",
        &cut_cmd,
        "-c",
        "file.newTab",
        "-c",
        &open_cmd,
        "-c",
        &paste_cmd,
        "-c",
        "window.prevTab",
    ]);
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"ok\":true"), "{text}");
    assert!(!text.contains("\"ok\":false"), "{text}");

    assert_eq!(
        Session::open(Path::new(&b)).unwrap().doc().live_count(),
        2,
        "B 上粘贴的主题落盘了"
    );
    assert_eq!(
        Session::open(Path::new(&a)).unwrap().doc().live_count(),
        1,
        "A 上的剪切也落盘了"
    );
}

#[test]
fn run_save_refuses_a_dirty_tab_without_a_path() {
    let dir = TempDir::new("save-untitled");
    let a = dir.path("a.xmind");
    write_document(&a, "甲根", "");
    let before = std::fs::read(&a).unwrap();

    let out = mm(&["run", &a, "--save", "-c", "file.newTab", "-c", "sheet.add"]);
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"ok\":false"), "{text}");
    assert!(text.contains("没有保存位置"), "{text}");
    assert_eq!(std::fs::read(&a).unwrap(), before, "不会只保存一部分");
}

/// 版本历史放在本机持久化目录里，重启后还能列出并恢复。
#[test]
fn version_history_survives_process_restarts() {
    let dir = TempDir::new("cli-version-persist");
    let store = dir.path("store");
    let src = dir.path("source.xmind");
    let restored = dir.path("restored.xmind");
    write_document(&src, "CLI持久化测试", "跨进程子节点");
    let run = |args: &[&str]| -> Vec<Value> {
        let out = Command::new(env!("CARGO_BIN_EXE_mm"))
            .env("MINDMAP_CLOUD_ROOT", &store)
            .arg("run")
            .args(args)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{text}");
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    };

    let created = run(&[
        &src,
        "-c",
        r#"file.versionHistory {"action":"create","label":"重启验证","docKey":"doc"}"#,
    ]);
    let version = created[0]["result"]["id"].as_str().unwrap();

    let restore = format!(
        r#"file.versionHistory {{"action":"restore","version":"{version}","docKey":"doc","discardChanges":true}}"#
    );
    let save = format!(
        r#"file.saveAs {{"path":"{}"}}"#,
        restored.replace('\\', "\\\\")
    );
    let lines = run(&[
        "-c",
        r#"file.versionHistory {"action":"list","docKey":"doc"}"#,
        "-c",
        &restore,
        "-c",
        &save,
    ]);
    assert_eq!(lines[0]["result"]["count"], 1);
    assert_eq!(lines[1]["result"]["verified"], true);
    let reopened = Session::open(Path::new(&restored)).unwrap();
    assert_eq!(reopened.doc().live_count(), 2);
}

/// P1 #493 佐证：真实 `mm mcp` 进程经 stdio 完成 JSON-RPC 握手、工具发现、
/// 导图写入、读取验证与错误路径——全部真实进程间交互，不依赖外网。
#[test]
fn p1_mm_mcp_stdio_end_to_end_real_process() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_mm"))
        .args(["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());

    let send = |stdin: &mut dyn Write, msg: Value| {
        writeln!(stdin, "{}", msg).unwrap();
        stdin.flush().unwrap();
    };
    let mut lines = stdout.lines();
    let recv = |lines: &mut std::io::Lines<BufReader<std::process::ChildStdout>>| -> Value {
        let line = lines.next().unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    };

    // 1. initialize 握手：真实协议版本与工具能力
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "clientInfo": {"name": "test", "version": "0"}, "capabilities": {}}}),
    );
    let init = recv(&mut lines);
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert_eq!(init["result"]["serverInfo"]["name"], "mindmap");
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("mindmap_run")
    );

    // 2. tools/list：恰好三个工具（查命令、执行、看画面），schema 真实完整
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    let tools = recv(&mut lines);
    let list = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    let names: Vec<&str> = list.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"mindmap_commands"));
    assert!(names.contains(&"mindmap_run"));
    assert!(names.contains(&"mindmap_view"));

    // 3. 经 mindmap_commands 发现真实命令注册表
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "mindmap_commands", "arguments": {"filter": "topic.addChild"}}}),
    );
    let cmds = recv(&mut lines);
    let text = cmds["result"]["content"][0]["text"].as_str().unwrap();
    let discovered: Value = serde_json::from_str(text).unwrap();
    assert!(
        discovered["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == "topic.addChild"),
        "命令发现必须返回真实注册表条目：{text}"
    );

    // 4. mindmap_run：新建→取大纲→加子主题→读回验证真实文档状态
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "mindmap_run", "arguments": {"commands": [
            {"id": "doc.stats"},
            {"id": "doc.outline"}
        ]}}}),
    );
    let ran = recv(&mut lines);
    let text = ran["result"]["content"][0]["text"].as_str().unwrap();
    let results: Value = serde_json::from_str(text).unwrap();
    let root_id = results["results"][1]["result"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(!root_id.is_empty());
    assert_eq!(results["results"][1]["ok"], true);

    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "mindmap_run", "arguments": {"commands": [
            {"id": "topic.addChild", "args": {"parent": root_id, "title": "MCP新增分支"}},
            {"id": "doc.outline"}
        ]}}}),
    );
    let ran2 = recv(&mut lines);
    let text2 = ran2["result"]["content"][0]["text"].as_str().unwrap();
    let results2: Value = serde_json::from_str(text2).unwrap();
    let outline = results2["results"][1]["result"].as_array().unwrap();
    assert!(
        outline.iter().any(|row| row["title"] == "MCP新增分支"),
        "真实写入必须可读回：{text2}"
    );

    // 5. 错误路径：未知命令真实报错且批次停止
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "mindmap_run", "arguments": {"commands": [
            {"id": "no.suchCommand", "args": {}},
            {"id": "doc.stats"}
        ]}}}),
    );
    let err_resp = recv(&mut lines);
    assert!(
        err_resp["result"]["isError"] == true
            || err_resp.get("error").is_some_and(Value::is_object),
        "未知命令必须报错：{err_resp}"
    );

    // 6. 未知工具名与畸形 JSON 的真实协议错误
    send(
        &mut stdin,
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "nope", "arguments": {}}}),
    );
    let bad_tool = recv(&mut lines);
    assert!(
        bad_tool.get("error").is_some_and(Value::is_object),
        "未知工具必须协议级报错"
    );

    writeln!(stdin, "not-json").unwrap();
    stdin.flush().unwrap();
    let parse_err = recv(&mut lines);
    assert_eq!(
        parse_err["error"]["code"], -32700,
        "畸形 JSON 必须是 -32700"
    );

    drop(stdin);
    let _ = child.wait();
}

/// P1 #493 佐证：`mm commands --json` 真实导出注册表，供 Agent 使用包离线发现。
#[test]
fn p1_mm_commands_json_export_is_real_registry() {
    let out = mm(&["commands", "--json"]);
    assert!(out.status.success(), "mm commands --json 必须成功");
    let text = String::from_utf8_lossy(&out.stdout);
    let parsed: Value = serde_json::from_str(&text).expect("输出必须是合法 JSON");
    let arr = parsed.as_array().unwrap();
    assert!(arr.len() > 100, "注册表必须有 100+ 条命令：{}", arr.len());
    let spec = arr
        .iter()
        .find(|c| c["id"] == "topic.addChild")
        .expect("必须包含 topic.addChild");
    assert!(spec["title"].as_str().unwrap().len() > 4);
    assert!(
        spec["params"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "parent"),
        "参数文档必须真实完整：{spec}"
    );
    // 审阅和撤回 Agent 改动的安全阀必须找得到。
    assert!(arr.iter().any(|c| c["id"] == "ai.agent.review"));
}

/// 第一版范围：`mm run` 拒绝隐藏档位的命令，`mm commands` 不列出它们；
/// 开发者开关 `MINDMAP_DEV_ALL_COMMANDS=1` 放行，供调试和验证这些命令的真实实现。
#[test]
fn v1_cli_refuses_hidden_commands_unless_developer_switch_is_on() {
    let refused = mm(&["run", "-c", "ai.agent {}"]);
    assert!(!refused.status.success());
    let line = String::from_utf8_lossy(&refused.stdout);
    let reply: Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(reply["error"]["code"], "unavailable-in-v1", "{line}");

    let listed = mm(&["commands", "--json"]);
    let all: Value = serde_json::from_slice(&listed.stdout).unwrap();
    let ids: Vec<&str> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert!(!ids.contains(&"ai.agent"), "冻结的内置 AI 不应列出");
    assert!(ids.contains(&"topic.addChild"));

    let unlocked = Command::new(env!("CARGO_BIN_EXE_mm"))
        .env("MINDMAP_DEV_ALL_COMMANDS", "1")
        .args(["commands", "--json"])
        .output()
        .unwrap();
    let everything: Value = serde_json::from_slice(&unlocked.stdout).unwrap();
    assert_eq!(
        everything.as_array().unwrap().len(),
        mm_session::commands::registry().len(),
        "开发者开关下全部命令可见"
    );
}

/// 用假的 `curl` 代替外网：检查更新认得发布页的回复，网页预览会跟着 HTTPS 跳转走。
#[cfg(unix)]
#[test]
fn https_commands_read_releases_and_follow_redirects() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("fake-curl");
    let curl = dir.path("curl");
    std::fs::write(
        &curl,
        r#"#!/bin/sh
for url; do :; done
say() { printf '%s\n__MM_HTTP_META__%s\n%s\n%s' "$1" "$2" "$3" "$4"; }
case "$url" in
  https://api.github.com/*) say '{"tag_name":"v999.1","html_url":"https://github.com/wang5333/ramo/releases/tag/999.1"}' 200 'application/json; charset=utf-8' '' ;;
  https://old.test/) say moved 301 text/html https://new.test/page ;;
  https://new.test/page) say '<html><head><title>New home</title></head></html>' 200 'text/html; charset=utf-8' '' ;;
  *) exit 6 ;;
esac
"#,
    )
    .unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mm = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_mm"))
            .args(args)
            .env("PATH", format!("{}:/usr/bin:/bin", dir.0.display()))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success(),
            "{text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        text
    };

    let found = mm(&["run", "-c", "app.checkForUpdates"]);
    assert!(found.contains("999.1") && found.contains("releases/tag/999.1"));

    let map = dir.path("link.xmind");
    write_document(&map, "Root", "Page");
    let s = Session::open(Path::new(&map)).unwrap();
    let root = s.doc().topic(s.doc().sheets()[0].root).unwrap();
    let page = s.doc().topic(root.children()[0]).unwrap().id.clone();
    let link = format!(r#"insert.webLink {{"topic":"{page}","url":"https://old.test/"}}"#);
    let fetch = format!(r#"link.refresh {{"topic":"{page}","fetch":true}}"#);
    let got = mm(&["run", &map, "-c", &link, "-c", &fetch]);
    assert!(
        got.contains("New home") && got.contains("https://new.test/page"),
        "{got}"
    );
}

/// 命令行工具没有窗口，不能把自己登记成 .xmind 的打开程序。
#[test]
fn the_cli_refuses_to_register_itself_as_the_default_app() {
    let dir = TempDir::new("default-app");
    let out = Command::new(env!("CARGO_BIN_EXE_mm"))
        .args(["run", "-c", "app.setDefaultApp"])
        .env("HOME", &dir.0)
        .env("XDG_DATA_HOME", &dir.0)
        .output()
        .unwrap();
    assert!(!out.status.success());
    for made in ["applications", "mime"] {
        assert!(!dir.0.join(made).exists(), "不该登记 {made}");
    }
}

/// `mm commands | head`：对方只看前几行就关掉管道，不能报崩溃。
#[test]
fn closing_the_pipe_early_is_not_a_crash() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mm"))
        .arg("commands")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// 建一张只有一个任务的图，返回文件路径和任务主题的 ID。
#[cfg(unix)]
fn one_task(dir: &TempDir, start: u64, due: u64, extra: &[(&str, Value)]) -> (String, String) {
    let path = dir.path("task.xmind");
    let mut s = Session::blank_seeded(1);
    let root = run(&mut s, "doc.stats", json!({}))["sheets"][0]["rootTopic"].clone();
    let added = run(
        &mut s,
        "topic.addChild",
        json!({"parent": root, "title": "交稿"}),
    );
    let topic = added["id"].as_str().unwrap().to_owned();
    run(&mut s, "insert.task", json!({"topic": topic}));
    run(
        &mut s,
        "gantt.edit",
        json!({"topic": topic, "start": start, "due": due}),
    );
    for (id, args) in extra {
        run(&mut s, id, args.clone());
    }
    run(
        &mut s,
        "file.saveAs",
        json!({"path": path, "overwrite": true}),
    );
    (path, topic)
}

#[cfg(unix)]
fn run_in_zone(zone: &str, path: &str, command: &str) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_mm"))
        .args(["run", path, "-c", command])
        .env("TZ", zone)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// 「今天」按用户所在的时区算。东十四区和西十二区差 26 小时，西边的今天在东边一定已经过去。
#[cfg(unix)]
#[test]
fn overdue_colors_follow_the_local_calendar_day() {
    let dir = TempDir::new("local-day");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let west_today = (now - 12 * 3600) / 86_400 * 86_400_000;
    let rule = json!({"when": "overdue", "fill": "#FF0000"});
    let (path, topic) = one_task(&dir, west_today, west_today, &[("rules.add", rule)]);
    // POSIX 的 TZ 写法里正负号是反的：<+14>-14 是东十四区。
    let overdue = |zone| run_in_zone(zone, &path, "rules.list {}").contains(&topic);
    assert!(overdue("<+14>-14"), "东十四区已经是第二天，算逾期");
    assert!(!overdue("<-12>12"), "西十二区还在当天，不算逾期");
}

/// 按当地零点存的日期（东八区的 1 月 5 日零点是 UTC 的 4 日 16 点）不能显示成前一天；
/// 千枝自己按 UTC 零点存的，换时区也不变。
#[cfg(unix)]
#[test]
fn dates_stored_as_local_midnight_keep_their_day() {
    let jan_5 = 1_799_107_200_000u64;
    let dir = TempDir::new("local-midnight");
    let east = jan_5 - 8 * 3_600_000;
    let (path, _) = one_task(&dir, east, east + 86_400_000, &[]);
    let model = run_in_zone("<+08>-8", &path, "gantt.open {}");
    assert!(model.contains(&format!("\"startMs\":{jan_5}")), "{model}");
    let board = run_in_zone("<+08>-8", &path, "kanban.open {}");
    assert!(board.contains("2027-01-06"), "{board}");

    let (path, _) = one_task(&dir, jan_5, jan_5, &[]);
    for zone in ["<+08>-8", "<-08>8", "UTC0"] {
        let board = run_in_zone(zone, &path, "kanban.open {}");
        assert!(board.contains("2027-01-05"), "{zone} {board}");
    }
}

/// 打包检查靠它确认应用里带的 `mm` 和应用是同一版。
#[test]
fn version_flag_prints_the_same_version_as_the_app() {
    for flag in ["--version", "-V"] {
        let out = mm(&[flag]);
        assert!(out.status.success(), "{flag}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            format!("mm {}\n", mm_session::display_version()),
            "{flag}"
        );
    }
}

#[test]
fn a_file_manager_gets_a_thumbnail() {
    let dir = TempDir::new("thumbnail");
    let map = dir.path("a.xmind");
    write_document(&map, "根", "下级");
    let out = dir.path("a.png");
    let done = mm(&["thumbnail", &map, &out]);
    assert!(done.status.success(), "{done:?}");
    assert!(std::fs::read(&out).unwrap().starts_with(b"\x89PNG"));
    assert!(!mm(&["thumbnail", &map, &out]).status.success());
    assert!(
        mm(&["thumbnail", &map, &out, "--overwrite"])
            .status
            .success()
    );
    std::fs::write(&map, "不是导图").unwrap();
    assert!(
        !mm(&["thumbnail", &map, &out, "--overwrite"])
            .status
            .success()
    );
}
