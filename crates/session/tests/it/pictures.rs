//! 画布背景图片和图片裁剪。

use crate::field_render::svg;
use crate::*;

/// 左半红、右半蓝的图。
fn halves(w: u32, h: u32, format: image::ImageFormat) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, _| {
        image::Rgb(if x < w / 2 {
            [220, 20, 20]
        } else {
            [20, 20, 220]
        })
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn layout(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap()
}

#[test]
fn a_background_picture_is_saved_drawn_everywhere_and_undone() {
    let dir = TempDir::new("wallpaper");
    let photo = dir.path("photo.png");
    std::fs::write(&photo, halves(40, 20, image::ImageFormat::Png)).unwrap();
    let mut s = Session::blank_seeded(1);
    let plain = svg(&mut s, 0);

    // 没图时不能只改深浅；不是图片的文件不收。
    assert!(run(&mut s, "map.backgroundImage", json!({"opacity": 0.5})).is_err());
    let fake = dir.path("fake.png");
    std::fs::write(&fake, "不是图片").unwrap();
    assert!(run(&mut s, "map.backgroundImage", json!({"path": fake})).is_err());
    assert!(!s.can_undo(), "失败的命令不留历史");

    ok(&mut s, "map.backgroundImage", json!({"path": photo}));
    let cover = svg(&mut s, 0);
    assert!(cover.contains(r#"class="wallpaper""#) && cover.contains("slice"));
    ok(
        &mut s,
        "map.backgroundImage",
        json!({"fit": "tile", "opacity": 0.8}),
    );
    assert!(run(&mut s, "map.backgroundImage", json!({"fit": "stretch"})).is_err());
    assert!(run(&mut s, "map.backgroundImage", json!({"opacity": 1.5})).is_err());

    let file = dir.path("map.xmind");
    ok(&mut s, "file.saveAs", json!({"path": file}));
    let mut again = Session::open(std::path::Path::new(&file)).unwrap();
    let paper = layout(&again).wallpaper.unwrap();
    assert_eq!((paper.fit, paper.opacity), (mm_layout::Fit::Tile, 0.8));
    assert_eq!(paper.size, Some((40.0, 20.0)), "平铺要知道原图多大");
    assert!(svg(&mut again, 0).contains(r#"<pattern id="mm-wallpaper" width="40.0""#));

    // 图片像素真的出现在 PNG 里：平铺后左上角一带既有红也有蓝。
    let png = dir.path("out.png");
    ok(&mut again, "export.png", json!({"path": png}));
    let shot = image::open(&png).unwrap().to_rgb8();
    let (mut red, mut blue) = (0, 0);
    for p in shot
        .enumerate_pixels()
        .filter(|(x, y, _)| *y < 8 && *x < 90)
    {
        let [r, _, b] = p.2.0;
        red += u32::from(r > b.saturating_add(60));
        blue += u32::from(b > r.saturating_add(60));
    }
    assert!(red > 50 && blue > 50, "红 {red} 蓝 {blue}");
    let pdf = dir.path("out.pdf");
    ok(&mut again, "export.pdf", json!({"path": pdf}));
    let html = dir.path("out.html");
    ok(&mut again, "export.webPage", json!({"path": html}));
    let page = std::fs::read_to_string(&html).unwrap();
    assert!(page.contains("url(data:image/png;base64,") && page.contains("0 0/40px 20px"));

    ok(&mut s, "map.backgroundImage", json!({"clear": true}));
    assert_eq!(svg(&mut s, 0), plain);
    for _ in 0..3 {
        ok(&mut s, "edit.undo", json!({}));
    }
    assert_eq!(svg(&mut s, 0), plain);
}

#[test]
fn a_large_svg_background_works_and_text_on_it_stays_readable() {
    let dir = TempDir::new("wallpaper-svg");
    // 画图软件导出的 SVG 常常很长，识别时不能只认几 KB 的小文件。
    let body = r##"<rect width="300" height="200" fill="#101820"/>"##.repeat(400);
    let file = dir.path("night.svg");
    std::fs::write(
        &file,
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200">{body}</svg>"#),
    )
    .unwrap();
    let mut s = Session::blank_seeded(1);
    ok(
        &mut s,
        "map.backgroundImage",
        json!({"path": file, "opacity": 1.0}),
    );
    let l = layout(&s);
    let paper = l.wallpaper.as_ref().unwrap();
    let under = paper.tint(l.background);
    assert!(under.luminance() < 0.05, "深色图铺上去，身后就是深色");
    let ink = mm_layout::Backdrop::new(&l, under)
        .label("标签", (0.0, 0.0))
        .1;
    assert!(ink.luminance() > 0.2, "字要跟着变浅：{ink:?}");

    // 带外部引用的 SVG 不收。
    let risky = dir.path("risky.svg");
    std::fs::write(
        &risky,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><image href="http://a.b/c.png"/></svg>"#,
    )
    .unwrap();
    assert!(run(&mut s, "map.backgroundImage", json!({"path": risky})).is_err());
}

#[test]
fn unknown_background_settings_are_kept_but_not_guessed() {
    let mut s = from_content(
        r#"[{"id":"s","class":"sheet","extensions":[{"provider":"ramo.background","content":{"src":"xap:resources/a.png","fit":"future","extra":1}}],"rootTopic":{"id":"r","title":"根"}}]"#,
    );
    assert_eq!(layout(&s).wallpaper, None);
    ok(&mut s, "map.backgroundImage", json!({"opacity": 0.5}));
    let kept = &s.doc().sheets()[0].extra["extensions"][0]["content"];
    assert_eq!(
        (&kept["extra"], &kept["fit"]),
        (&json!(1), &json!("future"))
    );
}

#[test]
fn cropping_always_starts_from_the_original_and_can_be_undone() {
    let dir = TempDir::new("crop");
    let photo = dir.path("photo.jpg");
    std::fs::write(&photo, halves(200, 100, image::ImageFormat::Jpeg)).unwrap();
    let mut s = Session::blank_seeded(1);
    let r = root(&mut s, 0);
    let t = add(&mut s, &r, "照片");
    assert!(run(&mut s, "image.crop", json!({"topic": t, "left": 0.5})).is_err());
    ok(
        &mut s,
        "insert.localImage",
        json!({"topic": t, "path": photo, "width": 100, "height": 50}),
    );
    let original = field(&s, &t, "image").unwrap().clone();

    ok(&mut s, "image.crop", json!({"topic": t, "left": 0.5}));
    let image = field(&s, &t, "image").unwrap().clone();
    // 画面上的大小按比例变，不会把剩下的部分拉大。
    assert_eq!(
        (&image["width"], &image["height"]),
        (&json!(50.0), &json!(50.0))
    );
    let bytes = |s: &Session, image: &serde_json::Value| {
        let entry = image["src"].as_str().unwrap().strip_prefix("xap:").unwrap();
        let bytes = s.package().entry_bytes(entry).unwrap().unwrap();
        image::load_from_memory(&bytes).unwrap().to_rgb8()
    };
    let half = bytes(&s, &image);
    assert_eq!(half.dimensions(), (100, 100));
    assert!(half.pixels().all(|p| p.0[2] > p.0[0]), "只剩蓝色那半");

    // 存盘重开后再改：还是对着原图算，能把左边要回来。
    let file = dir.path("map.xmind");
    ok(&mut s, "file.saveAs", json!({"path": file}));
    let mut s = Session::open(std::path::Path::new(&file)).unwrap();
    ok(
        &mut s,
        "image.crop",
        json!({"topic": t, "left": 0.0, "right": 0.5}),
    );
    let left = field(&s, &t, "image").unwrap().clone();
    assert!(bytes(&s, &left).pixels().all(|p| p.0[0] > p.0[2]));
    for bad in [json!(1.0), json!(-0.1), json!(0.495)] {
        assert!(run(&mut s, "image.crop", json!({"topic": t, "left": bad})).is_err());
    }
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(field(&s, &t, "image"), Some(image));

    ok(&mut s, "image.crop", json!({"topic": t, "reset": true}));
    let back = field(&s, &t, "image").unwrap();
    assert_eq!(back["src"], original["src"]);
    assert_eq!(
        (&back["width"], &back["height"]),
        (&json!(100.0), &json!(50.0))
    );
    assert_eq!(field(&s, &t, "extensions"), None, "恢复后不留记录");

    // 裁过之后换了别的图，旧记录不能套到新图上。
    ok(&mut s, "image.crop", json!({"topic": t, "top": 0.2}));
    let other = dir.path("other.png");
    std::fs::write(&other, halves(60, 60, image::ImageFormat::Png)).unwrap();
    ok(&mut s, "image.change", json!({"topic": t, "path": other}));
    let key = s.doc().find(&t).unwrap();
    assert_eq!(commands::image_crop(&s, key).unwrap().cut, [0.0; 4]);
}
