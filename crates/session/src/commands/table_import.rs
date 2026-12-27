//! `import.csv`、`import.excel`：一行一个主题，各列对应到负责人、标签、日期或自定义属性。
//! `preview: true` 只看会怎样对应，不导入；窗口里的对应表靠它。

use super::import_ext::{insert_outline_sheet, read_bounded};
use super::{Args, CommandError, flag, text};
use crate::Session;
use mm_import::{ImportError, Plan, Role, Table};
use serde_json::{Value, json};
use std::path::Path;

/// 工作表的一个部件解压后最多多大，防压缩炸弹。
const MAX_PART_BYTES: u64 = 64 << 20;

pub(super) fn import_csv(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let bytes = match (text(args, "path"), text(args, "text")) {
        (Some(path), None) => read_bounded(Path::new(path))?,
        (None, Some(content)) => content.as_bytes().to_vec(),
        _ => {
            return Err(CommandError::BadArgs(
                "path（文件）和 text（内容）必须给且只给一个".into(),
            ));
        }
    };
    let table = mm_import::csv(&bytes)?;
    import(session, args, &table, Vec::new())
}

pub(super) fn import_excel(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let path = Path::new(text(args, "path").unwrap_or_default());
    let kind = path.extension().and_then(|e| e.to_str());
    let kind = kind.map(str::to_ascii_lowercase).unwrap_or_default();
    if !matches!(kind.as_str(), "xlsx" | "xlsm") {
        return Err(CommandError::BadArgs(
            "只支持 .xlsx 和 .xlsm；旧的 .xls 请先在表格软件里另存为 .xlsx".into(),
        ));
    }
    let bytes = read_bounded(path)?;
    let read = |name: &str| {
        mm_format_xmind::zip_part(&bytes, name, MAX_PART_BYTES)
            .map_err(|e| ImportError::Malformed(e.to_string()))
    };
    let (mut table, names) = mm_import::xlsx(&read, 0)?;
    if let Some(wanted) = args.get("worksheet") {
        let number = wanted.as_u64().and_then(|n| usize::try_from(n).ok());
        let at = match (number, wanted.as_str()) {
            (Some(n), _) => n.checked_sub(1).filter(|i| *i < names.len()),
            (_, Some(name)) => names.iter().position(|n| n == name),
            _ => None,
        };
        let at = at.ok_or_else(|| {
            CommandError::BadArgs(format!("没有这张工作表；现有：{}", names.join("、")))
        })?;
        if at > 0 {
            table = mm_import::xlsx(&read, at)?.0;
        }
    }
    import(session, args, &table, names)
}

fn import(
    session: &mut Session,
    args: &Args,
    table: &Table,
    worksheets: Vec<String>,
) -> Result<Value, CommandError> {
    if table.rows.is_empty() {
        return Err(CommandError::BadArgs("表格里没有内容".into()));
    }
    let mut plan = Plan::guess(table, flag(args, "header"));
    if let Some(columns) = args.get("columns") {
        assign(&mut plan, columns)?;
    }
    let mut result = if flag(args, "preview") == Some(true) {
        json!({ "preview": true })
    } else {
        let path = text(args, "path").map(Path::new);
        let stem = path
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| session.export_word("表格").to_string());
        let outline = mm_import::table_outline(table, &plan, &stem)?;
        let title = text(args, "title").map(str::to_owned);
        let title = title.or_else(|| outline.title.clone()).unwrap_or(stem);
        insert_outline_sheet(session, &outline, title)?
    };
    result["header"] = json!(plan.header);
    result["rows"] = json!(table.rows.len() - usize::from(plan.header));
    result["columns"] = columns_of(table, &plan);
    result["worksheets"] = json!(worksheets);
    Ok(result)
}

/// 每一列的名字、用途和前三个值。
fn columns_of(table: &Table, plan: &Plan) -> Value {
    let first = usize::from(plan.header);
    let columns = plan.columns.iter().enumerate();
    let columns = columns.map(|(c, (name, role))| {
        let cells = (first..table.rows.len()).map(|r| table.cell(r, c));
        let sample = cells.filter(|v| !v.is_empty()).take(3);
        json!({
            "name": name,
            "as": role.as_str(),
            "sample": sample.map(|v| v.text()).collect::<Vec<_>>(),
        })
    });
    Value::Array(columns.collect())
}

/// `{"部门": "level", "3": "assignee"}`：键是列名，或从 1 开始的列号。
fn assign(plan: &mut Plan, columns: &Value) -> Result<(), CommandError> {
    let map = columns.as_object().ok_or_else(|| {
        CommandError::BadArgs("columns 必须是对象，例如 {\"部门\": \"level\"}".into())
    })?;
    for (key, role) in map {
        let role = role.as_str().and_then(Role::parse).ok_or_else(|| {
            let all: Vec<&str> = Role::all().map(Role::as_str).collect();
            CommandError::BadArgs(format!("列的用途只能是 {}", all.join("、")))
        })?;
        let named = plan.columns.iter().position(|(n, _)| n == key.trim());
        let numbered = || key.trim().parse::<usize>().ok()?.checked_sub(1);
        let at = named.or_else(numbered);
        let Some(column) = at.and_then(|i| plan.columns.get_mut(i)) else {
            return Err(CommandError::BadArgs(format!("表格里没有「{key}」这一列")));
        };
        column.1 = role;
    }
    Ok(())
}
