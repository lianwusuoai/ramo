//! `mm`：没有窗口的入口。
//!
//! 所有编辑都通过 `mm run` 执行会话层登记的命令，和将来的界面、MCP 走同一条路。

use mm_format_xmind::{Access, Generation, package_diff};
use mm_session::tiers::{self, Tier};
use mm_session::{Args, CommandError, Session, commands};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// 标准库的 `println!` 在对方提前关掉管道时（例如 `mm outline 文件 | head`）会崩溃。
/// 这里改成写不出去就算了：命令照样做完，该保存的照样保存。
macro_rules! println {
    () => { print!("\n") };
    ($($arg:tt)*) => { print!("{}\n", format_args!($($arg)*)) };
}
macro_rules! print {
    ($($arg:tt)*) => {{ let _ = write!(std::io::stdout(), $($arg)*); }};
}

const USAGE: &str = "\
mm：无界面的导图工具

用法：
  mm inspect <文件>                 查看文件包、画布、注意事项和尚未建模的字段
  mm outline <文件> [--sheet N]     打印大纲
  mm roundtrip <文件>               检查重写之后内容是否完全保留
  mm render <文件> <输出.svg> [--sheet N] [--overwrite]
  mm thumbnail <文件> <输出.png> [--overwrite]   导图的缩略图，Linux 的文件管理器用它
  mm commands [--json]              列出全部命令
  mm run [<文件>] [选项] -c '<命令> <JSON 参数>' ...
      不给文件时从空白文档开始。
      -c '<命令> [JSON]'   执行一条命令，可重复
      --stdin              从标准输入逐行读取命令（每行：命令 [JSON]）
      --out <路径>         全部成功后另存到这里
      --save               全部成功后保存所有有路径且有修改的标签页
      --overwrite          --out 的目标已存在时覆盖
      每条命令输出一行 JSON。任何一条失败就停止，不保存。
      第一版不提供的命令（云、分享、账号等）会被拒绝；实验命令的结果带 tier 说明。
      开发者调试全部命令：设置环境变量 MINDMAP_DEV_ALL_COMMANDS=1。

  mm mcp [<文件>]                   MCP 服务，给 AI Agent 用（标准输入输出）
      --attach             命令在正在运行的窗口里执行，改动立刻显示。
                           软件没打开时照常启动，用到时再连，窗口重开后自动接上
      接入方法见 docs/agents.md。

  mm agent clients                  列出能一键接入的 Agent 客户端
  mm agent setup <客户端> [--attach] [--write]
      打印这个客户端的 MCP 配置；加 --write 合并写进它的用户配置文件
      （只增改 mindmap 一项，原文件先备份；带注释或格式不认识的文件不写）
  mm agent instructions             打印给只会跑命令行的 Agent 看的说明（可放进 AGENTS.md）
  mm agent doctor                   检查窗口通道能不能连上、命令能不能执行
  mm --version                      打印版本号（与桌面应用一致）

示例：
  mm run 计划.xmind --out 新计划.xmind \\
     -c 'topic.setTitle {\"topic\":\"<ID>\",\"title\":\"第三版\"}' -c 'edit.undo' -c 'edit.redo'
";

/// 这次启动是不是以 `mm` 的名字。桌面程序据此决定当命令行工具用还是开窗口，
/// 这样安装包里不用再放一份内容几乎相同的程序。
pub fn called_as_mm() -> bool {
    std::env::args_os()
        .next()
        .is_some_and(|name| is_mm(Path::new(&name)))
}

fn is_mm(path: &Path) -> bool {
    path.file_stem().is_some_and(|name| name == "mm")
}

/// `mm` 自己的完整路径，要写进别的软件的配置。`mm` 是指向桌面程序的链接时，
/// 必须给出链接的路径：直接启动桌面程序不会当命令行工具用。
fn own_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("找不到 mm 自己的路径：{e}"))?;
    let exe = exe.canonicalize().unwrap_or(exe);
    if is_mm(&exe) {
        return Ok(exe);
    }
    let called = std::env::args_os()
        .next()
        .map(PathBuf::from)
        .filter(|path| path.components().count() > 1)
        .and_then(|path| std::path::absolute(path).ok());
    link_to(&exe, called)
        .ok_or_else(|| "找不到 mm 自己的路径，请用完整路径运行 mm 再试".to_string())
}

/// 找指向 `exe` 的 `mm`：先看安装包里的固定位置（Mac 在同一目录，Linux 在 lib/ramo），
/// 再看这次启动用的路径。
fn link_to(exe: &Path, called: Option<PathBuf>) -> Option<PathBuf> {
    let dir = exe.parent()?;
    [
        Some(dir.join("mm")),
        dir.parent().map(|prefix| prefix.join("lib/ramo/mm")),
        called,
    ]
    .into_iter()
    .flatten()
    .find(|path| is_mm(path) && path.canonicalize().is_ok_and(|real| real == exe))
}

/// 命令行入口：读进程参数，返回退出码。
pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("inspect") => inspect(&args[1..]),
        Some("outline") => outline(&args[1..]),
        Some("roundtrip") => roundtrip(&args[1..]),
        Some("render") => render(&args[1..]),
        Some("thumbnail") => thumbnail(&args[1..]),
        Some("commands") => list_commands(&args[1..]),
        Some("run") => run(&args[1..]),
        Some("mcp") => mcp(&args[1..]),
        Some("agent") => agent(&args[1..]),
        Some("--version" | "-V") => {
            println!("mm {}", mm_session::display_version());
            Ok(true)
        }
        Some("help" | "--help" | "-h") | None => {
            print!("{USAGE}");
            Ok(true)
        }
        Some(other) => Err(format!("没有这个子命令：{other}\n\n{USAGE}")),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// 选项名和它的值；不带值的选项值为空。
type Options = Vec<(String, String)>;

/// 把参数分成位置参数和选项。`valued` 里的选项后面跟一个值。
fn split_args(args: &[String], valued: &[&str]) -> Result<(Vec<String>, Options), String> {
    let mut positional = Vec::new();
    let mut options = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if valued.contains(&arg.as_str()) {
            let value = iter.next().ok_or_else(|| format!("{arg} 后面缺少值"))?;
            options.push((arg.clone(), value.clone()));
        } else if arg.starts_with('-') && arg.len() > 1 {
            options.push((arg.clone(), String::new()));
        } else {
            positional.push(arg.clone());
        }
    }
    Ok((positional, options))
}

fn has(options: &[(String, String)], name: &str) -> bool {
    options.iter().any(|(k, _)| k == name)
}

fn value<'a>(options: &'a [(String, String)], name: &str) -> Option<&'a str> {
    options
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn default_cli_cloud_dir() -> Option<std::path::PathBuf> {
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed));
        }
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Some(
            std::path::PathBuf::from(home)
                .join(".mindmap-rs")
                .join("cloud-store"),
        );
    }
    if let Ok(appdata) = std::env::var("APPDATA")
        && !appdata.trim().is_empty()
    {
        return Some(
            std::path::PathBuf::from(appdata)
                .join("mindmap-rs")
                .join("cloud-store"),
        );
    }
    None
}

fn attach_cli_persistence(session: &mut Session) {
    if let Some(dir) = default_cli_cloud_dir() {
        let _ = session.set_cloud_store_root(dir);
    }
}

fn open(path: &str) -> Result<Session, String> {
    let mut s = Session::open(Path::new(path)).map_err(|e| format!("打不开 {path}：{e}"))?;
    attach_cli_persistence(&mut s);
    Ok(s)
}

fn args_of(pairs: &[(&str, Value)]) -> Args {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

fn sheet_option(options: &[(String, String)]) -> Result<Option<Value>, String> {
    match value(options, "--sheet") {
        None => Ok(None),
        Some(text) => match text.parse::<u64>() {
            Ok(n) => Ok(Some(json!(n))),
            Err(_) => Ok(Some(json!(text))),
        },
    }
}

fn inspect(args: &[String]) -> Result<bool, String> {
    let (positional, _) = split_args(args, &[])?;
    let [path] = positional.as_slice() else {
        return Err("用法：mm inspect <文件>".into());
    };
    let session = open(path)?;
    println!("文件　　{path}");
    println!(
        "格式　　{}",
        match session.generation() {
            Generation::Json => "现代 JSON 格式",
            Generation::LegacyXml => "早期 XML 格式",
            Generation::Unknown => "无法识别",
        }
    );
    match session.access() {
        Access::Editable => println!("权限　　可编辑"),
        Access::ReadOnly(reason) => println!("权限　　只读（{reason}）"),
    }

    println!("\n文件包条目");
    for entry in session.package().entries() {
        println!("  {:>10} 字节  {}", entry.size, entry.name);
    }

    let doc = session.doc();
    println!(
        "\n画布（共 {} 张，{} 个主题）",
        doc.sheets().len(),
        doc.live_count()
    );
    for (i, sheet) in doc.sheets().iter().enumerate() {
        let root = doc.topic(sheet.root);
        println!(
            "  {i}  {}　{} 个主题　结构 {}",
            sheet.title.as_deref().unwrap_or("（无标题）"),
            doc.walk(sheet.root).count(),
            root.and_then(|t| t.structure.as_deref())
                .unwrap_or("（未指定）")
        );
    }

    if !session.diagnostics().is_empty() {
        println!("\n注意事项");
        for notice in session.diagnostics() {
            println!("  {}", notice.message);
        }
    }

    // 这些字段会原样保留，但软件还不理解它们。真实样本里出现得多的，就是下一步该建模的。
    let mut sheet_fields: BTreeMap<&str, usize> = BTreeMap::new();
    let mut topic_fields: BTreeMap<&str, usize> = BTreeMap::new();
    for sheet in doc.sheets() {
        for key in sheet.extra.keys() {
            *sheet_fields.entry(key).or_default() += 1;
        }
        for key in doc.walk(sheet.root) {
            for name in doc.topic(key).into_iter().flat_map(|t| t.extra.keys()) {
                *topic_fields.entry(name).or_default() += 1;
            }
        }
    }
    for (label, fields) in [("画布", sheet_fields), ("主题", topic_fields)] {
        if !fields.is_empty() {
            println!("\n{label}上原样保留、尚未建模的字段");
            for (name, count) in fields {
                println!("  {count:>8} 处  {name}");
            }
        }
    }
    Ok(true)
}

fn outline(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &["--sheet"])?;
    let [path] = positional.as_slice() else {
        return Err("用法：mm outline <文件> [--sheet N]".into());
    };
    let mut session = open(path)?;
    let mut call = Args::new();
    if let Some(sheet) = sheet_option(&options)? {
        call.insert("sheet".into(), sheet);
    }
    let rows = session
        .run("doc.outline", &call)
        .map_err(|e| e.to_string())?;
    for row in rows.as_array().into_iter().flatten() {
        let depth = row["depth"].as_u64().unwrap_or(0) as usize;
        let mut line = format!(
            "{}{}",
            "  ".repeat(depth),
            row["title"]
                .as_str()
                .unwrap_or("（无标题）")
                .replace('\n', " ⏎ ")
        );
        if let Some(kind) = row["kind"].as_str() {
            line.push_str(&format!("　〔{kind}〕"));
        }
        if row["folded"].as_bool() == Some(true) {
            line.push_str("　〔已折叠〕");
        }
        println!("{line}");
    }
    Ok(true)
}

fn roundtrip(args: &[String]) -> Result<bool, String> {
    let (positional, _) = split_args(args, &[])?;
    let [path] = positional.as_slice() else {
        return Err("用法：mm roundtrip <文件>".into());
    };
    let original = std::fs::read(path).map_err(|e| format!("读不了 {path}：{e}"))?;
    let opened = mm_format_xmind::open(original.clone()).map_err(|e| e.to_string())?;
    println!("原样另存　未改动时直接写回原始字节，逐字节相同");

    let Some(doc) = &opened.document else {
        println!("重写检查　跳过：内容无法识别，文件只读");
        return Ok(true);
    };
    if let Access::ReadOnly(reason) = opened.package.access() {
        println!("重写检查　跳过：文件只读（{reason}）");
        return Ok(true);
    }
    let rewritten = opened.package.write(doc).map_err(|e| e.to_string())?;
    let differences = package_diff(&original, &rewritten, 20).map_err(|e| e.to_string())?;
    let reread = mm_format_xmind::open(rewritten).map_err(|e| e.to_string())?;
    let same_model = reread.document.as_ref().is_some_and(|d| d.content_eq(doc));

    if differences.is_empty() && same_model {
        println!(
            "重写检查　通过：{} 个主题、{} 个条目，重写后内容完全一致",
            doc.live_count(),
            opened.package.entries().len()
        );
        Ok(true)
    } else {
        println!("重写检查　失败");
        for line in &differences {
            println!("  {line}");
        }
        if !same_model {
            println!("  重写后的文件读回来与原文档不一致");
        }
        Ok(false)
    }
}

fn render(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &["--sheet"])?;
    let [path, output] = positional.as_slice() else {
        return Err("用法：mm render <文件> <输出.svg> [--sheet N] [--overwrite]".into());
    };
    let mut session = open(path)?;
    let mut call = args_of(&[
        ("path", json!(output)),
        ("overwrite", json!(has(&options, "--overwrite"))),
    ]);
    if let Some(sheet) = sheet_option(&options)? {
        call.insert("sheet".into(), sheet);
    }
    let result = session
        .run("file.export.svg", &call)
        .map_err(|e| e.to_string())?;
    println!("已导出 {output}（{} 个主题）", result["topics"]);
    if let Some(structure) = result["unsupportedStructure"].as_str() {
        println!("注意：结构 {structure} 还没有实现，暂按思维导图排布");
    }
    if result["skippedTopics"].as_u64().unwrap_or(0) > 0 {
        println!(
            "注意：{} 个概要、标注或自由主题还不会画，没有出现在图里",
            result["skippedTopics"]
        );
    }
    Ok(true)
}

/// 文件管理器给每个文件都调一次，画不出来就报错，由它换成普通图标。
fn thumbnail(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &[])?;
    let [path, output] = positional.as_slice() else {
        return Err("用法：mm thumbnail <文件> <输出.png> [--overwrite]".into());
    };
    if Path::new(output).exists() && !has(&options, "--overwrite") {
        return Err(format!("{output} 已存在；确认覆盖请加 --overwrite"));
    }
    let picture = commands::map_cover(Path::new(path))
        .ok_or("这份文件画不出缩略图：可能加了密码、太大，或者不是导图")?;
    std::fs::write(output, picture).map_err(|e| format!("{output}：{e}"))?;
    Ok(true)
}

/// 开发者调试用：设置 `MINDMAP_DEV_ALL_COMMANDS=1` 时不拦隐藏档位的命令。
fn all_commands_enabled() -> bool {
    std::env::var("MINDMAP_DEV_ALL_COMMANDS").is_ok_and(|v| v.trim() == "1")
}

/// 对外可见的命令：第一版隐藏的命令不列出，除非开了开发者开关。
fn visible_commands() -> impl Iterator<Item = &'static commands::CommandSpec> {
    let all = all_commands_enabled();
    commands::registry()
        .iter()
        .filter(move |c| all || tiers::classify(c.id).0 != Tier::Hidden)
}

fn list_commands(args: &[String]) -> Result<bool, String> {
    let (_, options) = split_args(args, &[])?;
    if has(&options, "--json") {
        let all: Vec<Value> = visible_commands().map(|c| c.describe()).collect();
        println!("{}", Value::Array(all));
        return Ok(true);
    }
    for command in visible_commands() {
        let params: Vec<String> = command
            .params
            .iter()
            .map(|p| match p.required {
                true => p.name.to_string(),
                false => format!("[{}]", p.name),
            })
            .collect();
        let mark = match tiers::classify(command.id).0 {
            Tier::Stable => "",
            Tier::Experimental => "〔实验〕",
            Tier::FieldOnly => "〔只写字段〕",
            Tier::Hidden => "〔隐藏〕",
        };
        println!(
            "{:<18} {}{mark}　{}",
            command.id,
            command.title,
            params.join(" ")
        );
    }
    Ok(true)
}

fn run(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &["-c", "--out"])?;
    let mut session = match positional.as_slice() {
        [] => {
            let mut s = Session::blank();
            attach_cli_persistence(&mut s);
            s
        }
        [path] => open(path)?,
        _ => return Err("mm run 最多接受一个文件".into()),
    };

    let mut lines: Vec<String> = options
        .iter()
        .filter(|(k, _)| k == "-c")
        .map(|(_, v)| v.clone())
        .collect();
    if has(&options, "--stdin") {
        for line in std::io::stdin().lock().lines() {
            let line = line.map_err(|e| format!("读取标准输入失败：{e}"))?;
            if !line.trim().is_empty() {
                lines.push(line);
            }
        }
    }

    let mut out = std::io::stdout().lock();
    let mut emit =
        |line: Value| -> Result<(), String> { writeln!(out, "{line}").map_err(|e| e.to_string()) };
    for line in &lines {
        let (tier, note) = tiers::classify(line_id(line));
        if tier == Tier::Hidden && !all_commands_enabled() {
            emit(json!({
                "ok": false,
                "command": line_id(line),
                "error": { "code": "unavailable-in-v1", "message": note },
            }))?;
            return Ok(false);
        }
        match execute(&mut session, line) {
            Ok(result) => {
                let mut entry = json!({ "ok": true, "command": line_id(line), "result": result });
                if tier != Tier::Stable {
                    entry["tier"] = json!(tier.as_str());
                    entry["tierNote"] = json!(note);
                }
                emit(entry)?
            }
            Err(error) => {
                emit(json!({
                    "ok": false,
                    "command": line_id(line),
                    "error": { "code": error.code(), "message": error.to_string() },
                }))?;
                return Ok(false);
            }
        }
    }

    if let Some(path) = value(&options, "--out") {
        let id = "file.saveAs";
        let call = args_of(&[
            ("path", json!(path)),
            ("overwrite", json!(has(&options, "--overwrite"))),
        ]);
        match session.run(id, &call) {
            Ok(result) => emit(json!({ "ok": true, "command": id, "result": result }))?,
            Err(error) => {
                emit(json!({
                    "ok": false,
                    "command": id,
                    "error": { "code": error.code(), "message": error.to_string() },
                }))?;
                return Ok(false);
            }
        }
    } else if has(&options, "--save") {
        match session.save_dirty_tabs() {
            Ok(saved) => {
                let saved: Vec<Value> = saved
                    .iter()
                    .map(|tab| {
                        json!({
                            "index": tab.index,
                            "path": tab.path.display().to_string(),
                            "written": tab.written,
                        })
                    })
                    .collect();
                emit(json!({
                    "ok": true,
                    "command": "file.save",
                    "result": { "saved": saved },
                }))?;
            }
            Err(error) => {
                emit(json!({
                    "ok": false,
                    "command": "file.save",
                    "error": { "code": error.code(), "message": error.to_string() },
                }))?;
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// MCP 服务：从标准输入读请求，往标准输出写回复，直到输入结束。
fn mcp(args: &[String]) -> Result<bool, String> {
    let (positional, options) = split_args(args, &[])?;
    let input = std::io::stdin().lock();
    let output = std::io::stdout().lock();
    let served = if has(&options, "--attach") {
        if !positional.is_empty() {
            return Err("mm mcp --attach 控制的是窗口里打开的文件，不能再指定文件".into());
        }
        let host = mm_agent::bridge::LazyRemote::new(mm_agent::bridge::endpoint_file());
        mm_agent::mcp::Server::attached(host).serve(input, output)
    } else {
        let session = match positional.as_slice() {
            [] => {
                let mut s = Session::blank();
                attach_cli_persistence(&mut s);
                s
            }
            [path] => open(path)?,
            _ => return Err("mm mcp 最多接受一个文件".into()),
        };
        mm_agent::mcp::Server::new(session).serve(input, output)
    };
    served.map_err(|e| format!("MCP 服务中断：{e}"))?;
    Ok(true)
}

/// 接入各家 Agent：打印或写入配置、打印说明、自检。
fn agent(args: &[String]) -> Result<bool, String> {
    use mm_agent::setup::{self, Client, Env};
    let (positional, options) = split_args(args, &[])?;
    let mm = own_path()?;
    match positional.first().map(String::as_str) {
        Some("clients") => {
            for client in Client::ALL {
                let target = match client.config_path(&Env::current()) {
                    Some(path) => path.display().to_string(),
                    None => "打印配置，手动添加".into(),
                };
                println!("{:<15} {}　{}", client.id(), client.name(), target);
            }
            Ok(true)
        }
        Some("setup") => {
            let name = positional.get(1).ok_or(
                "用法：mm agent setup <客户端> [--attach] [--write]，客户端见 mm agent clients",
            )?;
            let client = Client::parse(name)
                .ok_or_else(|| format!("不认识 {name}，可选：{}", client_ids()))?;
            let attach = has(&options, "--attach");
            if has(&options, "--write") {
                let written = setup::write(client, &Env::current(), &mm, attach)?;
                println!("已写入 {}", written.path.display());
                if let Some(backup) = written.backup {
                    println!("原文件备份在 {}", backup.display());
                }
                println!("重启 {} 后生效。", client.name());
            } else {
                println!("{}", setup::snippet(client, &mm, attach));
                if let Some(path) = client.config_path(&Env::current()) {
                    eprintln!(
                        "\n把上面的内容加进 {}，或加 --write 自动合并（会先备份）。",
                        path.display()
                    );
                }
            }
            Ok(true)
        }
        Some("instructions") => {
            print!("{}", setup::instructions(&mm));
            Ok(true)
        }
        Some("doctor") => agent_doctor(),
        _ => Err(format!(
            "用法：mm agent clients | setup <客户端> [--attach] [--write] | instructions | doctor\n客户端：{}",
            client_ids()
        )),
    }
}

fn client_ids() -> String {
    mm_agent::setup::Client::ALL
        .iter()
        .map(|c| c.id())
        .collect::<Vec<_>>()
        .join("、")
}

fn agent_doctor() -> Result<bool, String> {
    use mm_agent::Host;
    let Some(path) = mm_agent::bridge::endpoint_file() else {
        println!("✗ 找不到用户目录");
        return Ok(false);
    };
    println!("连接文件：{}", path.display());
    let endpoint = match mm_agent::bridge::Endpoint::read(&path) {
        Ok(endpoint) => endpoint,
        Err(message) => {
            println!("✗ {message}");
            println!("  不连窗口的 `mm mcp` 不受影响，可以照常读写文件。");
            return Ok(false);
        }
    };
    let mut host = match mm_agent::bridge::RemoteHost::connect(&endpoint) {
        Ok(host) => host,
        Err(message) => {
            println!("✗ {message}");
            return Ok(false);
        }
    };
    match host.run("doc.stats", &mm_session::Args::new()) {
        Ok(stats) => {
            println!("✓ 已连上窗口（端口 {}），当前文档：{stats}", endpoint.port);
            Ok(true)
        }
        Err(error) => {
            println!("✗ 窗口拒绝了查询：{}（{}）", error.message, error.code);
            Ok(false)
        }
    }
}

fn line_id(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or_default()
}

/// 一行是「命令 ID」后面跟可选的 JSON 对象。
fn execute(session: &mut Session, line: &str) -> Result<Value, CommandError> {
    let line = line.trim();
    let (id, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let call = match rest.trim() {
        "" => Args::new(),
        text => match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(map)) => map,
            Ok(_) => return Err(CommandError::BadArgs("参数必须是 JSON 对象".into())),
            Err(e) => return Err(CommandError::BadArgs(format!("参数不是有效的 JSON：{e}"))),
        },
    };
    session.run(id, &call)
}
