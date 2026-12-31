//! 乱用全部命令：参数从说明、文档和一批刁钻的值里随机取，每一步都核对。
//!
//! 守住的是所有命令共有的承诺：不崩溃；失败就什么也没改；撤销回到原样、重做回到改后；
//! 只读的命令不改文档；改完总能存下来再读回，也总能排版。
//! 平时跑少量步数；要深挖就设 `RAMO_SWEEP_STEPS` 和 `RAMO_SWEEP_SEED`。

use crate::*;
use mm_session::commands::{CommandSpec, Effect, ParamKind, registry};
use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// 会联网、启动别的程序或改系统设置的，不在这里跑。
const OUTSIDE: &[&str] = &[
    "app.setDefaultApp",
    "app.checkForUpdates",
    "app.installUpdate",
    "audio.play",
    "file.openAttachment",
    "home.quickNote",
    "link.refresh",
    "export.copyAsImage",
];

/// 放在临时目录里、给导入和插入用的文件。
const FIXTURES: [(&str, &[u8]); 7] = [
    ("in.md", "# 甲\n\n- 乙\n  - 丙\n\n## 丁\n\n正文\n".as_bytes()),
    ("in.opml", b"<opml version=\"2.0\"><body><outline text=\"a\"><outline text=\"b\"/></outline></body></opml>"),
    ("in.mm", b"<map version=\"1.0.1\"><node TEXT=\"a\"><node TEXT=\"b\"/></node></map>"),
    ("in.txt", "甲\n\t乙\n\t\t丙\n".as_bytes()),
    ("in.wav", b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x10\0data\0\0\0\0"),
    ("in.png", include_bytes!("../../../desktop/assets/icon-32.png")),
    ("in.xmind", include_bytes!("../../../../corpus/real/xmindparser-zen-attachment-callout.xmind")),
];

pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() >> 8) as usize % n.max(1)
    }
    pub(crate) fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.below(list.len())]
    }
    pub(crate) fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// 参数说明里出现过的英文词，多半就是能填的取值。
fn hinted(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || "-_.#:".contains(c)))
        .map(|w| w.trim_matches(['.', ':', '-']))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn ids(session: &Session) -> Vec<String> {
    let doc = session.doc();
    let mut out = Vec::new();
    for sheet in doc.sheets() {
        out.extend(
            doc.walk(sheet.root)
                .filter_map(|k| Some(doc.topic(k)?.id.clone())),
        );
    }
    out
}

/// 文档里别的带 id 的东西：外框、概要、关系线、专区……
fn other_ids(session: &Session) -> Vec<String> {
    fn collect(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Array(list) => list.iter().for_each(|v| collect(v, out)),
            Value::Object(map) => {
                out.extend(map.get("id").and_then(Value::as_str).map(str::to_owned));
                map.values().for_each(|v| collect(v, out));
            }
            _ => {}
        }
    }
    let doc = session.doc();
    let mut out = Vec::new();
    for sheet in doc.sheets() {
        out.push(sheet.id.clone());
        sheet.extra.values().for_each(|v| collect(v, &mut out));
        for key in doc.walk(sheet.root) {
            let extra = &doc.topic(key).unwrap().extra;
            for field in ["boundaries", "summaries"] {
                extra
                    .get(field)
                    .into_iter()
                    .for_each(|v| collect(v, &mut out));
            }
        }
    }
    out
}

fn text_value(rng: &mut Rng, hints: &[String], session: &Session) -> String {
    match rng.below(20) {
        0 => String::new(),
        1 => " \n\t ".into(),
        2 => "很长".repeat(400),
        3 => "👩‍👩‍👧 é \u{202e}abc\u{0} <b>&\"'".into(),
        4 => "-1".into(),
        5 => "1e999".into(),
        6 => "#ff8800".into(),
        7 | 8 => rng.pick(&ids(session)).clone(),
        9 | 10 => {
            let others = other_ids(session);
            others
                .get(rng.below(others.len()))
                .cloned()
                .unwrap_or_default()
        }
        11 => "2026-02-30".into(),
        12 => "文字 text".into(),
        _ if hints.is_empty() => "文字".into(),
        _ => rng.pick(hints).clone(),
    }
}

fn argument(
    rng: &mut Rng,
    name: &str,
    kind: ParamKind,
    hints: &[String],
    s: &Session,
    dir: &Path,
) -> Value {
    match kind {
        ParamKind::Topic => json!(match rng.below(20) {
            0 => "没有这个主题".into(),
            _ => rng.pick(&ids(s)).clone(),
        }),
        ParamKind::TopicSelection => {
            let all = ids(s);
            let n = 1 + rng.below(4);
            json!((0..n).map(|_| rng.pick(&all).clone()).collect::<Vec<_>>())
        }
        ParamKind::Sheet => {
            let beyond = usize::from(rng.chance(5));
            json!(rng.below(s.doc().sheets().len() + beyond))
        }
        ParamKind::Text => {
            let named = ["boundary", "relationship", "summary", "zone", "id"];
            let others = other_ids(s);
            if named.contains(&name) && !others.is_empty() && rng.chance(75) {
                return json!(rng.pick(&others));
            }
            if name == "url" && rng.chance(60) {
                // 本机没人听的端口，马上就会连不上。
                return json!("http://127.0.0.1:9/video.mp4");
            }
            json!(text_value(rng, hints, s))
        }
        ParamKind::Bool => json!(rng.chance(60)),
        ParamKind::Number => {
            let list = [
                0.0, 1.0, -1.0, 0.5, 2.0, 12.0, 37.5, 100.0, 400.0, 1e9, -1e9, 1e300, 1e-300,
            ];
            json!(*rng.pick(&list))
        }
        ParamKind::Index => json!(*rng.pick(&[0u64, 0, 1, 1, 2, 3, 5, 100, u64::MAX])),
        ParamKind::Path => {
            let ends = [
                "xmind",
                "png",
                "svg",
                "pdf",
                "md",
                "opml",
                "html",
                "txt",
                "wav",
                "json",
                "",
                "xlsx",
                "docx",
                "pptx",
                "ics",
                "xtheme",
                "jpg",
                "textbundle",
                "textpack",
            ];
            let name = if rng.chance(55) {
                rng.pick(&FIXTURES).0.to_owned()
            } else {
                format!("f{}.{}", rng.below(6), rng.pick(&ends))
            };
            json!(dir.join(name).to_str().unwrap())
        }
        ParamKind::Json => {
            let id = rng.pick(&ids(s)).clone();
            let list = [
                json!([]),
                json!({}),
                json!([id]),
                json!([[id, id]]),
                json!("文字"),
                json!(-3),
                json!({"x": 10, "y": -20}),
                json!({"x": 1e300, "y": 0, "width": -5, "height": 0}),
                json!([{"text": "a", "bold": true}]),
                json!([["a", "b"], ["c"]]),
                json!([
                    "#112233", "#ff0000", "#00ff00", "#0000ff", "#888888", "#ffffff"
                ]),
                json!([dir.join("in.xmind"), dir.join("in.xmind")]),
                json!([{"command": "topic.setTitle", "args": {"topic": id, "title": "批"}},
                       {"command": "topic.delete", "args": {"topic": id}}]),
                json!([{"id": "topic.addChild", "args": {"parent": id}}]),
            ];
            rng.pick(&list).clone()
        }
    }
}

struct Sweep {
    /// 命令和毛病 → 第一次出现时的说明。
    faults: BTreeMap<String, String>,
    worked: HashMap<&'static str, usize>,
    /// 报错里提到的取值，下次就会填。
    learned: HashMap<&'static str, Vec<String>>,
    last_error: HashMap<&'static str, String>,
    saves: usize,
}

impl Sweep {
    fn fault(&mut self, id: &str, what: &str, detail: String) {
        self.faults
            .entry(format!("{id} · {what}"))
            .or_insert(detail);
    }

    /// 执行一步。文档从此不可信时返回 `false`，换一份新的。
    fn step(&mut self, s: &mut Session, spec: &'static CommandSpec, args: &Value) -> bool {
        let map = args.as_object().unwrap();
        let before = s.doc().clone();
        let could_undo = s.can_undo();
        let told = || args.to_string().chars().take(400).collect::<String>();
        let done = catch_unwind(AssertUnwindSafe(|| s.run(spec.id, map)));
        let Ok(result) = done else {
            self.fault(spec.id, "崩溃", told());
            return false;
        };
        if let Err(why) = s.doc().check() {
            self.fault(spec.id, "文档结构坏了", format!("{why} {}", told()));
            return false;
        }
        let same = s.doc().content_eq(&before);
        if result.is_err() && !same {
            self.fault(spec.id, "失败了却改了文档", told());
            return false;
        }
        if matches!(spec.effect, Effect::Query | Effect::View)
            && !same
            && !matches!(
                spec.id,
                "file.newTab"
                    | "window.list"
                    | "window.prevTab"
                    | "window.nextTab"
                    | "file.closeWindow"
                    | "window.switch"
                    | "window.tabMenu"
                    | "app.closeAllWindows"
            )
        {
            self.fault(spec.id, "只看不改的命令改了文档", told());
            return false;
        }
        if let Err(e) = &result {
            let e = e.to_string();
            let known = self.learned.entry(spec.id).or_default();
            for word in hinted(&e) {
                if known.len() < 80 && !known.contains(&word) {
                    known.push(word);
                }
            }
            self.last_error.insert(spec.id, e);
        }
        if result.is_ok() {
            *self.worked.entry(spec.id).or_default() += 1;
        }
        if spec.effect == Effect::Edit && result.is_ok() && !same {
            let after = s.doc().clone();
            for (id, want) in [("edit.undo", &before), ("edit.redo", &after)] {
                let ran = catch_unwind(AssertUnwindSafe(|| s.run(id, &Default::default())));
                if !matches!(ran, Ok(Ok(_))) {
                    self.fault(spec.id, "撤销或重做失败", format!("{id} {}", told()));
                    return false;
                }
                if !s.doc().content_eq(want) {
                    self.fault(spec.id, "撤销或重做没有还原", format!("{id} {}", told()));
                    return false;
                }
            }
        } else if spec.effect == Effect::Edit && result.is_err() && s.can_undo() != could_undo {
            self.fault(spec.id, "失败了却留下撤销记录", told());
        }
        true
    }

    fn settle(&mut self, s: &mut Session, last: &str, args: &Value, dir: &Path) -> bool {
        let told: String = args.to_string().chars().take(400).collect();
        for i in 0..s.doc().sheets().len() {
            let made = catch_unwind(AssertUnwindSafe(|| {
                mm_layout::layout_sheet(
                    s.doc(),
                    i,
                    &mm_layout::EstimateMeasurer,
                    &Default::default(),
                )
            }));
            let Ok(made) = made else {
                self.fault(last, "排版崩溃", told);
                return false;
            };
            if let Some(layout) = made
                && let Some(n) = layout.nodes.iter().find(|n| {
                    ![n.rect.x, n.rect.y, n.rect.w, n.rect.h]
                        .iter()
                        .all(|v| v.is_finite() && v.abs() < 1e8)
                })
            {
                self.fault(last, "排版出了无效坐标", format!("{:?} {told}", n.rect));
                return false;
            }
        }
        // 每次存成新文件：存过的文件归这份文档，再被别的文档覆盖会（应该）报冲突。
        self.saves += 1;
        let path = dir.join(format!("out-{}.xmind", self.saves));
        let save = json!({"path": path.to_str(), "overwrite": true});
        let saved = catch_unwind(AssertUnwindSafe(|| {
            s.run("file.saveSheetAs", save.as_object().unwrap())
        }));
        let _ = saved.map_err(|_| self.fault(last, "另存画布崩溃", told.clone()));
        let _ = std::fs::remove_file(&path);
        let saved = catch_unwind(AssertUnwindSafe(|| {
            s.run("file.saveAs", save.as_object().unwrap())
        }));
        match saved {
            Err(_) => self.fault(last, "保存崩溃", told),
            Ok(Err(e)) => self.fault(last, "改完存不了", format!("{e} {told}")),
            Ok(Ok(_)) => return true,
        }
        false
    }
}

/// 一份不大、但各种东西都有的导图。主题少，随机挑中对的主题才不难。
fn start(rng: &mut Rng, samples: &[std::path::PathBuf], dir: &Path) -> Session {
    if rng.chance(60) {
        let mut s = Session::blank_seeded(rng.next());
        let top = root(&mut s, 0);
        let kids: Vec<String> = ["teh 甲", "乙", "丙"].map(|t| add(&mut s, &top, t)).into();
        let (a, b) = (&kids[0], &kids[1]);
        let low = add(&mut s, a, "下级");
        let mut floats = Vec::new();
        for i in 0..3 {
            let at = json!({"x": 300 + 90 * i, "y": 200 - 150 * i, "title": "自由"});
            floats.push(ok(&mut s, "topic.addFloating", at)["id"].clone());
        }
        let file = |name: &str| dir.join(name).to_str().unwrap().to_owned();
        for (id, args) in [
            ("boundary.add", json!({"topic": [a, b]})),
            ("topic.addSummary", json!({"topic": a})),
            ("rel.add", json!({"topic": [a, b]})),
            (
                "zone.create",
                json!({"x": 0, "y": 0, "width": 200, "height": 100}),
            ),
            ("topic.addCallout", json!({"topic": [a]})),
            (
                "insert.localImage",
                json!({"topic": a, "path": file("in.png")}),
            ),
            (
                "insert.attachment",
                json!({"topic": b, "path": file("in.txt")}),
            ),
            (
                "insert.audioNote",
                json!({"topic": low, "path": file("in.wav")}),
            ),
            (
                "insert.webLink",
                json!({"topic": kids[2], "url": "http://127.0.0.1:9/"}),
            ),
            ("insert.marker", json!({"topic": a, "marker": "priority-1"})),
            ("insert.label", json!({"topic": a, "label": "文字"})),
            ("insert.note", json!({"topic": low, "text": "笔记"})),
            ("insert.task", json!({"topic": a, "progress": 0.5})),
            ("insert.task", json!({"topic": b})),
            (
                "numbering.setPattern",
                json!({"topic": a, "pattern": "numeral-arabic"}),
            ),
            ("insert.equation", json!({"topic": kids[2], "latex": "x^2"})),
        ] {
            ok(&mut s, id, args);
        }
        return s;
    }
    // 从字节打开，不会碰到样本文件本身。
    let mut s = Session::from_bytes(std::fs::read(rng.pick(samples)).unwrap()).unwrap();
    s.reseed(rng.next());
    s
}

#[test]
fn any_command_with_any_arguments_keeps_its_promises() {
    let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let steps = env("RAMO_SWEEP_STEPS").unwrap_or(1200);
    let mut rng = Rng(env("RAMO_SWEEP_SEED").unwrap_or(20_261_222) | 1);
    let dir = std::env::temp_dir().join(format!("mm-sweep-{}-{}", std::process::id(), rng.0));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in FIXTURES {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/real");
    let samples: Vec<_> = std::fs::read_dir(real)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            Session::from_bytes(std::fs::read(p).unwrap())
                .is_ok_and(|s| matches!(s.access(), Access::Editable) && ids(&s).len() < 400)
        })
        .collect();
    assert!(samples.len() > 5);
    let here = || std::fs::read_dir(".").unwrap().count();
    let files_before = here();
    let specs: Vec<&'static CommandSpec> = registry()
        .iter()
        .filter(|s| {
            !s.id.starts_with("ai.")
                && !s.id.starts_with("print.")
                && !s.id.starts_with("cloud.")
                && !OUTSIDE.contains(&s.id)
                && !matches!(s.id, "edit.undo" | "edit.redo")
        })
        .collect();
    let mut sweep = Sweep {
        faults: BTreeMap::new(),
        worked: HashMap::new(),
        learned: HashMap::new(),
        last_error: HashMap::new(),
        saves: 0,
    };
    let quiet = std::panic::take_hook();
    // 撞出来的崩溃统一汇总，这里只留一行位置。
    std::panic::set_hook(Box::new(|info| println!("崩溃 {info}")));
    let mut s = start(&mut rng, &samples, &dir);
    let mut age = 0;
    for step in 0..steps {
        if age > 60 || ids(&s).is_empty() || ids(&s).len() > 1500 {
            s = start(&mut rng, &samples, &dir);
            age = 0;
        }
        age += 1;
        // 前面按顺序保证每条命令都轮到，后面随机。
        let spec = specs[if step % 2 == 0 {
            (step / 2) as usize % specs.len()
        } else {
            rng.below(specs.len())
        }];
        let hints = |p: &mm_session::commands::ParamSpec| {
            let mut out = hinted(p.doc);
            out.extend(hinted(spec.title));
            // 报错里的取值更可能对，多给几份机会。
            for _ in 0..3 {
                out.extend(sweep.learned.get(spec.id).into_iter().flatten().cloned());
            }
            out
        };
        let mut args = serde_json::Map::new();
        for p in spec.params {
            if p.required || rng.chance(45) {
                args.insert(
                    p.name.into(),
                    argument(&mut rng, p.name, p.kind, &hints(p), &s, &dir),
                );
            }
        }
        let args = Value::Object(args);
        let mut good = sweep.step(&mut s, spec, &args);
        if good && matches!(s.access(), Access::Editable) && (step % 7 == 0 || age > 60) {
            good = sweep.settle(&mut s, spec.id, &args, &dir);
        }
        if !good || !matches!(s.access(), Access::Editable) {
            age = 1000;
        }
    }
    std::panic::set_hook(quiet);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(here(), files_before, "有命令把普通文字参数当成了文件名");
    let never: Vec<&str> = specs
        .iter()
        .map(|s| s.id)
        .filter(|id| !sweep.worked.contains_key(id))
        .collect();
    println!(
        "成功执行过 {} 条，从没成功 {} 条：{never:?}",
        sweep.worked.len(),
        never.len()
    );
    for id in &never {
        let why = sweep.last_error.get(id).map_or("", String::as_str);
        println!("未成 {id}：{why}");
    }
    let list: Vec<String> = sweep
        .faults
        .iter()
        .map(|(k, v)| format!("{k}\n    {v}"))
        .collect();
    assert!(
        list.is_empty(),
        "{} 个毛病：\n{}",
        list.len(),
        list.join("\n")
    );
}
