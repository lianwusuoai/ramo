use super::*;

fn zip_names(bytes: &[u8]) -> String {
    // zip 的本地文件头里文件名不压缩，直接找即可。
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn export_word_writes_a_docx_package() {
    let dir = TempDir::new("word-export");
    let path = dir.path("out.docx");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.word", json!({"path": path}));
    assert_eq!(v["topics"], 8);
    assert_eq!(v["skippedTopics"], 0);
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "是 zip 包");
    let names = zip_names(&bytes);
    assert!(names.contains("word/document.xml"));
    assert!(names.contains("[Content_Types].xml"));

    assert!(
        run(&mut s, "export.word", json!({"path": path})).is_err(),
        "不悄悄覆盖"
    );
    ok(
        &mut s,
        "export.word",
        json!({"path": path, "overwrite": true}),
    );
    assert!(run(&mut s, "export.word", json!({"path": dir.path("x.txt")})).is_err());
}

#[test]
fn export_excel_writes_an_xlsx_package() {
    let dir = TempDir::new("excel-export");
    let path = dir.path("out.xlsx");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.excel", json!({"path": path}));
    assert_eq!(v["topics"], 8);
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "是 zip 包");
    let names = zip_names(&bytes);
    assert!(names.contains("xl/workbook.xml"));
    assert!(names.contains("xl/worksheets/sheet1.xml"));
    assert!(run(&mut s, "export.excel", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.excel",
        json!({"path": path, "overwrite": true}),
    );
    assert!(run(&mut s, "export.excel", json!({"path": dir.path("x.docx")})).is_err());
}

#[test]
fn export_powerpoint_writes_a_pptx_package() {
    let dir = TempDir::new("ppt-export");
    let path = dir.path("out.pptx");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.powerpoint", json!({"path": path}));
    assert_eq!(v["topics"], 8);
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "是 zip 包");
    let names = zip_names(&bytes);
    assert!(names.contains("ppt/presentation.xml"));
    assert!(names.contains("ppt/slides/slide1.xml"));
    assert!(names.contains("ppt/slides/slide8.xml"));
    assert!(run(&mut s, "export.powerpoint", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.powerpoint",
        json!({"path": path, "overwrite": true}),
    );
    assert!(
        run(
            &mut s,
            "export.powerpoint",
            json!({"path": dir.path("x.ppt")})
        )
        .is_err()
    );
}

#[test]
fn export_textbundle_writes_directory_and_textpack() {
    let dir = TempDir::new("textbundle-export");
    let bundle = dir.path("out.textbundle");
    let mut s = launch_plan();
    let v = ok(&mut s, "export.textBundle", json!({"path": bundle}));
    assert_eq!(v["topics"], 8);
    let info = std::fs::read_to_string(format!("{bundle}/info.json")).unwrap();
    assert!(info.contains("net.daringfireball.markdown"));
    let text = std::fs::read_to_string(format!("{bundle}/text.md")).unwrap();
    assert!(text.contains("发布会"));
    assert!(run(&mut s, "export.textBundle", json!({"path": bundle})).is_err());
    ok(
        &mut s,
        "export.textBundle",
        json!({"path": bundle, "overwrite": true}),
    );

    let pack = dir.path("out.textpack");
    ok(&mut s, "export.textBundle", json!({"path": pack}));
    let bytes = std::fs::read(&pack).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"));
    let names = zip_names(&bytes);
    assert!(names.contains("text.md") && names.contains("info.json"));
    assert!(
        run(
            &mut s,
            "export.textBundle",
            json!({"path": dir.path("x.md")})
        )
        .is_err()
    );
}

#[test]
fn export_task_excel_counts_only_valid_tasks() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
            {"id":"a","title":"任务甲","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"todo","progress":0.5,"priority":3,"start":1735689600000,"due":1735862400000,"duration":86400000,"assignees":["张三"]}}]},
            {"id":"b","title":"任务乙","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"done"}}]},
            {"id":"c","title":"不是任务","extensions":[{"provider":"org.xmind.ui.task","content":{}}]}
        ]}}"#,
    );
    let dir = TempDir::new("task-excel");
    let path = dir.path("tasks.xlsx");
    let v = ok(&mut s, "export.taskExcel", json!({"path": path}));
    assert_eq!(v["tasks"], 2, "没有 status/progress 的不算有效任务");
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"));
    assert!(zip_names(&bytes).contains("xl/worksheets/sheet1.xml"));
    assert!(run(&mut s, "export.taskExcel", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.taskExcel",
        json!({"path": path, "overwrite": true}),
    );
}

#[test]
fn export_task_calendar_writes_valid_ics_for_tasks() {
    let mut s = from_root(
        r#"{"id":"r","title":"根","children":{"attached":[
            {"id":"a","title":"任务甲,含逗号","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"todo","progress":0.5,"start":1735689600000,"due":1735862400000,"assignees":["张三"]}}]},
            {"id":"b","title":"任务乙","extensions":[{"provider":"org.xmind.ui.task","content":{"status":"done"}}]},
            {"id":"c","title":"不是任务","extensions":[{"provider":"org.xmind.ui.task","content":{}}]}
        ]}}"#,
    );
    let dir = TempDir::new("task-ics");
    let path = dir.path("tasks.ics");
    let v = ok(&mut s, "export.taskCalendar", json!({"path": path}));
    assert_eq!(v["tasks"], 2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("BEGIN:VCALENDAR\r\n"));
    assert!(text.ends_with("END:VCALENDAR\r\n"));
    assert_eq!(text.matches("BEGIN:VTODO\r\n").count(), 2);
    assert!(text.contains("SUMMARY:任务甲\\,含逗号\r\n"));
    assert!(text.contains("DTSTART;VALUE=DATE:20250101\r\n"));
    assert!(text.contains("DUE;VALUE=DATE:20250103\r\n"));
    assert!(text.contains("PERCENT-COMPLETE:50\r\n"));
    assert!(text.contains("STATUS:COMPLETED\r\n"));
    assert!(run(&mut s, "export.taskCalendar", json!({"path": path})).is_err());
    ok(
        &mut s,
        "export.taskCalendar",
        json!({"path": path, "overwrite": true}),
    );
    assert!(
        run(
            &mut s,
            "export.taskCalendar",
            json!({"path": dir.path("x.txt")})
        )
        .is_err()
    );
}

/// 标题里混进 XML 不收的字符（多半是从别处粘贴来的）时，每种格式都要照样导得出、打得开。
#[test]
fn characters_xml_forbids_do_not_break_any_export() {
    let dir = TempDir::new("odd-chars");
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "前\u{fffe}\u{ffff}\u{1}后");
    ok(&mut s, "insert.task", json!({"topic": a, "progress": 10}));
    for (id, name) in [
        ("file.export.svg", "a.svg"),
        ("export.png", "a.png"),
        ("export.pdf", "a.pdf"),
        ("export.word", "a.docx"),
        ("export.excel", "a.xlsx"),
        ("export.powerpoint", "a.pptx"),
        ("export.taskExcel", "b.xlsx"),
        ("export.webPage", "a.html"),
    ] {
        let path = dir.path(name);
        ok(&mut s, id, json!({"path": path}));
        let bytes = std::fs::read(&path).unwrap();
        let texts: Vec<Vec<u8>> = if bytes.starts_with(b"PK") {
            let zip = mm_format_xmind::salvage_zip_entries(&bytes).unwrap();
            zip.entries.into_values().collect()
        } else {
            vec![bytes]
        };
        for text in texts {
            if let Ok(text) = std::str::from_utf8(&text) {
                assert!(!text.contains(['\u{fffe}', '\u{ffff}', '\u{1}']), "{name}");
            }
        }
    }
}

/// 日历文件按标准写：每行不超过 75 字节、折行不切断文字、每条都有生成时刻；说明跟着界面语言。
#[test]
fn task_calendar_folds_long_lines_and_speaks_the_users_language() {
    let dir = TempDir::new("ics-lines");
    let mut s = Session::blank();
    ok(&mut s, "pref.language", json!({"language": "en"}));
    let r = root(&mut s, 0);
    let title = "很长的任务名😀".repeat(20);
    let a = add(&mut s, &r, &title);
    ok(
        &mut s,
        "insert.task",
        json!({"topic": a, "progress": 10, "assignees": ["Ann"]}),
    );
    let path = dir.path("t.ics");
    ok(&mut s, "export.taskCalendar", json!({"path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.split("\r\n").all(|line| line.len() <= 75), "{text}");
    let whole = text.replace("\r\n ", "");
    assert!(whole.contains(&format!("SUMMARY:{title}\r\n")));
    assert!(whole.contains("Assignees: Ann"), "{whole}");
    assert!(whole.contains("\r\nDTSTAMP:2"));
}

fn first_child(s: &Session) -> String {
    let doc = s.doc();
    let root = doc.topic(doc.sheets()[0].root).unwrap();
    doc.topic(root.children()[0]).unwrap().id.to_string()
}

/// 覆盖 TextBundle 要换掉整个文件夹，换错了就是删用户的东西。
#[test]
fn overwriting_a_textbundle_never_deletes_an_ordinary_folder() {
    let dir = TempDir::new("textbundle-folder");
    let mut s = launch_plan();
    let topic = first_child(&s);
    for name in ["照片", "照片.textbundle"] {
        let folder = dir.path(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(format!("{folder}/珍贵.jpg"), b"photo").unwrap();
        for (command, args) in [
            (
                "export.branch",
                json!({"topic": topic, "format": "textbundle", "path": folder, "overwrite": true}),
            ),
            (
                "export.textBundle",
                json!({"path": folder, "overwrite": true}),
            ),
        ] {
            assert!(run(&mut s, command, args).is_err(), "{command} {name}");
            assert_eq!(
                std::fs::read(format!("{folder}/珍贵.jpg")).unwrap(),
                b"photo",
                "{command} 动了普通文件夹"
            );
        }
    }
}

#[test]
fn a_branch_textbundle_has_one_title_and_keeps_its_files() {
    let dir = TempDir::new("textbundle-branch");
    let mut s = launch_plan();
    let topic = first_child(&s);
    let file = dir.path("附件.txt");
    std::fs::write(&file, b"attached").unwrap();
    ok(
        &mut s,
        "insert.attachment",
        json!({"topic": topic, "path": file}),
    );
    for name in ["b.textbundle", "b.textbundle", "b.textpack"] {
        let path = dir.path(name);
        let v = ok(
            &mut s,
            "export.branch",
            json!({"topic": topic, "path": path, "overwrite": true}),
        );
        assert_eq!(v["assetsCount"], 1, "{name}");
    }
    let bundle = dir.path("b.textbundle");
    let text = std::fs::read_to_string(format!("{bundle}/text.md")).unwrap();
    let headings = text.lines().filter(|l| l.starts_with("# ")).count();
    assert_eq!(headings, 1, "{text}");
    assert_eq!(
        std::fs::read_dir(format!("{bundle}/assets"))
            .unwrap()
            .count(),
        1
    );
}
