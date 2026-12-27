//! 表格导入命令（M优4 M优5 M缺8 S优1）：各列落到文件里的字段、预览、撤销、压缩炸弹。

use super::*;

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
