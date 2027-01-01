//! 第一批补齐的界面入口（插入、移除、导入导出、Agent 审阅）：每个入口都要真的
//! 调用对应的引擎命令。断言落在文档、文件和撤销历史上。
use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use mm_desktop::MenuItem;
use serde_json::{Value, json};

pub(crate) fn harness_dialogs(
    open: Option<PathBuf>,
    save: Option<PathBuf>,
) -> Harness<'static, App> {
    harness_with(App::new(
        Session::blank_seeded(7),
        Box::new(FakeDialogs { open, save }),
    ))
}

pub(crate) fn topic_extra(h: &Harness<'_, App>, title: &str, field: &str) -> Option<Value> {
    let doc = doc(h);
    let key = doc.find(&id_by_title(h, title)).unwrap();
    doc.topic(key).unwrap().extra.get(field).cloned()
}

/// 本机起一个只认两个地址的小网站，不访问外网。
fn preview_site(png: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let (kind, body) = if buf[..n].starts_with(b"GET /cover.png") {
                ("image/png", png.clone())
            } else {
                let page = "<html><head><title>测试页</title>\
                    <meta property=\"og:image\" content=\"/cover.png\"></head></html>";
                ("text/html; charset=utf-8", page.as_bytes().to_vec())
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    base
}

#[test]
fn fetching_a_web_preview_puts_the_picture_on_the_topic_and_undoes() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(40, 20)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let base = preview_site(png.into_inner());
    let mut h = harness_dialogs(None, None);
    build_small_tree(&mut h);
    let id = h.state().selected().unwrap().to_owned();
    h.state_mut()
        .run_for_agent(
            "insert.webLink",
            json!({"topic": id, "url": format!("{base}/")})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    h.run();
    let pictured = |h: &Harness<'_, App>| {
        let key = doc(h).find(&id).unwrap();
        let layout = h.state().layout().unwrap();
        let node = layout.nodes.iter().find(|n| n.topic == key).unwrap();
        node.image.is_some()
    };
    assert!(!pictured(&h));
    let wait = |h: &mut Harness<'_, App>, done: &dyn Fn(&Harness<'_, App>) -> bool| {
        for _ in 0..100 {
            h.step();
            if done(h) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("等不到结果：{:?}", h.state().status());
    };
    h.state_mut().perform(Action::FetchPreview);
    wait(&mut h, &pictured);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert!(!pictured(&h), "一次撤销就回到没有预览图");

    // 等网络时把链接改掉，抓到的旧网页不能写进来。
    h.state_mut().perform(Action::FetchPreview);
    h.state_mut()
        .run_for_agent(
            "insert.webLink",
            json!({"topic": id, "url": format!("{base}/other")})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    wait(&mut h, &|h| {
        h.state().status().is_some_and(|s| s.contains("没有写入"))
    });
    assert!(!pictured(&h));
}

fn select_title(h: &mut Harness<'_, App>, title: &str) {
    let id = id_by_title(h, title);
    h.state_mut().select(Some(&id));
    h.run();
}

fn run_entry(h: &mut Harness<'_, App>, id: &'static str) {
    h.state_mut().perform(Action::Run(id));
    // 表单窗口第一帧只量尺寸，第二帧才画出内容。
    h.run();
    h.run();
}

/// 菜单里（不是工具栏上）名称以 `label` 开头的项。菜单项的名称后面带快捷键。
fn click_menu_item(h: &mut Harness<'_, App>, label: &str) {
    h.get_all_by_label_contains(label)
        .find(|n| {
            !n.accesskit_node()
                .label()
                .unwrap_or_default()
                .starts_with("工具栏")
        })
        .expect("菜单里有这一项")
        .click();
    h.run();
}

/// 表单里按名称找输入框并输入文字。
fn fill(h: &mut Harness<'_, App>, field: &str, text: &str) {
    let input = h
        .query_by_role_and_label(Role::TextInput, field)
        .or_else(|| h.query_by_role_and_label(Role::MultilineTextInput, field))
        .unwrap_or_else(|| panic!("表单里没有「{field}」输入框"));
    input.click();
    h.run();
    type_text(h, text);
}

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ramo-entries-{}-{name}", std::process::id()))
}

/// 菜单、工具栏、右键菜单里出现的命令都必须是第一版的正式命令，标明「试用」的子菜单除外。
#[test]
fn every_new_entry_uses_a_stable_command() {
    use mm_session::tiers::{self, Tier};
    let h = harness();
    let ids: Vec<&str> = h
        .state()
        .menus()
        .iter()
        .flat_map(|m| m.entries())
        .filter_map(|e| e.action.command())
        .collect();
    for id in [
        "topic.addSummary",
        "boundary.add",
        "rel.add",
        "topic.addCallout",
        "insert.label",
        "insert.webLink",
        "insert.topicLink",
        "insert.fileLink",
        "insert.folderLink",
        "insert.localImage",
        "insert.attachment",
        "insert.sticker",
        "insert.illustration",
        "insert.equation",
        "insert.task",
        "insert.todo",
        "edit.removeLabel",
        "edit.removeLink",
        "edit.removeNote",
        "edit.removeStickerImage",
        "label.delete",
        "todo.check",
        "todo.uncheck",
        "todo.cancel",
        "todo.remove",
        "export.pdf",
        "export.textBundle",
        "export.branch",
        "export.zone",
        "export.copyAsImage",
        "import.markdown",
        "import.opml",
        "import.freeMind",
        "import.textBundle",
        "import.pasteContent",
        "ai.agent.review",
    ] {
        assert!(ids.contains(&id), "菜单里缺少 {id} 的入口");
    }
    // 2026-12-21 老板要求把做好的实验功能也放进界面：只能放在写明「试用」的子菜单里。
    let menus = h.state().menus();
    let trial: Vec<&str> = menus
        .iter()
        .flat_map(|m| &m.items)
        .filter_map(|item| match item {
            MenuItem::Submenu(title, items) if title.contains("（试用）") => Some(items),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            MenuItem::Entry(e) => e.action.command(),
            _ => None,
        })
        .collect();
    assert!(trial.contains(&"export.word") && trial.contains(&"tools.mergeFiles"));
    for id in ids {
        let expected = match trial.contains(&id) {
            true => Tier::Experimental,
            false => Tier::Stable,
        };
        assert_eq!(tiers::classify(id).0, expected, "{id} 放错了菜单");
    }
}

#[test]
fn todo_entries_insert_check_and_remove_with_undo() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    run_entry(&mut h, "insert.todo");
    let task = |h: &Harness<'_, App>| {
        topic_extra(h, "A", "extensions")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .find(|e| e["provider"] == "org.xmind.ui.task")
            .map(|e| e["content"]["status"].clone())
    };
    assert_eq!(task(&h), Some(json!("todo")));
    run_entry(&mut h, "todo.check");
    assert_eq!(task(&h), Some(json!("done")));
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(task(&h), Some(json!("todo")), "撤销回到未完成");
    run_entry(&mut h, "todo.remove");
    assert_eq!(task(&h), None);
}

#[test]
fn label_form_inserts_a_label_and_remove_clears_it() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    run_entry(&mut h, "insert.label");
    assert_eq!(
        h.state().form_command(),
        Some("insert.label"),
        "缺标签文字，先弹表单"
    );
    fill(&mut h, "标签", "紧急");
    h.get_by_label("确定").click();
    h.run();
    assert_eq!(h.state().form_command(), None, "成功后表单关闭");
    assert_eq!(topic_extra(&h, "A", "labels"), Some(json!(["紧急"])));

    run_entry(&mut h, "edit.removeLabel");
    assert_eq!(topic_extra(&h, "A", "labels"), None);
}

#[test]
fn form_keeps_the_engine_error_and_cancel_changes_nothing() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    let before = doc(&h).revision();
    run_entry(&mut h, "insert.webLink");
    fill(&mut h, "网址", "不是网址");
    h.get_by_label("确定").click();
    h.run();
    assert_eq!(
        h.state().form_command(),
        Some("insert.webLink"),
        "失败时表单留着"
    );
    assert_eq!(doc(&h).revision(), before);
    h.get_by_label("取消").click();
    h.run();
    assert_eq!(h.state().form_command(), None);
    assert_eq!(doc(&h).revision(), before);
}

#[test]
fn summary_boundary_and_callout_entries_work_on_the_selection() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A1");
    // 工具栏上的「概要」：概要记在父主题 A 上，覆盖选中的 A1。
    h.get_by_label("工具栏·概要").click();
    h.run();
    let summaries = topic_extra(&h, "A", "summaries").expect("A 上应有概要");
    assert_eq!(summaries.as_array().map(Vec::len), Some(1));
    assert!(h.state().is_editing(), "新概要直接进入编辑");
    press(&mut h, Key::Escape);

    select_title(&mut h, "B");
    h.get_by_label("工具栏·外框").click();
    h.run();
    let root = doc(&h).sheets()[0].root;
    let boundaries = doc(&h)
        .topic(root)
        .unwrap()
        .extra
        .get("boundaries")
        .cloned();
    assert_eq!(boundaries.and_then(|b| b.as_array().map(Vec::len)), Some(1));

    select_title(&mut h, "B");
    let callouts = |h: &Harness<'_, App>| {
        let doc = doc(h);
        let key = doc.find(&id_by_title(h, "B")).unwrap();
        doc.topic(key)
            .unwrap()
            .aux()
            .iter()
            .filter(|g| g.kind == "callout")
            .map(|g| g.items.len())
            .sum::<usize>()
    };
    h.get_by_label("工具栏·标注").click();
    h.run();
    assert_eq!(callouts(&h), 1, "B 上有一个标注");
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(callouts(&h), 0, "撤销后标注消失");
}

#[test]
fn relationship_entry_waits_for_a_second_click() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    h.get_by_label("工具栏·联系").click();
    h.run();
    assert_eq!(
        h.state().session().doc().sheets()[0]
            .extra
            .get("relationships"),
        None
    );
    let b = center_of(&h, "B");
    click_at(&mut h, b);
    let rels = doc(&h).sheets()[0]
        .extra
        .get("relationships")
        .and_then(|r| r.as_array().cloned())
        .unwrap_or_default();
    assert_eq!(rels.len(), 1, "点第二个主题后建立一条联系");
    assert_eq!(rels[0]["end1Id"], json!(id_by_title(&h, "A")));
    assert_eq!(rels[0]["end2Id"], json!(id_by_title(&h, "B")));

    // Esc 取消：再点主题也不会建联系。
    select_title(&mut h, "A1");
    run_entry(&mut h, "rel.add");
    press(&mut h, Key::Escape);
    let b = center_of(&h, "B");
    click_at(&mut h, b);
    let count = doc(&h).sheets()[0]
        .extra
        .get("relationships")
        .and_then(|r| r.as_array().map(Vec::len));
    assert_eq!(count, Some(1));
}

#[test]
fn context_menu_on_a_topic_offers_insert_commands() {
    let mut h = harness();
    build_small_tree(&mut h);
    let b = center_of(&h, "B");
    h.hover_at(b);
    h.event(egui::Event::PointerButton {
        pos: b,
        button: PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.run();
    h.event(egui::Event::PointerButton {
        pos: b,
        button: PointerButton::Secondary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.run();
    assert_eq!(h.state().selected(), Some(id_by_title(&h, "B").as_str()));
    click_menu_item(&mut h, "外框");
    let root = doc(&h).sheets()[0].root;
    assert!(
        doc(&h)
            .topic(root)
            .unwrap()
            .extra
            .get("boundaries")
            .is_some()
    );
}

#[test]
fn export_pdf_entry_asks_for_content_then_writes_a_pdf() {
    let path = temp_path("map.pdf");
    let _ = std::fs::remove_file(&path);
    let mut h = harness_dialogs(None, Some(path.clone()));
    build_small_tree(&mut h);
    run_entry(&mut h, "export.pdf");
    assert_eq!(h.state().form_command(), Some("export.pdf"));
    h.get_by_label("大纲").click();
    h.run();
    h.get_by_label("导出…").click();
    h.run();
    let bytes = std::fs::read(&path).expect("应写出 PDF");
    assert!(bytes.starts_with(b"%PDF"), "是 PDF 文件");
    assert_eq!(h.state().form_command(), None);
    assert!(h.state().status().unwrap_or("").contains("已导出"));
}

#[test]
fn export_text_bundle_and_branch_entries_write_files() {
    let pack = temp_path("map.textpack");
    let _ = std::fs::remove_file(&pack);
    let mut h = harness_dialogs(None, Some(pack.clone()));
    build_small_tree(&mut h);
    run_entry(&mut h, "export.textBundle");
    assert!(pack.exists(), "TextBundle 写出到选的位置");

    let branch = temp_path("branch.md");
    let _ = std::fs::remove_file(&branch);
    let mut h = harness_dialogs(None, Some(branch.clone()));
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    run_entry(&mut h, "export.branch");
    h.get_by_label("Markdown").click();
    h.run();
    h.get_by_label("导出…").click();
    h.run();
    let text = std::fs::read_to_string(&branch).expect("分支导出为 Markdown");
    assert!(text.contains("A1"));
    assert!(!text.contains("B"), "只导出选中的分支");
}

/// 「试用」菜单里的导出：选好位置就写出文件，格式对得上扩展名。
#[test]
fn trial_exports_write_the_picked_file() {
    for (id, name) in [
        ("export.word", "t.docx"),
        ("export.excel", "t.xlsx"),
        ("export.powerpoint", "t.pptx"),
    ] {
        let path = temp_path(name);
        let _ = std::fs::remove_file(&path);
        let mut h = harness_dialogs(None, Some(path.clone()));
        build_small_tree(&mut h);
        run_entry(&mut h, id);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{id}：{e}"));
        assert!(bytes.starts_with(b"PK"), "{id} 应写出 Office 文件包");
    }
}

/// 合并文件：选中的文件变成当前文档里新的画布，能撤销。
#[test]
fn merge_entry_adds_the_picked_files_as_sheets() {
    let path = temp_path("merge.xmind");
    let _ = std::fs::remove_file(&path);
    let mut other = harness_dialogs(None, Some(path.clone()));
    build_small_tree(&mut other);
    other.state_mut().perform(Action::SaveAs);
    other.run();
    let mut h = harness_dialogs(Some(path), None);
    let sheets = doc(&h).sheets().len();
    run_entry(&mut h, "tools.mergeFiles");
    assert_eq!(doc(&h).sheets().len(), sheets + 1);
    let doc_now = doc(&h);
    let merged = doc_now.sheets()[sheets].root;
    assert_eq!(doc_now.walk(merged).count(), 4);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(doc(&h).sheets().len(), sheets);
}

#[test]
fn import_markdown_entry_adds_a_sheet_and_switches_to_it() {
    let md = temp_path("import.md");
    std::fs::write(&md, "# 导入的中心\n\n- 甲\n- 乙\n").unwrap();
    let mut h = harness_dialogs(Some(md), None);
    let sheets = doc(&h).sheets().len();
    run_entry(&mut h, "import.markdown");
    assert_eq!(doc(&h).sheets().len(), sheets + 1);
    assert_eq!(h.state().sheet(), sheets, "切到导入的画布");
    assert!(titles(&h).contains(&"甲".to_string()));
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(doc(&h).sheets().len(), sheets);
}

#[test]
fn local_image_entry_inserts_the_picked_file() {
    let png = temp_path("pic.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255]))
        .save(&png)
        .unwrap();
    let mut h = harness_dialogs(Some(png), None);
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    run_entry(&mut h, "insert.localImage");
    assert!(topic_extra(&h, "A", "image").is_some(), "主题上有图片");
    run_entry(&mut h, "edit.removeStickerImage");
    assert_eq!(topic_extra(&h, "A", "image"), None);
}

#[test]
fn copy_as_image_entry_puts_a_png_on_the_clipboard() {
    let mut h = harness();
    build_small_tree(&mut h);
    let before = doc(&h).revision();
    h.state_mut()
        .perform(Action::RunWith("export.copyAsImage", r#"{"format":"png"}"#));
    h.run();
    assert_eq!(h.state().status(), Some("已拷贝为图片"));
    assert_eq!(doc(&h).revision(), before, "拷贝不改文档");
}

#[test]
fn agent_review_reverts_only_the_agent_change() {
    let mut h = harness();
    let root = root_id(&h);
    let mut args = serde_json::Map::new();
    args.insert("parent".into(), json!(root));
    args.insert("title".into(), json!("Agent 加的"));
    h.state_mut()
        .run_for_agent("topic.addChild", &args)
        .expect("Agent 改动成功");
    h.run();
    assert!(titles(&h).contains(&"Agent 加的".to_string()));

    h.get_by_label("工具栏·审阅").click();
    h.run();
    assert!(h.state().review_open());
    h.get_by_label_contains("撤回 ").click();
    h.run();
    assert!(
        !titles(&h).contains(&"Agent 加的".to_string()),
        "Agent 的改动被撤回"
    );
}

#[test]
fn agent_review_keeps_batch_links_and_actions_inside_the_window() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    let b = id_by_title(&h, "B");
    let args = json!({"commands": [
        {"id":"insert.webLink","args":{"topic":a,"url":"https://example.org/a"}},
        {"id":"insert.webLink","args":{"topic":b,"url":"https://example.org/b"}}
    ]});
    h.state_mut()
        .run_for_agent("edit.batch", args.as_object().unwrap())
        .unwrap();
    h.state_mut().perform(Action::AgentReview);
    for size in [egui::vec2(1000., 700.), egui::vec2(480., 320.)] {
        h.set_size(size);
        h.run();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        for label in ["待审阅", "撤回 ", "保留 ", "没帮助"] {
            let rect = h.get_by_label_contains(label).rect();
            assert!(
                screen.contains_rect(rect),
                "{label} 超出 {screen:?}：{rect:?}"
            );
        }
        assert!(h.query_by_label_contains("$ref").is_none());
        h.get_by_label("批量修改链接");
        h.get_by_label("修改「A」的链接");
        let last = h.get_by_label("修改「B」的链接").rect();
        let keep = h.get_by_label_contains("保留 ").rect();
        assert!(
            keep.top() - last.bottom() < 2.0 * keep.height(),
            "操作按钮应紧跟改动列表"
        );
        shot(&mut h, &format!("review-links-{}", size.x));
    }
    h.get_by_label_contains("撤回 ").click();
    h.run();
    for title in ["A", "B"] {
        assert!(topic_extra(&h, title, "href").is_none());
    }
    assert!(!h.state().status().unwrap().contains("$ref"));
}

#[test]
fn agent_review_wraps_long_titles_and_keeps_mixed_edits_distinct() {
    let mut h = harness();
    let root = root_id(&h);
    let title = format!("{} · href", "很长的主题名".repeat(10));
    let args = json!({"commands": [
        {"id":"topic.setTitle","args":{"topic":root,"title":title}},
        {"id":"insert.webLink","args":{"topic":root,"url":"https://example.org/"}}
    ]});
    h.state_mut()
        .run_for_agent("edit.batch", args.as_object().unwrap())
        .unwrap();
    h.state_mut().perform(Action::AgentReview);
    h.set_size(egui::vec2(480., 520.));
    h.run();
    h.get_by_label("批量修改");
    let line = h.get_by_label(&format!("修改「{title}」的链接")).rect();
    assert!(line.left() >= 0.0 && line.right() <= 480.0);
    assert!(line.height() > h.get_by_label("待审阅").rect().height() * 2.0);
    h.get_by_label_contains("保留 ").click();
    h.run();
    h.get_by_label("已保留");
    assert_eq!(
        topic_extra(&h, &title, "href"),
        Some(json!("https://example.org/"))
    );
}

#[test]
fn agent_review_without_changes_shows_an_empty_state() {
    let mut h = harness();
    h.state_mut().perform(Action::AgentReview);
    h.run();
    h.get_by_label("还没有 Agent 改动");
}

#[test]
fn sticker_form_searches_the_catalog_and_inserts_the_pick() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    run_entry(&mut h, "insert.sticker");
    assert_eq!(h.state().form_command(), Some("insert.sticker"));
    fill(&mut h, "搜索", "cat");
    h.run();
    let first = h
        .get_all_by_role(Role::Button)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.to_lowercase().contains("cat"))
        })
        .expect("搜索结果里有猫");
    first.click();
    h.run();
    h.get_by_label("确定").click();
    h.run();
    assert_eq!(h.state().form_command(), None);
    assert!(
        topic_extra(&h, "A", "image").is_some(),
        "贴纸作为图片插到主题上"
    );
}

#[test]
fn paste_content_entry_asks_for_text_and_adds_topics_under_the_selection() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "B");
    run_entry(&mut h, "import.pasteContent");
    assert_eq!(h.state().form_command(), Some("import.pasteContent"));
    fill(&mut h, "文本", "粘贴来的");
    h.get_by_label("确定").click();
    h.run();
    assert_eq!(children_of(&h, "B"), ["粘贴来的"]);
}

#[test]
fn plus_key_and_agent_review_shortcuts_follow_canvas_focus() {
    let mut h = harness();
    press_with(&mut h, Modifiers::COMMAND, Key::Plus);
    assert!((h.state().view().zoom - 1.2).abs() < 0.001);
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::R);
    assert!(h.state().review_open());
}

#[test]
fn local_history_window_compares_and_keeps_the_original_tab() {
    let dir = temp_path("history");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("保存历史.xmind");
    let mut session = Session::blank_seeded(77);
    session.load_preferences(dir.join("prefs.json")).unwrap();
    let root = session
        .doc()
        .topic(session.doc().sheets()[0].root)
        .unwrap()
        .id
        .clone();
    session
        .run("file.saveAs", json!({"path":file}).as_object().unwrap())
        .unwrap();
    session
        .run(
            "topic.addChild",
            json!({"parent":root,"title":"历史差异检查"})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    session.run("file.save", &Default::default()).unwrap();
    let hash = std::fs::read(&file).unwrap();
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    h.state_mut().perform(Action::LocalHistory);
    h.run();
    h.get_by_label("比较").click();
    h.run();
    h.get_by_label_contains("新增 1");
    h.get_by_label("恢复为副本").click();
    h.run();
    assert_eq!(h.state().session().tabs().count(), 2);
    assert!(h.state().session().is_dirty());
    assert_eq!(doc(&h).live_count(), 1);
    assert_eq!(std::fs::read(&file).unwrap(), hash);
}

/// 一份放在临时文件夹里的加密文件。
fn locked_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ramo-ui-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("加密.xmind");
    let mut s = Session::blank_seeded(11);
    let mut run = |id: &str, args: serde_json::Value| {
        s.run(id, args.as_object().unwrap()).unwrap();
    };
    run(
        "file.setPassword",
        json!({"password": "对的密码", "hint": "老地方"}),
    );
    run("file.saveAs", json!({"path": path, "overwrite": true}));
    path
}

#[test]
fn an_encrypted_file_asks_for_its_password_and_opens() {
    let path = locked_file("unlock");
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(path.clone()));
    h.run();
    h.get_by_label_contains("老地方");
    // 密码不对时留在窗口里说明原因。
    h.get_by_label("密码").focus();
    h.run();
    type_text(&mut h, "错的");
    h.get_by_label("打开").click();
    h.run();
    h.get_by_label_contains("密码错误");
    assert!(!h.state().session().is_readable());
    h.get_by_label("密码").focus();
    h.run();
    type_text(&mut h, "对的密码");
    h.get_by_label("打开").click();
    h.run();
    assert!(h.state().session().is_readable());
    assert_eq!(doc(&h).live_count(), 1);
    assert_eq!(h.state().session().path(), Some(path.as_path()));
    assert!(h.query_by_label("密码").is_none());

    // 取消后不会每一帧都重新弹出来。
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(path));
    h.run();
    h.get_by_label("取消").click();
    h.run();
    h.run();
    assert!(h.query_by_label("密码").is_none());
}

#[test]
fn a_password_is_set_from_the_menu_only_when_both_entries_match() {
    let mut h = harness();
    h.state_mut().perform(Action::SetPassword);
    h.run();
    for (label, text) in [("新密码", "abc-123"), ("再输一次", "abc-124")] {
        h.get_by_label(label).focus();
        h.run();
        type_text(&mut h, text);
    }
    h.get_by_label("确定").click();
    h.run();
    h.get_by_label_contains("两次输入的密码不一样");
    assert!(h.state().session().active_encryption().is_none());
    h.get_by_label("再输一次").focus();
    h.run();
    press_with(&mut h, Modifiers::COMMAND, Key::A);
    type_text(&mut h, "abc-123");
    h.get_by_label("确定").click();
    h.run();
    assert_eq!(
        h.state().session().active_encryption().map(|(p, _)| p),
        Some("abc-123".to_string())
    );
}

#[test]
fn print_and_map_shot_shortcuts_save_real_files() {
    let dir = std::env::temp_dir().join(format!("ramo-ui-print-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (pdf, png) = (dir.join("a.pdf"), dir.join("a.png"));
    let with = |save: &PathBuf| {
        harness_with(App::new(
            Session::blank_seeded(7),
            Box::new(FakeDialogs {
                save: Some(save.clone()),
                ..FakeDialogs::default()
            }),
        ))
    };
    let mut h = with(&pdf);
    press_with(&mut h, Modifiers::COMMAND, Key::P);
    h.get_by_label("纵向").click();
    h.run();
    h.get_by_label("存为 PDF…").click();
    h.run();
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF-"));

    let mut h = with(&png);
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.get_by_label("1:1").click();
    h.run();
    h.get_by_label("保存图片…").click();
    h.run();
    let shot = image::open(&png).unwrap();
    assert_eq!(shot.width(), shot.height(), "比例真的用上了");
}

#[test]
fn the_gantt_window_lists_tasks_and_dragging_a_bar_moves_its_dates() {
    const DAY: u64 = 86_400_000;
    let mut session = Session::blank_seeded(7);
    let root = session
        .doc()
        .topic(session.doc().sheets()[0].root)
        .unwrap()
        .id
        .clone();
    let mut run =
        |id: &str, args: serde_json::Value| session.run(id, args.as_object().unwrap()).unwrap();
    let topic = run("topic.addChild", json!({"parent": root, "title": "写说明"}))["id"].clone();
    run(
        "gantt.edit",
        json!({"topic": topic, "start": 20_000 * DAY, "due": 20_004 * DAY}),
    );
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::G);
    let bar = h.get_by_label("写说明 的时间条").rect();
    let day = bar.width() / 4.0;
    let from = bar.center();
    let to = from + egui::vec2(day * 2.0, 0.0);
    h.drag_at(from);
    h.run();
    h.hover_at(from + egui::vec2(day, 0.0));
    h.run();
    h.hover_at(to);
    h.run();
    h.drop_at(to);
    h.run();
    let d = doc(&h);
    let key = d.find(topic.as_str().unwrap()).unwrap();
    let task = &d.topic(key).unwrap().extra["extensions"][0]["content"];
    assert_eq!(task["start"], 20_002 * DAY);
    assert_eq!(task["due"], 20_006 * DAY);
    // 点任务名会在导图里选中它；再按一次快捷键关掉。
    h.get_by_label("写说明").click();
    h.run();
    assert_eq!(h.state().selected(), topic.as_str());
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::G);
    assert!(h.query_by_label("写说明 的时间条").is_none());
}

/// 从一个时间条右边的圆点拖到另一个任务，建立依赖；右键能取消；上下键换任务。
#[test]
fn gantt_tasks_are_linked_by_dragging_and_browsed_with_arrow_keys() {
    const DAY: u64 = 86_400_000;
    let mut session = Session::blank_seeded(7);
    let root = session
        .doc()
        .topic(session.doc().sheets()[0].root)
        .unwrap()
        .id
        .clone();
    let mut run =
        |id: &str, args: serde_json::Value| session.run(id, args.as_object().unwrap()).unwrap();
    let mut ids = Vec::new();
    for (i, title) in ["设计", "开发"].into_iter().enumerate() {
        let id = run("topic.addChild", json!({"parent": root, "title": title}))["id"].clone();
        let start = 20_000 + i as u64 * 6;
        run(
            "gantt.edit",
            json!({"topic": id, "start": start * DAY, "due": (start + 3) * DAY}),
        );
        ids.push(id);
    }
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    press_with(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::G);
    let from = h.get_by_label("从 设计 连到后续任务").rect().center();
    let to = h.get_by_label("开发 的时间条").rect().center();
    h.drag_at(from);
    h.run();
    h.hover_at(from + egui::vec2(12.0, 6.0));
    h.run();
    h.hover_at(to);
    h.run();
    h.drop_at(to);
    h.run();
    let links = |h: &Harness<'_, App>| {
        let d = doc(h);
        let key = d.find(ids[1].as_str().unwrap()).unwrap();
        d.topic(key).unwrap().extra["extensions"][0]["content"]["dependencies"].clone()
    };
    assert_eq!(links(&h)[0]["id"], ids[0]);

    h.get_by_label("设计").click();
    h.run();
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().selected(), ids[1].as_str(), "下键到下一个任务");

    h.get_by_role_and_label(egui::accesskit::Role::Button, "开发")
        .click_secondary();
    h.run();
    h.get_by_label("取消依赖「设计」").click();
    h.run();
    assert!(links(&h).as_array().is_none_or(Vec::is_empty));
}

/// 自动检查只在有新版本时出声；点了才打开下载页；跳过的版本不再提示。
#[test]
fn automatic_update_check_only_speaks_up_for_a_new_version() {
    let url = "https://github.com/wang5333/ramo/releases/tag/9.9";
    let mut h = harness_dialogs(None, None);
    let answer = |h: &mut Harness<'static, App>, reply: Result<Value, String>| {
        let (send, receive) = std::sync::mpsc::channel();
        send.send(reply).unwrap();
        h.state_mut().watch_updates(receive);
        h.run();
    };
    let new = || Ok(json!({"newer": true, "latest": "9.9", "url": url}));
    let notice = "千枝有新版本 9.9";

    let before = h.state().status().map(str::to_owned);
    answer(&mut h, Err("没有网络".into()));
    answer(
        &mut h,
        Ok(json!({"newer": false, "latest": "0.1", "url": url})),
    );
    assert!(h.query_by_label(notice).is_none());
    assert_eq!(h.state().status().map(str::to_owned), before);

    answer(&mut h, new());
    h.get_by_label(notice);
    h.get_by_label("查看并下载").click();
    h.step();
    let opened = h
        .output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::OpenUrl(open) if open.url == url));
    assert!(opened, "点了才打开下载页");
    h.run();
    assert!(h.query_by_label(notice).is_none());

    answer(&mut h, new());
    h.get_by_label("跳过这一版").click();
    h.run();
    answer(&mut h, new());
    assert!(h.query_by_label(notice).is_none(), "跳过的版本不再提示");
}

#[test]
fn software_update_dialog_guards_unsaved_maps_and_handles_online_upgrade() {
    let url = "https://github.com/wang5333/ramo/releases/tag/9.9";
    let mut h = harness_dialogs(None, None);
    let reply = json!({
        "current": "0.19.0",
        "latest": "9.9",
        "newer": true,
        "url": url,
        "notes": "- 在线升级支持校验后自动替换",
        "download": {
            "name": "Ramo-9.9-macos-universal.zip",
            "url": "https://github.com/wang5333/ramo/releases/download/9.9/Ramo-9.9-macos-universal.zip",
            "size": 1024,
            "kind": "macos-zip",
            "checksumsUrl": "https://github.com/wang5333/ramo/releases/download/9.9/SHA256SUMS.txt",
            "canAutoInstall": true
        }
    });

    // 关于对话框里可直接看到检查更新入口。
    h.state_mut().perform(Action::About);
    h.run();
    h.get_by_label("关于千枝 · Ramo");
    h.get_by_label("检查更新…");
    h.get_by_label("关闭关于").click();
    h.run();

    // 存在未保存修改时，点击立即在线升级会提醒先保存，不会直接退出丢数据。
    let root = root_id(&h);
    h.state_mut()
        .session_mut()
        .run(
            "topic.setTitle",
            &json!({"topic": root, "title": "未保存改动"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(Ok(reply)).unwrap();
    h.state_mut().watch_manual_updates(rx);
    h.run();
    h.get_by_label("软件更新");
    h.get_by_label("发现新版本 9.9（当前 0.19.0）");
    h.get_by_label("- 在线升级支持校验后自动替换");
    h.get_by_label("立即在线升级").click();
    h.run();
    assert!(
        h.query_all_by_label("有未保存的导图，请先保存后再在线升级")
            .next()
            .is_some()
    );
    assert!(!h.state().should_quit());

    // 下载校验完成后若需手动安装（如 Linux DEB 或未放入「应用程序」），展示提示与「显示文件」按钮。
    let (dtx, drx) = std::sync::mpsc::channel();
    dtx.send(Ok(json!({
        "updated": false,
        "verified": true,
        "restartRequired": false,
        "version": "9.9",
        "downloadedPath": "/tmp/Ramo-9.9-macos-universal.zip",
        "hint": "当前未从 Ramo.app 启动，已为你下载并校验新版本安装包。"
    })))
    .unwrap();
    h.state_mut().watch_update_install("9.9", drx);
    h.run();
    h.get_by_label("显示文件");

    // 后台安装完成且需要重启时，窗口会优雅退出以完成替换重启。
    let (itx, irx) = std::sync::mpsc::channel();
    itx.send(Ok(json!({
        "updated": true,
        "verified": true,
        "restartRequired": true,
        "version": "9.9"
    })))
    .unwrap();
    h.state_mut().watch_update_install("9.9", irx);
    h.run();
    assert!(h.state().should_quit());
}

#[test]
fn upgrade_mermaid_menu_and_undo() {
    let md = temp_path("import.mmd");
    let target = temp_path("export.mmd");
    std::fs::write(&md, "mindmap\n  root((主题))\n    一项\n    二项").unwrap();
    let mut h = harness_dialogs(Some(md), Some(target.clone()));
    let count = doc(&h).sheets().len();
    run_entry(&mut h, "import.mermaid");
    assert_eq!(h.state().sheet(), count);
    run_entry(&mut h, "export.mermaid");
    let result = std::fs::read_to_string(target).unwrap();
    assert!(result.starts_with("mindmap\n") && result.contains("一项"));
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(doc(&h).sheets().len(), count);
}

#[test]
fn mixed_level_box_selection_cannot_make_a_summary() {
    let mut h = harness();
    build_small_tree(&mut h);
    let root = h.state().topic_screen_rect(&root_id(&h)).unwrap();
    let child = h.state().topic_screen_rect(&id_by_title(&h, "A")).unwrap();
    let area = root.union(child).expand(4.);
    drag_canvas(&mut h, area.min, area.max, Modifiers::SHIFT);
    assert_eq!(h.state().selection_count(), 2);
    let before = doc(&h).revision();
    h.state_mut().perform(Action::Run("topic.addSummary"));
    assert_eq!(
        doc(&h).revision(),
        before,
        "父子混选不能给未选中的兄弟加概要"
    );
    assert!(!h.state().is_editing());
    assert_eq!(
        h.state().status(),
        Some("请选择同一父主题下的一个或几个主题")
    );
}

#[test]
fn new_floating_topic_remains_visible_when_focusing_a_branch() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    h.state_mut().perform(Action::FocusBranch);
    h.run();
    h.get_by_label("插入").click();
    h.run();
    h.get_by_label_contains("自由主题").click();
    h.run();
    assert!(h.state().is_editing());
    assert!(
        h.get_by_label("主题标题").is_focused(),
        "新主题的编辑框应自动获得焦点"
    );
    type_text(&mut h, "新想法");
    press(&mut h, Key::Enter);
    assert!(
        titles(&h).iter().any(|s| s == "新想法"),
        "{:?} {:?} editing={} selected={:?}",
        titles(&h),
        h.state().status(),
        h.state().is_editing(),
        h.state().selected()
    );
    let id = id_by_title(&h, "新想法");
    let area = h.state().topic_screen_rect(&id).unwrap();
    assert!(h.state().canvas_rect().contains_rect(area));
    h.state_mut().select(None);
    h.run();
    click_at(&mut h, area.center());
    assert_eq!(h.state().selected(), Some(id.as_str()));
}

#[test]
fn hovering_a_folded_branch_during_drag_reveals_a_drop_target() {
    let mut h = harness();
    build_small_tree(&mut h);
    select_title(&mut h, "A");
    h.state_mut().perform(Action::ToggleFold);
    h.run();
    let a1 = id_by_title(&h, "A1");
    let from = center_of(&h, "B");
    let to = center_of(&h, "A");
    let blank = to + egui::vec2(0., 100.);
    h.hover_at(from);
    pointer(&mut h, from, true);
    h.run();
    h.hover_at(to);
    h.run_steps(15);
    assert!(h.state().topic_screen_rect(&a1).is_none(), "路过时不展开");
    h.hover_at(blank);
    h.run_steps(40);
    assert!(h.state().topic_screen_rect(&a1).is_none(), "离开就取消");
    h.hover_at(to);
    h.run_steps(16);
    assert!(h.state().topic_screen_rect(&a1).is_none(), "回来重新计时");
    h.run_steps(26);
    let destination = center_of(&h, "A1");
    // A 展开后插入 A1，B 的布局下标改变，最终拖的仍应是 B。
    h.hover_at(destination);
    h.step();
    pointer(&mut h, destination, false);
    h.run();
    assert_eq!(children_of(&h, "A1"), ["B"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert!(h.state().topic_screen_rect(&a1).is_none());
}

#[test]
fn help_menu_and_release_notes_expose_check_updates_in_window_menu_bar() {
    let mut h = harness_dialogs(None, None);
    let menus = h.state().menus();
    let help = menus.iter().find(|m| m.title == "帮助").expect("帮助菜单");
    let help_actions: Vec<&Action> = help.entries().map(|e| &e.action).collect();
    assert!(help_actions.contains(&&Action::ReleaseNotes));
    assert!(help_actions.contains(&&Action::CheckUpdates));
    assert!(help_actions.contains(&&Action::About));
    let file = menus.iter().find(|m| m.title == "文件").expect("文件菜单");
    assert!(
        !file
            .entries()
            .any(|e| matches!(e.action, Action::CheckUpdates | Action::About)),
        "检查更新与关于放在帮助菜单，避免在 Windows 长文件菜单底部被裁切且不重复"
    );

    // 预置后台通道，避免测试期间触发真实联网。
    let (_tx, rx) = std::sync::mpsc::channel();
    h.state_mut().watch_updates(rx);

    // 窗口内菜单栏（Windows / Linux 路径）：帮助 → 检查更新… 可直接点击并打开软件更新弹窗。
    h.get_by_label("帮助").click();
    h.run();
    h.get_by_label_contains("更新说明");
    h.get_by_label_contains("关于千枝 · Ramo");
    h.get_by_label_contains("检查更新…").click();
    h.run_steps(2);
    h.get_by_label("软件更新");
    assert!(h.query_all_by_label("正在检查更新…").next().is_some());
    h.get_by_label("关闭").click();
    h.run_steps(2);
    assert!(h.query_by_label("软件更新").is_none());

    // 更新说明窗口里也能直接点「检查更新…」。
    h.get_by_label("帮助").click();
    h.run_steps(2);
    h.get_by_label_contains("更新说明").click();
    h.run_steps(2);
    h.get_by_label("检查更新…").click();
    h.run_steps(2);
    h.get_by_label("软件更新");
    assert!(h.query_all_by_label("正在检查更新…").next().is_some());
}
