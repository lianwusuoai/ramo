//! 快速记录小窗、录音、编辑时的拼写检查。

use super::*;
use mm_session::spelling::Speller;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Fakes {
    login: Rc<RefCell<Vec<bool>>>,
    login_fails: bool,
}

impl Dialogs for Fakes {
    fn open(&mut self) -> Option<PathBuf> {
        None
    }
    fn save(&mut self, _: &str, _: &str) -> Option<PathBuf> {
        None
    }
    fn record(&mut self, path: &std::path::Path) -> std::io::Result<mm_desktop::Stop> {
        let path = path.to_path_buf();
        Ok(Box::new(move || std::fs::write(path, b"RIFF0000WAVEfmt ")))
    }
    fn start_at_login(&mut self, on: bool) -> std::io::Result<()> {
        self.login.borrow_mut().push(on);
        if self.login_fails {
            return Err(std::io::Error::other("没能写入开机启动项"));
        }
        Ok(())
    }
}

fn topic_with(session: &mut Session, title: &str) -> String {
    let doc = session.doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap().id.clone();
    let args = json!({"parent": root, "title": title});
    let made = session.run("topic.addChild", args.as_object().unwrap());
    made.unwrap()["id"].as_str().unwrap().to_owned()
}

fn extra(h: &Harness<'_, App>, id: &str, key: &str) -> Option<serde_json::Value> {
    let doc = h.state().session().doc();
    doc.topic(doc.find(id).unwrap())
        .unwrap()
        .extra
        .get(key)
        .cloned()
}

#[test]
fn quick_window_writes_to_the_notebook_or_the_open_map() {
    let dir = std::env::temp_dir().join(format!("mm-quick-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let book = dir.join("记录.xmind");
    let mut session = Session::blank_seeded(7);
    let first = json!({"text": "先建好", "path": book.to_str()});
    session
        .run("home.quickNote", first.as_object().unwrap())
        .unwrap();
    let mut h = harness_with(App::new(session, Box::new(Fakes::default())));
    let count = |h: &Harness<'_, App>| {
        let doc = h.state().session().doc();
        doc.topic(doc.sheets()[0].root).unwrap().children().len()
    };
    let before = count(&h);
    for (target, added) in [("记录本", 0), ("当前导图", 1)] {
        h.state_mut().perform(Action::QuickNote);
        h.run();
        h.get_by_label(target).click();
        h.run();
        h.get_by_role(egui::accesskit::Role::MultilineTextInput)
            .focus();
        h.run();
        h.event(egui::Event::Text("忽然想到".into()));
        h.run();
        h.get_by_label("记下").click();
        h.run();
        assert!(h.query_by_label("记下").is_none(), "记完就关上");
        assert_eq!(count(&h), before + added);
    }
    let saved = Session::open(&book).unwrap();
    let doc = saved.doc();
    let titles: Vec<_> = doc
        .walk(doc.sheets()[0].root)
        .map(|k| doc.topic(k).unwrap().title_str().to_owned())
        .collect();
    assert!(titles.contains(&"忽然想到".to_owned()), "{titles:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_becomes_an_audio_note_unless_discarded() {
    let mut session = Session::blank_seeded(7);
    let id = topic_with(&mut session, "会议");
    let mut h = harness_with(App::new(session, Box::new(Fakes::default())));
    for (button, kept) in [("丢掉这段", false), ("停止并插入", true)] {
        h.state_mut().select(Some(&id));
        h.state_mut().perform(Action::Record);
        h.run_ok();
        h.get_by_label(button).click();
        h.run_ok();
        assert!(h.query_by_label(button).is_none());
        assert_eq!(extra(&h, &id, "extensions").is_some(), kept, "{button}");
    }
}

#[test]
fn login_item_switch_goes_back_when_the_system_refuses() {
    let login = Rc::default();
    let fakes = Fakes {
        login: Rc::clone(&login),
        login_fails: true,
    };
    let mut h = harness_with(App::new(Session::blank_seeded(7), Box::new(fakes)));
    let on = json!({"enabled": true});
    let result = h
        .state_mut()
        .run_for_agent("pref.quickEntryAtLogin", on.as_object().unwrap());
    assert!(result.is_err());
    assert_eq!(*login.borrow(), [true]);
    let kept = h.state().session().preference_value("quickEntryAtLogin");
    assert_eq!(kept, Some(&json!(false)));
}

#[test]
fn right_click_replaces_a_misspelled_word_without_leaving_the_editor() {
    let mut session = Session::blank_seeded(7);
    session.set_speller(Speller {
        check: |words| Some(words.iter().map(|w| *w != "teh").collect()),
        suggest: |_| vec!["the".into()],
    });
    let id = topic_with(&mut session, "teh");
    let mut h = harness_with(App::new(session, Box::new(Fakes::default())));
    h.state_mut().select(Some(&id));
    h.run();
    h.key_press(egui::Key::F2);
    h.run();
    h.event(egui::Event::Text(" plan".into()));
    h.run();
    let editor = h
        .get_by_role(egui::accesskit::Role::MultilineTextInput)
        .rect();
    let at = editor.left_center() + egui::vec2(16.0, 0.0);
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run();
    h.get_by_label("the").click();
    h.run();
    assert!(
        h.query_by_role(egui::accesskit::Role::MultilineTextInput)
            .is_some(),
        "还在编辑"
    );
    h.key_press(egui::Key::Enter);
    h.run();
    let doc = h.state().session().doc();
    let title = doc.topic(doc.find(&id).unwrap()).unwrap().title_str();
    assert_eq!(title, "the plan");
}

#[test]
fn spelling_window_fixes_or_learns_each_word() {
    let mut session = Session::blank_seeded(7);
    session.set_speller(Speller {
        check: |words| Some(words.iter().map(|w| *w != "teh" && *w != "ramo").collect()),
        suggest: |_| vec!["the".into()],
    });
    let id = topic_with(&mut session, "teh ramo");
    let mut h = harness_with(App::new(session, Box::new(Fakes::default())));
    h.state_mut().perform(Action::SpellCheck);
    h.run();
    h.get_all_by_label("改成").next().unwrap().click();
    h.run();
    h.get_by_label("the").click();
    h.run();
    let doc = h.state().session().doc();
    let title = doc.topic(doc.find(&id).unwrap()).unwrap().title_str();
    assert_eq!(title, "the ramo");
    h.get_by_label("记住这个词").click();
    h.run();
    h.get_by_label("没有发现拼错的词");
}

/// 录到一半去别的标签页、关窗口、主题被删，都不能把录音弄丢。
#[test]
fn a_recording_survives_switching_tabs_quitting_and_a_deleted_topic() {
    let mut session = Session::blank_seeded(7);
    let id = topic_with(&mut session, "会议");
    let mut h = harness_with(App::new(session, Box::new(Fakes::default())));
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::Record);
    h.run_ok();
    h.state_mut().perform(Action::NewTab);
    h.run_ok();
    assert!(
        h.query_by_label("停止并插入").is_none(),
        "主题不在这份导图里"
    );
    h.get_by_label("录音另存为…");
    assert!(!h.state_mut().request_quit(), "录音时不能悄悄退出");
    h.state_mut().perform(Action::OpenHome);
    h.run_ok();
    h.get_by_label("丢掉这段");
    h.state_mut().perform(Action::ActivateTab(0));
    h.run_ok();
    h.get_by_label("停止并插入").click();
    h.run_ok();
    assert!(extra(&h, &id, "extensions").is_some());

    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::Record);
    h.run_ok();
    let gone = json!({"topic": id});
    h.state_mut()
        .run_for_agent("topic.delete", gone.as_object().unwrap())
        .unwrap();
    h.run_ok();
    // 没选保存位置，录音还在，可以再选一次。
    h.get_by_label("录音另存为…").click();
    h.run_ok();
    h.get_by_label("录音另存为…");
}

#[test]
fn arrange_notes_before_saving_under_different_parents() {
    let mut session = Session::blank_seeded(8);
    topic_with(&mut session, "清单");
    let mut h = harness_with(App::new(session, Box::new(Fakes::default())));
    h.state_mut().perform(Action::QuickNote);
    h.run();
    h.get_by_label("当前导图").click();
    h.run();
    h.get_by_role(egui::accesskit::Role::MultilineTextInput)
        .focus();
    h.run();
    h.event(egui::Event::Text("咖啡\n\n会议".into()));
    h.run_steps(3);
    h.get_by_label("整理…").click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "咖啡")
        .click();
    h.run_steps(4);
    h.get_by_label("中心主题 › 清单").click();
    h.run_steps(4);
    shot(&mut h, "notes-arrange");
    h.get_by_label("记下").click();
    h.run_steps(3);
    assert_eq!(children_of(&h, "清单"), ["咖啡"]);
    assert_eq!(children_of(&h, "中心主题"), ["清单", "会议"]);
    h.state_mut().perform(Action::Undo);
    h.run();
    assert_eq!(children_of(&h, "中心主题"), ["清单"]);
    assert_eq!(children_of(&h, "清单"), Vec::<String>::new());
}

#[test]
fn note_and_recording_on_the_same_topic_open_independently() {
    struct Recorder(Rc<RefCell<Vec<u8>>>);
    impl Dialogs for Recorder {
        fn open(&mut self) -> Option<PathBuf> {
            None
        }
        fn save(&mut self, _: &str, _: &str) -> Option<PathBuf> {
            None
        }
        fn record(&mut self, path: &std::path::Path) -> std::io::Result<mm_desktop::Stop> {
            Fakes::default().record(path)
        }
        fn launch(&mut self, path: &std::path::Path) -> std::io::Result<()> {
            *self.0.borrow_mut() = std::fs::read(path)?;
            Ok(())
        }
    }
    let mut session = Session::blank_seeded(17);
    let id = topic_with(&mut session, "访谈");
    let args = json!({"topic":id,"text":"访谈记录"});
    session
        .run("insert.note", args.as_object().unwrap())
        .unwrap();
    let played = Rc::new(RefCell::new(vec![]));
    let mut h = harness_with(App::new(session, Box::new(Recorder(Rc::clone(&played)))));
    h.state_mut().select(Some(&id));
    h.state_mut().perform(Action::Record);
    h.run_ok();
    h.get_by_label("停止并插入").click();
    h.run_ok();
    let key = doc(&h).find(&id).unwrap();
    let node = h
        .state()
        .layout()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.topic == key)
        .unwrap();
    let rect = h.state().topic_screen_rect(&id).unwrap();
    let zoom = rect.width() / node.rect.w;
    let point = |name: &str| {
        let m = node.markers.iter().find(|m| m.id == name).unwrap();
        rect.min + egui::vec2(m.x + m.size * 0.5, m.y + m.size * 0.5) * zoom
    };
    let (audio, note) = (point("mm-audio"), point("mm-note"));
    assert!(audio.x > note.x);
    let before = doc(&h).revision();
    click_at(&mut h, audio);
    assert_eq!(played.borrow().as_slice(), b"RIFF0000WAVEfmt ");
    played.borrow_mut().clear();
    click_at(&mut h, note);
    h.get_by_label("保存笔记");
    assert!(played.borrow().is_empty());
    assert_eq!(doc(&h).revision(), before);
}
