//! 把本软件接到各家 AI Agent 上。
//!
//! 各家客户端读 MCP 配置的位置和格式不同：大多数是 JSON 里的 `mcpServers`，
//! VS Code 用 `servers`，Zed 用 `context_servers`，Codex 用 TOML。这里按客户端生成
//! 对应的配置片段；用户明确要求时（`mm agent setup <客户端> --write`）合并写进
//! 客户端的配置文件：只增改 `mindmap` 这一项，其余内容原样保留，写之前留一份备份。
//!
//! 不认识的格式（带注释的 JSON、解析失败的文件）一律不写，只打印片段让用户自己粘贴。

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// 配置里服务的名字。
pub const SERVER_NAME: &str = "mindmap";

/// 一家客户端。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
    Cursor,
    Gemini,
    VsCode,
    Windsurf,
    Zed,
    /// 其他支持 MCP 的客户端：给标准 JSON。
    Generic,
}

/// 配置文件的格式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// `{ "<key>": { "mindmap": {...} } }`
    Json(&'static str),
    /// Codex 的 `[mcp_servers.mindmap]`。
    Toml,
}

impl Client {
    pub const ALL: [Client; 9] = [
        Client::ClaudeCode,
        Client::ClaudeDesktop,
        Client::Codex,
        Client::Cursor,
        Client::Gemini,
        Client::VsCode,
        Client::Windsurf,
        Client::Zed,
        Client::Generic,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Client::ClaudeCode => "claude-code",
            Client::ClaudeDesktop => "claude-desktop",
            Client::Codex => "codex",
            Client::Cursor => "cursor",
            Client::Gemini => "gemini",
            Client::VsCode => "vscode",
            Client::Windsurf => "windsurf",
            Client::Zed => "zed",
            Client::Generic => "generic",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Client::ClaudeCode => "Claude Code",
            Client::ClaudeDesktop => "Claude 桌面版",
            Client::Codex => "Codex CLI",
            Client::Cursor => "Cursor",
            Client::Gemini => "Gemini CLI",
            Client::VsCode => "VS Code（Copilot 智能体模式）",
            Client::Windsurf => "Windsurf",
            Client::Zed => "Zed",
            Client::Generic => "其他支持 MCP 的客户端",
        }
    }

    pub fn parse(text: &str) -> Option<Client> {
        let text = text.to_ascii_lowercase();
        let alias = match text.as_str() {
            "claude" => "claude-code",
            "code" | "copilot" | "vs-code" => "vscode",
            "gemini-cli" => "gemini",
            "codex-cli" => "codex",
            other => other,
        };
        Client::ALL.into_iter().find(|c| c.id() == alias)
    }

    fn shape(self) -> Shape {
        match self {
            Client::Codex => Shape::Toml,
            Client::VsCode => Shape::Json("servers"),
            Client::Zed => Shape::Json("context_servers"),
            _ => Shape::Json("mcpServers"),
        }
    }

    /// 用户级配置文件的位置。Claude Code 用它自己的命令登记，Zed 的配置允许注释，
    /// 这两家和通用格式都不直接写文件，返回 `None`。
    pub fn config_path(self, env: &Env) -> Option<PathBuf> {
        let home = env.home.as_ref()?;
        let app_support = || {
            if env.windows {
                env.appdata.clone()
            } else if env.macos {
                Some(home.join("Library/Application Support"))
            } else {
                Some(home.join(".config"))
            }
        };
        match self {
            Client::ClaudeDesktop => Some(app_support()?.join("Claude/claude_desktop_config.json")),
            Client::Codex => Some(home.join(".codex/config.toml")),
            Client::Cursor => Some(home.join(".cursor/mcp.json")),
            Client::Gemini => Some(home.join(".gemini/settings.json")),
            Client::VsCode => Some(app_support()?.join("Code/User/mcp.json")),
            Client::Windsurf => Some(home.join(".codeium/windsurf/mcp_config.json")),
            Client::ClaudeCode | Client::Zed | Client::Generic => None,
        }
    }
}

/// 生成配置要用到的运行环境，测试时可以自己构造。
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub home: Option<PathBuf>,
    pub appdata: Option<PathBuf>,
    pub macos: bool,
    pub windows: bool,
}

impl Env {
    pub fn current() -> Env {
        Env {
            home: std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from),
            appdata: std::env::var_os("APPDATA").map(PathBuf::from),
            macos: cfg!(target_os = "macos"),
            windows: cfg!(windows),
        }
    }
}

/// 启动 MCP 服务的命令行。`attach` 为真时控制正在打开的窗口。
fn launch_args(attach: bool) -> Vec<String> {
    let mut args = vec!["mcp".to_string()];
    if attach {
        args.push("--attach".into());
    }
    args
}

/// 一家客户端里 `mindmap` 这一项的内容（JSON 形式）。
fn server_entry(client: Client, mm: &Path, attach: bool) -> Value {
    let command = mm.to_string_lossy().to_string();
    let args = launch_args(attach);
    match client {
        Client::VsCode => json!({ "type": "stdio", "command": command, "args": args }),
        Client::Zed => json!({ "source": "custom", "command": command, "args": args }),
        _ => json!({ "command": command, "args": args }),
    }
}

/// 给用户看的配置片段（可以直接粘贴的完整内容）。
pub fn snippet(client: Client, mm: &Path, attach: bool) -> String {
    match client {
        Client::ClaudeCode => {
            let mut line = format!(
                "claude mcp add --scope user {SERVER_NAME} -- {} mcp",
                shell_quote(&mm.to_string_lossy())
            );
            if attach {
                line.push_str(" --attach");
            }
            line
        }
        _ => match client.shape() {
            Shape::Toml => toml_section(mm, attach),
            Shape::Json(key) => {
                let mut servers = Map::new();
                servers.insert(SERVER_NAME.into(), server_entry(client, mm, attach));
                let mut root = Map::new();
                root.insert(key.into(), Value::Object(servers));
                serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
            }
        },
    }
}

fn shell_quote(text: &str) -> String {
    if text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-:\\".contains(c))
    {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn toml_section(mm: &Path, attach: bool) -> String {
    let args: Vec<String> = launch_args(attach).iter().map(|a| toml_string(a)).collect();
    format!(
        "[mcp_servers.{SERVER_NAME}]\ncommand = {}\nargs = [{}]\n",
        toml_string(&mm.to_string_lossy()),
        args.join(", ")
    )
}

/// 把 `mindmap` 这一项合并进已有的配置内容，返回新内容。`existing` 为 `None` 表示文件还不存在。
pub fn merge(
    client: Client,
    existing: Option<&str>,
    mm: &Path,
    attach: bool,
) -> Result<String, String> {
    match client.shape() {
        Shape::Toml => Ok(merge_toml(existing.unwrap_or_default(), mm, attach)),
        Shape::Json(key) => {
            let mut root = match existing.map(str::trim) {
                None | Some("") => Map::new(),
                Some(text) => match serde_json::from_str::<Value>(text) {
                    Ok(Value::Object(map)) => map,
                    Ok(_) => return Err("配置文件的最外层不是 JSON 对象，没有改动".into()),
                    Err(e) => {
                        return Err(format!(
                            "配置文件不是标准 JSON（可能带注释），为免损坏没有改动：{e}"
                        ));
                    }
                },
            };
            let servers = root
                .entry(key.to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            let Value::Object(servers) = servers else {
                return Err(format!("配置里的 {key} 不是对象，没有改动"));
            };
            servers.insert(SERVER_NAME.into(), server_entry(client, mm, attach));
            let mut text =
                serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| e.to_string())?;
            text.push('\n');
            Ok(text)
        }
    }
}

/// 换掉已有的 `[mcp_servers.mindmap]` 段（到下一个表头为止），没有就追加在末尾。
fn merge_toml(existing: &str, mm: &Path, attach: bool) -> String {
    let header = format!("[mcp_servers.{SERVER_NAME}]");
    let mut out = String::new();
    let mut skipping = false;
    let mut replaced = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            // 表头后面可以带注释。认不出来就会再加一段，整份配置都读不了。
            let trimmed = trimmed.split('#').next().unwrap_or(trimmed).trim_end();
            if trimmed == header {
                skipping = true;
                if !replaced {
                    out.push_str(&toml_section(mm, attach));
                    replaced = true;
                }
                continue;
            }
            // 子表 [mcp_servers.mindmap.env] 等也属于这一项，一并换掉。
            let sub = format!("[mcp_servers.{SERVER_NAME}.");
            skipping = trimmed.starts_with(&sub);
            if skipping {
                continue;
            }
        }
        if !skipping {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&toml_section(mm, attach));
    }
    out
}

/// 写配置的结果。
#[derive(Debug)]
pub struct Written {
    pub path: PathBuf,
    pub backup: Option<PathBuf>,
}

/// 合并写入客户端的配置文件。先写备份，再写临时文件替换，中途失败原文件不变。
pub fn write(client: Client, env: &Env, mm: &Path, attach: bool) -> Result<Written, String> {
    let path = client.config_path(env).ok_or_else(|| {
        format!(
            "{} 不支持直接写配置，请按打印出来的内容自己添加",
            client.name()
        )
    })?;
    // 配置可能是指向别处的软链接（例如用仓库管理的 dotfiles），改它指向的那个文件。
    let target = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("读不了 {}：{e}", path.display())),
    };
    let merged = merge(client, existing.as_deref(), mm, attach)?;
    if existing.as_deref() == Some(merged.as_str()) {
        return Ok(Written { path, backup: None });
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建不了 {}：{e}", dir.display()))?;
    }
    let backup = match &existing {
        Some(_) => {
            let backup = path.with_extension(format!(
                "{}.ramo-backup",
                path.extension().and_then(|e| e.to_str()).unwrap_or("cfg")
            ));
            // 连同权限一起复制：配置里可能有别的服务的密钥，备份不能变成人人可读。
            std::fs::copy(&target, &backup)
                .map_err(|e| format!("写不了备份 {}：{e}", backup.display()))?;
            Some(backup)
        }
        None => None,
    };
    let temp = target.with_extension("ramo-tmp");
    let staged = match &existing {
        Some(_) => std::fs::copy(&target, &temp).map(drop),
        None => Ok(()),
    };
    staged
        .and_then(|()| std::fs::write(&temp, &merged))
        .map_err(|e| format!("写不了 {}：{e}", temp.display()))?;
    std::fs::rename(&temp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("替换 {} 失败：{e}", path.display())
    })?;
    Ok(Written { path, backup })
}

/// 给不支持 MCP、只会跑命令行的 Agent 的说明，可以放进 AGENTS.md、CLAUDE.md、GEMINI.md 等文件。
pub fn instructions(mm: &Path) -> String {
    let mm = shell_quote(&mm.to_string_lossy());
    format!(
        "\
## 思维导图（Ramo）

这台电脑装了思维导图软件 Ramo，可以读写 .xmind 文件。软件的每个功能都是一条命令，界面和命令行调用的是同一条。

- 支持 MCP 的 Agent：把 `{mm} mcp` 登记为 MCP 服务（加 `--attach` 控制正在打开的窗口）。工具有 `mindmap_commands`（查命令）、`mindmap_run`（执行，`atomic: true` 时整组要么全做要么全不做）、`mindmap_view`（返回画面 PNG）。
- 只能跑命令行时：
  - `{mm} commands --json` 列出全部命令和参数，`{mm} commands --json | grep topic.` 可以缩小范围。
  - `{mm} run <文件> -c '<命令 ID> <JSON 参数>' … --save` 按顺序执行并保存；不加 `--save` 只预览结果。`--out <新文件>` 另存为副本。
  - 典型顺序：`doc.outline` 取主题 ID → `topic.addChild` / `topic.setTitle` 等修改 → 保存。
  - 同名主题用 `topic.path` 核对逐级 ID。给选中的标题加前后缀用 `topic.previewAffixes` 预览，核对同步副本，确认后保留原参数和 `preview` 调用 `topic.applyAffixes`。
  - 多条修改要一起成功时用一条 `edit.batch {{\"commands\":[…]}}`，失败整组回滚；后面的命令可用 `{{\"$ref\":\"0.id\"}}` 引用第 0 条返回的 id。
  - `doc.preview` 返回画面 PNG（base64），可以用来检查排版。
- 命令拒绝执行时会说明原因（只读、会破坏还不能维护的数据等），不要绕过。带 `tier` 的命令还不是正式功能，用之前把 `tierNote` 里的限制告诉用户。
- 不要覆盖用户的原文件，除非用户要求；不确定时用 `--out` 另存。
"
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn mm() -> PathBuf {
        PathBuf::from("/Applications/Ramo.app/Contents/MacOS/mm")
    }

    #[test]
    fn json_merge_keeps_other_servers_and_settings() {
        let existing = r#"{"theme":"dark","mcpServers":{"other":{"command":"x"}}}"#;
        let merged = merge(Client::Cursor, Some(existing), &mm(), true).unwrap();
        let value: Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["mcpServers"]["other"]["command"], "x");
        assert_eq!(
            value["mcpServers"]["mindmap"]["args"],
            json!(["mcp", "--attach"])
        );
        // 原有键的顺序不变，新项排在后面。
        let keys: Vec<&String> = value["mcpServers"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["other", "mindmap"]);
        // 再合并一次结果不变。
        assert_eq!(
            merge(Client::Cursor, Some(&merged), &mm(), true).unwrap(),
            merged
        );
    }

    #[test]
    fn json_with_comments_or_wrong_shape_is_refused() {
        assert!(merge(Client::Gemini, Some("// c\n{}"), &mm(), false).is_err());
        assert!(merge(Client::Gemini, Some("[1]"), &mm(), false).is_err());
        assert!(merge(Client::Gemini, Some(r#"{"mcpServers":3}"#), &mm(), false).is_err());
    }

    #[test]
    fn vscode_and_zed_use_their_own_keys() {
        let v: Value =
            serde_json::from_str(&merge(Client::VsCode, None, &mm(), false).unwrap()).unwrap();
        assert_eq!(v["servers"]["mindmap"]["type"], "stdio");
        let z: Value = serde_json::from_str(&snippet(Client::Zed, &mm(), false)).unwrap();
        assert_eq!(z["context_servers"]["mindmap"]["command"], json!(mm()));
    }

    #[test]
    fn toml_merge_replaces_only_our_section() {
        let existing = "model = \"o3\"\n\n[mcp_servers.mindmap]\ncommand = \"old\"\nargs = []\n\n[mcp_servers.mindmap.env]\nA = \"1\"\n\n[mcp_servers.other]\ncommand = \"y\"\n";
        let merged = merge(Client::Codex, Some(existing), &mm(), true).unwrap();
        assert!(merged.starts_with("model = \"o3\"\n"));
        assert!(merged.contains("[mcp_servers.other]\ncommand = \"y\""));
        assert!(!merged.contains("old"));
        assert!(!merged.contains("A = \"1\""));
        assert_eq!(merged.matches("[mcp_servers.mindmap]").count(), 1);
        assert!(merged.contains("args = [\"mcp\", \"--attach\"]"));
        assert_eq!(
            merge(Client::Codex, Some(&merged), &mm(), true).unwrap(),
            merged
        );
        let commented = "[mcp_servers.mindmap] # 导图\ncommand = \"old\"\n";
        let merged = merge(Client::Codex, Some(commented), &mm(), true).unwrap();
        assert_eq!(merged.matches("[mcp_servers.mindmap]").count(), 1);
        assert!(!merged.contains("old"));
        let fresh = merge(Client::Codex, None, &mm(), false).unwrap();
        assert_eq!(
            fresh,
            "[mcp_servers.mindmap]\ncommand = \"/Applications/Ramo.app/Contents/MacOS/mm\"\nargs = [\"mcp\"]\n"
        );
    }

    #[test]
    fn paths_follow_each_platform() {
        let mac = Env {
            home: Some("/Users/u".into()),
            appdata: None,
            macos: true,
            windows: false,
        };
        assert_eq!(
            Client::ClaudeDesktop.config_path(&mac).unwrap(),
            PathBuf::from("/Users/u/Library/Application Support/Claude/claude_desktop_config.json")
        );
        let win = Env {
            home: Some("C:/Users/u".into()),
            appdata: Some("C:/Users/u/AppData/Roaming".into()),
            macos: false,
            windows: true,
        };
        assert_eq!(
            Client::VsCode.config_path(&win).unwrap(),
            PathBuf::from("C:/Users/u/AppData/Roaming/Code/User/mcp.json")
        );
        assert!(Client::Zed.config_path(&mac).is_none());
    }

    #[test]
    fn claude_code_snippet_quotes_paths_with_spaces() {
        let line = snippet(
            Client::ClaudeCode,
            Path::new("/Applications/My Apps/mm"),
            true,
        );
        assert_eq!(
            line,
            "claude mcp add --scope user mindmap -- '/Applications/My Apps/mm' mcp --attach"
        );
    }

    #[test]
    fn write_backs_up_and_merges_into_a_real_file() {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).unwrap();
        let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let home = std::env::temp_dir().join(format!("mm-setup-{name}"));
        let env = Env {
            home: Some(home.clone()),
            appdata: None,
            macos: true,
            windows: false,
        };
        let path = Client::Cursor.config_path(&env).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"mcpServers":{"a":{"command":"b"}}}"#).unwrap();
        let written = write(Client::Cursor, &env, &mm(), false).unwrap();
        let backup = written.backup.unwrap();
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            r#"{"mcpServers":{"a":{"command":"b"}}}"#
        );
        let value: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["mcpServers"]["a"]["command"], "b");
        assert_eq!(value["mcpServers"]["mindmap"]["args"], json!(["mcp"]));
        // 第二次没有变化，不再写备份。
        assert!(
            write(Client::Cursor, &env, &mm(), false)
                .unwrap()
                .backup
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn writing_keeps_links_and_private_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).unwrap();
        let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let home = std::env::temp_dir().join(format!("mm-setup-{name}"));
        let env = Env {
            home: Some(home.clone()),
            ..Env::default()
        };
        let path = Client::Cursor.config_path(&env).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let real = home.join("dotfiles.json");
        std::fs::write(&real, r#"{"token":"x"}"#).unwrap();
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o600)).unwrap();
        symlink(&real, &path).unwrap();
        let backup = write(Client::Cursor, &env, &mm(), false).unwrap().backup;
        assert!(path.symlink_metadata().unwrap().is_symlink());
        assert!(std::fs::read_to_string(&real).unwrap().contains("mindmap"));
        for file in [real, backup.unwrap()] {
            let mode = file.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "{}", file.display());
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
