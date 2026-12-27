//! 表格导入：CSV 和 Excel 的读法，各列怎样变成主题（M优4 M优5 M缺8 S优1）。

use mm_import::{Cell, FieldValue, ImportError, Outline, Plan, Table, csv, table_outline, xlsx};

const DAY: i64 = 86_400_000;

fn tree(outline: &Outline) -> String {
    let line = |n: &mm_import::Node| format!("{}{}", "  ".repeat(n.depth), n.title);
    outline
        .nodes
        .iter()
        .map(line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn outline(text: &str) -> Outline {
    let table = csv(text.as_bytes()).unwrap();
    table_outline(&table, &Plan::guess(&table, None), "表").unwrap()
}

/// 用几个部件拼出一份 Excel。
fn book(sheet: &str, styles: &str) -> Result<Table, ImportError> {
    let workbook =
        "<workbook xmlns:r='r'><sheets><sheet name='Sheet1' r:id='a'/></sheets></workbook>";
    let rels = "<Relationships><Relationship Id='a' Target='worksheets/s.xml'/></Relationships>";
    let read = |name: &str| {
        Ok(match name {
            "xl/workbook.xml" => Some(workbook.into()),
            "xl/_rels/workbook.xml.rels" => Some(rels.into()),
            "xl/worksheets/s.xml" => Some(sheet.into()),
            "xl/styles.xml" => Some(styles.into()),
            _ => None,
        })
    };
    xlsx(&read, 0).map(|(table, _)| table)
}

#[test]
fn columns_become_people_labels_dates_and_fields() {
    let o = outline(
        "任务,负责人,标签,开始,截止,完成度,优先级,状态,单价,网址\n\
         设计,\"张三、李四[50%]\",\"#急,外包\",2026/12/1,2026年12月3日,50%,高,进行中,12.5,https://e.com\n\
         开发,王五,,2026-12-09,2026-12-01,很快,P2,已完成,面议,\n",
    );
    assert_eq!(tree(&o), "表\n  设计\n  开发");
    let (a, b) = (&o.nodes[1], &o.nodes[2]);
    let task = a.task.as_ref().unwrap();
    assert_eq!(task.assignees, ["张三", "李四"]);
    assert_eq!(a.labels, ["急", "外包"]);
    assert_eq!(
        (task.start, task.due),
        (Some(20_788 * DAY), Some(20_790 * DAY))
    );
    assert_eq!((task.progress, task.priority), (Some(0.5), Some(1)));
    assert_eq!(a.todo, Some(false));
    assert_eq!(a.link.as_deref(), Some("https://e.com"));
    let text = |s: &str| FieldValue::Text(s.into());
    assert_eq!(
        a.fields,
        [
            ("状态".into(), text("进行中")),
            ("单价".into(), FieldValue::Number(12.5))
        ]
    );
    // 认不出的值、早于开始的截止都不猜，也不丢。
    assert_eq!(b.task.as_ref().unwrap().due, None);
    assert_eq!(
        b.fields,
        [
            ("截止".into(), text("2026-12-01")),
            ("完成度".into(), text("很快")),
            ("单价".into(), text("面议")),
        ]
    );
}

#[test]
fn hierarchy_comes_from_levels_depth_parent_or_position() {
    let levels = "一级,二级,三级,备注\n甲,乙,丙,记\n,,丁,\n甲,戊,,\n";
    assert_eq!(tree(&outline(levels)), "甲\n  乙\n    丙\n    丁\n  戊");
    let depth = "大纲级别,任务名称\n1,甲\n2,乙\n3,丙\n2,丁\n";
    assert_eq!(tree(&outline(depth)), "甲\n  乙\n    丙\n  丁");
    // 上级写在后面也找得到；互为上级的不丢、不死循环。
    let parent = "名称,上级\n丙,乙\n乙,甲\n甲,\n子,丑\n丑,子\n";
    assert_eq!(
        tree(&outline(parent)),
        "表\n  甲\n    乙\n      丙\n  子\n    丑"
    );
    assert_eq!(
        tree(&outline("甲,,\n,乙,\n,,丙\n,丁,\n")),
        "甲\n  乙\n    丙\n  丁"
    );
    // 千枝自己导出的 Excel 没有列名，导回来层级和备注都在。
    let own = outline("0,根,\n1,甲,\"记\n二\"\n2,乙,\n1,丙,\n");
    assert_eq!(tree(&own), "根\n  甲\n    乙\n  丙");
    assert_eq!(own.nodes[1].note.as_deref(), Some("记\n二"));
}

#[test]
fn csv_quotes_separators_and_ids_are_read_as_written() {
    let table =
        csv("\u{feff}名称;编号;手机\r\n\"甲;\"\"乙\"\"\n丙\";007;13800138000\r\n".as_bytes());
    let table = table.unwrap();
    let text = |s: &str| Cell::Text(s.into());
    assert_eq!(
        table.rows[1],
        [text("甲;\"乙\"\n丙"), text("007"), text("13800138000")]
    );
    let o = table_outline(&table, &Plan::guess(&table, None), "表").unwrap();
    let kept = FieldValue::Text("007".into());
    assert_eq!(
        o.nodes[0].fields[0],
        ("编号".into(), kept),
        "前面的零不能丢"
    );
    // 日和月分不清时不猜。
    let day = |rows: &str| outline(&format!("任务,截止\n{rows}")).nodes[1].task.clone();
    assert_eq!(day("甲,03/04/2026\n乙,\n"), None);
    let due = day("甲,03/04/2026\n乙,25/04/2026\n").unwrap().due;
    assert_eq!(due, Some(20_546 * DAY), "同一列有 25，说明日在前");
}

#[test]
fn excel_dates_follow_the_cell_format() {
    let styles = "<styleSheet><numFmts>\
        <numFmt numFmtId='164' formatCode='mmm'/><numFmt numFmtId='165' formatCode='[$-409]mmmm'/>\
        <numFmt numFmtId='166' formatCode='mm:ss'/><numFmt numFmtId='167' formatCode='[h]:mm'/>\
        <numFmt numFmtId='168' formatCode='0.0\"m\"'/><numFmt numFmtId='169' formatCode='[Red]0.0'/>\
        </numFmts><cellXfs><xf numFmtId='0'/><xf numFmtId='14'/><xf numFmtId='164'/>\
        <xf numFmtId='165'/><xf numFmtId='166'/><xf numFmtId='167'/><xf numFmtId='168'/>\
        <xf numFmtId='169'/></cellXfs></styleSheet>";
    let cells: String = [
        (1, "46000"),
        (2, "46000"),
        (3, "46000"),
        (4, "0.5"),
        (5, "1.0625"),
        (6, "46000"),
        (7, "2"),
    ]
    .iter()
    .map(|(s, v)| format!("<c s='{s}'><v>{v}</v></c>"))
    .collect();
    let sheet = format!("<worksheet><sheetData><row>{cells}</row></sheetData></worksheet>");
    let table = book(&sheet, styles).unwrap();
    let date = Cell::Date("2025-12-09".into());
    assert_eq!(
        table.rows[0][..3],
        [date.clone(), date.clone(), date],
        "只有月份的格式也是日期"
    );
    let text = |s: &str| Cell::Text(s.into());
    assert_eq!(table.rows[0][3..5], [text("12:00"), text("25:30")]);
    assert_eq!(
        table.rows[0][5..],
        [Cell::Number(46000.0), Cell::Number(2.0)]
    );
}

/// 十万行、每行只有最右一格有字：补齐空格子会占几百 MB，要在补之前就拒绝。
#[test]
fn a_small_file_cannot_blow_up_into_millions_of_cells() {
    let row = "<row><c r='IV1'><v>1</v></c></row>";
    let sheet = format!(
        "<worksheet><sheetData>{}</sheetData></worksheet>",
        row.repeat(50_000)
    );
    let too_many = |r: Result<Table, ImportError>| {
        assert!(matches!(r, Err(ImportError::TooManyCells { .. })), "{r:?}");
    };
    too_many(book(&sheet, "<styleSheet/>"));
    let line = format!("{}1\n", ",".repeat(255));
    too_many(csv(line.repeat(50_000).as_bytes()));
    // 合并单元格往下补的也算。
    let rows = "<row><c r='A1'><v>1</v></c></row>".repeat(90_000);
    let merges = "<mergeCell ref='IV1:IV90000'/>";
    let first = "<row><c r='IV1'><v>1</v></c></row>";
    too_many(book(
        &format!(
            "<worksheet><sheetData>{first}{rows}</sheetData><mergeCells>{merges}</mergeCells></worksheet>"
        ),
        "<styleSheet/>",
    ));
}

/// 按名字取属性时不分大小写、只认第一个：同名的列要改名，不然后面的值看不到也用不了。
#[test]
fn columns_with_the_same_name_get_numbers() {
    let text = "标题,金额, 金额 ,金额 2,Cost,cost,,b\n甲,1,2,3,4,5,6,7\n乙,1,2,3,4,5,6,7\n";
    let table = csv(text.as_bytes()).unwrap();
    let plan = Plan::guess(&table, None);
    let names: Vec<&str> = plan.columns.iter().map(|c| c.0.as_str()).collect();
    let want = [
        "标题", "金额", "金额 3", "金额 2", "Cost", "cost 2", "G", "b",
    ];
    assert_eq!(names, want);
    let o = table_outline(&table, &plan, "表").unwrap();
    assert_eq!(o.nodes[1].fields.len(), 7);
    // 没有列名的 B 列不和真叫 b 的列撞上。
    let table = csv("标题,,b,\n甲,1,2,3\n".as_bytes()).unwrap();
    let plan = Plan::guess(&table, Some(true));
    let names: Vec<&str> = plan.columns.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["标题", "B 2", "b", "D"]);
}
