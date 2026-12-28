//! 联系线上的笔记、主题宽度的上下限、永远展开。
use super::*;
use serde_json::json;

fn placed(s: &Session, id: &str) -> mm_layout::Placed {
    let layout = mm_layout::layout_sheet(s.doc(), 0, &mm_export::FontMeasurer, &Default::default());
    let key = s.doc().find(id).unwrap();
    let mut nodes = layout.unwrap().nodes.into_iter();
    nodes.find(|n| n.topic == key).unwrap()
}

#[test]
fn a_note_on_a_line_keeps_the_end_texts_and_shows_in_the_picture() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let (a, b) = (add(&mut s, &r, "甲"), add(&mut s, &r, "乙"));
    let line = ok(&mut s, "rel.add", json!({"topic": [a, b]}))["id"].clone();
    ok(
        &mut s,
        "rel.endTexts",
        json!({"relationship": line, "startText": "1"}),
    );
    let title = json!({"relationship": line, "title": "依赖"});
    ok(&mut s, "rel.editTitle", title);
    let note = json!({"relationship": line, "text": "为什么 <有关>\n第二行"});
    ok(&mut s, "rel.note", note);
    let layout =
        mm_layout::layout_sheet(s.doc(), 0, &mm_export::FontMeasurer, &Default::default()).unwrap();
    let rel = &layout.relationships[0];
    assert_eq!(rel.end_texts[0].0, "1");
    let (_, (x, y)) = rel.note.clone().unwrap();
    let title = &rel.title.as_ref().unwrap().1;
    assert!(
        x > title.right() && (y - title.center_y()).abs() < 1.0,
        "圆点在标题右边"
    );
    let dir = TempDir::new("line-notes");
    let path = dir.path("图.svg");
    ok(&mut s, "file.export.svg", json!({"path": path}));
    let svg = std::fs::read_to_string(path).unwrap();
    assert!(svg.contains("<title>为什么 &lt;有关&gt;"));

    let seen = ok(&mut s, "rel.note", json!({"relationship": line}));
    assert_eq!(seen["text"], "为什么 <有关>\n第二行");
    ok(
        &mut s,
        "rel.note",
        json!({"relationship": line, "text": ""}),
    );
    let rels = &s.doc().sheets()[0].extra["relationships"][0];
    let left: Vec<_> = rels["extensions"].as_array().unwrap().iter().collect();
    assert_eq!(left.len(), 1, "只去掉笔记，两端的字还在");
    ok(&mut s, "edit.undo", json!({}));
    let seen = ok(&mut s, "rel.note", json!({"relationship": line}));
    assert_eq!(seen["text"], "为什么 <有关>\n第二行");
}

#[test]
fn width_limits_hold_until_a_fixed_width_takes_over() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let short = add(&mut s, &r, "短");
    let long = add(&mut s, &r, &"很长的一段文字".repeat(12));
    let before = placed(&s, &long).rect;
    ok(
        &mut s,
        "topic.widthRange",
        json!({"topic": short, "min": 180}),
    );
    assert!((placed(&s, &short).rect.w - 180.0).abs() < 1.0);
    ok(
        &mut s,
        "topic.widthRange",
        json!({"topic": long, "max": 160}),
    );
    let narrow = placed(&s, &long).rect;
    assert!(narrow.w <= 161.0 && narrow.h > before.h, "{narrow:?}");
    // 上限也能放宽默认的 300。
    ok(
        &mut s,
        "topic.widthRange",
        json!({"topic": long, "max": 600}),
    );
    let wide = placed(&s, &long).rect;
    assert!(wide.w > before.w + 100.0 && wide.w <= 601.0 && wide.h < before.h);
    let crossed = json!({"topic": long, "min": 700});
    assert!(run(&mut s, "topic.widthRange", crossed).is_err());
    ok(&mut s, "topic.width", json!({"topic": short, "width": 90}));
    assert!((placed(&s, &short).rect.w - 90.0).abs() < 1.0);
    ok(&mut s, "topic.widthRange", json!({"topic": long, "max": 0}));
    assert_eq!(placed(&s, &long).rect.w, before.w);
}

#[test]
fn a_kept_open_topic_is_skipped_when_everything_folds() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let (a, b) = (add(&mut s, &r, "甲"), add(&mut s, &r, "乙"));
    add(&mut s, &a, "甲一");
    add(&mut s, &b, "乙一");
    let folded = |s: &Session, id: &str| s.doc().topic(s.doc().find(id).unwrap()).unwrap().folded;
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );
    ok(&mut s, "topic.keepOpen", json!({"topic": a}));
    assert!(!folded(&s, &a), "标上就展开");
    ok(&mut s, "view.toggleFoldAll", json!({}));
    assert_eq!((folded(&s, &a), folded(&s, &b)), (false, true));
    // 能折的都折了，再按一次是展开，不会卡在「还有没折的」。
    ok(&mut s, "view.toggleFoldAll", json!({}));
    assert!(!folded(&s, &b));
    ok(&mut s, "view.foldToLevel", json!({"level": 1}));
    assert_eq!((folded(&s, &a), folded(&s, &b)), (false, true));
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );
    assert!(folded(&s, &a), "自己点仍能折叠");
    ok(
        &mut s,
        "topic.keepOpen",
        json!({"topic": a, "enabled": false}),
    );
    ok(&mut s, "view.foldToLevel", json!({"level": 1}));
    assert!(folded(&s, &a));
}
