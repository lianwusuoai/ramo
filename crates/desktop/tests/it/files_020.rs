//! 0.20 文件类的窗口行为：修复、恢复标签页、保存全部等。
use super::*;

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ramo-files020-{}-{name}", std::process::id()))
}

/// 存一份导图再截掉末尾，相当于没下载完。
fn cut_file(name: &str) -> PathBuf {
    let path = temp_path(name);
    let mut h = harness_with(App::new(
        Session::blank_seeded(7),
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.clone()),
        }),
    ));
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Save);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() - 40]).unwrap();
    path
}

#[test]
fn a_damaged_file_offers_to_recover_its_content() {
    let path = cut_file("damaged.xmind");
    let before = std::fs::read(&path).unwrap();
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(path.clone()));
    h.run();
    h.get_by_label("修复打开（试用）").click();
    h.run();
    assert!(h.query_by_label("修复打开（试用）").is_none());
    let session = h.state().session();
    assert_eq!(session.access(), &mm_session::Access::Editable);
    assert!(titles(&h).len() > 1, "{:?}", titles(&h));
    assert!(session.is_dirty() && session.path().is_none());
    assert_eq!(std::fs::read(&path).unwrap(), before, "原文件不动");

    // 文件根本不在时，修复没有意义，不要问。
    let mut h = harness();
    h.state_mut()
        .perform(Action::OpenPath(temp_path("not-there.xmind")));
    h.run();
    assert!(h.query_by_label("修复打开（试用）").is_none());
}

struct Copied(mm_desktop::Clip);

impl Dialogs for Copied {
    fn open(&mut self) -> Option<PathBuf> {
        None
    }
    fn save(&mut self, _: &str, _: &str) -> Option<PathBuf> {
        None
    }
    fn clipboard(&mut self) -> mm_desktop::Clip {
        self.0.clone()
    }
}

/// F缺4：窗口里按粘贴键时，读得到网页格式就按它的层级来。
#[test]
fn pasting_a_web_page_in_the_window_uses_its_structure() {
    let clip = mm_desktop::Clip::Rich {
        text: "甲\n乙".into(),
        html: "<ul><li>甲<ul><li>乙</li></ul></li></ul>".into(),
    };
    let mut h = harness_with(App::new(Session::blank_seeded(7), Box::new(Copied(clip))));
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    h.event(egui::Event::Paste("甲\n乙".into()));
    h.run();
    assert_eq!(children_of(&h, "甲"), vec!["乙"]);
}

thread_local! {
    static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct Named(Vec<PathBuf>);

impl Dialogs for Named {
    fn open(&mut self) -> Option<PathBuf> {
        None
    }
    fn save(&mut self, _: &str, _: &str) -> Option<PathBuf> {
        ASKED.with(|n| n.set(n.get() + 1));
        self.0.pop()
    }
    fn reveal(&mut self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path.with_extension("revealed"), "")
    }
}

/// F优55：没有位置的逐份问，取消的那份如实说没存，当前标签页不变。
#[test]
fn save_all_asks_for_places_and_reports_what_was_left() {
    let path = temp_path("save-all.xmind");
    let _ = std::fs::remove_file(&path);
    let app = App::new(
        Session::blank_seeded(7),
        Box::new(Named(vec![path.clone()])),
    );
    let mut h = harness_with(app);
    build_small_tree(&mut h);
    h.state_mut().perform(Action::NewTab);
    h.run();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::SaveAll);
    h.run();
    assert!(path.exists());
    assert_eq!(h.state().session().tab_index(), 1);
    let dirty: Vec<bool> = h.state().session().tabs().map(|t| t.is_dirty()).collect();
    assert_eq!(dirty, vec![false, true]);
    let said = h.state().status().unwrap_or_default().to_string();
    assert!(said.contains("还有 1 份没有保存"), "{said}");

    // F优60：打开所在文件夹。
    h.state_mut().perform(Action::ActivateTab(0));
    h.run();
    h.state_mut().perform(Action::Run("file.reveal"));
    h.run();
    assert!(path.with_extension("revealed").exists());

    // F优90：关掉再找回来。
    h.state_mut().perform(Action::CloseWindow);
    h.run();
    assert_eq!(h.state().session().tabs().count(), 1);
    h.state_mut().perform(Action::Run("file.reopenClosed"));
    h.run();
    assert_eq!(h.state().session().path(), Some(path.as_path()));
    assert_eq!(h.state().session().tabs().count(), 2);
}

/// 取消一次就停下，后面的不再接着弹，都算没保存。
#[test]
fn cancelling_one_save_dialog_stops_the_rest() {
    let mut h = harness_with(App::new(
        Session::blank_seeded(7),
        Box::new(Named(Vec::new())),
    ));
    build_small_tree(&mut h);
    for _ in 0..2 {
        h.state_mut().perform(Action::NewTab);
        h.run();
        build_small_tree(&mut h);
    }
    let before = ASKED.with(std::cell::Cell::get);
    h.state_mut().perform(Action::SaveAll);
    h.run();
    assert_eq!(ASKED.with(std::cell::Cell::get) - before, 1);
    let said = h.state().status().unwrap_or_default().to_string();
    assert!(said.contains("还有 3 份没有保存"), "{said}");
}

/// M优4：选好表格先看各列会变成什么，改一列再导入。
#[test]
fn importing_a_table_shows_what_each_column_becomes() {
    let csv = temp_path("people.csv");
    std::fs::write(&csv, "任务,负责人,城市\n设计,张三,北京\n开发,李四,上海\n").unwrap();
    let mut h = crate::entries::harness_dialogs(Some(csv), None);
    h.state_mut().perform(Action::Run("import.csv"));
    h.run();
    assert_eq!(doc(&h).sheets().len(), 1, "确认前不改文档");
    assert!(h.query_by_label("负责人：负责人").is_some());
    h.get_by_label("城市：自定义属性").click();
    h.run();
    h.get_by_label("标签").click();
    h.run();
    h.get_by_label("导入").click();
    h.run();
    assert_eq!(doc(&h).sheets().len(), 2);
    assert_eq!(
        crate::entries::topic_extra(&h, "设计", "labels"),
        Some(serde_json::json!(["北京"]))
    );
}

fn drag(h: &mut Harness<'_, App>, from: egui::Pos2, by: egui::Vec2, button: egui::PointerButton) {
    for (pos, pressed) in [
        (from, Some(true)),
        (from + by, None),
        (from + by, Some(false)),
    ] {
        h.hover_at(pos);
        if let Some(pressed) = pressed {
            h.event(egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.run();
    }
}

/// F缺13、D缺6：中键拖、按住空格拖都是移动画布，从主题上开始拖也不会把主题拖走。
#[test]
fn middle_button_and_space_drags_move_the_canvas() {
    let mut h = harness();
    build_small_tree(&mut h);
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    h.run();
    let on_topic = |h: &Harness<'_, App>| h.state().topic_screen_rect(&a).unwrap().center();
    let before = titles(&h);
    let by = egui::vec2(-70.0, 60.0);
    let (at, pan) = (on_topic(&h), h.state().view().pan);
    drag(&mut h, at, by, egui::PointerButton::Middle);
    assert_eq!(h.state().view().pan, pan + by);

    let (at, pan) = (on_topic(&h), h.state().view().pan);
    h.key_down(egui::Key::Space);
    h.run();
    drag(&mut h, at, by, egui::PointerButton::Primary);
    h.key_up(egui::Key::Space);
    h.run();
    assert_eq!(h.state().view().pan, pan + by);
    assert!(!h.state().is_typing(), "拖过之后松开空格不进入编辑");
    assert_eq!(titles(&h), before);

    // 只按一下空格还是编辑。
    h.key_press(egui::Key::Space);
    h.run();
    assert!(h.state().is_typing());
}

#[test]
fn settings_search_and_reset_are_scoped_to_one_item() {
    let mut h = harness();
    h.state_mut().perform(Action::Preferences);
    h.run();
    h.get_by_label("深色").click();
    h.run();
    h.get_by_label("显示添加主题按钮").click();
    h.run();
    h.get_by_role(egui::accesskit::Role::TextInput).focus();
    h.run();
    type_text(&mut h, "深色");
    h.get_by_label("深色");
    assert!(h.query_by_label("显示添加主题按钮").is_none());
    h.get_by_label("恢复默认 外观模式").click();
    h.run();
    assert_eq!(h.state().session().appearance(), "auto");
    assert!(!h.state().session().add_topic_button());
    h.get_by_label("完成设置").click();
    h.run();
    h.state_mut().perform(Action::Preferences);
    h.run();
    h.get_by_label("编辑时检查拼写（用系统词典）");
    assert!(h.state().session().checks_spelling());
}

#[test]
fn shortcut_preset_reaches_canvas_and_folds_the_selection() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Shortcuts);
    h.run();
    h.get_by_label("整套切换").click();
    h.run();
    h.get_by_label("Freeplane、FreeMind 习惯").click();
    h.run();
    h.get_by_label("关闭").click();
    h.run();
    let a = id_by_title(&h, "A");
    h.state_mut().select(Some(&a));
    press(&mut h, Key::Insert);
    type_text(&mut h, "快捷键新建");
    press(&mut h, Key::Enter);
    assert!(children_of(&h, "A").iter().any(|c| c == "快捷键新建"));
    h.state_mut().select(Some(&a));
    press(&mut h, Key::Space);
    assert!(doc(&h).topic(doc(&h).find(&a).unwrap()).unwrap().folded);
}

// F缺5、F缺38、X缺35、F缺24：新主题里用输入法，接着打字，不应覆盖上一层。
#[test]
fn composition_inside_a_new_topic_preserves_neighbors_and_caret() {
    let mut h = harness();
    let r = root_id(&h);
    h.state_mut().select(Some(&r));
    press(&mut h, Key::Tab);
    type_text(&mut h, "Caf");
    for (candidate, confirmed) in [("´", "é"), ("hua", "花")] {
        h.event(egui::Event::Ime(egui::ImeEvent::Preedit {
            text: candidate.into(),
            active_range_chars: None,
        }));
        h.run();
        h.event(egui::Event::Ime(egui::ImeEvent::Commit(confirmed.into())));
        h.run();
    }
    type_text(&mut h, "!");
    press(&mut h, Key::Enter);
    assert_eq!(titles(&h), ["中心主题", "Café花!"]);
    press(&mut h, Key::Enter);
    type_text(&mut h, "下一个");
    press(&mut h, Key::Enter);
    assert_eq!(titles(&h), ["中心主题", "Café花!", "下一个"]);
}

#[test]
fn printer_preview_can_turn_pages_and_return_without_a_pdf_reader() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Print);
    h.run();
    h.get_by_label("纵向").click();
    h.run();
    h.get_by_label("打印预览").click();
    h.run();
    h.get_by_label("1 / 1");
    shot(&mut h, "print-preview");
    h.get_by_label("返回设置").click();
    h.run();
    h.get_by_label("存为 PDF…");
    h.get_by_label("取消").click();
    h.run();
    assert!(h.query_by_label("打印预览").is_none());
}

#[test]
fn alt_drop_links_files_while_normal_drop_embeds_them() {
    #[derive(Debug)]
    struct Local(PathBuf);
    impl egui::DroppedFile for Local {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }
    let path = temp_path("image.svg");
    std::fs::write(
        &path,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="25" height="10"/>"#,
    )
    .unwrap();
    for (alt, scheme) in [(true, "file:"), (false, "xap:")] {
        let mut h = harness();
        h.event(egui::Event::ModifiersChanged(if alt {
            Modifiers::ALT
        } else {
            Modifiers::NONE
        }));
        h.input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Local(path.clone())));
        h.run();
        let id = id_by_title(&h, path.file_name().unwrap().to_str().unwrap());
        let topic = doc(&h).topic(doc(&h).find(&id).unwrap()).unwrap();
        assert!(topic.extra["href"].as_str().unwrap().starts_with(scheme));
        h.state_mut().perform(Action::Undo);
        h.run();
        assert_eq!(titles(&h), ["中心主题"]);
    }
}

#[test]
fn printer_preview_pages_follow_split_settings() {
    let mut session = Session::blank_seeded(7);
    session
        .run(
            "print.split",
            serde_json::json!({"columns":2,"rows":1})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Print);
    h.run();
    h.get_by_label("打印预览").click();
    h.run();
    h.get_by_label("1 / 2");
    h.get_by_label("下一页").click();
    h.run();
    h.get_by_label("2 / 2");
    h.get_by_label("上一页").click();
    h.run();
    h.get_by_label("1 / 2");
    press(&mut h, Key::Escape);
    h.get_by_label("打印预览");
}

#[test]
fn opening_print_settings_does_not_invert_color_choices() {
    let mut session = Session::blank_seeded(13);
    for (key, enabled) in [("print.background", true), ("print.monochrome", false)] {
        session
            .run(
                key,
                serde_json::json!({"enabled":enabled}).as_object().unwrap(),
            )
            .unwrap();
    }
    let mut h = harness_with(App::new(session, Box::new(FakeDialogs::default())));
    for _ in 0..2 {
        h.state_mut().perform(Action::Print);
        h.run();
        let cfg = h.state().session().preference_value("printConfig").unwrap();
        assert_eq!(cfg["background"], true);
        assert_eq!(cfg["monochrome"], false);
        h.get_by_label("取消").click();
        h.run();
    }
}

#[test]
fn svg_outline_menu_exports_paths_and_leaves_default_unchanged() {
    let path = temp_path("svg-outlines.svg");
    let mut h = harness_with(App::new(
        Session::blank_seeded(7),
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.clone()),
        }),
    ));
    build_small_tree(&mut h);
    h.state_mut().perform(Action::RunWith(
        "file.export.svg",
        r#"{"outlineText":true}"#,
    ));
    h.run();
    let curves = std::fs::read_to_string(&path).unwrap();
    assert!(curves.contains("<path") && !curves.contains("<text"));
    h.state_mut().perform(Action::ExportSvg);
    h.run();
    assert!(std::fs::read_to_string(path).unwrap().contains("<text"));
}

#[test]
fn remember_branch_format_after_success_but_not_cancellation() {
    let path = temp_path("remember.md");
    let session = Session::blank_seeded(45);
    let mut h = harness_with(App::new(
        session,
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.clone()),
        }),
    ));
    build_small_tree(&mut h);
    let id = id_by_title(&h, "A");
    h.state_mut().select(Some(&id));
    for (i, action) in ["Markdown", "SVG", ""].into_iter().enumerate() {
        h.state_mut().perform(Action::Run("export.branch"));
        h.run();
        if !action.is_empty() {
            h.get_by_label(action).click();
            h.run();
        }
        if i == 1 {
            h.get_by_label("取消").click();
        } else {
            h.get_by_label("导出…").click();
        }
        h.run();
        assert_eq!(
            h.state()
                .session()
                .preference_value("exportChoices")
                .unwrap()["export.branch"],
            "markdown"
        );
        assert!(std::fs::read_to_string(&path).unwrap().contains("A1"));
    }
}

#[test]
fn deleting_on_the_left_keeps_selection_on_a_sibling() {
    let mut h = harness();
    let root = root_id(&h);
    let names = ["甲", "乙", "丙", "丁", "戊", "己"];
    for title in names {
        h.state_mut()
            .run_for_agent(
                "topic.addChild",
                serde_json::json!({"parent":root,"title":title})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
    }
    h.run();
    let center = center_of(&h, "中心主题");
    let idx = names
        .iter()
        .position(|title| center_of(&h, title).x < center.x)
        .expect("至少一个主题在左侧");
    let pos = center_of(&h, names[idx]);
    click_at(&mut h, pos);
    assert_eq!(
        h.state().selected(),
        Some(id_by_title(&h, names[idx]).as_str())
    );
    press(&mut h, Key::Delete);
    assert!(!titles(&h).iter().any(|t| t == names[idx]));
    let neighbor = names
        .get(idx + 1)
        .copied()
        .unwrap_or_else(|| names[idx - 1]);
    assert_eq!(
        h.state().selected(),
        Some(id_by_title(&h, neighbor).as_str())
    );
}

#[test]
fn read_only_topic_can_be_selected_and_copied_but_not_removed() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/real/xmind-sdk-javascript-features-legacy.xmind");
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(path));
    h.run();
    assert!(matches!(
        h.state().session().access(),
        mm_session::Access::ReadOnly(_)
    ));
    let before = titles(&h);
    let title = &before[1];
    h.state_mut().perform(Action::FitScreen);
    h.run();
    let position = center_of(&h, title);
    assert!(
        (0.0..730.0).contains(&position.x) && (90.0..680.0).contains(&position.y),
        "{position:?}"
    );
    click_at(&mut h, position);
    assert_eq!(h.state().selected(), Some(id_by_title(&h, title).as_str()));
    h.event(egui::Event::Copy);
    h.step();
    assert!(
        h.output().platform_output.commands.iter().any(
            |cmd| matches!(cmd,egui::OutputCommand::CopyText(text) if text.starts_with(title))
        )
    );
    press(&mut h, Key::Delete);
    assert_eq!(titles(&h), before);
    assert!(!h.state().session().is_dirty());
}

#[test]
fn long_text_edit_can_be_accepted_undone_and_redone() {
    let mut h = harness();
    build_small_tree(&mut h);
    let long = "第 120 页，校稿时应核对中英文标点（draft）。".repeat(400);
    press(&mut h, Key::F2);
    h.event(egui::Event::Paste(long.clone()));
    h.run();
    press(&mut h, Key::Enter);
    assert!(titles(&h).iter().any(|title| title.contains(&long)));
    press_with(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(children_of(&h, "中心主题"), ["A", "B"]);
    press_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert!(titles(&h).iter().any(|title| title.contains(&long)));
}

#[test]
fn idle_startup_does_not_raise_the_window() {
    let mut h = harness();
    for _ in 0..10 {
        h.step();
        for viewport in h.output().viewport_output.values() {
            assert!(
                !viewport
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd, egui::ViewportCommand::Focus))
            );
        }
    }
}

#[test]
fn markdown_preview_refreshes_and_leaves_unsaved_work_alone() {
    fn wait_for(h: &mut Harness<'_, App>, label: &str) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(25);
        loop {
            h.step();
            if h.query_by_label(label).is_some() {
                return;
            }
            assert!(std::time::Instant::now() < until, "未等到 {label}");
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }
    let path = temp_path("watch.md");
    std::fs::write(&path, "# 计划\n- 设计").unwrap();
    let mut h = crate::entries::harness_dialogs(Some(path.clone()), None);
    build_small_tree(&mut h);
    let before = titles(&h);
    let revision = doc(&h).revision();
    h.state_mut().perform(Action::Run("file.previewMarkdown"));
    wait_for(&mut h, "主题数 2");
    std::fs::write(&path, "# 计划\n- 设计\n- 开发\n- 验收").unwrap();
    wait_for(&mut h, "主题数 4");
    h.step();
    shot(&mut h, "markdown-watch");
    h.get_by_label("关闭预览").click();
    h.run();
    assert!(h.query_by_label("Markdown 实时预览").is_none());
    assert_eq!(doc(&h).revision(), revision);
    assert_eq!(titles(&h), before);
    assert!(h.state().session().is_dirty());
    assert_eq!(doc(&h).sheets().len(), 1);
}

#[test]
fn idle_window_stops_requesting_immediate_repaints() {
    let mut h = harness();
    build_small_tree(&mut h);
    h.run();
    for _ in 0..5 {
        h.step();
        let root = h
            .output()
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .unwrap();
        assert!(!root.repaint_delay.is_zero(), "静止后不应每帧重画");
    }
}

#[test]
fn opening_a_link_forwards_the_exact_path_and_reports_a_launch_error() {
    struct Launcher(Arc<std::sync::Mutex<Vec<PathBuf>>>);
    impl Dialogs for Launcher {
        fn open(&mut self) -> Option<PathBuf> {
            None
        }
        fn save(&mut self, _: &str, _: &str) -> Option<PathBuf> {
            None
        }
        fn launch(&mut self, path: &std::path::Path) -> std::io::Result<()> {
            self.0.lock().unwrap().push(path.to_path_buf());
            Err(std::io::Error::other("测试打开失败"))
        }
    }
    let path = temp_path("文档 A & B.txt");
    std::fs::write(&path, "文档正文").unwrap();
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut h = harness_with(App::new(
        Session::blank_seeded(7),
        Box::new(Launcher(calls.clone())),
    ));
    let r = root_id(&h);
    h.state_mut()
        .run_for_agent(
            "insert.fileLink",
            serde_json::json!({"topic":r,"path":path})
                .as_object()
                .unwrap(),
        )
        .unwrap();
    h.state_mut().select(Some(&r));
    h.state_mut().perform(Action::OpenLink);
    h.run();
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        std::slice::from_ref(&path)
    );
    assert!(
        h.state()
            .status()
            .is_some_and(|s| s.contains("测试打开失败"))
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "文档正文");
}
