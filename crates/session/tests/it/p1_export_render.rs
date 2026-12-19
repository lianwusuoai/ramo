//! P1 收尾第二批：导出层补画布局层已产出、但此前没有被导出消费的三项——
//! 富文本分段 `.spans`（#178）、表格格线 `table_cells`（#344–#346）、
//! 标记图例 `legend`（#263）。断言 SVG 元素与布局几何逐项一致，位图看像素。
//! 位图里的文字像素依赖系统字体，这里只断言不依赖字体的线条与图形像素。

use super::*;

fn layout0(s: &Session) -> mm_layout::SheetLayout {
    mm_layout::layout_sheet(
        s.doc(),
        0,
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap()
}

/// 取 `<tag ...>` 片段里某个属性的数值。
fn attr(el: &str, name: &str) -> f32 {
    let key = format!(" {name}=\"");
    let at = el
        .find(&key)
        .unwrap_or_else(|| panic!("元素缺少 {name}：{el}"))
        + key.len();
    el[at..].split('"').next().unwrap().parse().unwrap()
}

fn attr_str<'a>(el: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let at = el.find(&key)? + key.len();
    el[at..].split('"').next()
}

/// SVG 里所有以 `<{tag} class="{class}"` 开头的元素（到 `>` 为止的开标签 + 紧随的文字）。
fn elements<'a>(svg: &'a str, tag: &str, class: &str) -> Vec<&'a str> {
    let open = format!("<{tag} class=\"{class}\"");
    svg.match_indices(&open)
        .map(|(i, _)| {
            let rest = &svg[i..];
            let end = rest.find("</").or_else(|| rest.find("/>")).unwrap();
            &rest[..end]
        })
        .collect()
}

fn export_svg(s: &mut Session, dir: &TempDir, name: &str) -> String {
    let path = dir.path(name);
    ok(s, "file.export.svg", json!({ "path": path }));
    std::fs::read_to_string(&path).unwrap()
}

/// SVG 根 `<g transform="translate(dx dy)">` 的平移量。
fn translate(svg: &str) -> (f32, f32) {
    let tr = &svg[svg.find("translate(").unwrap() + "translate(".len()..];
    let mut parts = tr.split([' ', ')']);
    (
        parts.next().unwrap().parse().unwrap(),
        parts.next().unwrap().parse().unwrap(),
    )
}

// ---- #178 富文本分段 ----

/// 带 attributedTitle 的主题：导出按段输出字重/颜色/字号，位置取布局层 PlacedSpan，
/// 不再把整段标题当纯文本画一遍。
#[test]
fn p1_178_rich_text_spans_rendered_per_segment() {
    let content = r##"[{"id":"s","class":"sheet","title":"画布","rootTopic":{
        "id":"r","title":"中心","children":{"attached":[
            {"id":"t","title":"粗体红字大号","attributedTitle":[
                {"text":"粗体","fo:font-weight":"bold"},
                {"text":"红字","fo:color":"#FF0000"},
                {"text":"大号","fo:font-size":30}
            ]}
        ]}}}]"##;
    let mut s = from_content(content);
    let layout = layout0(&s);
    let key = s.doc().find("t").unwrap();
    let node = layout.nodes.iter().find(|n| n.topic == key).unwrap();
    let spans = node.spans.as_ref().expect("布局层应产出分段");
    assert_eq!(spans.len(), 3);

    let dir = TempDir::new("p1-spans");
    let svg = export_svg(&mut s, &dir, "spans.svg");
    let drawn = elements(&svg, "text", "title-span");
    assert_eq!(drawn.len(), 3, "三段各画一次：{svg}");
    for (span, el) in spans.iter().zip(&drawn) {
        assert!(el.ends_with(&format!(">{}", span.text)), "段文字顺序：{el}");
        let abs = node.absolute(span.rect);
        assert!(
            (attr(el, "x") - abs.x).abs() < 0.11,
            "段 {} 的 x 应取布局段位置 {}：{el}",
            span.text,
            abs.x
        );
        assert!((attr(el, "font-size") - span.font_size).abs() < 0.6);
    }
    assert_eq!(attr_str(drawn[0], "font-weight"), Some("bold"));
    assert_eq!(attr_str(drawn[1], "fill"), Some("#FF0000"));
    assert_eq!(attr(drawn[2], "font-size"), 30.0);
    // 同一行的段共用一条基线。
    let y0 = attr(drawn[0], "y");
    assert!(drawn.iter().all(|e| (attr(e, "y") - y0).abs() < 0.11));
    // 段与段首尾相接、依次排开。
    for w in spans.windows(2) {
        assert!((w[0].rect.right() - w[1].rect.x).abs() < 0.01);
    }
    // 整段标题不再额外以纯文本画一遍。
    assert!(
        !svg.contains(">粗体红字大号<"),
        "有分段时不应再画整段纯文本标题"
    );
}

// ---- #344–#346 表格格线 ----

/// 表格族（矩阵、树型表格、网格）：每个格子画一条真实框线，
/// 没有对应主题的表头格画出表头文字；画布范围包住全部格子。
#[test]
fn p1_344_346_table_cells_rendered_as_grid_lines() {
    for structure in ["spreadsheet", "treetable", "grid"] {
        let mut s = Session::blank();
        let r = root(&mut s, 0);
        ok(
            &mut s,
            "structure.set",
            json!({ "topic": r, "structure": structure }),
        );
        for t in ["甲", "乙"] {
            let b = add(&mut s, &r, t);
            for (n, label) in [("一", "计划"), ("二", "实际")] {
                let c = add(&mut s, &b, &format!("{t}{n}"));
                // 矩阵按孙主题标签分列，列表头文字来自标签。
                ok(
                    &mut s,
                    "insert.label",
                    json!({ "topic": c, "label": label }),
                );
            }
        }
        let layout = layout0(&s);
        assert!(
            !layout.table_cells.is_empty(),
            "{structure}：布局层应产出格子"
        );
        for cell in &layout.table_cells {
            let b = layout.bounds;
            assert!(
                cell.rect.x >= b.x - 0.01
                    && cell.rect.y >= b.y - 0.01
                    && cell.rect.right() <= b.right() + 0.01
                    && cell.rect.bottom() <= b.bottom() + 0.01,
                "{structure}：画布范围 {b:?} 应包住格子 {:?}",
                cell.rect
            );
        }

        let dir = TempDir::new("p1-table-cells");
        let svg = export_svg(&mut s, &dir, &format!("{structure}.svg"));
        let drawn = elements(&svg, "rect", "table-cell");
        assert_eq!(
            drawn.len(),
            layout.table_cells.len(),
            "{structure}：每个格子一条框线"
        );
        for (cell, el) in layout.table_cells.iter().zip(&drawn) {
            for (name, want) in [
                ("x", cell.rect.x),
                ("y", cell.rect.y),
                ("width", cell.rect.w),
                ("height", cell.rect.h),
            ] {
                assert!(
                    (attr(el, name) - want).abs() < 0.11,
                    "{structure}：格子 {name} 应为 {want}：{el}"
                );
            }
            assert_eq!(attr_str(el, "fill"), Some("none"));
        }
        // 格线画在主题下面：第一条格线出现在第一个主题盒之前。
        let first_cell = svg.find("class=\"table-cell\"").unwrap();
        let root_title = s
            .doc()
            .topic(s.doc().sheets()[0].root)
            .unwrap()
            .title_str()
            .to_string();
        let first_node = svg
            .find(&format!(">{root_title}<"))
            .expect("中心主题标题应画出");
        assert!(first_cell < first_node, "{structure}：格线应在主题下层");
        // 没有主题的表头格画出文字（矩阵的列表头「计划」「实际」必须出现）。
        if structure == "spreadsheet" {
            for want in ["计划", "实际"] {
                assert!(
                    layout
                        .table_cells
                        .iter()
                        .any(|c| c.node.is_none() && c.text.as_deref() == Some(want)),
                    "前提：矩阵应有列表头格 {want}"
                );
            }
        }
        for cell in layout.table_cells.iter().filter(|c| c.node.is_none()) {
            if let Some(text) = cell.text.as_deref().filter(|t| !t.trim().is_empty()) {
                assert!(
                    elements(&svg, "text", "table-cell-text")
                        .iter()
                        .any(|e| e.ends_with(&format!(">{text}"))),
                    "{structure}：表头文字 {text} 应画出"
                );
            }
        }
    }
}

/// 位图继承 SVG：格线像素出现在格子左边框上（与字体无关）。
#[test]
fn p1_344_table_cells_visible_in_png() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "structure.set",
        json!({ "topic": r, "structure": "spreadsheet" }),
    );
    for t in ["甲", "乙"] {
        let b = add(&mut s, &r, t);
        add(&mut s, &b, &format!("{t}一"));
    }
    let layout = layout0(&s);
    let dir = TempDir::new("p1-table-png");
    let svg_path = dir.path("t.svg");
    ok(&mut s, "file.export.svg", json!({ "path": svg_path }));
    let svg = std::fs::read_to_string(&svg_path).unwrap();
    let (dx, dy) = translate(&svg);
    let png_path = dir.path("t.png");
    ok(&mut s, "export.png", json!({ "path": png_path }));
    let img = image::open(&png_path).unwrap().to_rgba8();
    let svg_w = attr(&svg, "width");
    let scale = img.width() as f32 / svg_w;
    let bg = *img.get_pixel(1, 1);
    // 找一个格子左边框中点附近 ±2px 内有非背景像素（框线），格子内部中点留给主题。
    let mut hits = 0;
    for cell in &layout.table_cells {
        let x = ((cell.rect.x + dx) * scale) as i64;
        let y = ((cell.rect.y + cell.rect.h * 0.25 + dy) * scale) as i64;
        let near = (-2..=2).any(|o| {
            let px = x + o;
            px >= 0
                && (px as u32) < img.width()
                && y >= 0
                && (y as u32) < img.height()
                && *img.get_pixel(px as u32, y as u32) != bg
        });
        if near {
            hits += 1;
        }
    }
    assert_eq!(hits, layout.table_cells.len(), "每个格子的左框线都应有像素");
}

// ---- #263 标记图例 ----

/// 图例可见时导出真实绘制：条目来自画布实际使用的标记（与 marker.legend 同源），
/// 位置取 legend.position，说明文字覆盖默认名；隐藏时不画。
#[test]
fn p1_263_marker_legend_rendered_in_export() {
    let mut s = Session::blank_seeded(4307);
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "甲");
    let t2 = add(&mut s, &r, "乙");
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": t1, "marker": "priority-1" }),
    );
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": t2, "marker": "priority-1" }),
    );
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": t2, "marker": "smiley-smile" }),
    );
    let dir = TempDir::new("p1-legend");

    // 默认隐藏：不画。
    let svg = export_svg(&mut s, &dir, "hidden.svg");
    assert!(!svg.contains("class=\"legend\""), "图例默认隐藏时不画");

    let v = ok(
        &mut s,
        "marker.legend",
        json!({ "enabled": true, "x": 300.0, "y": -200.0,
                "marker": "priority-1", "description": "最高优先级" }),
    );
    assert_eq!(v["renderedByExport"], true, "可见图例已由导出绘制");
    let svg = export_svg(&mut s, &dir, "shown.svg");
    let body = elements(&svg, "rect", "legend");
    assert_eq!(body.len(), 1, "图例框画一次：{svg}");
    assert!((attr(body[0], "x") - 300.0).abs() < 0.11);
    assert!((attr(body[0], "y") + 200.0).abs() < 0.11);
    let names: Vec<&str> = elements(&svg, "text", "legend-name")
        .iter()
        .map(|e| e.rsplit('>').next().unwrap())
        .collect();
    assert_eq!(
        names,
        vec!["最高优先级", "smiley-smile"],
        "条目按首次出现顺序，说明覆盖默认名"
    );
    assert_eq!(
        elements(&svg, "g", "legend-icon").len(),
        2,
        "每个条目一个标记图标"
    );
    // 条目都在图例框内。
    let (bx, by) = (attr(body[0], "x"), attr(body[0], "y"));
    let (bw, bh) = (attr(body[0], "width"), attr(body[0], "height"));
    for e in elements(&svg, "text", "legend-name") {
        let (x, y) = (attr(e, "x"), attr(e, "y"));
        assert!(x > bx && x < bx + bw && y > by && y < by + bh);
    }
    // 画布扩展到能容下图例（右上角远离主题）。
    let (dx, dy) = translate(&svg);
    assert!(bx + dx >= 0.0 && by + dy >= 0.0);
    assert!(bx + bw + dx <= attr(&svg, "width") + 0.5);

    // 位图：图例框区域内有标记图标的彩色像素（与字体无关）。
    let png_path = dir.path("shown.png");
    ok(&mut s, "export.png", json!({ "path": png_path }));
    let img = image::open(&png_path).unwrap().to_rgba8();
    let scale = img.width() as f32 / attr(&svg, "width");
    let (x0, y0) = (((bx + dx) * scale) as u32, ((by + dy) * scale) as u32);
    let (x1, y1) = (
        (((bx + bw + dx) * scale) as u32).min(img.width()),
        (((by + bh + dy) * scale) as u32).min(img.height()),
    );
    let colored = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = img.get_pixel(x, y).0;
            let (mx, mn) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            mx - mn > 60
        })
        .count();
    assert!(colored > 20, "图例区域应有彩色标记图标像素，实际 {colored}");

    // 隐藏后不画，命令如实汇报未绘制。
    let v = ok(&mut s, "marker.legend", json!({ "enabled": false }));
    assert_eq!(v["renderedByExport"], false);
    let svg = export_svg(&mut s, &dir, "off.svg");
    assert!(!svg.contains("class=\"legend\""));
}

/// 图例几何在布局层（mm_layout::legend_layout），导出和桌面画布共用：
/// 整张画布的布局给出图例框，条目与 marker.legend 同源；以分支为根的布局
/// （分支导出、聚焦）不给——这条规则以前只在导出里，挪到布局层后由这里守住。
#[test]
fn p1_263_legend_geometry_shared_and_whole_sheet_only() {
    let mut s = Session::blank_seeded(4308);
    let r = root(&mut s, 0);
    let t1 = add(&mut s, &r, "甲");
    add(&mut s, &t1, "甲一");
    ok(
        &mut s,
        "insert.marker",
        json!({ "topic": t1, "marker": "priority-2" }),
    );
    // 不可见时没有图例框。
    assert!(
        mm_layout::legend_layout(s.doc(), 0, &layout0(&s), &mm_layout::EstimateMeasurer).is_none()
    );
    ok(&mut s, "marker.legend", json!({ "enabled": true }));

    let whole = layout0(&s);
    let legend = mm_layout::legend_layout(s.doc(), 0, &whole, &mm_layout::EstimateMeasurer)
        .expect("整张画布的布局应给出图例");
    let ids: Vec<&str> = legend.rows.iter().map(|r| r.marker_id.as_str()).collect();
    assert_eq!(ids, vec!["priority-2"]);
    // 没写位置时放在内容右侧，与内容顶边对齐。
    assert!(legend.body.x > whole.bounds.right());
    assert!((legend.body.y - whole.bounds.y).abs() < 0.01);

    let branch_key = s.doc().find(&t1).unwrap();
    let branch = mm_layout::layout_branch(
        s.doc(),
        0,
        Some(branch_key),
        &mm_layout::EstimateMeasurer,
        &mm_layout::Metrics::default(),
    )
    .unwrap();
    assert!(
        mm_layout::legend_layout(s.doc(), 0, &branch, &mm_layout::EstimateMeasurer).is_none(),
        "分支为根的布局不画整张画布的图例"
    );
}
