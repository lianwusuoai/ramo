//! 编辑标题时给选中的字换格式、用 Markdown 写标题、按住 Ctrl 点局部链接。
use super::*;
use serde_json::{Value, json};

fn call(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    let args = serde_json::from_value(args).unwrap();
    let result = h.state_mut().run_for_agent(id, &args).unwrap();
    h.run();
    result
}

fn runs(h: &Harness<'_, App>, topic: &str) -> Value {
    let doc = h.state().session().doc();
    let topic = doc.topic(doc.find(topic).unwrap()).unwrap();
    topic
        .extra
        .get("attributedTitle")
        .cloned()
        .unwrap_or_default()
}

#[test]
fn selected_words_are_highlighted_from_the_bar_above_the_editor() {
    let mut h = harness();
    let root = root_id(&h);
    call(
        &mut h,
        "topic.setTitle",
        json!({"topic": root, "title": "请看官网"}),
    );
    h.state_mut().select(Some(&root));
    h.state_mut().perform(Action::StartEdit);
    h.run();
    assert!(h.query_by_label("高亮").is_none(), "没选中字时不出现");
    // 选中最后两个字。
    press(&mut h, Key::End);
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
        h.run();
    }
    h.get_by_label("高亮").click();
    h.run();
    let expected = json!([{"text": "请看"}, {"text": "官网", "fo:background-color": "#FFF176"}]);
    assert_eq!(runs(&h, &root), expected);
    // 还在编辑，接着打字接在后面。
    type_text(&mut h, "吧");
    press(&mut h, Key::Enter);
    let doc = h.state().session().doc();
    assert_eq!(
        doc.topic(doc.sheets()[0].root).unwrap().title_str(),
        "请看官网吧"
    );
    shot(&mut h, "highlight");
}

#[test]
fn titles_are_edited_as_markdown_when_switched_on() {
    let mut h = harness();
    let root = root_id(&h);
    call(&mut h, "pref.markdownTitles", json!({"enabled": true}));
    call(
        &mut h,
        "topic.markdown",
        json!({"topic": root, "markdown": "**重要**"}),
    );
    h.state_mut().select(Some(&root));
    h.state_mut().perform(Action::StartEdit);
    h.run();
    assert_eq!(
        h.get_by_label("主题标题").value().as_deref(),
        Some("**重要**")
    );
    press(&mut h, Key::End);
    type_text(&mut h, " *事*");
    press(&mut h, Key::Enter);
    let expected = json!([
        {"text": "重要", "fo:font-weight": "700"}, {"text": " "}, {"text": "事", "fo:font-style": "italic"},
    ]);
    assert_eq!(runs(&h, &root), expected);
}

#[test]
fn a_linked_word_opens_only_with_the_command_key() {
    let mut h = harness();
    let root = root_id(&h);
    let args = json!({"topic": root, "markdown": "去[官网看看](https://example.com/x)吧"});
    call(&mut h, "topic.markdown", args);
    let at = {
        let app = h.state();
        let layout = app.layout_ref().unwrap();
        let node = &layout.nodes[0];
        let span = node
            .spans
            .iter()
            .flatten()
            .find(|s| s.link.is_some())
            .unwrap();
        let world = node.absolute(span.rect);
        let screen = app.topic_screen_rect(&root).unwrap();
        let zoom = app.view_state().zoom;
        let (x, y) = (
            world.x + world.w / 2.0 - node.rect.x,
            world.center_y() - node.rect.y,
        );
        screen.min + egui::vec2(x, y) * zoom
    };
    let click = |h: &mut Harness<'_, App>, modifiers: Modifiers| {
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::ModifiersChanged(modifiers));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            });
        }
        let mut opened = Vec::new();
        for _ in 0..4 {
            h.step();
            let commands = &h.output().platform_output.commands;
            opened.extend(commands.iter().filter_map(|c| match c {
                egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            }));
        }
        opened
    };
    assert!(click(&mut h, Modifiers::NONE).is_empty());
    assert_eq!(h.state().selected(), Some(root.as_str()));
    assert_eq!(click(&mut h, Modifiers::COMMAND), ["https://example.com/x"]);
}
