use super::*;

#[test]
fn security_prompt_classifies_risks_and_trusts_targets() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let child = add(&mut s, &r, "外部链接");
    ok(
        &mut s,
        "insert.webLink",
        json!({ "topic": child, "url": "https://example.com/docs" }),
    );

    let check = ok(&mut s, "file.securityPrompt", json!({ "topic": child }));
    assert_eq!(check["kind"], "externalWeb");
    assert_eq!(check["requiresPrompt"], true);

    let trusted = ok(
        &mut s,
        "file.securityPrompt",
        json!({ "topic": child, "trust": true }),
    );
    assert_eq!(trusted["trusted"], true);
    assert_eq!(trusted["requiresPrompt"], false);

    let exec = ok(
        &mut s,
        "file.securityPrompt",
        json!({ "target": "/tmp/run.sh" }),
    );
    assert_eq!(exec["kind"], "executable");
    assert_eq!(exec["risk"], "high");

    ok(
        &mut s,
        "file.securityPrompt",
        json!({ "clearTrusted": true }),
    );
    assert_eq!(
        ok(&mut s, "file.securityPrompt", json!({ "topic": child }))["requiresPrompt"],
        true
    );
}

#[test]
fn import_other_mindmap_textbundle_and_word_with_undo_redo() {
    let dir = TempDir::new("import-ext");
    let mut s = Session::blank();

    // import.otherMindMap (JSON 格式如 MindMeister)
    let other = ok(
        &mut s,
        "import.otherMindMap",
        json!({
            "format": "mindmeister",
            "title": "外部导图",
            "text": r#"{"title":"根节点","children":[{"title":"分支一"},{"title":"分支二"}]}"#
        }),
    );
    assert_eq!(other["sheetIndex"], 1);
    assert_eq!(other["topics"], 3);
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc().sheets().len(), 2);

    // import.textBundle（先导出再导入）
    let tb_path = dir.path("note.textbundle");
    ok(&mut s, "export.textBundle", json!({ "path": tb_path }));
    let tb = ok(&mut s, "import.textBundle", json!({ "path": tb_path }));
    assert_eq!(tb["sheetIndex"], 2);
    assert!(tb["topics"].as_u64().unwrap() >= 1);

    // import.word（先导出 .docx 再导入）
    let docx_path = dir.path("outline.docx");
    ok(
        &mut s,
        "export.word",
        json!({ "path": docx_path, "sheet": 1 }),
    );
    let word = ok(&mut s, "import.word", json!({ "path": docx_path }));
    assert_eq!(word["sheetIndex"], 3);
    assert!(word["topics"].as_u64().unwrap() >= 2);

    // 只读文件拒绝导入
    let mut ro = Session::open(&fixture("legacy-xml-only.xmind")).unwrap();
    assert_eq!(
        run(&mut ro, "import.word", json!({ "path": docx_path }))
            .unwrap_err()
            .code(),
        "read-only"
    );
}

#[test]
fn custom_theme_export_import_and_template_import() {
    let dir = TempDir::new("theme-template");
    let xtheme_path = dir.path("ocean.xtheme");
    let xmt_path = dir.path("sample.xmt");

    let mut s = Session::blank();
    ok(&mut s, "map.background", json!({ "palette": "bay" }));
    let exported = ok(
        &mut s,
        "export.customTheme",
        json!({ "path": xtheme_path, "title": "海湾自定义" }),
    );
    assert!(exported["bytes"].as_u64().unwrap() > 10);

    let mut target = Session::blank();
    let imported = ok(
        &mut target,
        "import.customTheme",
        json!({ "path": xtheme_path }),
    );
    assert_eq!(imported["applied"], true);
    assert_eq!(imported["name"], "海湾自定义");
    assert!(sheet_field(&target, 0, "theme").is_some());
    ok(&mut target, "edit.undo", json!({}));
    assert!(sheet_field(&target, 0, "theme").is_none());

    // 保存一个 .xmt 模板并导入
    let r = root(&mut s, 0);
    add(&mut s, &r, "模板分支");
    ok(&mut s, "file.saveAs", json!({ "path": xmt_path }));
    let tmpl = ok(
        &mut target,
        "import.template",
        json!({ "path": xmt_path, "title": "来自模板" }),
    );
    assert_eq!(tmpl["sheets"].as_array().unwrap().len(), 1);
    assert_eq!(target.doc().sheets().len(), 2);
    ok(&mut target, "edit.undo", json!({}));
    assert_eq!(target.doc().sheets().len(), 1);
}

#[test]
fn drag_file_drag_folder_and_paste_content_undo_redo() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);

    let f = ok(
        &mut s,
        "import.dragFile",
        json!({ "parent": r, "path": "/tmp/demo-report.pdf", "mode": "attachment" }),
    );
    assert!(f["href"].as_str().unwrap().starts_with("file:///"));
    assert_eq!(f["mode"], "attachment");

    // P1 #48 审计要求引擎验证真实目录：改用真实存在的临时目录（原 /tmp/project-docs 并不存在）。
    let folder = TempDir::new("project-docs");
    let d = ok(
        &mut s,
        "import.dragFolder",
        json!({ "parent": r, "path": folder.path("") }),
    );
    assert!(d["href"].as_str().unwrap().ends_with('/'));

    let pasted = ok(
        &mut s,
        "import.pasteContent",
        json!({
            "parent": r,
            "text": "需求收集\n  用户访谈\n  竞品调研\n开发测试",
            "image": "https://example.com/pic.png"
        }),
    );
    assert_eq!(pasted["count"], 4);
    let before_undo = s.doc().live_count();
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().live_count(), before_undo - 4);
    ok(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc().live_count(), before_undo);
}

#[test]
fn p1_word_other_mindmap_textbundle_template_recent_and_properties() {
    let dir = TempDir::new("p1-batch1");

    // 1) #44 import.word：自导出 3 主题（根->子->孙）回读精确还原 3 主题且层级一致
    let mut w_src = Session::blank_seeded(701);
    let wr = root(&mut w_src, 0);
    ok(
        &mut w_src,
        "topic.setTitle",
        json!({ "topic": wr, "title": "产品规划" }),
    );
    let wc = add(&mut w_src, &wr, "核心模块");
    let _wgc = add(&mut w_src, &wc, "离线引擎");
    let docx_path = dir.path("plan.docx");
    ok(&mut w_src, "export.word", json!({ "path": docx_path }));

    let mut w_dst = Session::blank_seeded(702);
    let w_imp = ok(&mut w_dst, "import.word", json!({ "path": docx_path }));
    assert_eq!(
        w_imp["topics"], 3,
        "自导出 3 主题回读必须精确为 3 主题而非 4 主题"
    );
    let imported_sheet = &w_dst.doc().sheets()[1];
    let root_node = w_dst.doc().topic(imported_sheet.root).unwrap();
    assert_eq!(root_node.title_str(), "产品规划");
    assert_eq!(root_node.children().len(), 1);
    let child_node = w_dst.doc().topic(root_node.children()[0]).unwrap();
    assert_eq!(child_node.title_str(), "核心模块");
    assert_eq!(child_node.children().len(), 1);
    let grand_node = w_dst.doc().topic(child_node.children()[0]).unwrap();
    assert_eq!(grand_node.title_str(), "离线引擎");

    // 2) #39 import.otherMindMap：MindManager 嵌套 XML 与树形 JSON 均保留多层层级而非扁平拍平
    let mmap_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Map>
  <OneTopic>
    <Topic>
      <Text PlainText="架构总览"/>
      <SubTopics>
        <Topic>
          <Text PlainText="存储层"/>
          <SubTopics>
            <Topic><Text PlainText="内容寻址"/></Topic>
          </SubTopics>
        </Topic>
      </SubTopics>
    </Topic>
  </OneTopic>
</Map>"#;
    let mm_res = ok(
        &mut w_dst,
        "import.otherMindMap",
        json!({ "format": "mindmanager", "text": mmap_xml }),
    );
    assert_eq!(mm_res["topics"], 3);
    let mm_root = w_dst.doc().topic(w_dst.doc().sheets()[2].root).unwrap();
    assert_eq!(mm_root.title_str(), "架构总览");
    assert_eq!(mm_root.children().len(), 1);
    let mm_child = w_dst.doc().topic(mm_root.children()[0]).unwrap();
    assert_eq!(mm_child.title_str(), "存储层");
    assert_eq!(mm_child.children().len(), 1);

    let json_mind =
        r#"{"title":"知识库","children":[{"title":"工程","children":[{"title":"Rust"}]}]}"#;
    let jm_res = ok(
        &mut w_dst,
        "import.otherMindMap",
        json!({ "format": "mindmeister", "text": json_mind }),
    );
    assert_eq!(jm_res["topics"], 3);
    let jm_root = w_dst.doc().topic(w_dst.doc().sheets()[3].root).unwrap();
    assert_eq!(jm_root.children().len(), 1);
    let jm_child = w_dst.doc().topic(jm_root.children()[0]).unwrap();
    assert_eq!(jm_child.children().len(), 1);

    // 3) #59 export.textBundle & #43 import.textBundle：资源 assets/ 完整往返并嵌入包内
    let mut tb_src = Session::blank_seeded(703);
    let tr = root(&mut tb_src, 0);
    let tc = add(&mut tb_src, &tr, "资料附件");
    let att_file = dir.path("brief.txt");
    std::fs::write(&att_file, b"textbundle-asset-payload").unwrap();
    ok(
        &mut tb_src,
        "insert.attachment",
        json!({ "topic": tc, "path": att_file }),
    );
    let pack_path = dir.path("with-assets.textpack");
    let exp_tb = ok(
        &mut tb_src,
        "export.textBundle",
        json!({ "path": pack_path }),
    );
    assert_eq!(exp_tb["assetsCount"], 1);

    let mut tb_dst = Session::blank_seeded(704);
    let imp_tb = ok(
        &mut tb_dst,
        "import.textBundle",
        json!({ "path": pack_path }),
    );
    assert_eq!(imp_tb["importedAssets"], 1);

    // 4) #46 import.template：保留样式、资源、xmind:# 内部链接与关系线
    let mut tmpl_src = Session::blank_seeded(705);
    let sr = root(&mut tmpl_src, 0);
    let sa = add(&mut tmpl_src, &sr, "起点");
    let sb = add(&mut tmpl_src, &sr, "终点");
    ok(
        &mut tmpl_src,
        "insert.attachment",
        json!({ "topic": sa, "path": att_file }),
    );
    ok(
        &mut tmpl_src,
        "insert.topicLink",
        json!({ "topic": sb, "target": sa }),
    );
    ok(&mut tmpl_src, "rel.add", json!({ "topic": [sa, sb] }));
    let xmt_path = dir.path("rich-template.xmt");
    ok(&mut tmpl_src, "file.saveAs", json!({ "path": xmt_path }));

    let mut tmpl_dst = Session::blank_seeded(706);
    let imp_tmpl = ok(
        &mut tmpl_dst,
        "import.template",
        json!({ "path": xmt_path }),
    );
    assert_eq!(imp_tmpl["importedResources"], 1);
    assert_eq!(imp_tmpl["relationships"], 1);
    let new_sheet = &tmpl_dst.doc().sheets()[1];
    let new_children = tmpl_dst.doc().topic(new_sheet.root).unwrap().children();
    let new_sa_id = tmpl_dst.doc().topic(new_children[0]).unwrap().id.clone();
    let new_sb_href = tmpl_dst
        .doc()
        .topic(new_children[1])
        .unwrap()
        .extra
        .get("href")
        .and_then(Value::as_str)
        .unwrap();
    assert_eq!(new_sb_href, format!("xmind:#{new_sa_id}"));

    // 5) #22 file.openRecent 跨会话持久化与失效清理 + #36 file.properties 真实版本数
    let store_dir = dir.path("persist-store");
    let doc_a = dir.path("recent-a.xmind");
    let doc_b = dir.path("recent-b.xmind");
    ok(&mut tmpl_dst, "file.saveAs", json!({ "path": doc_a }));
    ok(&mut tmpl_dst, "file.saveAs", json!({ "path": doc_b }));
    tmpl_dst
        .set_cloud_store_root(std::path::PathBuf::from(&store_dir))
        .unwrap();
    ok(
        &mut tmpl_dst,
        "file.open",
        json!({ "path": doc_a, "discardChanges": true }),
    );
    ok(
        &mut tmpl_dst,
        "file.open",
        json!({ "path": doc_b, "discardChanges": true }),
    );

    std::fs::remove_file(&doc_a).unwrap();
    let mut fresh = Session::blank_seeded(707);
    let rec = ok(
        &mut fresh,
        "file.openRecent",
        json!({ "storeDir": store_dir }),
    );
    assert_eq!(rec["paths"].as_array().unwrap().len(), 2);
    assert_eq!(rec["missingCount"], 1);
    let pruned = ok(
        &mut fresh,
        "file.openRecent",
        json!({ "storeDir": store_dir, "pruneMissing": true }),
    );
    assert_eq!(pruned["prunedCount"], 1);
    assert_eq!(pruned["paths"].as_array().unwrap().len(), 1);

    // #36 file.properties 真实汇报 versionCount 与 resourceCount
    ok(
        &mut tmpl_dst,
        "file.versionHistory",
        json!({ "action": "create", "label": "版本一", "storeDir": store_dir }),
    );
    ok(
        &mut tmpl_dst,
        "file.versionHistory",
        json!({ "action": "create", "label": "版本二", "storeDir": store_dir }),
    );
    let props = ok(&mut tmpl_dst, "file.properties", json!({}));
    assert_eq!(props["versionCount"], 2);
    assert!(props["resourceCount"].as_u64().unwrap() >= 1);
}

fn docx(dir: &TempDir, body: &str, styles: &str) -> String {
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://r""#;
    let path = dir.path("in.docx");
    let bytes = stored_zip(&[
        ("[Content_Types].xml", b"<Types/>".as_slice()),
        ("word/document.xml", format!("<w:document {ns}><w:body>{body}</w:body></w:document>").as_bytes()),
        ("word/styles.xml", format!("<w:styles {ns}>{styles}</w:styles>").as_bytes()),
        ("word/_rels/document.xml.rels", br#"<Relationships><Relationship Id="rId5" Target="https://a.b/" TargetMode="External"/></Relationships>"#),
    ]);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// 中文版 Word 存的文件：「标题 1」的样式编号是 1。正文进备注，表格跟着所在的章，
/// 目录和修订里删掉的字不要。
#[test]
fn a_document_from_chinese_word_keeps_its_headings() {
    let dir = TempDir::new("word-zh");
    let styles = r#"
        <w:style w:styleId="a"><w:name w:val="Normal"/></w:style>
        <w:style w:styleId="1"><w:name w:val="heading 1"/><w:basedOn w:val="a"/></w:style>
        <w:style w:styleId="2"><w:name w:val="heading 2"/><w:basedOn w:val="a"/></w:style>
        <w:style w:styleId="3"><w:name w:val="heading 3"/></w:style>
        <w:style w:styleId="af3"><w:name w:val="公司二级标题"/><w:basedOn w:val="2"/></w:style>
        <w:style w:styleId="TOC1"><w:name w:val="toc 1"/></w:style>"#;
    let p = |style: &str, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let cell = |text: &str| format!("<w:tc>{}</w:tc>", p("a", text));
    let body = [
        p("TOC1", "第一章 1"),
        "<w:p/>".into(),
        p("1", "第一章"),
        p("a", "正文一 &amp; 二"),
        r#"<w:p><w:r><w:t>正文</w:t></w:r><w:del><w:r><w:delText>删掉的</w:delText></w:r></w:del><w:hyperlink r:id="rId5"><w:r><w:t>三</w:t></w:r></w:hyperlink></w:p>"#.into(),
        p("1", ""),
        p("1", "第一章续"),
        p("2", ""),
        p("3", "空标题的下级"),
        p("af3", "第一节"),
        format!("<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>", cell("甲"), cell("乙"), cell("1"), cell("2")),
        p("1", "第二章"),
    ]
    .concat();
    let path = docx(&dir, &body, styles);
    let mut s = Session::blank_seeded(5);
    let v = ok(&mut s, "import.word", json!({ "path": path }));
    assert_eq!((&v["tables"], &v["tableCells"]), (&json!(1), &json!(4)));
    assert_eq!(v["skipped"]["目录"], 1);
    assert_eq!(
        tree(&mut s, 1),
        "in\n  第一章\n  第一章续\n    \n      空标题的下级\n    第一节\n      表格 1\n        甲 ｜ 乙\n        1 ｜ 2\n  第二章"
    );
    let sheet = s.doc().sheets()[1].root;
    let chapter = s
        .doc()
        .topic(s.doc().topic(sheet).unwrap().children()[0])
        .unwrap();
    assert_eq!(
        chapter.extra["notes"]["plain"]["content"],
        "正文一 & 二\n正文三"
    );
}

/// 导出成 Word 再导回来：层级、换行的标题、多行备注都要还在。
#[test]
fn word_export_comes_back_with_notes_and_deep_levels() {
    let dir = TempDir::new("word-round");
    let mut s = Session::blank_seeded(6);
    let mut at = root(&mut s, 0);
    for i in 0..14 {
        at = add(&mut s, &at, &format!("第 {i} 层\n第二行"));
        ok(
            &mut s,
            "insert.note",
            json!({"topic": at, "text": format!("备注 {i}\n又一行")}),
        );
    }
    let path = dir.path("out.docx");
    ok(&mut s, "export.word", json!({ "path": path }));
    let mut back = Session::blank_seeded(7);
    ok(&mut back, "import.word", json!({ "path": path }));
    assert_eq!(tree(&mut back, 1), tree(&mut s, 0));
    let notes = |s: &Session, sheet: usize| -> Vec<Value> {
        let root = s.doc().sheets()[sheet].root;
        s.doc()
            .walk(root)
            .filter_map(|k| Some(s.doc().topic(k)?.extra.get("notes")?["plain"]["content"].clone()))
            .collect()
    };
    assert_eq!(notes(&back, 1), notes(&s, 0));
    assert_eq!(notes(&back, 1).len(), 14);
}

/// 图片、附件要回到各自的主题上，不多出写着 `![…](…)` 的主题，标题和备注里也不留下引用。
#[test]
fn textbundle_brings_images_and_files_back_to_their_own_topics() {
    let dir = TempDir::new("textbundle-owners");
    let png = dir.path("p.png");
    std::fs::write(&png, include_bytes!("../../../desktop/assets/icon-32.png")).unwrap();
    let txt = dir.path("f.txt");
    std::fs::write(&txt, "x").unwrap();
    let mut s = Session::blank_seeded(8);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "有图");
    let b = add(&mut s, &r, "有附件");
    add(&mut s, &r, "什么都没有");
    ok(&mut s, "insert.note", json!({"topic": a, "text": "备注"}));
    ok(
        &mut s,
        "insert.localImage",
        json!({"topic": a, "path": png}),
    );
    ok(
        &mut s,
        "insert.attachment",
        json!({"topic": b, "path": txt}),
    );
    let path = dir.path("t.textpack");
    ok(&mut s, "export.textBundle", json!({"path": path}));
    let mut back = Session::blank_seeded(9);
    ok(&mut back, "import.textBundle", json!({"path": path}));
    assert_eq!(tree(&mut back, 1), tree(&mut s, 0));
    let kids = back
        .doc()
        .topic(back.doc().sheets()[1].root)
        .unwrap()
        .children()
        .to_vec();
    let extra = |i: usize| &back.doc().topic(kids[i]).unwrap().extra;
    assert!(
        extra(0)["image"]["src"]
            .as_str()
            .unwrap()
            .starts_with("xap:")
    );
    assert_eq!(extra(0)["notes"]["plain"]["content"], "备注");
    assert!(extra(1)["href"].as_str().unwrap().starts_with("xap:"));
    assert!(extra(2).get("image").is_none() && extra(2).get("href").is_none());
}

#[test]
fn markdown_files_choose_colors_and_levels_at_the_top() {
    let mut s = Session::blank();
    let text = "---\ntitle: 总标题\nmarkmap:\n  initialExpandLevel: 2\n  color:\n    - '#abc'\n    - \"#112233\"\n---\n\n# 一\n## 一一\n### 深\n# 二\n";
    let done = ok(&mut s, "import.markdown", json!({"text": text}));
    assert_eq!(done["options"]["colors"], json!(["#AABBCC", "#112233"]));
    let index = done["sheetIndex"].as_u64().unwrap() as usize;
    let sheet = &s.doc().sheets()[index];
    let top = s.doc().topic(sheet.root).unwrap();
    assert_eq!(top.title_str(), "总标题");
    assert!(top.extra.get("notes").is_none(), "选项不能留成笔记");
    let first = s.doc().topic(top.children()[0]).unwrap();
    assert_eq!((first.title_str(), first.folded), ("一", true));
    assert!(!top.folded);
    let theme = sheet.extra["theme"]["map"]["properties"]["multi-line-colors"].clone();
    assert_eq!(theme, "#AABBCC #112233");

    // 不认识的选项照旧当文字，一个字都不丢。
    let done = ok(
        &mut s,
        "import.markdown",
        json!({"text": "---\ntags: x\n---\n# 一\n# 二\n"}),
    );
    let index = done["sheetIndex"].as_u64().unwrap() as usize;
    let root = s.doc().sheets()[index].root;
    let notes = s.doc().topic(root).unwrap().extra["notes"].to_string();
    assert!(notes.contains("tags: x"));
}
