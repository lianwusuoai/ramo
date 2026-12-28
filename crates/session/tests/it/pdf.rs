use super::*;

/// 检查是结构完整的矢量 PDF：有文件头、startxref 指到的位置确实是 xref 表、以 %%EOF 收尾。
fn assert_pdf(bytes: &[u8], pages: usize) {
    assert!(bytes.starts_with(b"%PDF-1."), "PDF 文件头");
    let text = String::from_utf8_lossy(bytes);
    assert!(text.trim_end().ends_with("%%EOF"), "PDF 收尾");
    let needle = b"startxref\n";
    let pos = bytes
        .windows(needle.len())
        .rposition(|w| w == needle)
        .unwrap();
    let rest = &bytes[pos + needle.len()..];
    let end = rest.iter().position(|&b| b == b'\n').unwrap();
    let num: usize = std::str::from_utf8(&rest[..end]).unwrap().parse().unwrap();
    assert!(bytes[num..].starts_with(b"xref"), "startxref 指向 xref");
    assert_eq!(
        text.matches("/Type/Page/").count(),
        pages,
        "页对象数等于 pages"
    );
    assert!(!text.contains("/DCTDecode"), "页面不是一张图片");
    assert!(text.contains("/ToUnicode"), "文字能选中和搜索");
}

#[test]
fn export_pdf_map_writes_a_valid_pdf() {
    let dir = TempDir::new("pdf-map");
    let path = dir.path("map.pdf");
    let mut s = launch_plan();
    ok(
        &mut s,
        "file.saveAs",
        json!({"path": dir.path("map.xmind")}),
    );
    let v = ok(&mut s, "export.pdf", json!({"path": path}));
    assert_eq!(v["content"], "map");
    assert_eq!(v["pages"], 1);
    let bytes = std::fs::read(&path).unwrap();
    assert_pdf(&bytes, 1);
    assert!(!s.is_dirty(), "导出不算修改文档");
}

#[test]
fn export_pdf_refuses_to_overwrite_by_default() {
    let dir = TempDir::new("pdf-overwrite");
    let path = dir.path("map.pdf");
    let mut s = launch_plan();
    ok(&mut s, "export.pdf", json!({"path": path}));
    let before = std::fs::read(&path).unwrap();
    assert!(run(&mut s, "export.pdf", json!({"path": path})).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    ok(
        &mut s,
        "export.pdf",
        json!({"path": path, "overwrite": true}),
    );
}

#[test]
fn export_pdf_outline_and_pitch_contents() {
    let dir = TempDir::new("pdf-contents");
    let mut s = launch_plan();
    let outline = ok(
        &mut s,
        "export.pdf",
        json!({"path": dir.path("outline.pdf"), "content": "outline"}),
    );
    assert_eq!(outline["content"], "outline");
    assert_eq!(outline["pages"], 1);
    assert_pdf(&std::fs::read(dir.path("outline.pdf")).unwrap(), 1);

    let pitch = ok(
        &mut s,
        "export.pdf",
        json!({"path": dir.path("pitch.pdf"), "content": "pitch"}),
    );
    assert_eq!(pitch["content"], "pitch");
    assert_eq!(pitch["pages"], 8, "演说模式每个普通子主题一页");
    assert_pdf(&std::fs::read(dir.path("pitch.pdf")).unwrap(), 8);
}

#[test]
fn export_pdf_rejects_bad_content_and_extension() {
    let dir = TempDir::new("pdf-bad-args");
    let mut s = launch_plan();
    assert!(
        run(
            &mut s,
            "export.pdf",
            json!({"path": dir.path("a.pdf"), "content": "slides"})
        )
        .is_err()
    );
    assert!(run(&mut s, "export.pdf", json!({"path": dir.path("a.txt")})).is_err());
    assert!(
        run(
            &mut s,
            "export.pdf",
            json!({"path": dir.path("a.pdf"), "sheet": 99})
        )
        .is_err()
    );
    assert!(!std::path::Path::new(&dir.path("a.txt")).exists());
}

#[test]
fn export_pdf_background_toggles_canvas_background() {
    let dir = TempDir::new("pdf-background");
    let mut s = launch_plan();
    ok(&mut s, "map.background", json!({"value": "#112233"}));

    let with_bg = ok(&mut s, "export.pdf.background", json!({"enabled": true}));
    assert_eq!(with_bg["enabled"], true);
    let path_bg = dir.path("with-bg.pdf");
    ok(&mut s, "export.pdf", json!({"path": path_bg}));

    let without_bg = ok(&mut s, "export.pdf.background", json!({"enabled": false}));
    assert_eq!(without_bg["enabled"], false);
    let path_white = dir.path("white-bg.pdf");
    ok(&mut s, "export.pdf", json!({"path": path_white}));

    let bytes_bg = std::fs::read(&path_bg).unwrap();
    let bytes_white = std::fs::read(&path_white).unwrap();
    assert_pdf(&bytes_bg, 1);
    assert_pdf(&bytes_white, 1);
    assert_ne!(bytes_bg, bytes_white, "关闭背景色后渲染出的 PDF 应不同");
    assert!(run(&mut s, "export.pdf.background", json!({})).is_err());
}

fn first_media_box(bytes: &[u8]) -> (u32, u32) {
    let text = String::from_utf8_lossy(bytes);
    let marker = "/MediaBox[0 0 ";
    let start = text.find(marker).expect("包含 MediaBox") + marker.len();
    let end = start + text[start..].find(']').expect("MediaBox 结束");
    let mut parts = text[start..end].split_whitespace();
    let w: u32 = parts.next().expect("w").parse().expect("u32 w");
    let h: u32 = parts.next().expect("h").parse().expect("u32 h");
    (w, h)
}

#[test]
fn export_pdf_scope_controls_sheet_range_and_scale() {
    let dir = TempDir::new("pdf-scope");
    let mut s = launch_plan();
    ok(&mut s, "sheet.add", json!({"title": "第二画布"}));

    let path_1x = dir.path("one-1x.pdf");
    let v1 = ok(&mut s, "export.pdf", json!({"path": path_1x}));
    assert_eq!(v1["pages"], 1);
    let (w1, h1) = first_media_box(&std::fs::read(&path_1x).unwrap());

    let total_sheets = s.doc().sheets().len();
    assert!(total_sheets >= 2);
    let set_all = ok(&mut s, "export.pdf.scope", json!({"scope": "all"}));
    assert_eq!(set_all["scope"], "all");
    assert_eq!(set_all["scale"], 1);
    let path_all = dir.path("all.pdf");
    let v_all = ok(&mut s, "export.pdf", json!({"path": path_all}));
    assert_eq!(v_all["pages"], total_sheets);
    assert_pdf(&std::fs::read(&path_all).unwrap(), total_sheets);

    let set_2x = ok(
        &mut s,
        "export.pdf.scope",
        json!({"scope": "current", "scale": 2}),
    );
    assert_eq!(set_2x["scope"], "current");
    assert_eq!(set_2x["scale"], 2);
    let path_2x = dir.path("one-2x.pdf");
    let v2 = ok(&mut s, "export.pdf", json!({"path": path_2x}));
    assert_eq!(v2["pages"], 1);
    let (w2, h2) = first_media_box(&std::fs::read(&path_2x).unwrap());
    assert!(
        w2 >= w1 * 2 - 2 && h2 >= h1 * 2 - 2,
        "2 倍尺寸应约为原尺寸两倍"
    );

    // 非法参数拒绝且不改变状态
    assert!(run(&mut s, "export.pdf.scope", json!({})).is_err());
    assert!(run(&mut s, "export.pdf.scope", json!({"scope": "branch"})).is_err());
    assert!(run(&mut s, "export.pdf.scope", json!({"scale": 0})).is_err());
    assert!(run(&mut s, "export.pdf.scope", json!({"scale": 3})).is_err());
}

#[test]
fn oversized_maps_export_a_reduced_image_instead_of_failing() {
    let dir = TempDir::new("oversized");
    let children: Vec<String> = (0..1_500)
        .map(|i| format!(r#"{{"id":"c{i}","title":"很长的主题标题用来撑大画布 {i}"}}"#))
        .collect();
    let mut s = from_content(&format!(
        r#"[{{"id":"s","title":"大","rootTopic":{{"id":"r","title":"根","structureClass":"org.xmind.ui.logic.right","children":{{"attached":[{}]}}}}}}]"#,
        children.join(",")
    ));
    let png = dir.path("big.png");
    let v = ok(&mut s, "export.png", json!({"path": png}));
    let percent = v["shrunkToPercent"].as_u64().unwrap();
    assert!((1..100).contains(&percent), "{percent}");
    let image = image::load_from_memory(&std::fs::read(&png).unwrap()).unwrap();
    assert!(image.width() <= 16_384 && image.height() <= 16_384);
    assert!(u64::from(image.width()) * u64::from(image.height()) <= 32_000_000);
    // PDF 是矢量，不受像素上限影响。
    let pdf = ok(&mut s, "export.pdf", json!({"path": dir.path("big.pdf")}));
    assert_eq!(pdf["vector"], true, "{pdf}");

    let mut small = launch_plan();
    let v = ok(
        &mut small,
        "export.png",
        json!({"path": dir.path("small.png")}),
    );
    assert_eq!(v["shrunkToPercent"], Value::Null, "放得下就不缩");
}

/// PDF 里的网址和主题链接要能点。Freeplane 用户投票最多的抱怨就是点不了。
#[test]
fn export_pdf_links_can_be_clicked() {
    let dir = TempDir::new("pdf-links");
    let mut s = Session::blank_seeded(7);
    let root = ok(&mut s, "doc.outline", json!({}))[0]["id"].clone();
    let mut child = |title: &str| {
        ok(
            &mut s,
            "topic.addChild",
            json!({"parent": root, "title": title}),
        )["id"]
            .clone()
    };
    let (web, script, jump, folded) = (child("网站"), child("脚本"), child("跳转"), child("折叠"));
    let inner = ok(
        &mut s,
        "topic.addChild",
        json!({"parent": folded, "title": "里面"}),
    )["id"]
        .clone();
    ok(
        &mut s,
        "insert.webLink",
        json!({"topic": web, "url": "https://example.com/a?b=1"}),
    );
    ok(
        &mut s,
        "insert.fileLink",
        json!({"topic": script, "path": "/tmp/秘密.txt"}),
    );
    ok(
        &mut s,
        "insert.topicLink",
        json!({"topic": jump, "target": inner}),
    );
    ok(
        &mut s,
        "topic.setFolded",
        json!({"topic": folded, "folded": true}),
    );

    let path = dir.path("links.pdf");
    let v = ok(&mut s, "export.pdf", json!({"path": path}));
    assert_eq!(
        v["links"], 2,
        "网址一个，主题跳转一个；本机文件路径不写进去"
    );
    let bytes = std::fs::read(&path).unwrap();
    assert_pdf(&bytes, 1);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("(https://example.com/a?b=1)"));
    assert_eq!(text.matches("/Subtype/Link").count(), 2);
    assert!(text.contains("/XYZ"), "目标折叠时跳到看得见的上级");
    assert!(!text.contains("file:"), "别人的电脑上打不开，还会泄露路径");

    // 两张画布一起导出时，跳转能跨页。
    ok(&mut s, "sheet.add", json!({}));
    ok(&mut s, "export.pdf.scope", json!({"scope": "all"}));
    let v = ok(
        &mut s,
        "export.pdf",
        json!({"path": path, "overwrite": true}),
    );
    assert_eq!(
        (v["pages"].clone(), v["links"].clone()),
        (json!(2), json!(2))
    );
}

#[test]
fn pdf_page_content_actually_draws_titles() {
    let dir = TempDir::new("pdf-not-empty");
    let mut s = launch_plan();
    for content in ["map", "pitch", "outline"] {
        let path = dir.path(&format!("{content}.pdf"));
        let result = ok(&mut s, "export.pdf", json!({"path":path,"content":content}));
        let bytes = std::fs::read(path).unwrap();
        // 只读本测试生成的 PDF。核实每页引用的绘制指令，而非仅检查字库或页数。
        let text = String::from_utf8_lossy(&bytes);
        let mut pages = 0;
        for reference in text.split("/Contents ").skip(1) {
            let id = reference
                .split_ascii_whitespace()
                .next()
                .unwrap()
                .parse::<u32>()
                .unwrap();
            let object = format!("\n{id} 0 obj");
            let start = bytes
                .windows(object.len())
                .position(|w| w == object.as_bytes())
                .unwrap();
            let data = &bytes[start..];
            let pos = data.windows(7).position(|w| w == b"stream\n").unwrap();
            let dict = String::from_utf8_lossy(&data[..pos]);
            let stream = &data[pos + 7..];
            let end = stream.windows(9).position(|w| w == b"endstream").unwrap();
            let page = if dict.contains("/FlateDecode") {
                crate::p1_elements::inflate(&stream[2..end])
            } else {
                stream[..end].to_vec()
            };
            let operations = String::from_utf8_lossy(&page);
            assert!(
                operations.contains("BT")
                    && (operations.contains("TJ") || operations.contains("Tj")),
                "{content} 第 {} 页未画出文字",
                pages + 1
            );
            pages += 1;
        }
        assert_eq!(result["pages"], pages, "{content}");
        assert!(pages > 0);
    }
}

#[test]
fn attachments_travel_inside_the_pdf_and_text_can_be_outlined() {
    let dir = std::env::temp_dir().join(format!("ramo-pdf-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    for (folder, body) in [("甲", "first"), ("乙", "second")] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        let file = dir.join(folder).join("合同.txt");
        std::fs::write(&file, body).unwrap();
        let a = add(&mut s, &r, "合同.txt");
        ok(
            &mut s,
            "insert.attachment",
            json!({"topic": a, "path": file}),
        );
    }
    let out = dir.join("a.pdf");
    let args = json!({"path": out, "attachments": true, "overwrite": true});
    let done = ok(&mut s, "export.pdf", args);
    assert_eq!(
        (&done["attachments"], &done["vector"]),
        (&json!(2), &json!(true))
    );
    let bytes = std::fs::read(&out).unwrap();
    let has = |part: &[u8]| bytes.windows(part.len()).any(|w| w == part);
    assert!(has(b"/EmbeddedFiles") && has(b"/EmbeddedFile"));
    let plain = ok(
        &mut s,
        "export.pdf",
        json!({"path": out, "overwrite": true}),
    );
    assert_eq!(plain["attachments"], 0);
    let fonts = |b: &[u8]| b.windows(9).any(|w| w == b"/FontFile");
    assert!(fonts(&std::fs::read(&out).unwrap()));
    let args = json!({"path": out, "fonts": "outline", "overwrite": true});
    assert_eq!(ok(&mut s, "export.pdf", args)["vector"], true);
    assert!(!fonts(&std::fs::read(&out).unwrap()), "画成轮廓就不嵌字体");
    assert!(
        run(
            &mut s,
            "export.pdf",
            json!({"path": out, "fonts": "x", "overwrite": true})
        )
        .is_err()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
