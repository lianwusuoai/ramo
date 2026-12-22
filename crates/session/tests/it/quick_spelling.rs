//! 快速记录本和拼写检查。

use crate::*;
use mm_session::spelling::Speller;

#[test]
fn quick_notes_collect_under_today_and_never_touch_the_open_map() {
    let dir = std::env::temp_dir().join(format!("mm-quick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("里层").join("记录.xmind");
    let mut s = Session::blank_seeded(3);
    let before = s.doc().revision();
    ok(
        &mut s,
        "home.quickNote",
        json!({"text": "买牛奶\n\n  回电话 ", "path": path.to_str()}),
    );
    // 第二次不用再给路径。
    ok(&mut s, "home.quickNote", json!({"text": "第三条"}));
    assert_eq!(s.doc().revision(), before);
    let book = Session::open(&path).unwrap();
    let doc = book.doc();
    let days = doc.topic(doc.sheets()[0].root).unwrap().children();
    assert_eq!(days.len(), 1, "同一天放在一起");
    let titles: Vec<&str> = doc
        .topic(days[0])
        .unwrap()
        .children()
        .iter()
        .map(|k| doc.topic(*k).unwrap().title_str())
        .collect();
    assert_eq!(titles, ["买牛奶", "回电话", "第三条"]);
    assert!(
        run(
            &mut s,
            "home.quickNote",
            json!({"text": "x", "path": "a.xmind"})
        )
        .is_err()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn spelling_reports_wrong_words_until_learned_or_fixed() {
    let mut s = Session::blank_seeded(3);
    s.set_speller(Speller {
        check: |words| Some(words.iter().map(|w| *w != "teh" && *w != "Ramo").collect()),
        suggest: |_| vec!["the".into()],
    });
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "teh plan, other");
    ok(
        &mut s,
        "insert.note",
        json!({"topic": a, "text": "Ramo notes"}),
    );
    let v = ok(&mut s, "edit.spellCheck", json!({"topic": a}));
    assert_eq!(v["total"], 2);
    assert_eq!(v["misspelled"][0]["suggestions"][0], "the");
    assert_eq!(v["misspelled"][1]["in"], "notes");
    ok(&mut s, "edit.learnWord", json!({"word": "ramo"}));
    ok(
        &mut s,
        "edit.fixSpelling",
        json!({"topic": a, "word": "teh", "with": "the"}),
    );
    let doc = s.doc();
    assert_eq!(
        doc.topic(doc.find(&a).unwrap()).unwrap().title_str(),
        "the plan, other"
    );
    assert_eq!(ok(&mut s, "edit.spellCheck", json!({}))["total"], 0);
    s.set_speller(Speller {
        check: |_| None,
        suggest: |_| Vec::new(),
    });
    assert_eq!(ok(&mut s, "edit.spellCheck", json!({}))["available"], false);
}
