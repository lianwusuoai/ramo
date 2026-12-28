//! 裁剪图片的窗口、画布背景图片的菜单和绘制。

use super::*;
use egui::accesskit::Role;
use serde_json::json;

fn picture(name: &str, size: (u32, u32)) -> PathBuf {
    let path = std::env::temp_dir().join(format!("mm-pictures-{}-{name}", std::process::id()));
    image::RgbImage::from_fn(size.0, size.1, |x, _| {
        image::Rgb(if x < size.0 / 2 {
            [230, 120, 90]
        } else {
            [70, 130, 200]
        })
    })
    .save(&path)
    .unwrap();
    path
}

fn ready(h: &mut Harness<'_, App>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while h.state().image_texture_bytes() == 0 {
        assert!(std::time::Instant::now() < until, "图片一直没解码出来");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    h.run_steps(4);
}

#[test]
fn dragging_the_crop_frame_changes_the_picture_only_after_confirming() {
    let mut h = harness();
    let root = root_id(&h);
    let path = picture("crop.png", (240, 120));
    let args = json!({"topic": root, "path": path});
    h.state_mut()
        .run_for_agent("insert.localImage", args.as_object().unwrap())
        .unwrap();
    h.state_mut().select(Some(&root));
    h.state_mut().perform(Action::CropImage);
    h.run_steps(3);
    ready(&mut h);
    let image = |h: &Harness<'_, App>| {
        let doc = h.state().session().doc();
        doc.topic(doc.find(&root).unwrap()).unwrap().extra["image"].clone()
    };
    let before = image(&h);

    // 图片宽 480、高 240，摆在 480×340 的显示区正中。
    let button = h.get_by_role_and_label(Role::Button, "裁剪").rect();
    let left = h.get_by_role_and_label(Role::SpinButton, "左边").rect();
    let area = egui::Rect::from_min_max(
        egui::pos2(button.left(), left.top() - 350.0),
        egui::pos2(button.left() + 480.0, left.top() - 10.0),
    );
    let from = egui::pos2(area.left() + 2.0, area.center().y);
    h.drag_at(from);
    h.step();
    h.hover_at(from + egui::vec2(60.0, 0.0));
    h.step();
    h.hover_at(from + egui::vec2(240.0, 0.0));
    h.step();
    h.drop_at(from + egui::vec2(240.0, 0.0));
    h.run_steps(3);
    shot(&mut h, "crop");
    assert_eq!(image(&h), before, "确定之前不动文件");
    h.get_by_role_and_label(Role::Button, "裁剪").click();
    h.run_steps(3);
    let after = image(&h);
    let width = after["width"].as_f64().unwrap() / before["width"].as_f64().unwrap();
    assert!((width - 0.5).abs() < 0.03, "左边拖掉一半，还剩 {width}");
    assert_eq!(after["height"], before["height"].as_f64().unwrap());

    // 再打开还是原图和上次的框，一键恢复。
    h.state_mut().perform(Action::CropImage);
    h.run_steps(5);
    h.get_by_role_and_label(Role::Button, "恢复原图").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "裁剪").click();
    h.run_steps(2);
    assert_eq!(image(&h)["src"], before["src"]);
}

#[test]
fn background_picture_is_painted_behind_the_map() {
    let path = picture("wall.png", (60, 40));
    let dialogs = FakeDialogs {
        open: Some(path),
        save: None,
    };
    let mut h = harness_with(App::new(Session::blank_seeded(3), Box::new(dialogs)));
    h.state_mut().perform(Action::Run("map.backgroundImage"));
    h.run_steps(3);
    ready(&mut h);
    shot(&mut h, "background-cover");
    // 只调摆放和深浅，不重新选文件。
    h.state_mut()
        .perform(Action::RunWith("map.backgroundImage", r#"{"clear":false}"#));
    h.run_steps(3);
    let value = |h: &Harness<'_, App>, key: &str| {
        let sheet = &h.state().session().doc().sheets()[0];
        sheet.extra["extensions"][0]["content"][key].clone()
    };
    assert_eq!(value(&h, "opacity"), 0.35);
    h.get_by_label("不透明度").focus();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("不透明度").type_text("0.9");
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "确定").click();
    h.run_steps(3);
    assert_eq!(value(&h, "opacity"), 0.9);
    let args = json!({"fit": "tile"});
    h.state_mut()
        .run_for_agent("map.backgroundImage", args.as_object().unwrap())
        .unwrap();
    h.run_steps(3);
    shot(&mut h, "background-tile");
    h.state_mut()
        .perform(Action::RunWith("map.backgroundImage", r#"{"clear":true}"#));
    h.run_steps(2);
    assert!(
        !h.state().session().doc().sheets()[0]
            .extra
            .contains_key("extensions")
    );
}
