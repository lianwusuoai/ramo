//! 从立项文档生成多画布合成样本。只写规划，不读写用户的工作文件。
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs::{File, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const OVERVIEW: &str = include_str!("../../README.md");
const MATRIX: &str = include_str!("../../docs/acceptance.md");

#[derive(Default)]
struct Branch {
    title: String,
    items: Vec<Branch>,
    notes: Option<String>,
    phase: Option<String>,
}

fn branch(title: &str) -> Branch {
    Branch {
        title: title.into(),
        ..Branch::default()
    }
}

fn fields(line: &str) -> Vec<&str> {
    line.trim_matches('|').split('|').map(str::trim).collect()
}

fn plan(overview: &str, matrix: &str) -> Result<Vec<Branch>> {
    let mut roadmap = branch("纯 Rust 重写 Xmind");
    let mut counts = BTreeMap::new();
    for line in overview.lines().filter(|s| s.starts_with("| R")) {
        let cells = fields(line);
        let [name, window, goal] = cells.as_slice() else {
            return Err(format!("阶段栏格式错误，{line}").into());
        };
        let key = name.split_whitespace().next().ok_or("阶段名为空")?;
        if counts.insert(key, 0usize).is_some() {
            return Err(format!("重复阶段 {key}").into());
        }
        let mut stage = branch(name);
        stage.items.push(branch(window));
        for task in goal.split('，') {
            stage.items.push(branch(task));
        }
        roadmap.items.push(stage);
    }
    if roadmap.items.is_empty() {
        return Err("没有找到阶段表".into());
    }

    let mut sheets: Vec<Branch> = Vec::new();
    let mut ids = HashSet::new();
    for line in matrix.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            sheets.push(branch(name));
        } else if let Some(group) = line.strip_prefix("### ") {
            sheets
                .last_mut()
                .ok_or("任务分组缺画布")?
                .items
                .push(branch(group));
        } else if line.starts_with('|') && !line.starts_with("|---") && !line.starts_with("| 编号 ")
        {
            let cells = fields(line);
            let [id, phase, name, action, mac, windows] = cells.as_slice() else {
                return Err(format!("验收栏格式错误，{line}").into());
            };
            if cells.contains(&"")
                || !matches!(id.as_bytes(), [b'A'..=b'Z', b'0'..=b'9', b'0'..=b'9'])
            {
                return Err(format!("编号格式错误或内容为空，{line}").into());
            }
            if !ids.insert(*id) {
                return Err(format!("重复任务 {id}").into());
            }
            *counts
                .get_mut(*phase)
                .ok_or_else(|| format!("未知阶段 {phase}"))? += 1;
            let mut task = branch(&format!("{id} · {name}"));
            task.phase = Some(phase.to_string());
            task.notes = Some(format!("{phase}　Mac {mac}　Windows {windows}\n\n{action}"));
            sheets
                .last_mut()
                .and_then(|s| s.items.last_mut())
                .ok_or("任务缺分组")?
                .items
                .push(task);
        }
    }
    if sheets.is_empty()
        || sheets
            .iter()
            .any(|s| s.items.is_empty() || s.items.iter().any(|g| g.items.is_empty()))
    {
        return Err("画布或分组缺少任务".into());
    }
    for stage in &mut roadmap.items {
        let key = stage.title.split_whitespace().next().ok_or("缺阶段")?;
        stage.notes = Some(format!(
            "本阶段新增 {} 组任务，每组均需 Mac 和 Windows 分别验收。",
            counts[key]
        ));
    }
    roadmap.notes = Some(format!(
        "共 {} 组验收。切换画布查看各项，主题备注中列出具体验收动作和双端状态。",
        ids.len()
    ));
    sheets.insert(0, roadmap);
    Ok(sheets)
}

fn next_id(counter: &mut u64) -> String {
    *counter += 1;
    format!("{:026x}", *counter)
}

fn topic(branch: &Branch, counter: &mut u64) -> Value {
    let mut data = json!({"class":"topic","id":next_id(counter),"title":branch.title});
    if let Some(txt) = &branch.notes {
        data["notes"] = json!({"plain":{"content":txt}});
    }
    if let Some(phase) = &branch.phase {
        data["labels"] = json!([phase]);
    }
    if !branch.items.is_empty() {
        let children: Vec<_> = branch.items.iter().map(|b| topic(b, counter)).collect();
        data["children"] = json!({"attached":children});
    }
    data
}

fn entries(sheets: &[Branch]) -> [(&'static str, Value); 3] {
    let mut counter = 0;
    let mut content = Vec::new();
    for (i, b) in sheets.iter().enumerate() {
        let sid = next_id(&mut counter);
        let mut root = topic(b, &mut counter);
        root["structureClass"] = json!("org.xmind.ui.logic.right");
        let title = if i == 0 { "重构路线" } else { &b.title };
        content.push(json!({"class":"sheet","id":sid,"title":title,"rootTopic":root}));
    }
    let metadata = json!({"creator":{"name":"plan-map","version":env!("CARGO_PKG_VERSION")},"activeSheetId":content[0]["id"]});
    let manifest = json!({"file-entries":{"content.json":{},"metadata.json":{}}});
    [
        ("content.json", Value::Array(content)),
        ("metadata.json", metadata),
        ("manifest.json", manifest),
    ]
}

fn encode(entries: &[(&str, Value)]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        zip.start_file(*name, options)?;
        zip.write_all(&serde_json::to_vec(data)?)?;
    }
    Ok(zip.finish()?.into_inner())
}

fn verify(input: impl Read + std::io::Seek, expected: &[(&str, Value)]) -> Result<()> {
    let mut zip = ZipArchive::new(input)?;
    if zip.len() != expected.len() {
        return Err("条目数量与规划不符".into());
    }
    for (name, data) in expected {
        let mut bytes = Vec::new();
        zip.by_name(name)?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 8 * 1024 * 1024 || serde_json::from_slice::<Value>(&bytes)? != *data {
            return Err(format!("{name} 与规划不符").into());
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (check, path) = match args.as_slice() {
        [path] if path != "--check" => (false, Path::new(path)),
        [flag, path] if flag == "--check" => (true, Path::new(path)),
        _ => return Err("用法为 plan-map [--check] 规划文件.xmind".into()),
    };
    let sheets = plan(OVERVIEW, MATRIX)?;
    let files = entries(&sheets);
    if !check {
        let buf = encode(&files)?;
        verify(Cursor::new(&buf), &files)?;
        let mut out = OpenOptions::new().create_new(true).write(true).open(path)?;
        out.write_all(&buf)?;
        out.sync_all()?;
    }
    verify(File::open(path)?, &files)?;
    println!(
        "{} 共 {} 张画布，规划内容比对通过。",
        path.display(),
        sheets.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_prepared_document() -> Result<()> {
        let sheets = plan(OVERVIEW, MATRIX)?;
        let files = entries(&sheets);
        let buf = encode(&files)?;
        verify(Cursor::new(&buf), &files)?;
        let mut changed = files;
        changed[0].1[0]["rootTopic"]["title"] = json!("不同的内容");
        assert!(verify(Cursor::new(&buf), &changed).is_err());
        Ok(())
    }

    #[test]
    fn keeps_chinese_status_and_action() -> Result<()> {
        let sheets = plan(
            "| R1 试用 | 两周 | 编辑，保存 |",
            "## 画布\n### 分组\n| F01 | R1 | 标题 | 另存副本。 | 通过 | 待测 |",
        )?;
        let files = entries(&sheets);
        let task =
            &files[0].1[1]["rootTopic"]["children"]["attached"][0]["children"]["attached"][0];
        assert_eq!(task["title"], "F01 · 标题");
        assert_eq!(
            task["notes"]["plain"]["content"],
            "R1　Mac 通过　Windows 待测\n\n另存副本。"
        );
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_rows() {
        let overview = "| R1 测试 | 第一天 | 核验 |";
        let row = "| F01 | R1 | 标题 | 另存 | 通过 | 待测 |";
        let source = format!("## 画布\n### 分组\n{row}");
        assert!(plan(overview, &format!("{source}\n{row}")).is_err());
        assert!(plan(overview, &source.replace("R1", "R2")).is_err());
        assert!(plan(overview, row).is_err());
        assert!(plan(overview, &source.replace("通过 |", "")).is_err());
    }
}
