//! 真实文件能不能改。
//!
//! 逐个打开文件，对抽到的每个主题真的执行删除、加同级、加子主题，再撤销。
//! 功能清单只能说明命令存在，这里回答用户关心的事：我自己的文件改得动吗。

use crate::Result;
use mm_model::Slot;
use mm_session::{Access, Session};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// 每份文件最多抽多少个主题，按出现顺序均匀地抽。
const SAMPLE: usize = 400;

#[derive(Default)]
pub struct Tally {
    pub files: usize,
    /// 抽到的主题都能删、能加同级和子主题。
    pub full: usize,
    pub partial: usize,
    /// 只读，但能转成可编辑副本（旧版 XML）。
    pub convertible: usize,
    pub read_only: usize,
    pub refusals: Vec<String>,
}

enum Verdict {
    Full,
    Partial(String),
    Convertible,
    ReadOnly,
}

/// 命令行入口：`cargo xtask editable [目录]`，不给目录时用样本库。
pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let dir = args.first().map_or(root.join("corpus/real"), PathBuf::from);
    let tally = measure(&dir)?;
    println!("{}", table(&tally));
    for refusal in tally.refusals.iter().take(20) {
        println!("  {refusal}");
    }
    Ok(())
}

pub fn measure(dir: &Path) -> Result<Tally> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "xmind"))
        .collect();
    files.sort();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let mut results: Vec<(usize, Verdict)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = files.get(i) else {
                            return done;
                        };
                        done.push((i, probe(path)));
                    }
                })
            })
            .collect();
        let joined = handles.into_iter().map(|h| h.join());
        joined.collect::<std::result::Result<Vec<_>, _>>()
    })
    .map_err(|_| "检查线程崩溃")?
    .into_iter()
    .flatten()
    .collect();
    results.sort_by_key(|(i, _)| *i);

    let mut tally = Tally {
        files: files.len(),
        ..Tally::default()
    };
    for (i, verdict) in results {
        match verdict {
            Verdict::Full => tally.full += 1,
            Verdict::Convertible => tally.convertible += 1,
            Verdict::ReadOnly => tally.read_only += 1,
            Verdict::Partial(reason) => {
                tally.partial += 1;
                let name = files[i].file_name().unwrap_or_default().to_string_lossy();
                tally.refusals.push(format!("{name}：{reason}"));
            }
        }
    }
    Ok(tally)
}

fn probe(path: &Path) -> Verdict {
    let Ok(mut session) = Session::open(path) else {
        return Verdict::ReadOnly;
    };
    if !matches!(session.access(), Access::Editable) {
        return match std::fs::read(path).map(|b| mm_format_xmind::convert_legacy(&b).is_ok()) {
            Ok(true) => Verdict::Convertible,
            _ => Verdict::ReadOnly,
        };
    }
    let mut topics = Vec::new();
    for sheet in session.doc().sheets() {
        for (depth, key) in session.doc().walk(sheet.root).enumerate() {
            if let Some(topic) = session.doc().topic(key) {
                let ordinary = depth > 0 && *topic.slot() == Slot::Attached;
                topics.push((topic.id.to_string(), depth > 0, ordinary));
            }
        }
    }
    let step = topics.len().div_ceil(SAMPLE).max(1);
    for (id, deletable, ordinary) in topics.into_iter().step_by(step) {
        // 中心主题不能删，概要、标注和自由主题没有同级，这是规则，不算改不了。
        let edits = [
            (
                "topic.addChild",
                json!({"parent": id, "title": "新主题"}),
                true,
            ),
            (
                "topic.addSibling",
                json!({"topic": id, "title": "新主题"}),
                ordinary,
            ),
            ("topic.delete", json!({"topic": id}), deletable),
        ];
        for (command, args, applies) in edits {
            if !applies {
                continue;
            }
            let args = args.as_object().cloned().unwrap_or_default();
            if let Err(error) = session.run(command, &args) {
                return Verdict::Partial(format!("{command}：{error}"));
            }
            if let Err(error) = session.run("edit.undo", &Default::default()) {
                return Verdict::Partial(format!("撤销 {command}：{error}"));
            }
        }
    }
    Verdict::Full
}

pub fn table(t: &Tally) -> String {
    let row = |name: &str, n: usize| {
        let percent = n as f64 * 100.0 / t.files.max(1) as f64;
        format!("| {name} | {n} | {percent:.0}% |\n")
    };
    format!(
        "| {} 份文件 | 份数 | 占比 |\n|---|---:|---:|\n{}{}{}{}",
        t.files,
        row("抽到的主题都能删、能加同级和子主题", t.full),
        row("能打开编辑，但有主题改不了", t.partial),
        row("旧版 XML：只读，可以转成可编辑副本", t.convertible),
        row("只能看", t.read_only),
    )
}
