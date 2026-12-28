//! 每一层的预设样式，和只管一个分支的变样式规则。
use super::*;
use serde_json::json;

fn look(s: &Session, id: &str) -> mm_layout::TopicStyle {
    let styles = mm_layout::resolve(s.doc(), 0).unwrap();
    styles.topic(s.doc().find(id).unwrap()).unwrap().clone()
}

fn fill(s: &Session, id: &str) -> Option<String> {
    look(s, id).fill.map(|c| c.to_hex())
}

#[test]
fn a_level_preset_reaches_new_topics_but_not_ones_with_their_own_style() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    let (b, own) = (add(&mut s, &a, "乙"), add(&mut s, &a, "丙"));
    let deep = add(&mut s, &b, "丁");
    let before = fill(&s, &deep);
    assert!(run(&mut s, "style.level", json!({"topic": b})).is_err());
    let set = |s: &mut Session, id: &str, color: &str| {
        ok(
            s,
            "style.shape",
            json!({"topic": id, "value": "roundedRect"}),
        );
        ok(s, "style.fillColor", json!({"topic": id, "value": color}));
    };
    set(&mut s, &b, "#112233");
    set(&mut s, &own, "#445566");
    ok(&mut s, "style.level", json!({"topic": b}));
    let new = add(&mut s, &a, "后来加的");
    assert_eq!(fill(&s, &new).as_deref(), Some("#112233"));
    assert_eq!(fill(&s, &own).as_deref(), Some("#445566"));
    assert_eq!(fill(&s, &deep), before);
    ok(&mut s, "style.level", json!({"topic": b, "deeper": true}));
    assert_eq!(fill(&s, &deep).as_deref(), Some("#112233"));
    ok(&mut s, "edit.undo", json!({}));
    assert_eq!(fill(&s, &deep), before);
    ok(&mut s, "style.level", json!({"topic": new, "clear": true}));
    assert_ne!(fill(&s, &new).as_deref(), Some("#112233"));
    let key = s.doc().find(&r).unwrap();
    let extra = &s.doc().sheets()[s.doc().sheet_of(key).unwrap()].extra;
    assert!(mm_layout::numbers::extension(extra, "ramo.levels").is_none());
}

#[test]
fn a_rule_can_cover_one_branch_only() {
    let mut s = Session::blank();
    let r = root(&mut s, 0);
    let (a, b) = (add(&mut s, &r, "风险甲"), add(&mut s, &r, "风险乙"));
    let under = add(&mut s, &a, "风险丙");
    let plain = add(&mut s, &a, "没事");
    let rule = json!({"when": "titleContains", "value": "风险", "fill": "#FF0000", "within": a});
    ok(&mut s, "rules.add", rule);
    let red = |s: &Session, id: &str| fill(s, id).as_deref() == Some("#FF0000");
    assert!(red(&s, &a) && red(&s, &under));
    assert!(!red(&s, &b) && !red(&s, &plain));
    // 移进这个分支就归它管，移出去就不管。
    ok(&mut s, "topic.move", json!({"topic": b, "parent": a}));
    assert!(red(&s, &b));
    ok(&mut s, "topic.move", json!({"topic": b, "parent": r}));
    assert!(!red(&s, &b));
    ok(&mut s, "topic.delete", json!({"topic": a}));
    assert!(!red(&s, &b));
}
