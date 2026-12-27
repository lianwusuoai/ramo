use mm_import::html;

/// 画成缩进文本；链接写在尖括号里，待办写成方框，备注写在行尾。
fn draw(source: &str) -> String {
    let (outline, single) = html(source, "粘贴").unwrap();
    let skip = usize::from(!single);
    let rows = outline.nodes.iter().skip(skip).map(|n| {
        let mut line = "  ".repeat(n.depth - skip) + &n.title;
        if let Some(link) = &n.link {
            line += &format!("<{link}>");
        }
        if let Some(done) = n.todo {
            line += if done { "[x]" } else { "[ ]" };
        }
        if let Some(note) = &n.note {
            line += &format!("（{}）", note.replace('\n', "/"));
        }
        line
    });
    rows.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_web_page_keeps_its_headings_lists_and_links() {
    let page = r#"<html><head><title>不要</title><style>p{}</style></head><body><!--StartFragment-->
      <h1>指南 &amp; 说明</h1><p>开头<b>一段</b>&nbsp;话。</p>
      <h2>安装</h2>
      <ol><li>下载 <a href="https://e.com/d?a=1&amp;b=2">安装包</a>
            <ul><li><p>Windows</p><p>要 10 以上</p></li><li>Mac</li></ul>
          </li><li>运行</li></ol>
      <h2>代码</h2><p>这样写：</p><pre><code>fn a() {
    b &lt; 1
}</code></pre><script>alert("<p>x</p>")</script>
      <!--EndFragment--></body></html>"#;
    assert_eq!(
        draw(page),
        "指南 & 说明\n  开头一段 话。\n  安装\n    下载 安装包<https://e.com/d?a=1&b=2>\n      Windows（要 10 以上）\n      Mac\n    运行\n  代码\n    这样写：（```/fn a() {/    b < 1/}/```）"
    );
}

#[test]
fn documents_that_nest_lists_their_own_way_keep_the_levels() {
    // 在线文档：整段包在不加粗的 b 里，下级列表直接写在上级列表里。
    let docs = r#"<b style="font-weight:normal"><ul><li><span style="font-weight:700">甲</span></li>
        <ul><li>乙</li><ul><li>丙</li></ul></ul><li>丁</li></ul></b>"#;
    assert_eq!(draw(docs), "甲\n  乙\n    丙\n丁");
    let (outline, _) = html(docs, "").unwrap();
    assert!(outline.nodes[1].spans[0].bold);
    assert!(outline.nodes[2].spans.is_empty());
    // Word：列表是带级别标记的普通段落，符号写在条件注释里。
    let word = "<p style='mso-list:l0 level1 lfo1'><![if !supportLists]><span>·</span><![endif]>一</p>\
        <p style='mso-list:l0 level2 lfo1'>一之一</p><p style='mso-list:l0 level1 lfo1'>二</p><p>正文</p>";
    assert_eq!(draw(word), "一\n  一之一\n二\n正文");
    let tasks =
        "<ul><li><input type=checkbox checked> 做完</li><li><input type='checkbox'>没做</li></ul>";
    assert_eq!(draw(tasks), "做完[x]\n没做[ ]");
    let table = "<table><tr><th>名</th><th>价</th></tr><tr><td>笔</td><td>3</td></tr></table>";
    assert_eq!(draw(table), "名 | 价\n笔 | 3");
}

#[test]
fn broken_or_hostile_html_never_panics_or_hangs() {
    let started = std::time::Instant::now();
    assert_eq!(draw("只有字"), "只有字");
    assert_eq!(
        draw("<p>a < b && c</p><b>没关<li>项"),
        "a < b && c\n没关\n项"
    );
    assert_eq!(draw("<a href='javascript:alert(1)'>点</a>"), "点");
    for unit in [
        "<a \"",
        "<!--",
        "<ul>",
        "<b>",
        "</",
        "&#x",
        "<li>a",
        "<script>",
        "<p style=\"",
    ] {
        let _ = html(&unit.repeat(1_000_000 / unit.len()), "");
    }
    // 层数有上限：再深的列表不再往下分，文字一个不少。
    let (deep, _) = html(&"<ul><li>a".repeat(5_000), "").unwrap();
    assert_eq!(deep.nodes.iter().filter(|n| n.title == "a").count(), 5_000);
    assert!(deep.nodes.iter().all(|n| n.depth <= 65));
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
}

/// 不配对的标签再多，耗时也只按长度增长，不会卡住粘贴。
#[test]
fn unbalanced_tags_take_time_in_step_with_their_length() {
    let many = |unit: &str| unit.repeat(400_000);
    let cases = [
        ("只开不闭", many("<b>")),
        ("只闭不开", many("</b>")),
        ("名字对不上", many("<b>") + &many("</i>")),
        ("交错", many("<b><i></u>")),
        (
            "超深列表",
            many("<ul>") + &"<li>a".repeat(90_000) + &many("</ul>"),
        ),
        ("只开列表项", "<ul><li>a".repeat(90_000)),
    ];
    for (name, source) in cases {
        let started = std::time::Instant::now();
        let source = source + "<p>末尾</p>";
        let (outline, _) = html(&source, "").unwrap();
        assert!(outline.nodes.iter().any(|n| {
            n.title == "末尾" || n.note.as_deref().is_some_and(|t| t.contains("末尾"))
        }));
        let took = started.elapsed();
        assert!(took.as_secs() < 20, "{name}：{took:?}");
    }
}
