//! unsafe 边界检查（`cargo xtask unsafe`，gate 的一步）。
//!
//! 2026-12-18 老板决定：全工作区只有平台适配 crate（`crates/platform`，mm-platform）允许
//! unsafe。编译器层面靠其余 crate 的 `[lints] workspace = true` 继承
//! `unsafe_code = "forbid"`；这里再从源码上把关两件事，防止有人在别的 crate 里
//! 关掉继承或绕开它：
//! 1. 除 `crates/platform` 外，每个 crate 的 Cargo.toml 都必须继承工作区 lints；
//! 2. 除 `crates/platform` 外，任何 `.rs` 源码（含测试）都不能出现 unsafe 块、
//!    `unsafe fn`、`unsafe impl`、`unsafe trait`、`unsafe extern` 或 `#[unsafe(...)]` 属性。
//!    注释里的 unsafe 一词不算。

use crate::Result;
use std::path::{Path, PathBuf};

/// 唯一允许 unsafe 的目录（相对工作区根）。
const ALLOWED: &str = "crates/platform";

pub fn run(root: &Path) -> Result<()> {
    let mut problems = Vec::new();
    let mut manifests = vec![root.join("xtask/Cargo.toml")];
    for entry in std::fs::read_dir(root.join("crates"))? {
        let dir = entry?.path();
        if dir.join("Cargo.toml").is_file() && !dir.ends_with(ALLOWED) {
            manifests.push(dir.join("Cargo.toml"));
        }
    }
    for manifest in &manifests {
        let text = std::fs::read_to_string(manifest)?;
        if !inherits_workspace_lints(&text) {
            problems.push(format!(
                "{} 没有继承工作区 lints（需要 [lints] workspace = true，unsafe_code = forbid 才生效）",
                rel(root, manifest)
            ));
        }
    }
    let mut files = Vec::new();
    collect_rs(&root.join("crates"), &mut files)?;
    collect_rs(&root.join("xtask"), &mut files)?;
    let allowed = root.join(ALLOWED);
    let mut scanned = 0usize;
    for file in files.iter().filter(|f| !f.starts_with(&allowed)) {
        scanned += 1;
        let text = std::fs::read_to_string(file)?;
        for (line_no, what) in unsafe_uses(&text) {
            problems.push(format!("{}:{line_no} 出现 {what}", rel(root, file)));
        }
    }
    if problems.is_empty() {
        println!(
            "✓ unsafe 边界：{} 个 crate 继承 forbid，{scanned} 个源码文件没有 unsafe（只有 {ALLOWED} 允许）",
            manifests.len()
        );
        Ok(())
    } else {
        Err(format!(
            "unsafe 只允许出现在 {ALLOWED}：\n  {}",
            problems.join("\n  ")
        )
        .into())
    }
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// 显式栈遍历目录，跳过 target 和隐藏目录。
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    stack.push(path);
                }
            } else if name.ends_with(".rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(())
}

/// Cargo.toml 里有没有 `[lints]` 段且其中写了 `workspace = true`。
fn inherits_workspace_lints(manifest: &str) -> bool {
    let mut in_lints = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_lints = line == "[lints]";
        } else if in_lints && line.replace(' ', "") == "workspace=true" {
            return true;
        }
    }
    false
}

/// 找出源码里 unsafe 的用法，返回（行号，说明）。先去掉注释和字符串字面量，
/// 再看 `unsafe` 这个词后面紧跟的是什么。
fn unsafe_uses(source: &str) -> Vec<(usize, String)> {
    let code = strip_comments_and_strings(source);
    let mut found = Vec::new();
    for (i, line) in code.lines().enumerate() {
        let bytes = line.as_bytes();
        let mut start = 0;
        while let Some(pos) = line[start..].find("unsafe") {
            let at = start + pos;
            let end = at + "unsafe".len();
            start = end;
            let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            if at > 0 && ident(bytes[at - 1]) || bytes.get(end).is_some_and(|&b| ident(b)) {
                continue;
            }
            let rest = line[end..].trim_start();
            let what = if rest.starts_with('{') {
                Some("unsafe 块")
            } else if rest.starts_with('(') {
                Some("#[unsafe(...)] 属性")
            } else {
                ["fn", "impl", "trait", "extern"]
                    .into_iter()
                    .find(|kw| {
                        rest.strip_prefix(kw).is_some_and(|r| {
                            r.chars()
                                .next()
                                .is_none_or(|c| !c.is_alphanumeric() && c != '_')
                        })
                    })
                    .map(|kw| match kw {
                        "fn" => "unsafe fn",
                        "impl" => "unsafe impl",
                        "trait" => "unsafe trait",
                        _ => "unsafe extern",
                    })
            };
            // 行尾的 unsafe（块的花括号在下一行）也算。
            let what = what.or(rest.is_empty().then_some("unsafe（后接下一行）"));
            if let Some(what) = what {
                found.push((i + 1, what.to_string()));
            }
        }
    }
    found
}

/// 把注释和字符串、字符字面量的内容换成空格（保留换行，行号不变）。
/// 处理 `//`、`/* */`（可嵌套）、普通字符串、原始字符串 `r#"…"#`、字符字面量；
/// 生命周期 `'a` 不当成字符字面量。
fn strip_comments_and_strings(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0usize;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth = depth.saturating_sub(1);
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(chars[i]));
                    i += 1;
                }
            }
        } else if c == 'r'
            && (next == Some('"') || next == Some('#'))
            && (i == 0 || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '_'))
        {
            // 原始字符串：r"…" 或 r#…#"…"#…#。
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            out.extend(std::iter::repeat_n(' ', j + 1 - i));
            i = j + 1;
            while i < chars.len() {
                if chars[i] == '"' && (0..hashes).all(|k| chars.get(i + 1 + k) == Some(&'#')) {
                    out.extend(std::iter::repeat_n(' ', 1 + hashes));
                    i += 1 + hashes;
                    break;
                }
                out.push(blank(chars[i]));
                i += 1;
            }
        } else if c == '"' {
            out.push(' ');
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    out.push(' ');
                    if let Some(&escaped) = chars.get(i + 1) {
                        out.push(blank(escaped));
                    }
                    i += 2;
                } else if chars[i] == '"' {
                    out.push(' ');
                    i += 1;
                    break;
                } else {
                    out.push(blank(chars[i]));
                    i += 1;
                }
            }
        } else if c == '\'' {
            // 字符字面量 'x' 或 '\n'；否则是生命周期，原样保留。
            let close = if next == Some('\\') {
                (i + 3..chars.len().min(i + 12)).find(|&k| chars[k] == '\'')
            } else {
                (chars.get(i + 2) == Some(&'\'')).then_some(i + 2)
            };
            match close {
                Some(end) => {
                    out.extend(std::iter::repeat_n(' ', end + 1 - i));
                    i = end + 1;
                }
                None => {
                    out.push(c);
                    i += 1;
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<String> {
        unsafe_uses(source).into_iter().map(|(_, w)| w).collect()
    }

    #[test]
    fn real_unsafe_uses_are_found_with_line_numbers() {
        let src = "fn a() {}\nfn b() { unsafe { x() } }\npub unsafe fn c() {}\nunsafe impl Send for T {}\n#[unsafe(no_mangle)]\nunsafe extern \"C\" {}\nunsafe trait U {}\nlet v =\n    unsafe\n    { y() };";
        let found = unsafe_uses(src);
        let lines: Vec<usize> = found.iter().map(|(l, _)| *l).collect();
        assert_eq!(lines, vec![2, 3, 4, 5, 6, 7, 9]);
        assert_eq!(
            kinds(src),
            vec![
                "unsafe 块",
                "unsafe fn",
                "unsafe impl",
                "#[unsafe(...)] 属性",
                "unsafe extern",
                "unsafe trait",
                "unsafe（后接下一行）"
            ]
        );
    }

    #[test]
    fn comments_strings_and_identifiers_are_not_unsafe_code() {
        let src = r##"
            // 本工作区禁用 unsafe { 这只是注释 }
            /* unsafe fn 在块注释里 /* 嵌套 unsafe {} */ 仍是注释 */
            /// 文档注释：unsafe impl
            let s = "unsafe { not code }";
            let r = r#"unsafe fn x() {}"#;
            let c = '"'; let lt: &'static str = "";
            let unsafe_code = 1; let not_unsafe = unsafe_code;
            fn is_unsafe() {}
        "##;
        assert_eq!(kinds(src), Vec::<String>::new());
    }

    #[test]
    fn manifests_must_inherit_workspace_lints() {
        assert!(inherits_workspace_lints(
            "[package]\nname = \"x\"\n\n[lints]\nworkspace = true\n"
        ));
        assert!(!inherits_workspace_lints(
            "[package]\nname = \"x\"\n\n[lints.rust]\nunsafe_code = \"allow\"\n"
        ));
        assert!(!inherits_workspace_lints(
            "[package]\nworkspace = true\n[lints]\n"
        ));
    }
}
