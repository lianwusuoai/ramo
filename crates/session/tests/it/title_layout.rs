//! 标题折行、富文本、标签和信息图标的排版，以真实文件里出现的字段为输入。

use mm_layout::{EstimateMeasurer, Metrics, layout_sheet};
use mm_model::{Document, Sheet, Slot, Topic};

/// 中心主题下挂若干主分支。
fn sheet_of(branches: Vec<Topic>) -> Document {
    let mut doc = Document::new();
    let mut root = Topic::new("root", Some("中心主题".into()));
    root.structure = Some("org.xmind.ui.logic.right".into());
    let root = doc.alloc(root).unwrap();
    for branch in branches {
        let key = doc.alloc(branch).unwrap();
        doc.link(root, Slot::Attached, key).unwrap();
    }
    doc.push_sheet(Sheet {
        id: "s".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();
    doc
}

/// 只有一个主分支的画布，主分支带指定字段。
fn one_branch(title: &str, extra: serde_json::Value) -> mm_layout::Placed {
    let mut topic = Topic::new("t", Some(title.into()));
    topic.extra = extra.as_object().cloned().unwrap();
    let doc = sheet_of(vec![topic]);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    layout.nodes[1].clone()
}

#[test]
fn long_titles_wrap_at_the_default_width() {
    let title =
        "把这一整段比较长的说明文字放进一个主题里，原版会在大约三百宽的地方自动换行，不会拉成一条";
    let node = one_branch(title, serde_json::json!({}));
    let shown = node.wrapped_title.unwrap();
    assert!(shown.contains('\n') && shown.replace('\n', "") == title);
    assert!(node.text.w <= 300.0);
}

#[test]
fn rich_titles_wrap_and_keep_hard_breaks() {
    let spans = serde_json::json!({"attributedTitle": [
        {"text": "第一行\n第二"}, {"text": "行 bold", "fo:font-weight": "700"},
    ]});
    let node = one_branch("第一行\n第二行 bold", spans.clone());
    let rows: Vec<String> = node
        .span_rows()
        .iter()
        .map(|(row, _, _)| row.iter().map(|s| s.text.as_str()).collect())
        .collect();
    assert_eq!(rows, ["第一行", "第二行 bold"]);

    // 设了自定义宽度的富文本也按宽度折行，盒子就是那个宽度。
    let mut narrow = spans;
    narrow["customWidth"] = 90.into();
    let node = one_branch("第一行\n第二行 bold", narrow);
    assert!(node.span_rows().len() > 2);
    assert!((node.rect.w - 90.0).abs() < 0.6, "{}", node.rect.w);
    for span in node.spans.as_deref().unwrap() {
        assert!(span.rect.x >= 0.0 && span.rect.right() <= node.rect.w);
    }
}

#[test]
fn links_notes_and_attachments_show_icons_right_of_the_title() {
    let node = one_branch(
        "标题",
        serde_json::json!({
            "href": "https://example.com",
            "notes": {"plain": {"content": "备注"}},
            "markers": [{"markerId": "priority-1"}],
        }),
    );
    let x = |id: &str| node.markers.iter().find(|m| m.id == id).unwrap().x;
    assert!(x("priority-1") < node.text.x);
    assert!(x("mm-note") > node.text.right() && x("mm-link") > x("mm-note"));
    assert!(x("mm-link") < node.rect.w);
    let file = one_branch("标题", serde_json::json!({"href": "xap:resources/a.pdf"}));
    assert!(file.markers.iter().any(|m| m.id == "mm-attachment"));
}

#[test]
fn labels_hang_below_the_box_and_neighbours_make_room() {
    let plain = one_branch("标题", serde_json::json!({}));
    let node = one_branch(
        "标题",
        serde_json::json!({"labels": ["甲", "乙", "丙", "丁", "戊"]}),
    );
    assert_eq!((plain.rect.w, plain.rect.h), (node.rect.w, node.rect.h));
    assert!(node.labels.iter().all(|(_, r)| r.y >= node.rect.h + 4.0));
    // 最多三行，放不下的收成「N+」。
    let rows: std::collections::BTreeSet<i32> =
        node.labels.iter().map(|(_, r)| r.y as i32).collect();
    assert!(rows.len() <= 3);
    assert!(node.labels.last().unwrap().0.ends_with('+'));

    let labelled = |id: &str| {
        let mut topic = Topic::new(id, Some(id.into()));
        topic.extra = serde_json::json!({"labels": ["一", "二", "三"]})
            .as_object()
            .cloned()
            .unwrap();
        topic
    };
    let doc = sheet_of(vec![labelled("a"), labelled("b")]);
    let layout = layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap();
    assert!(
        !layout.nodes[1]
            .occupied()
            .intersects(&layout.nodes[2].occupied())
    );
}
