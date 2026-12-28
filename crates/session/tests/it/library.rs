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
    assert_eq!(title["parents"], json!(["中心主题"]));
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

#[test]
fn a_link_into_another_map_is_found_from_the_other_side_even_after_the_folder_moves() {
    let dir = folder("互联");
    let (plan, budget) = (dir.join("计划 #1.xmind"), dir.join("子目录/预算.xmind"));
    let mut b = Session::blank_seeded(2);
    let r = root(&mut b, 0);
    let hotel = add(&mut b, &r, "酒店");
    let other = add(&mut b, &r, "机票");
    ok(
        &mut b,
        "insert.topicLink",
        json!({"topic": other, "target": hotel}),
    );
    save(&mut b, &budget);

    let mut a = Session::blank_seeded(1);
    let r = root(&mut a, 0);
    let stay = add(&mut a, &r, "住哪儿");
    save(&mut a, &plan);
    let link = json!({"topic": stay, "path": budget.to_str(), "target": hotel});
    assert_eq!(ok(&mut a, "insert.mapLink", link.clone())["title"], "酒店");
    // 没有这个主题、链接到自己，都说明原因，不改文件。
    let mut bad = link.clone();
    bad["target"] = json!("没有");
    assert!(run(&mut a, "insert.mapLink", bad).is_err());
    let own = json!({"topic": stay, "path": plan.to_str()});
    assert!(run(&mut a, "insert.mapLink", own).is_err());
    save(&mut a, &dir.join("另一份.xmind"));
    std::fs::rename(dir.join("另一份.xmind"), &plan).unwrap();

    let mut who = |topic: &str| {
        let out = ok(
            &mut b,
            "link.mentions",
            json!({"topic": topic, "folder": dir.to_str()}),
        );
        out["hits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| (h["title"].clone(), h["path"].is_null()))
            .collect::<Vec<_>>()
    };
    // 本导图里的和别的导图里的都找得到。
    assert_eq!(
        who(&hotel),
        [(json!("机票"), true), (json!("住哪儿"), false)]
    );
    assert_eq!(who(&other), []);

    // 整个文件夹搬走，相对位置没变就还认得。
    let moved = dir.with_extension("搬走了");
    let _ = std::fs::remove_dir_all(&moved);
    std::fs::rename(&dir, &moved).unwrap();
    let mut b = Session::open(&moved.join("子目录/预算.xmind")).unwrap();
    let args = json!({"topic": hotel, "folder": moved.to_str()});
    let out = ok(&mut b, "link.mentions", args);
    assert_eq!(out["total"], 2);

    // 换成别的链接以后，旧的记录不再算数。
    let mut a = Session::open(&moved.join("计划 #1.xmind")).unwrap();
    ok(
        &mut a,
        "insert.webLink",
        json!({"topic": stay, "url": "https://example.com"}),
    );
    let key = a.doc().find(&stay).unwrap();
    let extra = &a.doc().topic(key).unwrap().extra;
    assert_eq!(mm_session::map_link::of(extra, None), None);
}

#[test]
fn link_check_distinguishes_missing_files_topics_and_unreadable_maps() {
    let dir = folder("链接检查");
    let file = dir.join("目标.xmind");
    let mut peer = Session::blank_seeded(44);
    let root_id = root(&mut peer, 0);
    let child = add(&mut peer, &root_id, "目标");
    save(&mut peer, &file);
    let mut s = Session::blank_seeded(45);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "来自当前图");
    save(&mut s, &dir.join("来源.xmind"));
    ok(
        &mut s,
        "insert.mapLink",
        json!({"topic":a,"path":file,"target":child}),
    );
    let check = |s: &mut Session| ok(s, "link.checkMaps", json!({}));
    assert_eq!(check(&mut s)["total"], 0);
    ok(&mut peer, "topic.delete", json!({"topic":child}));
    ok(&mut peer, "file.save", json!({}));
    let before = tree(&mut s, 0);
    let report = check(&mut s);
    assert_eq!(report["issues"][0]["reason"], "missingTopic");
    assert_eq!(report["issues"][0]["topic"], a);
    assert_eq!(report["links"], 1);
    assert_eq!(tree(&mut s, 0), before);
    ok(
        &mut s,
        "insert.mapLink",
        json!({"topic":a,"path":file,"target":root_id}),
    );
    assert_eq!(check(&mut s)["total"], 0);
    ok(&mut s, "file.save", json!({}));
    let mut reopened = Session::open(&dir.join("来源.xmind")).unwrap();
    assert_eq!(check(&mut reopened)["total"], 0);
    assert_eq!(check(&mut reopened)["links"], 1);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(check(&mut s)["issues"][0]["reason"], "missingTopic");
    std::fs::write(&file, b"bad").unwrap();
    assert_eq!(check(&mut s)["issues"][0]["reason"], "unreadable");
    std::fs::rename(&file, dir.join("elsewhere.xmind")).unwrap();
    assert_eq!(check(&mut s)["issues"][0]["reason"], "missingFile");
    let all = ok(&mut s, "link.checkMaps", json!({"folder":dir}));
    assert_eq!(all["total"], 2);
    assert_eq!(all["links"], 1);
}

#[test]
fn knowledge_across_maps_retains_sources_and_excludes_unreadable_files() {
    let dir = folder("kg");
    let a = dir.join("A.xmind");
    let b = dir.join("B.xmind");
    let mut s = Session::blank_seeded(41);
    let r = root(&mut s, 0);
    let here = add(&mut s, &r, "需求评审");
    save(&mut s, &a);
    let mut peer = Session::blank_seeded(42);
    let other = root(&mut peer, 0);
    let found = add(&mut peer, &other, "需求评审会");
    save(&mut peer, &b);
    ok(
        &mut s,
        "insert.mapLink",
        json!({"topic":here,"path":b,"target":found}),
    );
    ok(
        &mut peer,
        "insert.mapLink",
        json!({"topic":found,"path":a,"target":here}),
    );
    ok(&mut peer, "file.save", json!({}));
    std::fs::write(dir.join("broken.xmind"), b"bad").unwrap();
    let before = tree(&mut s, 0);
    let graph = ok(&mut s, "knowledge.graph", json!({"folder":dir}));
    assert_eq!(graph["edges"].as_array().unwrap().len(), 2);
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(graph["unreadable"].as_array().unwrap().len(), 1);
    let matches = ok(
        &mut s,
        "knowledge.similar",
        json!({"topic":here,"folder":dir}),
    );
    assert_eq!(matches["items"][0]["topic"], found);
    assert_eq!(matches["items"][0]["current"], false);
    assert_eq!(tree(&mut s, 0), before);
}
#[test]
fn knowledge_collections_track_changes_and_isolated_topics_exclude_links() {
    let mut s = Session::blank_seeded(53);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "设计确认");
    let b = add(&mut s, &r, "研发确认");
    let c = add(&mut s, &r, "待补充");
    let matches = ok(&mut s, "knowledge.links", json!({"query":"[[确认]]"}));
    assert_eq!(matches["total"], 2);
    ok(
        &mut s,
        "insert.topicLink",
        json!({"topic":a,"target":b,"backlink":true}),
    );
    let isolated = ok(&mut s, "knowledge.orphans", json!({}));
    assert_eq!(isolated["total"], 1);
    assert_eq!(isolated["items"][0]["topic"], c);
    ok(
        &mut s,
        "knowledge.save",
        json!({"name":"未完成的确认","query":"确认","state":"todo"}),
    );
    let query = |s: &mut Session| ok(s, "knowledge.collection", json!({"name":"未完成的确认"}));
    assert_eq!(query(&mut s)["total"], 0);
    ok(&mut s, "insert.todo", json!({"topic":a}));
    assert_eq!(query(&mut s)["total"], 1);
    ok(&mut s, "todo.check", json!({"topic":a}));
    assert_eq!(query(&mut s)["total"], 0);
}
#[test]
fn knowledge_recovers_old_branch_without_overwriting_current_content() {
    let dir = folder("kg-history");
    let path = dir.join("plan.xmind");
    let mut s = Session::blank_seeded(5);
    s.load_preferences(dir.join("prefs.json")).unwrap();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "上周进度");
    add(&mut s, &a, "旧内容");
    save(&mut s, &path);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic":a,"title":"本周进度"}),
    );
    ok(&mut s, "file.save", json!({}));
    let old = tree(&mut s, 0);
    let list = ok(&mut s, "knowledge.history", json!({"topic":a}));
    let args = json!({"topic":a,"version":list["versions"][0]["id"]});
    let preview = ok(&mut s, "knowledge.history", args.clone());
    assert_eq!(preview["items"][0]["title"], "上周进度");
    let copy = ok(&mut s, "knowledge.restore", args);
    assert_ne!(copy["topic"], a);
    assert_eq!(copy["topics"], 2);
    assert_eq!(
        ok(&mut s, "topic.get", json!({"topic":a}))["title"],
        "本周进度"
    );
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), old);
    assert!(!s.is_dirty());
}

#[test]
fn project_saved_baseline_tasks_and_reading_positions_survive_reopen() {
    let dir = folder("project-week");
    let path = dir.join("工作.xmind");
    let prefs = dir.join("settings.json");
    let mut s = Session::blank_seeded(503);
    s.load_preferences(prefs.clone()).unwrap();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "整理资料");
    let b = add(&mut s, &r, "复核");
    ok(
        &mut s,
        "project.repeat",
        json!({"topic":a,"frequency":"weekly","date":"2026-12-28"}),
    );
    ok(&mut s, "insert.todo", json!({"topic":b}));
    ok(&mut s, "task.dependency", json!({"topic":b,"target":a}));
    save(&mut s, &path);
    ok(
        &mut s,
        "project.saveView",
        json!({"topic":b,"name":"复核","x":37,"y":-81,"zoom":1.25}),
    );
    let mut loaded = Session::blank_seeded(508);
    loaded.load_preferences(prefs).unwrap();
    ok(&mut loaded, "file.open", json!({"path":path}));
    assert_eq!(
        ok(&mut loaded, "project.restoreView", json!({"name":"复核"}))["y"],
        -81.0
    );
    let when = json!({"date":"2026-12-28"});
    assert_eq!(
        ok(&mut loaded, "project.risks", when.clone())["items"][0]["waiting"][0],
        "整理资料"
    );
    ok(&mut loaded, "todo.check", json!({"topic":a}));
    assert_eq!(
        ok(&mut loaded, "project.risks", when.clone())["items"],
        json!([])
    );
    assert_eq!(
        ok(&mut loaded, "project.today", json!({"date":"2027-01-04"}))["items"][0]["due"],
        "2027-01-04"
    );
    ok(&mut loaded, "file.save", json!({}));
    let report = ok(&mut loaded, "project.week", when);
    assert!(report["baseline"].is_string());
    assert!(
        report["markdown"]
            .as_str()
            .unwrap()
            .contains("完成 · 整理资料")
    );
    let paired = ok(&mut s, "project.split", json!({"path":path}));
    assert_eq!(paired["nodes"].as_array().unwrap().len(), 4);
    assert_eq!(s.tasks_here(true).len(), 2);
}

#[test]
fn unicode_root_directory_in_file_link_is_encoded() {
    let mut s = Session::blank_seeded(33);
    let r = root(&mut s, 0);
    let link = ok(
        &mut s,
        "insert.fileLink",
        json!({"topic":r,"path":"/资料/计划.xmind"}),
    );
    assert_eq!(
        link["href"],
        "file:///%E8%B5%84%E6%96%99/%E8%AE%A1%E5%88%92.xmind"
    );
}

#[test]
fn topic_addresses_round_trip_between_maps_and_within_their_own_map() {
    let dir = folder("地址");
    let path = dir.join("计划 #1.xmind");
    let mut a = Session::blank_seeded(15);
    let r = root(&mut a, 0);
    let target = add(&mut a, &r, "原文");
    let local = ok(&mut a, "topic.address", json!({"topic":target}));
    assert_eq!(local["address"], format!("xmind:#{target}"));
    ok(
        &mut a,
        "insert.topicAddress",
        json!({"topic":r,"address":local["address"]}),
    );
    assert_eq!(
        field(&a, &r, "href"),
        Some(json!(format!("xmind:#{target}")))
    );
    ok(&mut a, "edit.undo", json!({}));
    save(&mut a, &path);
    let address = ok(&mut a, "topic.address", json!({"topic":target}))["address"].clone();
    assert!(address.as_str().unwrap().contains("%20%231.xmind#topic="));
    assert!(!a.is_dirty());
    let mut b = Session::blank_seeded(17);
    let root_b = root(&mut b, 0);
    for bad in [
        "file:////server/share/other.xmind#topic=R",
        "file:///tmp/a.xmind#topic=",
        "https://example.invalid/a.xmind#topic=R",
    ] {
        assert!(
            run(
                &mut b,
                "insert.topicAddress",
                json!({"topic":root_b,"address":bad})
            )
            .is_err()
        );
        assert!(!b.is_dirty());
    }
    ok(
        &mut b,
        "insert.topicAddress",
        json!({"topic":root_b,"address":address}),
    );
    let t = b.doc().topic(b.doc().find(&root_b).unwrap()).unwrap();
    let link = mm_session::map_link::of(&t.extra, None).unwrap();
    assert_eq!(link.path, path);
    assert_eq!(link.topic, Some(target));
    ok(&mut b, "edit.undo", json!({}));
    assert!(!b.is_dirty());
}

#[test]
fn spaced_review_uses_due_cards_and_leaves_the_document_untouched() {
    let mut s = Session::blank_seeded(58);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "熟悉");
    let b = add(&mut s, &r, "再来");
    let before = s.doc().revision();
    let start = ok(&mut s, "review.start", json!({"topic":r,"spaced":true}));
    assert_eq!(start["total"], 2);
    assert_eq!(start["current"], a);
    let good = ok(&mut s, "review.grade", json!({"remembered":true}));
    assert_eq!(good["nextInDays"], 1);
    ok(&mut s, "review.grade", json!({"remembered":false}));
    let retry = ok(&mut s, "review.start", json!({"topic":r,"spaced":true}));
    assert_eq!(retry["total"], 1);
    assert_eq!(retry["current"], b);
    ok(&mut s, "review.grade", json!({"remembered":true}));
    assert!(run(&mut s, "review.start", json!({"topic":r,"spaced":true})).is_err());
    assert_eq!(ok(&mut s, "review.start", json!({"topic":r}))["total"], 2);
    assert_eq!(s.doc().revision(), before);
}

#[test]
fn reminders_survive_reopen_and_dismissal_is_undoable() {
    let dir = folder("提醒");
    let path = dir.join("到期.xmind");
    let mut s = Session::blank_seeded(71);
    let r = root(&mut s, 0);
    let item = add(&mut s, &r, "明天");
    ok(
        &mut s,
        "task.reminder",
        json!({"topic":item,"minutes":1440}),
    );
    ok(&mut s, "task.reminder", json!({"topic":r,"at":1000}));
    assert!(
        run(
            &mut s,
            "task.reminder",
            json!({"topic":r,"at":1,"clear":true})
        )
        .is_err()
    );
    save(&mut s, &path);
    let mut reopened = Session::open(&path).unwrap();
    let list = ok(&mut reopened, "task.reminders", json!({}));
    assert_eq!(list["items"][0]["due"], true);
    assert_eq!(list["items"][1]["due"], false);
    assert!(!reopened.is_dirty());
    ok(
        &mut reopened,
        "task.reminder",
        json!({"topic":r,"clear":true}),
    );
    assert_eq!(reopened.reminders().len(), 1);
    ok(&mut reopened, "edit.undo", json!({}));
    assert_eq!(reopened.reminders().len(), 2);
    assert!(!reopened.is_dirty());
}
#[test]
fn overview_updates_only_untouched_statistics_from_open_sources() {
    let dir = folder("项目");
    let mut s = Session::blank_seeded(71);
    let a = dir.join("甲.xmind");
    let b = dir.join("乙.xmind");
    let id = root(&mut s, 0);
    ok(&mut s, "insert.todo", json!({"topic":id}));
    save(&mut s, &a);
    ok(&mut s, "file.newTab", json!({}));
    let id = root(&mut s, 0);
    ok(&mut s, "insert.todo", json!({"topic":id}));
    save(&mut s, &b);
    ok(&mut s, "file.newTab", json!({}));
    let r = root(&mut s, 0);
    let args = json!({"topic":r,"sources":[a,b]});
    let before = s.doc().revision();
    assert!(
        run(
            &mut s,
            "project.overview",
            json!({"topic":r,"sources":[a,dir.join("未打开.xmind")]})
        )
        .is_err()
    );
    assert_eq!(s.doc().revision(), before);
    let out = ok(&mut s, "project.overview", args.clone());
    assert_eq!(out["added"], 2);
    let project = s.doc().find(out["projects"][1].as_str().unwrap()).unwrap();
    let cells = s.doc().topic(project).unwrap().children().to_vec();
    assert_eq!(cells.len(), 3);
    assert_eq!(s.doc().topic(cells[0]).unwrap().title_str(), "进度 · 0/1");
    let next = s.doc().topic(cells[2]).unwrap().id.clone();
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic":next,"title":"手工安排"}),
    );
    ok(&mut s, "window.prevTab", json!({}));
    ok(&mut s, "todo.check", json!({"topic":id}));
    ok(&mut s, "window.nextTab", json!({}));
    let out = ok(&mut s, "project.overview", args);
    assert_eq!(out["added"], 0);
    assert_eq!(out["updated"], 1);
    assert_eq!(out["preserved"], 1);
    assert_eq!(s.doc().topic(cells[0]).unwrap().title_str(), "进度 · 1/1");
    assert_eq!(s.doc().topic(cells[2]).unwrap().title_str(), "手工安排");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().topic(cells[0]).unwrap().title_str(), "进度 · 0/1");
}

#[test]
fn embed_code_points_at_a_page_or_carries_the_whole_map() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({"topic": r, "title": "引\"号<b>"}),
    );
    let linked = ok(
        &mut s,
        "export.embedCode",
        json!({"url": "https://example.com/a?x=1&y=\"", "height": 420}),
    );
    let code = linked["text"].as_str().unwrap();
    assert!(code.contains("src=\"https://example.com/a?x=1&amp;y=&quot;\""));
    assert!(code.contains("height:420px") && code.contains("title=\"引&quot;号&lt;b>\""));
    let whole = ok(&mut s, "export.embedCode", json!({}));
    let code = whole["text"].as_str().unwrap();
    assert_eq!(whole["selfContained"], true);
    // 五个属性，十个引号：正文里的引号都换掉了，不会把代码截断。
    assert_eq!(code.matches('"').count(), 10);
    assert!(code.contains("srcdoc=\"&lt;!DOCTYPE html>"));
    for bad in [
        json!({"url": "javascript:alert(1)"}),
        json!({"height": 5}),
        json!({"scope": "x"}),
    ] {
        assert!(run(&mut s, "export.embedCode", bad).is_err());
    }
    assert!(!s.is_dirty() || s.can_undo());
    if let Ok(keep) = std::env::var("RAMO_SHOTS") {
        std::fs::write(format!("{keep}/embed.html"), code).unwrap();
    }
}
