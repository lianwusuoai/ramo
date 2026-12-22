//! 跨导图搜索、单个网页导出、复习模式。

use crate::*;

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mm-library-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("子目录")).unwrap();
    dir
}

fn save(s: &mut Session, path: &std::path::Path) {
    ok(s, "file.saveAs", json!({"path": path.to_str()}));
}

#[test]
fn content_is_found_across_files_in_titles_notes_and_labels() {
    let dir = folder("search");
    let mut a = Session::blank_seeded(1);
    let r = root(&mut a, 0);
    let t = add(&mut a, &r, "季度预算");
    ok(
        &mut a,
        "insert.note",
        json!({"topic": t, "text": "先和财务\n确认供应商报价"}),
    );
    save(&mut a, &dir.join("a.xmind"));
    let mut b = Session::blank_seeded(2);
    let r = root(&mut b, 0);
    let u = add(&mut b, &r, "找供应商");
    save(&mut b, &dir.join("子目录/b.xmind"));
    std::fs::write(dir.join("坏.xmind"), b"not a zip").unwrap();
    std::fs::write(dir.join("别的.txt"), "供应商").unwrap();

    let mut s = Session::blank_seeded(3);
    let mut find = |query: &str| {
        ok(
            &mut s,
            "home.searchContent",
            json!({"query": query, "folder": dir.to_str()}),
        )
    };
    let got = find("供应商");
    assert_eq!(got["total"], 2);
    assert_eq!(got["files"], 3);
    assert_eq!(
        got["unreadable"].as_array().unwrap().len(),
        1,
        "坏文件要报出来"
    );
    let hits = got["hits"].as_array().unwrap();
    let note = hits.iter().find(|h| h["topic"] == json!(t)).unwrap();
    assert_eq!(note["in"], "note");
    assert!(note["excerpt"].as_str().unwrap().contains("确认供应商报价"));
    let title = hits.iter().find(|h| h["topic"] == json!(u)).unwrap();
    assert_eq!(title["in"], "title");
    // 两个词分别在标题和笔记里，也算同一个主题。
    assert_eq!(find("预算 报价")["total"], 1);
    assert_eq!(find("jdys")["hits"][0]["topic"], json!(t), "拼音首字母");
    assert_eq!(find("")["total"], 0);
}

#[test]
fn a_changed_file_is_read_again() {
    let dir = folder("again");
    let path = dir.join("a.xmind");
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    add(&mut s, &r, "旧标题");
    save(&mut s, &path);
    let files = [path.clone()];
    let mut library = mm_session::library::Library::default();
    let mut count = |q: &str| library.search(&files, q, 10, &|| false).total;
    assert_eq!((count("旧标题"), count("新的内容")), (1, 0));
    add(&mut s, &r, "新的内容，比原来长一些");
    ok(&mut s, "file.save", json!({}));
    assert_eq!(count("新的内容"), 1);
}

#[test]
fn a_remembered_folder_is_searched_by_default() {
    let dir = folder("remember");
    let mut a = Session::blank_seeded(1);
    let r = root(&mut a, 0);
    add(&mut a, &r, "藏在深处");
    save(&mut a, &dir.join("子目录/a.xmind"));
    let mut s = Session::blank_seeded(3);
    let query = json!({"query": "藏在深处"});
    assert_eq!(ok(&mut s, "home.searchContent", query.clone())["total"], 0);
    ok(
        &mut s,
        "home.searchContent",
        json!({"query": "", "remember": dir.to_str()}),
    );
    assert_eq!(ok(&mut s, "home.searchContent", query)["total"], 1);
}

#[test]
fn the_web_page_keeps_content_and_never_runs_text_from_the_map() {
    let dir = folder("web");
    let mut s = Session::blank_seeded(5);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "<script>alert(1)</script>");
    let b = add(&mut s, &a, "第一行\n第二行");
    ok(
        &mut s,
        "insert.note",
        json!({"topic": b, "text": "笔记 & \"引号\""}),
    );
    ok(
        &mut s,
        "insert.webLink",
        json!({"topic": b, "url": "https://example.com/?a=1&b=2"}),
    );
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": a, "folded": true}),
    );
    let path = dir.join("图.html");
    let done = ok(&mut s, "export.webPage", json!({"path": path.to_str()}));
    let html = std::fs::read_to_string(&path).unwrap();
    assert_eq!(html.matches("<script>").count(), 1, "只有页面自己的脚本");
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(
        html.contains("第一行\n第二行"),
        "折叠的分支也要在，换行不丢"
    );
    assert!(html.contains("笔记 &amp; &quot;引号&quot;"));
    assert!(html.contains("href=\"https://example.com/?a=1&amp;b=2\""));
    assert!(html.contains("<li class=\"folded\""));
    assert!(html.contains("default-src 'none'"));
    assert_eq!(html.matches("<li").count(), html.matches("</li>").count());
    assert_eq!(done["topics"], html.matches("<li").count());

    ok(
        &mut s,
        "export.webPage",
        json!({"path": path.to_str(), "overwrite": true, "includeNotes": false}),
    );
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("笔记 &amp;")
    );
}

#[test]
fn review_hides_answers_and_repeats_only_what_was_missed() {
    let mut s = Session::blank_seeded(6);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let b = add(&mut s, &r, "乙");
    let hidden = add(&mut s, &b, "折叠里的");
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": b, "folded": true}),
    );
    let before = s.doc().revision();
    let covers = |s: &Session, id: &str| {
        let key = s.doc().find(id).unwrap();
        s.view().review.as_ref().is_some_and(|v| v.covers(key))
    };
    let started = ok(&mut s, "review.start", json!({"topic": r}));
    assert_eq!(started["current"], json!(a));
    assert!(covers(&s, &a) && covers(&s, &b));
    assert!(!covers(&s, &r) && !covers(&s, &hidden));
    assert_eq!(ok(&mut s, "review.reveal", json!({}))["answerShown"], true);
    ok(&mut s, "review.grade", json!({"remembered": true}));
    let end = ok(&mut s, "review.grade", json!({"remembered": false}));
    assert_eq!(end["finished"], true);
    assert_eq!(end["missed"], 1);
    let again = ok(&mut s, "review.start", json!({"missedOnly": true}));
    assert_eq!((&again["current"], &again["total"]), (&json!(b), &json!(1)));
    assert!(!covers(&s, &a));
    ok(&mut s, "review.stop", json!({}));
    assert!(!covers(&s, &b));
    assert_eq!(s.doc().revision(), before, "复习不改文档");
    assert!(
        s.run(
            "review.grade",
            json!({"remembered": true}).as_object().unwrap()
        )
        .is_err()
    );
}
