//! 用别的导图里的内容：公式引用、嵌入分支，和单独加密的分支。
use super::*;
use serde_json::json;

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ramo-outside-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn titles(s: &Session) -> Vec<String> {
    let doc = s.doc();
    doc.walk(doc.sheets()[0].root)
        .filter_map(|k| doc.topic(k))
        .map(|t| t.title_str().to_owned())
        .collect()
}

#[test]
fn a_formula_uses_a_number_from_another_map_and_follows_it_on_refresh() {
    let dir = folder("formula");
    let price = dir.join("预算.xmind");
    let mut other = Session::blank();
    let r = root(&mut other, 0);
    let unit = add(&mut other, &r, "单价：12");
    let total = add(&mut other, &r, "合计");
    ok(
        &mut other,
        "formula.set",
        json!({"topic": total, "expr": "[单价] * 2"}),
    );
    ok(
        &mut other,
        "fields.set",
        json!({"topic": unit, "name": "交货", "value": "2027-01-03"}),
    );
    ok(&mut other, "file.saveAs", json!({"path": price}));

    let mut s = Session::blank();
    ok(&mut s, "file.saveAs", json!({"path": dir.join("主.xmind")}));
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "算");
    let names = ok(&mut s, "formula.outsideNames", json!({"path": price}));
    let names: Vec<&str> = names["names"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["name"].as_str())
        .collect();
    assert_eq!(names, ["单价", "单价@交货", "合计"]);
    let done = ok(
        &mut s,
        "formula.outside",
        json!({"path": price, "name": "合计"}),
    );
    assert_eq!(done["reference"], "[预算!合计]");
    let day = ok(
        &mut s,
        "formula.outside",
        json!({"path": price, "name": "单价@交货"}),
    );
    let expr = format!("{} - 日期(2027-01-01)", day["reference"].as_str().unwrap());
    let set = ok(&mut s, "formula.set", json!({"topic": a, "expr": expr}));
    assert_eq!(set["value"], 2.0);
    let set = ok(
        &mut s,
        "formula.set",
        json!({"topic": a, "expr": "[预算!合计] + 1"}),
    );
    assert_eq!(set["value"], 25.0);
    let missing = json!({"path": price, "name": "没有"});
    assert!(run(&mut s, "formula.outside", missing).is_err());

    ok(
        &mut other,
        "topic.setTitle",
        json!({"topic": unit, "title": "单价：20"}),
    );
    ok(&mut other, "file.save", json!({}));
    let fresh = ok(&mut s, "formula.refresh", json!({}));
    assert_eq!(fresh["changed"], json!(["预算!合计"]));
    let list = ok(&mut s, "formula.list", json!({}));
    assert_eq!(list["formulas"][0]["value"], 41.0);
    // 来源不在了：数还在，也说清楚。
    std::fs::remove_file(&price).unwrap();
    let gone = ok(&mut s, "formula.refresh", json!({}));
    assert_eq!(gone["missing"].as_array().unwrap().len(), 2);
    let list = ok(&mut s, "formula.list", json!({}));
    assert_eq!(list["formulas"][0]["value"], 41.0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_branch_from_another_map_is_embedded_and_refreshed_in_place() {
    let dir = folder("embed");
    let source = dir.join("来源.xmind");
    let mut other = Session::blank();
    let r = root(&mut other, 0);
    let b = add(&mut other, &r, "共用");
    let kid = add(&mut other, &b, "第一版");
    let away = add(&mut other, &r, "外面");
    ok(
        &mut other,
        "insert.topicLink",
        json!({"topic": kid, "target": away}),
    );
    ok(&mut other, "file.saveAs", json!({"path": source}));

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let args = json!({"topic": r, "path": source, "target": b});
    let made = ok(&mut s, "insert.mapBranch", args);
    assert_eq!(made["topics"], 2);
    add(&mut s, &r, "后面");
    assert_eq!(titles(&s)[1..], ["共用", "第一版", "后面"]);

    ok(
        &mut other,
        "topic.setTitle",
        json!({"topic": kid, "title": "第二版"}),
    );
    add(&mut other, &b, "新加的");
    ok(&mut other, "file.save", json!({}));
    let done = ok(&mut s, "branch.refreshEmbedded", json!({}));
    assert_eq!(done["updated"].as_array().unwrap().len(), 1);
    assert_eq!(titles(&s)[1..], ["共用", "第二版", "新加的", "后面"]);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(titles(&s)[1..], ["共用", "第一版", "后面"]);
    std::fs::remove_file(&source).unwrap();
    let gone = ok(&mut s, "branch.refreshEmbedded", json!({}));
    assert_eq!(gone["missing"], json!(["共用"]));
    assert_eq!(titles(&s)[1..], ["共用", "第一版", "后面"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_locked_branch_leaves_nothing_readable_in_the_file() {
    let dir = folder("lock");
    let file = dir.join("a.xmind");
    let picture = dir.join("p.png");
    let mut pixels = image::RgbaImage::new(9, 7);
    pixels.put_pixel(3, 3, image::Rgba([200, 10, 10, 255]));
    pixels.save(&picture).unwrap();
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "工资");
    let kid = add(&mut s, &a, "SECRET-9000");
    ok(
        &mut s,
        "insert.note",
        json!({"topic": kid, "text": "SECRET-NOTE"}),
    );
    ok(
        &mut s,
        "insert.localImage",
        json!({"topic": kid, "path": picture}),
    );
    add(&mut s, &r, "别的");
    let locked = ok(
        &mut s,
        "topic.lock",
        json!({"topic": a, "password": "开门", "hint": "老规矩"}),
    );
    assert_eq!(titles(&s)[1..], ["工资", "别的"]);
    ok(&mut s, "file.saveAs", json!({"path": file}));
    let package = mm_format_xmind::open(std::fs::read(&file).unwrap())
        .unwrap()
        .package;
    let mut names: Vec<String> = package.entries().iter().map(|e| e.name.clone()).collect();
    names.retain(|n| n.starts_with("resources/"));
    assert!(names.is_empty(), "图片还留在文件里：{names:?}");
    let content = package.entry_bytes("content.json").unwrap().unwrap();
    assert!(!String::from_utf8_lossy(&content).contains("SECRET"));

    // 存过之后再撤销，图片也要回来。
    ok(&mut s, "edit.undo", json!({}));
    ok(
        &mut s,
        "file.saveAs",
        json!({"path": dir.join("undone.xmind")}),
    );
    let undone = Session::open(&dir.join("undone.xmind")).unwrap();
    let count = undone.package().entries().iter();
    assert_eq!(
        count.filter(|e| e.name.starts_with("resources/")).count(),
        1
    );
    ok(&mut s, "edit.redo", json!({}));
    ok(&mut s, "file.save", json!({}));
    let again = mm_format_xmind::open(std::fs::read(dir.join("undone.xmind")).unwrap());
    let again = again.unwrap().package;
    assert!(
        !again
            .entries()
            .iter()
            .any(|e| e.name.starts_with("resources/"))
    );
    let manifest = again.entry_bytes("manifest.json").unwrap().unwrap();
    assert!(!String::from_utf8_lossy(&manifest).contains("resources/"));

    let mut back = Session::open(&file).unwrap();
    let id = locked["id"].clone();
    let wrong = json!({"topic": id, "password": "猜的"});
    assert!(run(&mut back, "topic.unlock", wrong).is_err());
    assert_eq!(titles(&back)[1..], ["工资", "别的"]);
    ok(
        &mut back,
        "topic.unlock",
        json!({"topic": id, "password": "开门"}),
    );
    assert_eq!(titles(&back)[1..], ["工资", "SECRET-9000", "别的"]);
    let doc = back.doc();
    let kid = doc.walk(doc.sheets()[0].root).nth(2).unwrap();
    let extra = &doc.topic(kid).unwrap().extra;
    assert_eq!(extra["notes"]["plain"]["content"], "SECRET-NOTE");
    let entry = extra["image"]["src"]
        .as_str()
        .unwrap()
        .strip_prefix("xap:")
        .unwrap();
    assert!(back.package().entry_bytes(entry).unwrap().is_some());
    assert!(run(&mut s, "topic.lock", json!({"topic": r, "password": "x"})).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_map_takes_or_follows_the_look_of_another() {
    let dir = folder("look");
    let house = dir.join("公司.xmind");
    let mut other = Session::blank();
    let r = root(&mut other, 0);
    ok(&mut other, "theme.colorTheme", json!({"id": "bay"}));
    ok(
        &mut other,
        "style.fillColor",
        json!({"topic": r, "value": "#ff0000"}),
    );
    ok(
        &mut other,
        "style.named.save",
        json!({"topic": r, "name": "重点"}),
    );
    ok(
        &mut other,
        "style.fillColor",
        json!({"topic": r, "value": "#00ff00"}),
    );
    ok(
        &mut other,
        "style.named.save",
        json!({"topic": r, "name": "次要"}),
    );
    ok(&mut other, "file.saveAs", json!({"path": house}));
    let look = |s: &Session| s.doc().sheets()[0].extra.get("theme").cloned();
    let theirs = look(&other).unwrap();

    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    ok(
        &mut s,
        "style.fillColor",
        json!({"topic": a, "value": "#0000ff"}),
    );
    ok(
        &mut s,
        "style.named.save",
        json!({"topic": a, "name": "重点"}),
    );
    let mine = look(&s);
    let kept = ok(
        &mut s,
        "look.fromMap",
        json!({"path": house, "keepOwn": true}),
    );
    assert_eq!(kept["styles"], json!(["次要"]));
    let fill = |s: &mut Session| {
        let id = s.doc().find(&a).unwrap();
        s.doc().topic(id).unwrap().extra["style"]["properties"]["svg:fill"].clone()
    };
    assert_eq!(fill(&mut s), "#0000ff");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(look(&s), mine);
    ok(&mut s, "look.follow", json!({"path": house}));
    assert_eq!(look(&s).unwrap(), theirs);
    // 同名的样式照着那边改，用着它的主题一起变。
    assert_eq!(fill(&mut s), "#ff0000");
    let own = dir.join("我的.xmind");
    ok(&mut s, "file.saveAs", json!({"path": own}));

    ok(&mut other, "theme.colorTheme", json!({"id": "mist"}));
    ok(&mut other, "file.save", json!({}));
    let theirs = look(&other).unwrap();
    let mut back = Session::blank();
    ok(&mut back, "file.open", json!({"path": own}));
    assert_eq!(look(&back).unwrap(), theirs);
    assert!(!back.is_dirty() && !back.can_undo());
    ok(&mut back, "look.follow", json!({"enabled": false}));
    std::fs::remove_file(&house).unwrap();
    assert!(run(&mut back, "look.follow", json!({})).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_map_opens_from_a_web_address_in_its_own_tab() {
    use std::io::{Read, Write};
    let dir = folder("url");
    let file = dir.join("网上.xmind");
    let mut other = Session::blank();
    let r = root(&mut other, 0);
    add(&mut other, &r, "网上来的");
    ok(&mut other, "file.saveAs", json!({"path": file}));
    let bytes = std::fs::read(&file).unwrap();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let thread = std::thread::spawn(move || {
        for body in [bytes, b"<html></html>".to_vec()] {
            let (mut stream, _) = server.accept().unwrap();
            let mut buf = [0; 2048];
            let _ = stream.read(&mut buf).unwrap();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    add(&mut s, &r, "手上的");
    let url = format!("http://127.0.0.1:{port}/a.xmind");
    ok(&mut s, "file.openUrl", json!({"url": url}));
    assert_eq!(titles(&s)[1..], ["网上来的"]);
    assert_eq!(s.tabs().count(), 2);
    assert!(s.path().is_none());
    assert!(run(&mut s, "file.openUrl", json!({"url": url})).is_err());
    assert!(run(&mut s, "file.openUrl", json!({"url": "file:///etc/passwd"})).is_err());
    thread.join().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn children_become_a_diagram_that_can_be_drawn_again() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "转化");
    assert!(
        run(
            &mut s,
            "insert.diagram",
            json!({"topic": a, "kind": "funnel"})
        )
        .is_err()
    );
    let mut kids = Vec::new();
    for title in ["访问：1000", "注册：400", "付款：120"] {
        kids.push(add(&mut s, &a, title));
    }
    let image = |s: &Session, id: &str| {
        let topic = s.doc().topic(s.doc().find(id).unwrap()).unwrap();
        topic.extra.get("image").cloned()
    };
    for kind in ["venn", "onion", "pyramid", "funnel"] {
        ok(&mut s, "insert.diagram", json!({"topic": a, "kind": kind}));
        if let Some(dir) = std::env::var_os("RAMO_SHOTS") {
            let src = image(&s, &a).unwrap()["src"].as_str().unwrap().to_owned();
            let bytes = s.package().entry_bytes(src.strip_prefix("xap:").unwrap());
            let to = PathBuf::from(dir).join(format!("diagram-{kind}.png"));
            std::fs::write(to, bytes.unwrap().unwrap()).unwrap();
        }
    }
    let first = image(&s, &a).unwrap();
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": kids[1], "title": "注册：900"}),
    );
    ok(&mut s, "insert.diagram", json!({"topic": a}));
    let second = image(&s, &a).unwrap();
    assert_ne!(first["src"], second["src"]);
    assert_eq!(first["width"], second["width"]);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(image(&s, &a).unwrap(), first);
}

#[test]
fn a_slide_keeps_its_own_depth_and_the_video_shows_real_pages() {
    let dir = folder("slides");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &a, "乙");
    add(&mut s, &b, "丙");
    let first = |s: &mut Session| {
        ok(s, "pitch.presentWindowed", json!({}));
        let items = s.view().pitch.as_ref().unwrap().slides[0].items.clone();
        ok(s, "pitch.exit", json!({}));
        items
    };
    assert_eq!(first(&mut s), ["甲"]);
    ok(
        &mut s,
        "pitch.slideLevels",
        json!({"topic": r, "levels": 3}),
    );
    assert_eq!(first(&mut s), ["甲\n乙 · 丙"]);
    ok(
        &mut s,
        "pitch.slideLevels",
        json!({"topic": r, "levels": 0}),
    );
    assert!(first(&mut s).is_empty());
    ok(&mut s, "pitch.slideLevels", json!({"topic": r}));
    assert_eq!(first(&mut s), ["甲"]);
    ok(&mut s, "pitch.aspectRatio", json!({"ratio": "1:1"}));
    let done = ok(
        &mut s,
        "pitch.video",
        json!({"path": dir.join("a.mp4"), "secondsPerSlide": 1}),
    );
    assert_eq!(
        (&done["width"], &done["height"]),
        (&json!(960), &json!(960))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_board_can_be_split_by_marker() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    add(&mut s, &r, "没有标记也不是任务");
    ok(
        &mut s,
        "insert.marker",
        json!({"topic": a, "marker": "star-red"}),
    );
    let board = ok(&mut s, "kanban.open", json!({"by": "marker"}));
    assert_eq!(board["columns"][0]["id"], "star-red");
    assert_eq!(board["columns"][0]["cards"].as_array().unwrap().len(), 1);
    let to = json!({"topic": a, "column": "flag-blue", "from": "star-red"});
    ok(&mut s, "kanban.move", to);
    let topic = s.doc().topic(s.doc().find(&a).unwrap()).unwrap();
    assert_eq!(topic.extra["markers"], json!([{"markerId": "flag-blue"}]));
}

#[test]
fn maths_in_titles_shows_as_text_only_when_asked() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "$x_1^2$");
    let shown = |s: &Session| {
        let layout = mm_layout::layout_sheet(
            s.doc(),
            0,
            &mm_layout::EstimateMeasurer,
            &mm_layout::Metrics::default(),
        );
        let layout = layout.unwrap();
        let key = s.doc().find(&a).unwrap();
        let node = layout.nodes.iter().find(|n| n.topic == key).unwrap();
        node.wrapped_title.clone()
    };
    assert_eq!(shown(&s), None);
    ok(&mut s, "map.inlineMath", json!({}));
    assert_eq!(shown(&s).as_deref(), Some("x₁²"));
    assert!(titles(&s).contains(&"$x_1^2$".to_owned()));
    ok(&mut s, "map.inlineMath", json!({}));
    assert_eq!(shown(&s), None);
}

#[test]
fn information_moves_between_topics_without_overwriting() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    ok(&mut s, "insert.note", json!({"topic": a, "text": "笔记"}));
    ok(
        &mut s,
        "insert.marker",
        json!({"topic": a, "marker": "star-red"}),
    );
    ok(&mut s, "topic.details", json!({"topic": a, "text": "说明"}));
    let has = |s: &Session, id: &str, key: &str| {
        let topic = s.doc().topic(s.doc().find(id).unwrap()).unwrap();
        topic.extra.contains_key(key)
    };
    let to = |what: &str| json!({"topic": a, "target": b, "what": what});
    ok(&mut s, "topic.moveInfo", to("note"));
    assert!(!has(&s, &a, "notes") && has(&s, &b, "notes"));
    assert!(run(&mut s, "topic.moveInfo", to("note")).is_err());
    ok(&mut s, "insert.note", json!({"topic": a, "text": "又一条"}));
    assert!(run(&mut s, "topic.moveInfo", to("note")).is_err());
    let mut copy = to("markers");
    copy["copy"] = json!(true);
    ok(&mut s, "topic.moveInfo", copy);
    assert!(has(&s, &a, "markers") && has(&s, &b, "markers"));
    ok(&mut s, "topic.moveInfo", to("details"));
    assert!(!has(&s, &a, "extensions") && has(&s, &b, "extensions"));
    ok(
        &mut s,
        "note.background",
        json!({"topic": b, "value": "#FFF2CC"}),
    );
    let key = s.doc().find(&b).unwrap();
    assert!(s.note_color(key).is_some());
    ok(&mut s, "note.background", json!({"topic": b}));
    assert!(s.note_color(key).is_none());
}
