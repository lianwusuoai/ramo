//! 表格导入命令（M优4 M优5 M缺8 S优1）：各列落到文件里的字段、预览、撤销、压缩炸弹。

use super::*;

fn part(name: &str, text: &str) -> (String, Vec<u8>) {
    (name.into(), text.as_bytes().to_vec())
}

/// 两张工作表的 Excel 文件。
fn workbook(path: &str, second: &str) {
    let sheet =
        |rows: &str| format!("<worksheet xmlns:r='r'><sheetData>{rows}</sheetData></worksheet>");
    let entries = [
        part(
            "xl/workbook.xml",
            "<workbook xmlns:r='r'><sheets><sheet name='说明' r:id='a'/><sheet name='计划' r:id='b'/></sheets></workbook>",
        ),
        part(
            "xl/_rels/workbook.xml.rels",
            "<Relationships><Relationship Id='a' Target='worksheets/1.xml'/><Relationship Id='b' Target='/xl/worksheets/2.xml'/></Relationships>",
        ),
        part(
            "xl/styles.xml",
            "<styleSheet><cellXfs><xf numFmtId='0'/><xf numFmtId='14'/></cellXfs></styleSheet>",
        ),
        part(
            "xl/sharedStrings.xml",
            "<sst><si><t>任务</t></si><si><r><t>张</t></r><r><t>三</t></r><rPh><t>zhang</t></rPh></si></sst>",
        ),
        part(
            "xl/worksheets/1.xml",
            &sheet("<row><c t='inlineStr'><is><t>看第二张</t></is></c></row>"),
        ),
        part("xl/worksheets/2.xml", &sheet(second)),
    ];
    std::fs::write(
        path,
        mm_format_xmind::pack_entries(&entries.into()).unwrap(),
    )
    .unwrap();
}

const PLAN: &str = "<row><c t='s'><v>0</v></c><c t='str'><v>负责人</v></c><c t='str'><v>开始</v></c><c t='str'><v>预算</v></c></row>\
    <row><c t='str'><v>设计</v></c><c t='s'><v>1</v></c><c s='1'><v>46357</v></c><c><v>1200</v></c></row>\
    <row><c t='str'><v>开发</v></c></row>";

#[test]
fn an_excel_sheet_becomes_tasks_with_people_dates_and_fields() {
    let dir = TempDir::new("excel-in");
    let path = dir.path("计划.xlsx");
    workbook(&path, PLAN);
    let mut s = Session::blank_seeded(3);
    let args = json!({ "path": path, "worksheet": "计划" });
    let done = ok(&mut s, "import.excel", args);
    assert_eq!(done["worksheets"], json!(["说明", "计划"]));
    assert_eq!(tree(&mut s, 1), "计划\n  设计\n  开发");
    let design = id(&mut s, "设计");
    let start = 20_788i64 * 86_400_000;
    assert_eq!(
        field(&s, &design, "extensions").unwrap(),
        json!([
            { "provider": "org.xmind.ui.task", "content": {
                "status": "todo", "progress": 0.0, "start": start, "due": start + 86_400_000,
                "duration": 86_400_000, "assignees": ["张三"] } },
            { "provider": "ramo.fields", "content": { "list": [{ "name": "预算", "value": 1200 }] } },
        ])
    );
    let plain = id(&mut s, "开发");
    assert!(field(&s, &plain, "extensions").is_none(), "空格子不留东西");
    let out = dir.path("out.xmind");
    ok(&mut s, "file.saveAs", json!({ "path": out }));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc().sheets().len(), 1);
}

#[test]
fn columns_can_be_previewed_and_reassigned() {
    let mut s = Session::blank_seeded(3);
    let text = "部门,姓名,城市\n研发,甲,北京\n研发,乙,上海\n市场,丙,北京\n";
    let seen = ok(
        &mut s,
        "import.csv",
        json!({ "text": text, "header": true, "preview": true }),
    );
    assert_eq!(s.doc().sheets().len(), 1, "预览不改文档");
    assert_eq!(
        seen["columns"][0],
        json!({ "name": "部门", "as": "title", "sample": ["研发", "研发", "市场"] })
    );
    let columns = json!({ "部门": "level", "2": "title", "城市": "label" });
    ok(
        &mut s,
        "import.csv",
        json!({ "text": text, "header": true, "columns": columns, "title": "人员" }),
    );
    assert_eq!(
        tree(&mut s, 1),
        "表格\n  研发\n    甲\n    乙\n  市场\n    丙"
    );
    let who = id(&mut s, "乙");
    assert_eq!(field(&s, &who, "labels").unwrap(), json!(["上海"]));
    for bad in [
        json!({ "没有": "title" }),
        json!({ "部门": "乱写" }),
        json!([1]),
    ] {
        let args = json!({ "text": text, "columns": bad });
        assert!(run(&mut s, "import.csv", args).is_err());
    }
}

/// 解压后有几百 MB 的部件要在解完之前就拒绝。
#[test]
fn a_zip_bomb_worksheet_is_refused() {
    let dir = TempDir::new("excel-bomb");
    let path = dir.path("bomb.xlsx");
    workbook(&path, &" ".repeat(65 << 20));
    assert!(std::fs::metadata(&path).unwrap().len() < 1 << 20);
    let mut s = Session::blank_seeded(3);
    let args = json!({ "path": path, "worksheet": 2 });
    let error = run(&mut s, "import.excel", args).unwrap_err().to_string();
    assert!(error.contains("sheet") || error.contains("上限"), "{error}");
    assert!(run(&mut s, "import.excel", json!({ "path": "旧.xls" })).is_err());
}
