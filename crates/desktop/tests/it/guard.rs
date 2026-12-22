//! 自动存回原文件、原文件在别处被改之后的提醒，以及画布按文件写的字体显示。

use super::*;
use serde_json::json;

fn args(v: serde_json::Value) -> mm_session::commands::Args {
    v.as_object().cloned().unwrap()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mm-guard-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn opened(path: &std::path::Path) -> Harness<'static, App> {
    if !path.exists() {
        let mut s = Session::blank_seeded(7);
        s.run("file.saveAs", &args(json!({"path": path.to_str()})))
            .unwrap();
    }
    let mut app = App::new(
        Session::blank_seeded(9),
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.with_file_name("mine.xmind")),
        }),
    );
    app.perform(Action::OpenPath(path.to_path_buf()));
    harness_with(app)
}

fn do_run(h: &mut Harness<'_, App>, id: &str, a: serde_json::Value) {
    h.state_mut().run_for_agent(id, &args(a)).unwrap();
}

fn rename_root(h: &mut Harness<'_, App>, title: &str) {
    let root = root_id(h);
    do_run(h, "topic.setTitle", json!({"topic": root, "title": title}));
}

fn title_on_disk(path: &std::path::Path) -> String {
    let s = Session::open(path).unwrap();
    let doc = s.doc();
    doc.topic(doc.sheets()[0].root)
        .unwrap()
        .title_str()
        .to_owned()
}

/// 让界面时钟往前走。
fn wait(h: &mut Harness<'_, App>, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        h.step();
    }
}

/// 后台每 1.5 秒看一次文件，等到提醒出现为止。
fn wait_for_label(h: &mut Harness<'_, App>, label: &str) {
    for _ in 0..80 {
        if h.query_by_label_contains(label).is_some() {
            // 提示刚出现的那一帧还在定大小，等它停稳再点。
            h.run();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        h.step();
    }
    panic!("没有等到「{label}」");
}

#[test]
fn auto_save_writes_back_only_when_turned_on_and_the_user_has_paused() {
    let dir = folder("auto");
    let path = dir.join("map.xmind");
    let mut h = opened(&path);
    let original = title_on_disk(&path);

    rename_root(&mut h, "第一次");
    wait(&mut h, 5.0);
    assert_eq!(title_on_disk(&path), original, "默认不自动写用户的文件");

    do_run(&mut h, "pref.autoSave", json!({"enabled": true}));
    wait(&mut h, 2.0);
    rename_root(&mut h, "第二次");
    wait(&mut h, 2.0);
    assert_eq!(title_on_disk(&path), original, "还在改就先不存");
    wait(&mut h, 1.5);
    assert_eq!(title_on_disk(&path), "第二次");
    assert!(!h.state().session().is_dirty());

    // 正在打字时不存，打完再存；退出前没存的直接存，不再弹窗问。
    rename_root(&mut h, "第三次");
    assert!(h.state_mut().request_quit());
    assert_eq!(title_on_disk(&path), "第三次");
}

#[test]
fn auto_save_never_overwrites_a_file_changed_elsewhere() {
    let dir = folder("conflict");
    let path = dir.join("map.xmind");
    let mut h = opened(&path);
    do_run(&mut h, "pref.autoSave", json!({"enabled": true}));

    let mut other = Session::open(&path).unwrap();
    let doc = other.doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap().id.clone();
    let edit = args(json!({"topic": root, "title": "同事改的"}));
    other.run("topic.setTitle", &edit).unwrap();
    other.run("file.save", &Default::default()).unwrap();

    rename_root(&mut h, "我改的");
    wait(&mut h, 4.0);
    assert_eq!(title_on_disk(&path), "同事改的");
    wait_for_label(&mut h, "你这边也有没保存的修改");

    // 先另存自己的，再重新打开原文件，两边的内容都在。
    h.get_by_label("另存为…").click();
    h.run();
    assert_eq!(title_on_disk(&dir.join("mine.xmind")), "我改的");
    assert_eq!(title_on_disk(&path), "同事改的");
}

#[test]
fn a_file_changed_elsewhere_can_be_reloaded_in_place() {
    let dir = folder("reload");
    let path = dir.join("map.xmind");
    let mut h = opened(&path);
    // 自己保存也会让文件变，不能误报。
    rename_root(&mut h, "自己存的");
    do_run(&mut h, "file.save", json!({}));
    std::thread::sleep(std::time::Duration::from_millis(1800));
    wait(&mut h, 0.2);
    assert!(h.query_by_label_contains("在别处被改过了").is_none());

    let mut other = Session::open(&path).unwrap();
    let doc = other.doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap().id.clone();
    let edit = args(json!({"topic": root, "title": "网盘同步来的新内容"}));
    other.run("topic.setTitle", &edit).unwrap();
    other.run("file.save", &Default::default()).unwrap();

    wait_for_label(&mut h, "在别处被改过了");
    h.get_by_label("重新载入").click();
    h.run();
    assert_eq!(titles(&h)[0], "网盘同步来的新内容");
    assert!(h.query_by_label_contains("在别处被改过了").is_none());

    std::fs::remove_file(&path).unwrap();
    wait_for_label(&mut h, "不在原来的位置了");
}

/// 等宽字体里 i 和 W 一样宽：文件指定了等宽字体，画布上两个主题就该一样宽。
#[test]
fn the_canvas_uses_the_font_named_in_the_file() {
    let mut h = harness();
    let root = root_id(&h);
    for title in ["iiiiiiiiii", "WWWWWWWWWW"] {
        do_run(
            &mut h,
            "topic.addChild",
            json!({"parent": root, "title": title}),
        );
    }
    h.run();
    let width = |h: &Harness<'_, App>, t: &str| {
        let id = id_by_title(h, t);
        h.state().topic_screen_rect(&id).unwrap().width()
    };
    let gap = |h: &Harness<'_, App>| (width(h, "iiiiiiiiii") - width(h, "WWWWWWWWWW")).abs();
    assert!(gap(&h) > 5.0, "默认字体不等宽");
    // 各系统自带的等宽字体不同，有一种生效就说明是按名字找的。
    let found = ["DejaVu Sans Mono", "Menlo", "Consolas", "Liberation Mono"]
        .into_iter()
        .any(|font| {
            for title in ["iiiiiiiiii", "WWWWWWWWWW"] {
                let id = id_by_title(&h, title);
                do_run(
                    &mut h,
                    "text.fontFamily",
                    json!({"topic": id, "value": font}),
                );
            }
            h.run();
            gap(&h) < 0.5
        });
    assert!(found);
}
