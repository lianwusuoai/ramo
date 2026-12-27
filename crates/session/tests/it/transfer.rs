use crate::*;

fn note(s: &Session, topic: &str) -> Option<String> {
    field(s, topic, "notes").map(|n| n["plain"]["content"].as_str().unwrap().to_string())
}

/// 一张画布的 (深度, 标题, 备注)，按先序。用来比较导出再导入后的树。
fn snapshot(s: &mut Session, sheet: usize) -> Vec<(u64, String, Option<String>)> {
    let rows = ok(s, "doc.outline", json!({ "sheet": sheet }));
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let id = row["id"].as_str().unwrap();
            (
                row["depth"].as_u64().unwrap(),
                row["title"].as_str().unwrap_or("").to_string(),
                note(s, id),
            )
        })
        .collect()
}

/// 指定画布上叫这个标题的主题。
fn id_on(s: &mut Session, sheet: usize, title: &str) -> String {
    let rows = ok(s, "doc.outline", json!({ "sheet": sheet }));
    let rows = rows.as_array().unwrap();
    let row = rows.iter().find(|r| r["title"] == title);
    let row = row.unwrap_or_else(|| panic!("没有「{title}」：{rows:?}"));
    row["id"].as_str().unwrap().to_owned()
}

fn sheets(s: &mut Session) -> usize {
    ok(s, "doc.stats", json!({}))["sheets"]
        .as_array()
        .unwrap()
        .len()
}

/// 带备注、容易和 Markdown 语法混淆的标题、超过六级标题的深链的一张画布。
fn tricky() -> Session {
    let mut s = Session::blank_seeded(11);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "计划" }),
    );
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": r, "text": "总说明\n\n- 不是列表\n# 不是标题\n1. 不是编号" }),
    );
    let a = add(&mut s, &r, "#标签开头");
    add(&mut s, &a, "反斜杠 a\\*b 和 C:\\Users");
    add(&mut s, &a, "结尾是井号#");
    let b = add(&mut s, &r, "1. 像编号");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": b, "text": "``` 不是代码块\n> 不是引用" }),
    );
    let mut parent = b;
    for level in 2..=9 {
        parent = add(&mut s, &parent, &format!("第 {level} 层"));
    }
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": parent, "text": "最深处的备注\n- 第二行" }),
    );
    add(&mut s, &r, "");
    s
}

#[test]
fn markdown_export_uses_headings_then_lists() {
    let mut s = Session::blank_seeded(3);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "根" }),
    );
    let mut parent = add(&mut s, &r, "一");
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": parent, "text": "备注第一行\n第二行" }),
    );
    for title in ["二", "三", "四", "五", "六", "七"] {
        parent = add(&mut s, &parent, title);
    }
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": parent, "text": "深处备注" }),
    );
    let dir = TempDir::new("md-export");
    let path = dir.path("out.md");
    let result = ok(&mut s, "export.markdown", json!({ "path": path }));
    assert_eq!(result["topics"], 8);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "# 根\n\n## 一\n\n备注第一行\n第二行\n\n### 二\n\n#### 三\n\n##### 四\n\n###### 五\n\n- 六\n  - 七\n    深处备注\n"
    );
    // 已存在的文件不覆盖，除非明确要求。
    let err = run(&mut s, "export.markdown", json!({ "path": path })).unwrap_err();
    assert_eq!(err.code(), "bad-args");
    ok(
        &mut s,
        "export.markdown",
        json!({ "path": path, "overwrite": true }),
    );
}

#[test]
fn opml_export_escapes_attributes_and_nests_outlines() {
    let mut s = Session::blank_seeded(5);
    let r = root(&mut s, 0);
    ok(
        &mut s,
        "topic.setTitle",
        json!({ "topic": r, "title": "A & \"B\" <C>" }),
    );
    ok(
        &mut s,
        "insert.note",
        json!({ "topic": r, "text": "行一\n行二" }),
    );
    let c = add(&mut s, &r, "子");
    add(&mut s, &c, "孙");
    ok(
        &mut s,
        "sheet.rename",
        json!({ "sheet": 0, "title": "画布 & 名" }),
    );
    let dir = TempDir::new("opml-export");
    let path = dir.path("out.opml");
    let result = ok(&mut s, "export.opml", json!({ "path": path }));
    assert_eq!(result["topics"], 3);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("<title>画布 &amp; 名</title>"), "{text}");
    assert!(
        text.contains(
            "    <outline text=\"A &amp; &quot;B&quot; &lt;C&gt;\" _note=\"行一&#10;行二\">\n      <outline text=\"子\">\n        <outline text=\"孙\"/>\n      </outline>\n    </outline>\n"
        ),
        "{text}"
    );
}

#[test]
fn markdown_export_then_import_restores_titles_notes_and_structure() {
    let mut s = tricky();
    let before = snapshot(&mut s, 0);
    let dir = TempDir::new("md-roundtrip");
    let path = dir.path("计划.md");
    ok(&mut s, "export.markdown", json!({ "path": path }));
    let result = ok(&mut s, "import.markdown", json!({ "path": path }));
    assert_eq!(result["sheetIndex"], 1);
    assert_eq!(result["topics"], before.len());
    assert_eq!(snapshot(&mut s, 1), before);
    // 画布名默认取文件名。
    assert_eq!(
        ok(&mut s, "doc.stats", json!({}))["sheets"][1]["title"],
        "计划"
    );
}

#[test]
fn opml_export_then_import_restores_titles_notes_and_structure() {
    let mut s = tricky();
    let before = snapshot(&mut s, 0);
    let dir = TempDir::new("opml-roundtrip");
    let path = dir.path("x.opml");
    ok(&mut s, "export.opml", json!({ "path": path }));
    ok(&mut s, "import.opml", json!({ "path": path }));
    assert_eq!(snapshot(&mut s, 1), before);
    // 画布名取 head/title，即导出时的画布名。
    assert_eq!(
        ok(&mut s, "doc.stats", json!({}))["sheets"][1]["title"],
        "画布 1"
    );
}

#[test]
fn import_adds_one_sheet_that_a_single_undo_removes() {
    let mut s = tricky();
    let before = tree(&mut s, 0);
    let result = ok(
        &mut s,
        "import.markdown",
        json!({ "text": "# 甲\n## 乙\n- 丙\n  - 丁\n## 戊", "title": "导入的" }),
    );
    assert_eq!(result["topics"], 5);
    assert_eq!(sheets(&mut s), 2);
    assert_eq!(tree(&mut s, 1), "甲\n  乙\n    丙\n      丁\n  戊");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheets(&mut s), 1);
    assert_eq!(tree(&mut s, 0), before);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(tree(&mut s, 1), "甲\n  乙\n    丙\n      丁\n  戊");
    // 导入的画布能存成文件并原样读回。
    let dir = TempDir::new("import-save");
    let path = dir.path("a.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": path }));
    let mut reopened = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(tree(&mut reopened, 1), "甲\n  乙\n    丙\n      丁\n  戊");
}

#[test]
fn markdown_import_with_several_top_level_headings_uses_the_file_name_as_root() {
    let mut s = Session::blank_seeded(1);
    let dir = TempDir::new("md-multi");
    let path = dir.path("读书笔记.md");
    std::fs::write(&path, "开头的话\n\n# 第一章\n正文\n# 第二章\n").unwrap();
    ok(&mut s, "import.markdown", json!({ "path": path }));
    assert_eq!(tree(&mut s, 1), "读书笔记\n  第一章\n  第二章");
    let first = id(&mut s, "第一章");
    assert_eq!(note(&s, &first).as_deref(), Some("正文"));
}

const FREEMIND: &str = r##"<map version="1.0.1">
<node TEXT="中心" ID="ID_1" CREATED="1" MODIFIED="2">
  <node TEXT="分支 &amp; 一" FOLDED="true" POSITION="right" COLOR="#ff0000">
    <icon BUILTIN="idea"/>
    <node TEXT="叶子" LINK="https://example.com/a"/>
    <richcontent TYPE="NOTE"><html><head><style>p { margin: 0 }</style></head>
      <body><p>备注   第一段</p><p>第二<br/>段</p></body></html></richcontent>
  </node>
  <node>
    <richcontent TYPE="NODE"><html><body><p><b>富文本</b> 标题</p></body></html></richcontent>
    <node TEXT="本地链接" LINK="file:///tmp/x"/>
  </node>
  <arrowlink DESTINATION="ID_1"/>
</node>
</map>"##;

#[test]
fn freemind_import_converts_titles_notes_folding_and_web_links() {
    let mut s = Session::blank_seeded(2);
    let result = ok(&mut s, "import.freeMind", json!({ "text": FREEMIND }));
    assert_eq!(
        tree(&mut s, 1),
        "中心\n  分支 & 一\n    叶子\n  富文本 标题\n    本地链接"
    );
    let branch = id(&mut s, "分支 & 一");
    assert_eq!(note(&s, &branch).as_deref(), Some("备注 第一段\n第二\n段"));
    let detail = ok(&mut s, "topic.get", json!({ "topic": branch }));
    assert_eq!(detail["folded"], true);
    let leaf = id(&mut s, "叶子");
    assert_eq!(
        field(&s, &leaf, "href"),
        Some(json!("https://example.com/a"))
    );
    let local = id(&mut s, "本地链接");
    assert_eq!(field(&s, &local, "href"), None);
    // 没有转换的内容如实列出。
    // P1 #39 后 arrowlink 不再是 skipped：可解析的目标建为真实关系线（见下方断言）。
    let skipped = &result["skipped"];
    assert_eq!(skipped["icon"], 1);
    assert_eq!(skipped["@POSITION"], 1);
    assert_eq!(skipped["@COLOR"], 1);
    assert_eq!(skipped["@LINK（非网页链接）"], 1);
    // 该 fixture 的 arrowlink 指向中心主题自身（自环）：关系线不支持自环，
    // 如实计入 skipped 而不是乱建（跨主题 arrowlink 建线见 p1_edit 的 #39 测试）。
    assert_eq!(result["relationships"], 0);
    assert_eq!(skipped["arrowlink（指向自身的自环，关系线不支持）"], 1);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheets(&mut s), 1);
}

#[test]
fn broken_or_oversized_imports_are_refused_and_change_nothing() {
    let mut s = Session::blank_seeded(4);
    let before = tree(&mut s, 0);
    let deep_list: String = (0..1_200)
        .map(|i| format!("{}- 层\n", "  ".repeat(i)))
        .collect();
    let deep_opml = format!(
        "<opml version=\"2.0\"><body>{}{}</body></opml>",
        "<outline text=\"x\">".repeat(5_000),
        "</outline>".repeat(5_000)
    );
    let cases = [
        (
            "import.opml",
            "<opml><body><outline text=\"a\"></body>".to_string(),
        ),
        ("import.opml", "<rss></rss>".to_string()),
        ("import.opml", deep_opml),
        (
            "import.freeMind",
            "<map><node TEXT=\"a\"></map>".to_string(),
        ),
        ("import.freeMind", "<opml/>".to_string()),
        ("import.markdown", deep_list),
        (
            "import.markdown",
            "x".repeat(mm_import::MAX_INPUT_BYTES + 1),
        ),
        (
            "import.opml",
            "<!DOCTYPE x [<!ENTITY a \"aaaa\">]><opml><body/></opml>".to_string(),
        ),
    ];
    for (command, text) in cases {
        let err = run(&mut s, command, json!({ "text": text })).unwrap_err();
        assert_eq!(err.code(), "import-failed", "{command}：{err}");
    }
    assert_eq!(sheets(&mut s), 1);
    assert_eq!(tree(&mut s, 0), before);
    assert!(run(&mut s, "edit.undo", json!({})).is_err());

    // 文件和内容必须二选一。
    let err = run(&mut s, "import.markdown", json!({})).unwrap_err();
    assert_eq!(err.code(), "bad-args");
    let err = run(
        &mut s,
        "import.markdown",
        json!({ "text": "# a", "path": "/nonexistent.md" }),
    )
    .unwrap_err();
    assert_eq!(err.code(), "bad-args");
}

/// K优2、K优3：标题里的格式、链接、待办、备注里的代码块，导入成真正的内容，导出再导入不走样。
#[test]
fn markdown_formatting_links_tasks_and_code_survive_a_round_trip() {
    let source = "# 计划\n\n## **重要**的 `run()` 和 ~~旧的~~\n\n- [ ] 写 *初稿*\n- [x] [资料](https://e.com/a_(b))\n  ```rust\n  fn a() {\n      b();\n  }\n  ```\n- 价格 3 * 4 * 5，__init__ 和 [甲](乙)\n";
    let mut s = Session::blank_seeded(12);
    ok(&mut s, "import.markdown", json!({ "text": source }));
    let head = id_on(&mut s, 1, "重要的 run() 和 旧的");
    let runs = field(&s, &head, "attributedTitle").unwrap();
    assert_eq!(runs[0]["fo:font-weight"], "bold");
    assert_eq!(runs[2]["fo:font-family"], "monospace");
    assert_eq!(runs[4]["fo:text-decoration"], "line-through");
    let draft = id_on(&mut s, 1, "写 初稿");
    let done = id_on(&mut s, 1, "资料");
    let status =
        |s: &Session, id: &str| field(s, id, "extensions").unwrap()[0]["content"]["status"].clone();
    assert_eq!(
        (status(&s, &draft), status(&s, &done)),
        (json!("todo"), json!("done"))
    );
    assert_eq!(
        field(&s, &done, "href").unwrap(),
        json!("https://e.com/a_(b)")
    );
    let code = note(&s, &done).unwrap();
    assert_eq!(code, "```rust\nfn a() {\n    b();\n}\n```");
    id_on(&mut s, 1, "价格 3 * 4 * 5，init 和 甲");

    // 看着像记号的普通标题也要原样回来。
    let root = root(&mut s, 1);
    for title in [
        "*星* **双** a_b _下_",
        "`码` ~~删~~ ==亮==",
        "[ ] 不是待办",
        "[甲](乙) <https://x.cn>",
    ] {
        add(&mut s, &root, title);
    }
    let dir = TempDir::new("md-rich");
    let path = dir.path("计划.md");
    ok(
        &mut s,
        "export.markdown",
        json!({ "path": path, "sheet": 1 }),
    );
    ok(&mut s, "import.markdown", json!({ "path": path }));
    let parts = |s: &mut Session, sheet: usize| -> Vec<Value> {
        let rows = snapshot(s, sheet);
        let titles: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
        titles
            .iter()
            .map(|t| {
                let id = id_on(s, sheet, t);
                let get = |k| field(s, &id, k);
                json!([t, note(s, &id), get("attributedTitle"), get("extensions")])
            })
            .collect()
    };
    assert_eq!(parts(&mut s, 2), parts(&mut s, 1));
}

/// F缺4：从网页粘贴，层级、链接和格式都在，一次撤销全部去掉。
#[test]
fn pasting_from_a_web_page_keeps_levels_and_links() {
    let mut s = Session::blank_seeded(13);
    let r = root(&mut s, 0);
    let before = tree(&mut s, 0);
    let html =
        "<h2>安装</h2><ul><li>下载<ul><li><a href='https://e.com'>官网</a></li></ul></li></ul>";
    let args = json!({ "parent": r, "text": "安装\n下载\n官网", "html": html });
    let done = ok(&mut s, "import.pasteContent", args);
    assert_eq!(
        (done["count"].as_u64(), &done["from"]),
        (Some(3), &json!("html"))
    );
    assert_eq!(
        tree(&mut s, 0),
        format!("{before}\n  安装\n    下载\n      官网")
    );
    let site = id(&mut s, "官网");
    assert_eq!(field(&s, &site, "href").unwrap(), json!("https://e.com"));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(tree(&mut s, 0), before);

    // 代码编辑器只带颜色，缩进以纯文本为准；表格仍按表格变。
    let code = "<div style='white-space:pre'><div><span>甲</span></div><div>  乙</div></div>";
    ok(
        &mut s,
        "import.pasteContent",
        json!({ "parent": r, "text": "甲\n  乙", "html": code }),
    );
    assert_eq!(tree(&mut s, 0), format!("{before}\n  甲\n    乙"));
    let table = "<table><tr><td>名</td><td>价</td></tr><tr><td>笔</td><td>3</td></tr></table>";
    let args = json!({ "parent": r, "text": "名\t价\n笔\t3", "html": table });
    assert!(
        ok(&mut s, "import.pasteContent", args)
            .get("from")
            .is_none()
    );
    assert!(run(&mut s, "import.pasteContent", json!({ "parent": r })).is_err());
}

#[test]
fn markdown_tracks_each_link_and_highlight_inside_a_title() {
    let mut s = Session::blank_seeded(91);
    let source = "# 资料\n\n## 查 [甲](https://a.test) 和 ==重点== 再看 [乙](https://b.test)";
    ok(&mut s, "import.markdown", json!({"text":source}));
    let title = "查 甲 和 重点 再看 乙";
    let item = id_on(&mut s, 1, title);
    let dir = TempDir::new("partial-title-links");
    let out = dir.path("局部链接.md");
    ok(&mut s, "export.markdown", json!({"sheet":1,"path":out}));
    assert_eq!(std::fs::read_to_string(&out).unwrap().trim(), source);
    ok(&mut s, "import.markdown", json!({"path":out}));
    let copy = id_on(&mut s, 2, title);
    for key in [item, copy] {
        assert_eq!(note(&s, &key), None);
        let links = field(&s, &key, "extensions").unwrap();
        let parts = &links[0]["content"]["links"];
        assert_eq!(parts[0]["at"], 2);
        assert_eq!(parts[1]["at"], title.chars().count() - 1);
        let runs = field(&s, &key, "attributedTitle").unwrap();
        assert!(
            runs.as_array()
                .unwrap()
                .iter()
                .any(|run| run["text"] == "重点" && run["fo:background-color"].is_string())
        );
    }
}

#[test]
fn folder_import_ignores_contents_and_symlinks_and_undoes_in_one_step() {
    let dir = TempDir::new("import-folder");
    let path = PathBuf::from(dir.path("素材"));
    std::fs::create_dir_all(path.join("音频")).unwrap();
    std::fs::write(path.join("音频").join("a.mp3"), [0xff, 0xff]).unwrap();
    std::fs::write(path.join("b.png"), "content").unwrap();
    std::fs::write(path.join(".hidden"), "unused").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&path, path.join("loop")).unwrap();
    let mut s = Session::blank();
    let before = tree(&mut s, 0);
    ok(&mut s, "import.folderTree", json!({"path":path}));
    assert_eq!(tree(&mut s, 1), "素材\n  音频\n    a.mp3\n  b.png");
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(sheets(&mut s), 1);
    assert_eq!(tree(&mut s, 0), before);
    assert!(
        run(
            &mut s,
            "import.folderTree",
            json!({"path":path.join("b.png")})
        )
        .is_err()
    );
    assert_eq!(sheets(&mut s), 1);
}

#[test]
fn bookmarks_keep_names_and_nesting_but_not_executable_links() {
    let dir = TempDir::new("import-bookmarks");
    let path = dir.path("收藏夹.html");
    std::fs::write(
        &path,
        r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
    <H1>Bookmarks</H1><DL><p>
    <DT><H3>Rust &amp; Go</H3><DL><p>
    <DT><A HREF="https://example.org/?x=1&amp;y=2">A &lt; B</A>
    <DT><A HREF="javascript:alert(1)">no</A>
    </DL><p>
    <DT><A href="https://example.com/">C</A>
    </DL><p>"#,
    )
    .unwrap();
    let mut s = Session::blank();
    let r = ok(&mut s, "import.bookmarks", json!({"path":path}));
    assert_eq!(r["skipped"]["href"], 1);
    assert_eq!(tree(&mut s, 1), "收藏夹\n  Rust & Go\n    A < B\n  C");
    let a = id_on(&mut s, 1, "A < B");
    assert_eq!(
        field(&s, &a, "href"),
        Some(json!("https://example.org/?x=1&y=2"))
    );
    ok(&mut s, "edit.undo", json!({}));
    std::fs::write(&path, "<h1>ordinary page</h1>").unwrap();
    assert!(run(&mut s, "import.bookmarks", json!({"path":path})).is_err());
    assert_eq!(sheets(&mut s), 1);
}

#[test]
fn tree_text_exports_quote_cells_and_preserve_levels_without_running_formulas() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    ok(&mut s, "topic.setTitle", json!({"topic":r,"title":"读书"}));
    let a = add(&mut s, &r, "one,\"two\"");
    ok(
        &mut s,
        "insert.note",
        json!({"topic":a,"text":"* 注释\n#+STARTUP: odd"}),
    );
    add(&mut s, &a, "=1+1");
    let dir = TempDir::new("tree-text");
    for (command, expected) in [
        (
            "export.csv",
            "\u{feff}Depth,Title,Note\r\n0,\"读书\",\"\"\r\n1,\"one,\"\"two\"\"\",\"* 注释\n#+STARTUP: odd\"\r\n2,\"'=1+1\",\"\"\r\n",
        ),
        (
            "export.org",
            "* 读书\n** one,\"two\"\n,* 注释\n,#+STARTUP: odd\n*** =1+1\n",
        ),
        (
            "export.plain",
            "读书\n\tone,\"two\"\n\t\t| * 注释\n\t\t| #+STARTUP: odd\n\t\t=1+1\n",
        ),
    ] {
        let path = dir.path(command);
        let report = ok(&mut s, command, json!({"path":path}));
        assert_eq!(report["topics"], 3);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        assert!(run(&mut s, command, json!({"path":path})).is_err());
    }
}

// X缺21、X缺30、X缺17：跨导图粘贴、保存、重开，仍有富文本、备注和子树。
#[test]
fn pasted_rich_subtree_keeps_notes_after_save_and_reopen() {
    let mut s = from_root(
        r#"{"id":"root","title":"原图","children":{"attached":[{"id":"a","title":"看这里","attributedTitle":[{"text":"看","fo:font-weight":"bold"},{"text":"这里"}],"notes":{"plain":{"content":"注释\n第二行"}},"children":{"attached":[{"id":"b","title":"保留下级"}]}}]}}"#,
    );
    let runs = field(&s, "a", "attributedTitle").unwrap();
    ok(&mut s, "edit.copy", json!({"topic":"a"}));
    ok(&mut s, "file.newTab", json!({}));
    let r = root(&mut s, 0);
    let paste = ok(&mut s, "edit.paste", json!({"topic":r}));
    let pasted = paste["ids"][0].as_str().unwrap();
    let dir = TempDir::new("paste-rich-subtree");
    let path = dir.path("roundtrip.xmind");
    ok(&mut s, "file.saveAs", json!({"path":path}));
    let mut again = Session::open(std::path::Path::new(&path)).unwrap();
    assert_eq!(field(&again, pasted, "attributedTitle"), Some(runs));
    assert_eq!(note(&again, pasted).as_deref(), Some("注释\n第二行"));
    assert!(tree(&mut again, 0).ends_with("\n  看这里\n    保留下级"));
}

// X缺26：超过 20 MiB 的附件仍按字节原样还原。
#[test]
fn attachment_over_twenty_mib_roundtrips() {
    let dir = TempDir::new("attachment-over-twenty");
    let src = dir.path("input.bin");
    let out = dir.path("out.bin");
    let file = dir.path("test.xmind");
    let bytes: Vec<u8> = (0u8..=255).cycle().take((20 << 20) + 7).collect();
    std::fs::write(&src, &bytes).unwrap();
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "大附件");
    ok(&mut s, "insert.attachment", json!({"topic":a,"path":src}));
    ok(&mut s, "file.saveAs", json!({"path":file}));
    let mut again = Session::open(std::path::Path::new(&file)).unwrap();
    ok(
        &mut again,
        "export.saveAttachment",
        json!({"topic":a,"path":out}),
    );
    assert!(std::fs::read(out).unwrap() == bytes);
}

#[test]
fn title_address_is_undoable_and_does_not_overwrite_a_link() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let id = add(
        &mut s,
        &r,
        "见（HTTPS://example.org/wiki/A_(B)?x=1&y=2）。链接二 https://second.com/",
    );
    let cmd = "insert.linkFromTitle";
    let args = json!({"topic":id});
    let before = tree(&mut s, 0);
    ok(&mut s, cmd, args.clone());
    assert_eq!(
        field(&s, &id, "href"),
        Some(json!("HTTPS://example.org/wiki/A_(B)?x=1&y=2"))
    );
    assert_eq!(tree(&mut s, 0), before);
    assert!(run(&mut s, cmd, args.clone()).is_err());
    ok(&mut s, "edit.undo", json!({}));
    assert!(field(&s, &id, "href").is_none());
    for text in [
        "nothing",
        "file:///tmp/test",
        "https://",
        "prefixhttp://example.com/",
        "https://user@example.org/",
    ] {
        let bad = add(&mut s, &r, text);
        assert!(run(&mut s, cmd, json!({"topic":bad})).is_err());
        assert!(field(&s, &bad, "href").is_none());
    }
}

#[test]
fn svg_outlines_are_optional_and_keep_text_in_place() {
    let mut s = Session::blank_seeded(9);
    let r = root(&mut s, 0);
    add(&mut s, &r, "Ramo 2026 · 新计划");
    let dir = TempDir::new("svg-outlines");
    let save = |s: &mut Session, name: &str, outline: Option<bool>| {
        let path = dir.path(name);
        let mut args = json!({"path":path});
        if let Some(on) = outline {
            args["outlineText"] = json!(on);
        }
        ok(s, "file.export.svg", args);
        std::fs::read_to_string(path).unwrap()
    };
    let plain = save(&mut s, "original.svg", None);
    assert_eq!(plain, save(&mut s, "text.svg", Some(false)));
    assert!(plain.contains("<text"));
    let curves = save(&mut s, "curves.svg", Some(true));
    assert!(!curves.contains("<text"));
    assert!(curves.matches("<path").count() > plain.matches("<path").count());
    let raster = |svg: &str| {
        let (bytes, _, _) = mm_export::svg_to_raster(svg, mm_export::RasterFormat::Png).unwrap();
        image::load_from_memory(&bytes).unwrap().into_rgba8()
    };
    let (a, b) = (raster(&plain), raster(&curves));
    assert_eq!(a.dimensions(), b.dimensions());
    let changed = a
        .pixels()
        .zip(b.pixels())
        .filter(|(a, b)| a.0.iter().zip(b.0).any(|(c, d)| c.abs_diff(d) > 20))
        .count();
    assert!(
        changed * 1000 < (a.width() * a.height()) as usize,
        "{changed} pixels shifted"
    );
}

#[test]
fn markdown_preview_uses_the_file_without_touching_the_map_or_source() {
    let mut s = launch_plan();
    let before = snapshot(&mut s, 0);
    let revision = s.doc().revision();
    let dir = TempDir::new("preview-md");
    let path = dir.path("notes.MD");
    let input = "# 小组\n## 设计\n## 测试";
    std::fs::write(&path, input).unwrap();
    let result = ok(&mut s, "file.previewMarkdown", json!({"path":path}));
    assert_eq!(result["topics"], 3);
    assert!(
        result["dataUrl"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,iVBOR")
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), input);
    std::fs::write(&path, "# 计划\n- 今天").unwrap();
    let updated = ok(&mut s, "file.previewMarkdown", json!({"path":path}));
    assert_eq!(updated["topics"], 2);
    assert_ne!(result["dataUrl"], updated["dataUrl"]);
    assert!(
        run(
            &mut s,
            "file.previewMarkdown",
            json!({"path":dir.path("missing.md")})
        )
        .is_err()
    );
    assert_eq!(s.doc().revision(), revision);
    assert_eq!(snapshot(&mut s, 0), before);
}
