#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use mm_agent::bridge::{Bridge, Endpoint, RemoteHost};
use mm_agent::mcp::Server;
use mm_agent::{Failure, Host};
use mm_session::{Args, Session};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn ask<H: Host>(server: &mut Server<H>, request: Value) -> Value {
    let reply = server.handle(&request.to_string()).expect("应该有回复");
    assert!(!reply.contains('\n'), "一条回复只能占一行");
    serde_json::from_str(&reply).unwrap()
}

/// 调用工具，返回工具结果里的 JSON 和是否出错。
fn call<H: Host>(server: &mut Server<H>, name: &str, arguments: Value) -> (Value, bool) {
    let reply = ask(
        server,
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
               "params": {"name": name, "arguments": arguments}}),
    );
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().expect("文本结果");
    (
        serde_json::from_str(text).unwrap(),
        result["isError"].as_bool().unwrap(),
    )
}

#[test]
fn handshake_announces_tools_and_keeps_the_clients_protocol_version() {
    let mut server = Server::new(Session::blank_seeded(1));
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                          "clientInfo": {"name": "t", "version": "0"}}}),
    );
    assert_eq!(reply["id"], 1);
    assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
    assert!(reply["result"]["capabilities"]["tools"].is_object());
    assert!(
        reply["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("mindmap_run")
    );

    // 不认识的版本回退到本服务支持的最新版。
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 2, "method": "initialize",
               "params": {"protocolVersion": "1999-01-01"}}),
    );
    assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");

    assert!(
        server
            .handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none(),
        "通知不回复"
    );

    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
    );
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["mindmap_commands", "mindmap_run", "mindmap_view"]);
    for tool in reply["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
}

#[test]
fn an_agent_can_discover_commands_then_build_and_read_a_map() {
    let mut server = Server::new(Session::blank_seeded(1));

    let (directory, _) = call(&mut server, "mindmap_commands", json!({}));
    let (all, _) = call(&mut server, "mindmap_commands", json!({"all": true}));
    // 第一版隐藏档位的命令（云、分享、账号等，见 docs/release-v1-scope.md）不列给 Agent，
    // 其余每条登记的命令 Agent 都看得到。
    let visible = mm_session::commands::registry()
        .iter()
        .filter(|c| mm_session::tiers::classify(c.id).0 != mm_session::tiers::Tier::Hidden)
        .count();
    assert_eq!(
        all["count"].as_u64().unwrap() as usize,
        visible,
        "除第一版隐藏的命令外，每条登记的命令 Agent 都看得到"
    );
    // 默认只给分组目录：一条不少，但要小到不占满 Agent 的上下文。
    let listed: std::collections::BTreeSet<String> = directory["groups"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(group, names)| {
            let names = names.as_str().unwrap().split(' ');
            names.map(move |name| format!("{group}{name}"))
        })
        .collect();
    let complete = all["commands"].as_array().unwrap().iter();
    assert_eq!(
        listed,
        complete
            .map(|c| c["id"].as_str().unwrap().to_string())
            .collect()
    );
    assert_eq!(directory["count"].as_u64().unwrap() as usize, visible);
    let (short, long) = (directory.to_string().len(), all.to_string().len());
    assert!(
        short < 12_000 && short * 20 < long,
        "目录 {short} 字节，全部 {long} 字节"
    );
    let (found, _) = call(
        &mut server,
        "mindmap_commands",
        json!({"filter": "topic.addChild"}),
    );
    let params = &found["commands"][0]["params"];
    assert!(
        params
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "parent")
    );

    let (outline, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "file.new"}, {"id": "doc.outline"}]}),
    );
    assert!(!failed);
    let root = outline["results"][1]["result"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [
            {"id": "topic.addChild", "args": {"parent": root, "title": "Agent 加的"}},
            {"id": "doc.outline"},
        ]}),
    );
    assert!(!failed);
    let titles: Vec<&str> = report["results"][1]["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect();
    assert!(titles.contains(&"Agent 加的"));
    assert!(server.host().can_undo(), "Agent 的修改和用户的一样能撤销");
}

#[test]
fn a_failing_command_stops_the_batch_and_is_reported_as_a_tool_error() {
    let mut server = Server::new(Session::blank_seeded(1));
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [
            {"id": "file.new"},
            {"id": "topic.delete", "args": {"topic": "不存在"}},
            {"id": "doc.outline"},
        ]}),
    );
    assert!(failed);
    assert_eq!(report["results"].as_array().unwrap().len(), 2);
    assert_eq!(report["results"][1]["ok"], false);
    assert!(report["results"][1]["error"]["code"].is_string());
    assert_eq!(report["skipped"], 1, "失败之后的命令不执行");
}

#[test]
fn protocol_errors_use_json_rpc_error_codes() {
    let mut server = Server::new(Session::blank_seeded(1));
    let reply: Value = serde_json::from_str(&server.handle("{不是 JSON").unwrap()).unwrap();
    assert_eq!(reply["error"]["code"], -32700);
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "completion/complete"}),
    );
    assert_eq!(reply["error"]["code"], -32601);
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "没有"}}),
    );
    assert_eq!(reply["error"]["code"], -32602);
}

#[test]
fn a_badly_encoded_line_does_not_stop_the_server() {
    let mut server = Server::new(Session::blank_seeded(1));
    let mut input = b"\xff\xfe\r\n".to_vec();
    input.extend_from_slice(br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
    let mut output = Vec::new();
    server.serve(input.as_slice(), &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    assert!(text.lines().last().unwrap().contains("\"result\""));
}

#[test]
fn serve_reads_lines_until_the_input_ends() {
    let mut server = Server::new(Session::blank_seeded(1));
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n",
    );
    let mut output = Vec::new();
    server.serve(input.as_bytes(), &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    assert_eq!(
        text.lines().count(),
        2,
        "两条请求两条回复，通知和空行没有回复"
    );
}

/// 模拟窗口的界面线程：有请求时醒来，用自己的文档执行。
fn window() -> (
    Endpoint,
    std::thread::JoinHandle<()>,
    Arc<AtomicUsize>,
    tempdir::Dir,
) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    let mut bridge = Bridge::listen(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    })
    .unwrap();
    let dir = tempdir::Dir::new();
    let file = dir.path.join("agent.json");
    bridge.publish(&file).unwrap();
    let endpoint = Endpoint::read(&file).unwrap();
    assert_eq!(&endpoint, bridge.endpoint());
    let handle = std::thread::spawn(move || {
        let mut session = Session::blank_seeded(1);
        loop {
            match bridge.try_next() {
                Some(request) if request.id == "test.quit" => {
                    request.respond(Ok(Value::Null));
                    break;
                }
                Some(request) => {
                    let result = session
                        .run(&request.id, &request.args)
                        .map_err(Failure::from);
                    request.respond(result);
                }
                None => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
        }
    });
    (endpoint, handle, wakes, dir)
}

mod tempdir {
    use std::path::PathBuf;

    pub struct Dir {
        pub path: PathBuf,
    }

    impl Dir {
        pub fn new() -> Dir {
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).unwrap();
            let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            let path = std::env::temp_dir().join(format!("mm-agent-test-{name}"));
            std::fs::create_dir_all(&path).unwrap();
            Dir { path }
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[test]
fn commands_sent_over_the_bridge_run_in_the_window() {
    let (endpoint, handle, wakes, dir) = window();
    let mut server = Server::attached(RemoteHost::connect(&endpoint).unwrap());

    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "file.new"}, {"id": "doc.outline"}]}),
    );
    assert!(!failed, "{report}");
    assert_eq!(report["results"][1]["result"][0]["depth"], 0);
    assert!(
        wakes.load(Ordering::SeqCst) >= 2,
        "每条请求都要叫醒界面线程"
    );

    // 窗口那边的拒绝原样传回来。
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "没有这条命令"}]}),
    );
    assert!(failed);
    assert_eq!(report["results"][0]["error"]["code"], "unknown-command");

    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
    assert!(
        !dir.path.join("agent.json").exists(),
        "窗口关闭后连接文件要删掉"
    );
}

#[test]
fn the_bridge_refuses_a_wrong_token() {
    let (endpoint, handle, _, _dir) = window();
    let mut intruder = RemoteHost::connect(&Endpoint {
        port: endpoint.port,
        token: "0".repeat(64),
    })
    .unwrap();
    let error = intruder.run("doc.outline", &Args::new()).unwrap_err();
    assert_eq!(error.code, "unauthorized");

    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
}

#[cfg(unix)]
#[test]
fn the_endpoint_file_is_readable_only_by_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let (endpoint, handle, _, dir) = window();
    let mode = std::fs::metadata(dir.path.join("agent.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
}

/// 第一版范围（docs/release-v1-scope.md）：隐藏档位的命令不列给 Agent、调用即拒绝；
/// 实验和只写字段的命令照常执行，但列出和返回时都带上限制说明。
#[test]
fn v1_tiers_hide_unavailable_commands_and_annotate_experimental_ones() {
    let mut server = Server::new(Session::blank_seeded(1));

    let (cloud, _) = call(&mut server, "mindmap_commands", json!({"filter": "cloud."}));
    assert_eq!(cloud["count"], 0, "云命令第一版不提供，不应列出：{cloud}");
    let (ai, _) = call(&mut server, "mindmap_commands", json!({"filter": "ai."}));
    let ids: Vec<&str> = ai["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["id"].as_str())
        .filter(|id| id.starts_with("ai."))
        .collect();
    assert_eq!(ids, ["ai.agent.review"], "内置 AI 已冻结，只留审阅撤回");
    let (texture, _) = call(
        &mut server,
        "mindmap_commands",
        json!({"filter": "map.texture"}),
    );
    assert_eq!(texture["commands"][0]["tier"], "experimental");
    assert!(
        texture["commands"][0]["tierNote"]
            .as_str()
            .unwrap()
            .contains("实验")
    );
    let (stable, _) = call(
        &mut server,
        "mindmap_commands",
        json!({"filter": "topic.addChild"}),
    );
    assert!(
        stable["commands"][0].get("tier").is_none(),
        "正式命令不带档位：{stable}"
    );

    let (refused, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "file.new"}, {"id": "ai.createWithAI"}, {"id": "doc.outline"}]}),
    );
    assert!(failed);
    assert_eq!(refused["results"][1]["error"]["code"], "unavailable-in-v1");
    assert_eq!(refused["skipped"], 1, "拒绝后照常停下：{refused}");

    let (noted, failed) = call(
        &mut server,
        "mindmap_run",
        // 灵活自由主题已经参与实际排版，改用仍然只写字段的水印开关守住旧档位。
        json!({"commands": [
            {"id": "doc.outline"},
            {"id": "pref.watermark", "args": {"enabled": true}},
            {"id": "map.flexibleFloating", "args": {"enabled": true}}
        ]}),
    );
    assert!(!failed, "{noted}");
    assert!(noted["results"][0].get("tier").is_none());
    assert_eq!(noted["results"][1]["tier"], "fieldOnly");
    assert_eq!(noted["results"][2]["tier"], "experimental");
}

fn outline_len<H: Host>(server: &mut Server<H>) -> usize {
    let (report, _) = call(
        server,
        "mindmap_run",
        json!({"commands": [{"id": "doc.outline"}]}),
    );
    report["results"][0]["result"].as_array().unwrap().len()
}

fn root_id<H: Host>(server: &mut Server<H>) -> String {
    let (report, _) = call(
        server,
        "mindmap_run",
        json!({"commands": [{"id": "doc.outline"}]}),
    );
    report["results"][0]["result"][0]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn atomic_runs_roll_back_on_failure_and_undo_as_one_step() {
    let mut server = Server::new(Session::blank_seeded(3));
    let root = root_id(&mut server);
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"atomic": true, "commands": [
            {"id": "topic.addChild", "args": {"parent": root, "title": "甲"}},
            {"id": "topic.addChild", "args": {"parent": {"$ref": "0.id"}, "title": "甲一"}},
            {"id": "topic.setTitle", "args": {"topic": "不存在", "title": "x"}},
        ]}),
    );
    assert!(failed, "{report}");
    assert_eq!(report["rolledBack"], true);
    assert!(
        report["error"]["message"]
            .as_str()
            .unwrap()
            .contains("第 2 条")
    );
    assert_eq!(outline_len(&mut server), 1, "失败时前两条也回滚");

    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"atomic": true, "commands": [
            {"id": "topic.addChild", "args": {"parent": root, "title": "甲"}},
            {"id": "topic.addChild", "args": {"parent": {"$ref": "0.id"}, "title": "甲一"}},
        ]}),
    );
    assert!(!failed, "{report}");
    assert_eq!(outline_len(&mut server), 3);
    let (_, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "edit.undo"}]}),
    );
    assert!(!failed);
    assert_eq!(outline_len(&mut server), 1, "一次撤销整组还原");
}

#[test]
fn atomic_runs_and_views_work_through_the_window_bridge() {
    let (endpoint, handle, _, _dir) = window();
    let mut server = Server::attached(RemoteHost::connect(&endpoint).unwrap());
    let root = root_id(&mut server);
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"atomic": true, "commands": [
            {"id": "topic.addChild", "args": {"parent": root, "title": "乙"}},
            {"id": "file.save"},
        ]}),
    );
    assert!(failed, "{report}");
    assert_eq!(outline_len(&mut server), 1, "窗口里的整组同样回滚");

    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
               "params": {"name": "mindmap_view", "arguments": {"maxSide": 200}}}),
    );
    let content = reply["result"]["content"].as_array().unwrap();
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    assert!(
        content[0]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBORw0KGgo")
    );
    let meta: Value = serde_json::from_str(content[1]["text"].as_str().unwrap()).unwrap();
    assert!(meta["width"].as_u64().unwrap() <= 200);
    assert!(meta.get("data").is_none(), "图片数据不重复放进文字");

    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
}

#[test]
fn resources_expose_the_outline_and_the_guide() {
    let mut server = Server::new(Session::blank_seeded(4));
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
    );
    let uris: Vec<&str> = reply["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&"mindmap://current/outline"));
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 2, "method": "resources/read",
               "params": {"uri": "mindmap://current/outline"}}),
    );
    let text = reply["result"]["contents"][0]["text"].as_str().unwrap();
    let outline: Value = serde_json::from_str(text).unwrap();
    assert_eq!(outline[0]["depth"], 0);
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": "mindmap://nope"}}),
    );
    assert_eq!(reply["error"]["code"], -32602);
}

#[test]
fn object_results_are_also_returned_as_structured_content() {
    let mut server = Server::new(Session::blank_seeded(5));
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": "mindmap_run", "arguments": {"commands": [{"id": "doc.stats"}]}}}),
    );
    let structured = &reply["result"]["structuredContent"];
    let text: Value =
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(structured, &text);
}

#[test]
fn attach_mode_starts_without_a_window_and_connects_once_it_opens() {
    use mm_agent::bridge::LazyRemote;
    let dir = tempdir::Dir::new();
    let file = dir.path.join("agent.json");
    let mut server = Server::attached(LazyRemote::new(Some(file.clone())));
    // 客户端先启动：握手和列工具不需要窗口。
    let reply = ask(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    );
    assert!(reply["result"]["tools"].is_array());
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "doc.stats"}]}),
    );
    assert!(failed);
    assert_eq!(report["results"][0]["error"]["code"], "no-window");

    // 用户打开软件后，同一个服务直接接上。
    let (endpoint, handle, _, window_dir) = window();
    std::fs::copy(window_dir.path.join("agent.json"), &file).unwrap();
    let (report, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands": [{"id": "doc.stats"}]}),
    );
    assert!(!failed, "{report}");

    let mut host = RemoteHost::connect(&endpoint).unwrap();
    host.run("test.quit", &Args::new()).unwrap();
    handle.join().unwrap();
}

#[test]
fn mcp_checks_paths_and_requires_a_current_title_preview() {
    let mut server = Server::new(Session::blank_seeded(11));
    for (id, effect) in [
        ("topic.path", "query"),
        ("topic.previewAffixes", "query"),
        ("topic.applyAffixes", "edit"),
    ] {
        let (found, failed) = call(&mut server, "mindmap_commands", json!({"filter":id}));
        assert!(!failed);
        assert_eq!(found["commands"][0]["effect"], effect);
    }
    let mut execute = |id: &str, args: Value| {
        let (result, failed) = call(
            &mut server,
            "mindmap_run",
            json!({"commands":[{"id":id,"args":args}]}),
        );
        assert!(!failed, "{result}");
        result["results"][0]["result"].clone()
    };
    let root = execute("doc.outline", json!({}))[0]["id"].clone();
    let left = execute("topic.addChild", json!({"parent":root,"title":"研发"}))["id"].clone();
    let a = execute("topic.addChild", json!({"parent":left,"title":"进度"}))["id"].clone();
    let b = execute("topic.addChild", json!({"parent":root,"title":"进度"}))["id"].clone();
    let path = execute("topic.path", json!({"topic":a}));
    assert_eq!(path["segments"][1]["id"], left);
    let mut args = json!({"topic":a,"prefix":"本周 "});
    let p = execute("topic.previewAffixes", args.clone());
    assert_eq!(p["changes"][0]["before"], "进度");
    args["preview"] = p["preview"].clone();
    assert_eq!(execute("topic.applyAffixes", args.clone())["changed"], 1);
    assert_eq!(execute("topic.get", json!({"topic":b}))["title"], "进度");
    assert_eq!(
        execute("topic.get", json!({"topic":a}))["title"],
        "本周 进度"
    );
    let (_, failed) = call(
        &mut server,
        "mindmap_run",
        json!({"commands":[{"id":"topic.applyAffixes","args":args}]}),
    );
    assert!(failed);
}
