//! 同一份导图的附加视图：分屏和分支窗口各看各的，选区共用。

use super::*;
use egui::accesskit::Role;
use serde_json::{Value, json};

fn call(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    let out = h.state_mut().run_for_agent(id, args.as_object().unwrap());
    out.unwrap()
}

fn add(h: &mut Harness<'_, App>, parent: &str, title: &str) -> String {
    let args = json!({"parent": parent, "title": title});
    call(h, "topic.addChild", args)["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// 在这个主题上打开附加视图。
fn view(h: &mut Harness<'_, App>, id: &str, mode: &'static str) {
    h.state_mut().select(Some(id));
    h.state_mut().perform(Action::Workspace(mode));
    h.run_steps(6);
}

fn press(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(5);
}

fn seen(h: &Harness<'_, App>, id: &str) -> Vec<bool> {
    let all = h.state().topic_in_views(id);
    all.iter().map(Option::is_some).collect()
}

#[test]
fn each_view_has_its_own_root_zoom_and_filter() {
    let mut h = harness();
    h.set_size(egui::vec2(1500.0, 900.0));
    let root = root_id(&h);
    let a = add(&mut h, &root, "设计");
    let b = add(&mut h, &root, "开发");
    let red = add(&mut h, &a, "配色");
    let icon = add(&mut h, &a, "图标");
    let api = add(&mut h, &b, "接口");
    view(&mut h, &root, "project.split");
    assert_eq!(seen(&h, &api), [true]);

    // 主画布过滤以后，分屏照旧全都看得见。
    call(
        &mut h,
        "view.filter",
        json!({"when": "titleContains", "value": "配色"}),
    );
    h.run_steps(4);
    assert!(h.state().topic_screen_rect(&api).is_none());
    assert_eq!(seen(&h, &api), [true]);
    // 把条件留给分屏，再清掉主画布的，两边正好反过来。
    press(&mut h, "沿用当前过滤");
    call(&mut h, "view.filter", json!({"clear": true}));
    h.run_steps(4);
    assert!(h.state().topic_screen_rect(&api).is_some());
    assert_eq!((seen(&h, &api), seen(&h, &red)), (vec![false], vec![true]));
    shot(&mut h, "split-filtered");
    press(&mut h, "取消这里的过滤");
    assert_eq!(seen(&h, &api), [true]);

    // 缩放只动这一个视图。
    let main = h.state().view();
    let before = h.state().topic_in_views(&a)[0].unwrap().width();
    press(&mut h, "−");
    assert!(h.state().topic_in_views(&a)[0].unwrap().width() < before);
    assert_eq!(h.state().view(), main);

    // 换成以选中的分支为根。
    h.state_mut().select(Some(&a));
    h.run_steps(3);
    press(&mut h, "看选中的分支");
    assert_eq!((seen(&h, &icon), seen(&h, &api)), (vec![true], vec![false]));

    // 改了内容，两边一起更新；根主题删掉以后视图自己关上。
    let new = add(&mut h, &a, "字体");
    h.run_steps(4);
    assert_eq!(seen(&h, &new), [true]);
    call(&mut h, "topic.delete", json!({"topic": a}));
    h.run_steps(4);
    assert!(seen(&h, &b).is_empty());
}

#[test]
fn several_branch_windows_share_the_selection() {
    let mut h = harness();
    h.set_size(egui::vec2(1500.0, 900.0));
    let root = root_id(&h);
    let a = add(&mut h, &root, "设计");
    let b = add(&mut h, &root, "开发");
    let red = add(&mut h, &a, "配色");
    let api = add(&mut h, &b, "接口");
    view(&mut h, &a, "project.window");
    view(&mut h, &b, "project.window");
    assert_eq!(seen(&h, &red), [true, false]);
    assert_eq!(seen(&h, &api), [false, true]);
    shot(&mut h, "branch-windows");

    // 在第二个窗口里点一下，主画布选中同一个主题；双击改标题。
    let at = h.state().topic_in_views(&api)[1].unwrap().center();
    click_at(&mut h, at);
    assert_eq!(h.state().selected(), Some(api.as_str()));
    assert!(!h.state().session().can_redo());

    // 静止以后不能因为两个视图比例不同就一直重画。
    h.run();
    for _ in 0..5 {
        h.step();
        let out = h.output().viewport_output.get(&egui::ViewportId::ROOT);
        assert!(!out.unwrap().repaint_delay.is_zero(), "静止后不应每帧重画");
    }
}
