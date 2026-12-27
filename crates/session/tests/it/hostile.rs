//! 喂坏文件：把真实样本随机弄坏，再打开、排版、导出、修改、保存。
//!
//! 守住的是「损坏的文件是正常输入」：可以打不开，可以只读，但不能崩溃、不能卡住；
//! 能改的文件，改完要能存、存完读回一样；没改的要一个字节不变。
//! 平时跑少量，要深挖就设 `RAMO_HOSTILE_CASES` 和 `RAMO_HOSTILE_SEED`。

use crate::sweep::Rng;
use crate::*;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Instant;

/// 导入用的好文件，弄坏之后再导入。
const IMPORTS: &[(&str, &str, &str)] = &[
    (
        "import.word",
        "docx",
        "<w:document xmlns:w=\"w\" xmlns:r=\"r\"><w:body><w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t>一</w:t><w:br/></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val=\"2\"/><w:numId w:val=\"1\"/></w:numPr><w:ind w:left=\"720\"/></w:pPr><w:hyperlink r:id=\"a\"><w:r><w:t>二</w:t></w:r></w:hyperlink></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>三</w:t></w:r></w:p></w:tc><w:tc><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl><w:sdt><w:sdtContent><w:p><w:r><w:t>四</w:t></w:r></w:p></w:sdtContent></w:sdt></w:body></w:document>",
    ),
    (
        "import.markdown",
        "md",
        "# 甲\n\n- [x] 乙\n  - **丙** [链接](http://a.b)\n\n1. 丁\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\ncode\n```\n> 引\n![图](a.png)\n$x^2$\n",
    ),
    (
        "import.csv",
        "csv",
        "任务,负责人,开始,上级\n甲,\"张三,李四\",2026/12/1,\n乙,,12:30,甲\n\"丙\n二\",x,,乙\n",
    ),
    (
        "import.opml",
        "opml",
        "<?xml version=\"1.0\"?><opml version=\"2.0\"><head><title>t</title></head><body><outline text=\"a\" _note=\"n\"><outline text=\"b\" url=\"http://a\"/></outline></body></opml>",
    ),
    (
        "import.freeMind",
        "mm",
        "<map version=\"1.0.1\"><node TEXT=\"a\" ID=\"1\" COLOR=\"#ff0000\"><edge COLOR=\"#00ff00\"/><node TEXT=\"b\" FOLDED=\"true\" LINK=\"http://a\"><icon BUILTIN=\"full-1\"/><richcontent TYPE=\"NOTE\"><html><body><p>x</p></body></html></richcontent><arrowlink DESTINATION=\"1\"/></node></node></map>",
    ),
    (
        "import.otherMindMap",
        "json",
        "{\"root\":{\"data\":{\"text\":\"a\",\"note\":\"n\",\"priority\":1},\"children\":[{\"data\":{\"text\":\"b\"},\"children\":[]}]}}",
    ),
    (
        "import.otherMindMap",
        "xml",
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>canvas</key><dict><key>mindMaps</key><array><dict><key>mainNode</key><dict><key>title</key><dict><key>text</key><string>a</string></dict><key>subnodes</key><array/></dict></dict></array></dict></dict></plist>",
    ),
    (
        "import.pasteContent",
        "",
        "甲\n\t乙\n\t\t丙\n- a\n  - b\nhttps://a.b/c\n",
    ),
    (
        "import.customTheme",
        "xtheme",
        "{\"name\":\"n\",\"map\":{\"id\":\"1\",\"properties\":{\"svg:fill\":\"#ffffff\"}},\"centralTopic\":{\"id\":\"2\",\"properties\":{\"fo:font-size\":\"30pt\"}}}",
    ),
];

fn odd(rng: &mut Rng) -> Value {
    let deep = |n: usize| {
        (0..n).fold(json!(1), |v, i| {
            if i % 2 == 0 {
                json!([v])
            } else {
                json!({"a": v})
            }
        })
    };
    match rng.below(18) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!(-1),
        3 => json!(u64::MAX),
        4 => json!(i64::MIN),
        5 => json!(1e300),
        6 => json!(-1e-300),
        7 => json!(""),
        8 => json!("很长 ".repeat(3000)),
        9 => json!("\u{202e}\u{0}\n\t👩‍👩‍👧é\u{feff}"),
        10 => json!([]),
        11 => json!({}),
        12 => deep(200),
        13 => json!("(0,99999999999999999999)"),
        14 => json!("(-1,-5)"),
        15 => json!("99999999999pt"),
        16 => json!("xap:resources/../../../etc/passwd"),
        _ => json!([null, 1, "a", {}, []]),
    }
}

/// 随机走到树里一处，改掉、删掉、复制或和别处调换。
fn mutate(rng: &mut Rng, root: &mut Value) {
    let mut at = root;
    let mut depth = 0;
    loop {
        depth += 1;
        let stop = depth > 2 && rng.chance(18);
        let step = match &*at {
            Value::Object(map) if !map.is_empty() && !stop => {
                let keys: Vec<String> = map.keys().cloned().collect();
                Some(rng.pick(&keys).clone())
            }
            Value::Array(list) if !list.is_empty() && !stop => {
                Some(rng.below(list.len()).to_string())
            }
            _ => None,
        };
        let Some(step) = step else {
            *at = odd(rng);
            return;
        };
        let here = rng.below(100);
        match at {
            Value::Object(map) => {
                if here < 6 {
                    map.shift_remove(&step);
                    return;
                }
                if here < 9 {
                    map.insert(step, odd(rng));
                    return;
                }
                at = map.get_mut(&step).unwrap();
            }
            Value::Array(list) => {
                let i: usize = step.parse().unwrap();
                match here {
                    0..4 => {
                        list.remove(i);
                        return;
                    }
                    // 整项复制，编号跟着重复。
                    4..9 => {
                        let twin = list[i].clone();
                        list.push(twin);
                        return;
                    }
                    9..12 => {
                        let n = list.len();
                        list.swap(i, rng.below(n));
                        return;
                    }
                    _ => at = &mut list[i],
                }
            }
            _ => return,
        }
    }
}

fn scramble(rng: &mut Rng, bytes: &mut Vec<u8>) {
    for _ in 0..=rng.below(4) {
        if bytes.is_empty() {
            return;
        }
        let i = rng.below(bytes.len());
        match rng.below(6) {
            0 => bytes[i] ^= 1 << rng.below(8),
            1 => bytes[i] = rng.next() as u8,
            2 => bytes.truncate(i),
            3 => {
                let end = (i + 1 + rng.below(40)).min(bytes.len());
                bytes.drain(i..end);
            }
            4 => {
                let end = (i + 1 + rng.below(60)).min(bytes.len());
                let part = bytes[i..end].to_vec();
                let times = 1 + rng.below(300);
                let grown: Vec<u8> = part
                    .iter()
                    .copied()
                    .cycle()
                    .take(part.len() * times)
                    .collect();
                bytes.splice(i..i, grown);
            }
            _ => {
                let word: &[u8] = rng.pick(&[
                    b"\0".as_slice(),
                    b"\xff\xfe",
                    b"<",
                    b"&",
                    b"]]>",
                    b"{{{{[[[[",
                    b"\"",
                    b"\\u",
                    b"&#x0;",
                    b"99999999999",
                    b"\r",
                    "\u{2028}".as_bytes(),
                ]);
                bytes.splice(i..i, word.iter().copied());
            }
        }
    }
}

fn save(s: &mut Session, to: &Path) -> Result<Value, CommandError> {
    run(s, "file.saveAs", json!({"path": to.to_str().unwrap()}))
}

struct Report(BTreeMap<String, String>);

impl Report {
    fn guard<T>(&mut self, what: &str, told: &str, f: impl FnOnce() -> T) -> Option<T> {
        let begin = Instant::now();
        let done = catch_unwind(AssertUnwindSafe(f)).ok();
        if done.is_none() {
            self.0
                .entry(format!("崩溃 {what}"))
                .or_insert_with(|| told.into());
        }
        if begin.elapsed().as_secs() >= 5 {
            self.0
                .entry(format!("太慢 {what}"))
                .or_insert_with(|| format!("{:?} {told}", begin.elapsed()));
        }
        done
    }
}

/// 一份打开了的坏文件：看、导出、改、存，全走一遍。
fn use_it(
    rng: &mut Rng,
    s: &mut Session,
    original: &[u8],
    dir: &Path,
    told: &str,
    bad: &mut Report,
) {
    if let Err(why) = s.doc().check() {
        bad.0
            .entry("打开后结构不自洽".into())
            .or_insert(format!("{why} {told}"));
    }
    let same = dir.join("same.xmind");
    let _ = std::fs::remove_file(&same);
    if let Some(saved) = bad.guard("原样另存", told, || save(s, &same)) {
        match saved {
            Ok(_) if std::fs::read(&same).unwrap() != original => {
                bad.0.entry("没改却变了字节".into()).or_insert(told.into());
            }
            Err(e) => {
                bad.0
                    .entry("没改却存不了".into())
                    .or_insert(format!("{e} {told}"));
            }
            Ok(_) => {}
        }
    }
    for i in 0..s.doc().sheets().len().min(3) {
        bad.guard("排版", told, || {
            mm_layout::layout_sheet(
                s.doc(),
                i,
                &mm_layout::EstimateMeasurer,
                &Default::default(),
            )
        });
    }
    let out = |ext: &str| json!({"path": dir.join(format!("out.{ext}")).to_str().unwrap(), "overwrite": true});
    let views: Vec<(&str, Value)> = vec![
        ("doc.stats", json!({})),
        ("gantt.open", json!({"enabled": true})),
        ("file.export.svg", out("svg")),
        ("export.pdf", out("pdf")),
        ("export.word", out("docx")),
        ("export.excel", out("xlsx")),
        ("export.powerpoint", out("pptx")),
        ("export.markdown", out("md")),
        ("export.opml", out("opml")),
        ("export.taskCalendar", out("ics")),
        ("export.taskExcel", out("xlsx")),
        ("export.webPage", out("html")),
    ];
    for _ in 0..4 {
        let (id, args) = rng.pick(&views);
        bad.guard(id, told, || run(s, id, args.clone()).map(drop).ok());
    }
    if s.access() != &mm_session::Access::Editable {
        return;
    }
    let before = s.doc().clone();
    let ids: Vec<String> = s
        .doc()
        .sheets()
        .iter()
        .map(|x| x.root)
        .flat_map(|k| s.doc().walk(k))
        .filter_map(|k| Some(s.doc().topic(k)?.id.clone()))
        .collect();
    let topic = rng.pick(&ids).clone();
    let edits: Vec<(&str, Value)> = vec![
        ("topic.addChild", json!({"parent": topic, "title": "新"})),
        ("topic.delete", json!({"topic": topic})),
        ("topic.duplicate", json!({"topic": topic})),
        ("topic.setTitle", json!({"topic": topic, "title": "改"})),
        ("insert.task", json!({"topic": topic, "progress": 0.5})),
        ("insert.label", json!({"topic": topic, "label": "签"})),
        (
            "insert.marker",
            json!({"topic": topic, "marker": "star-red"}),
        ),
        ("boundary.add", json!({"topic": [topic]})),
        ("topic.addSummary", json!({"topic": topic})),
    ];
    let mut steps = 0;
    let mut made = Vec::new();
    for _ in 0..4 {
        let (id, args) = rng.pick(&edits);
        if let Some(Some(_)) = bad.guard(id, told, || run(s, id, args.clone()).ok())
            && !s.doc().content_eq(&before)
        {
            steps += 1;
            made.push(format!("{id} {args}"));
        }
    }
    if let Err(why) = s.doc().check() {
        bad.0
            .entry("修改后结构不自洽".into())
            .or_insert(format!("{why} {told}"));
        return;
    }
    let edited = dir.join("edited.xmind");
    let _ = std::fs::remove_file(&edited);
    match bad.guard("改后保存", told, || save(s, &edited)) {
        Some(Ok(_)) => match Session::open(&edited) {
            Ok(back) if !back.doc().content_eq(s.doc()) => {
                bad.0.entry("存了再开不一样".into()).or_insert(told.into());
            }
            Err(e) => {
                bad.0
                    .entry("存了打不开".into())
                    .or_insert(format!("{e} {told}"));
            }
            Ok(_) => {}
        },
        Some(Err(e)) => {
            if let Ok(keep) = std::env::var("RAMO_HOSTILE_KEEP") {
                std::fs::write(&keep, original).unwrap();
            }
            bad.0
                .entry(format!("能改却存不了 {e}"))
                .or_insert_with(|| format!("{told} {made:?}"));
        }
        None => {}
    }
    for _ in 0..steps {
        while s.can_undo() {
            if run(s, "edit.undo", json!({})).is_err() {
                bad.0.entry("撤销失败".into()).or_insert(told.into());
                return;
            }
        }
    }
    if !s.doc().content_eq(&before) {
        bad.0.entry("撤销没有还原".into()).or_insert(told.into());
    }
}

#[test]
fn damaged_files_never_crash_hang_or_lose_data() {
    let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let cases = env("RAMO_HOSTILE_CASES").unwrap_or(150);
    let mut rng = Rng(env("RAMO_HOSTILE_SEED").unwrap_or(20_261_222) | 1);
    let dir = std::env::temp_dir().join(format!("mm-hostile-{}-{}", std::process::id(), rng.0));
    std::fs::create_dir_all(&dir).unwrap();
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut whole = Vec::new();
    for sub in ["real", "synthetic"] {
        for entry in std::fs::read_dir(corpus.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "xmind") {
                whole.push((
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read(&path).unwrap(),
                ));
            }
        }
    }
    whole.sort();
    // 正文单独拿出来，好在里面动手脚。
    let bodies: Vec<(String, Value)> = whole
        .iter()
        .filter_map(|(name, bytes)| {
            let opened = mm_format_xmind::open(bytes.clone()).ok()?;
            let text = opened.package.entry_bytes("content.json").ok()??;
            Some((name.clone(), serde_json::from_slice(&text).ok()?))
        })
        .collect();
    assert!(bodies.len() >= 8, "样本少了：{}", bodies.len());

    let mut bad = Report(BTreeMap::new());
    let (mut opened, mut editable, mut imported) = (0, 0, 0);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| println!("崩溃 {info}")));
    for case in 0..cases {
        match case % 5 {
            // 包本身坏了。
            0 => {
                let (name, bytes) = rng.pick(&whole);
                let mut bytes = bytes.clone();
                scramble(&mut rng, &mut bytes);
                let told = format!("包 {name} 第 {case} 份");
                if let Some(Ok(mut s)) =
                    bad.guard("打开", &told, || Session::from_bytes(bytes.clone()))
                {
                    opened += 1;
                    use_it(&mut rng, &mut s, &bytes, &dir, &told, &mut bad);
                }
            }
            // 包是好的，里面的内容不对。
            1..=3 => {
                let (name, body) = rng.pick(&bodies);
                let mut body = body.clone();
                for _ in 0..=rng.below(5) {
                    mutate(&mut rng, &mut body);
                }
                let text = serde_json::to_vec(&body).unwrap();
                let bytes = stored_zip(&[
                    ("content.json", &text),
                    ("metadata.json", b"{}"),
                    (
                        "manifest.json",
                        br#"{"file-entries":{"content.json":{},"metadata.json":{}}}"#,
                    ),
                ]);
                std::fs::write(dir.join("last.json"), &text).unwrap();
                let told = format!("内容 {name} 第 {case} 份");
                if let Some(Ok(mut s)) =
                    bad.guard("打开", &told, || Session::from_bytes(bytes.clone()))
                {
                    opened += 1;
                    editable += usize::from(s.access() == &mm_session::Access::Editable);
                    use_it(&mut rng, &mut s, &bytes, &dir, &told, &mut bad);
                }
            }
            // 别家软件的文件。
            _ => {
                let (id, ext, good) = rng.pick(IMPORTS);
                let mut bytes = good.as_bytes().to_vec();
                scramble(&mut rng, &mut bytes);
                let told = format!(
                    "{id} 第 {case} 份：{}",
                    String::from_utf8_lossy(&bytes)
                        .chars()
                        .take(300)
                        .collect::<String>()
                );
                let mut s = Session::blank_seeded(rng.next());
                let args = if ext.is_empty() {
                    json!({"text": String::from_utf8_lossy(&bytes), "topic": root(&mut s, 0)})
                } else {
                    let path = dir.join(format!("bad.{ext}"));
                    let packed = stored_zip(&[("word/document.xml", &bytes)]);
                    let whole = if *ext == "docx" { &packed } else { &bytes };
                    std::fs::write(&path, whole).unwrap();
                    json!({"path": path.to_str().unwrap()})
                };
                if let Some(Ok(_)) = bad.guard(id, &told, || run(&mut s, id, args)) {
                    imported += 1;
                    if let Err(why) = s.doc().check() {
                        bad.0
                            .entry(format!("{id} 导入后结构不自洽"))
                            .or_insert(format!("{why} {told}"));
                    }
                    bad.guard("导入后排版", &told, || {
                        mm_layout::layout_sheet(
                            s.doc(),
                            s.doc().sheets().len() - 1,
                            &mm_layout::EstimateMeasurer,
                            &Default::default(),
                        )
                    });
                    let to = dir.join("imported.xmind");
                    let _ = std::fs::remove_file(&to);
                    if let Some(Err(e)) = bad.guard("导入后保存", &told, || save(&mut s, &to))
                    {
                        bad.0
                            .entry(format!("{id} 导入后存不了"))
                            .or_insert(format!("{e} {told}"));
                    }
                }
            }
        }
    }
    std::panic::set_hook(hook);
    std::fs::remove_dir_all(&dir).unwrap();
    println!("坏文件 {cases} 份：打开 {opened}（能改 {editable}），导入 {imported}");
    let list: Vec<String> = bad
        .0
        .iter()
        .map(|(k, v)| format!("{k}\n     {v}"))
        .collect();
    assert!(
        list.is_empty(),
        "共 {} 处毛病：\n{}",
        list.len(),
        list.join("\n")
    );
    assert!(opened > 0 && imported > 0);
}
