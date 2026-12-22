//! 带概要、外框、标注和自由主题时的增删移。

use super::*;
use mm_model::Extra;
use serde_json::{Value, json};
use std::collections::HashSet;

/// root ─ p ─ a b c d（概要 s 盖住 b–c，外框盖住 b–c，另有 master 外框，b 有标注 n）
///      ─ q ─ x
///      ┄ 自由主题 f
struct Map {
    doc: Document,
    root: TopicKey,
    p: TopicKey,
    q: TopicKey,
    kids: [TopicKey; 4],
    s: TopicKey,
    s1: TopicKey,
    n: TopicKey,
    f: TopicKey,
}

fn map() -> Map {
    let mut doc = Document::new();
    let root = topic(&mut doc, "root");
    let mut extra = Extra::new();
    extra.insert("before".into(), json!(1));
    extra.insert(
        "boundaries".into(),
        json!([
            {"id": "box", "range": "(1,2)", "rangeStart": 1, "rangeEnd": 2, "title": "框"},
            {"id": "whole", "range": "master"},
        ]),
    );
    extra.insert("between".into(), json!(2));
    extra.insert(
        "summaries".into(),
        json!([{"id": "sum", "range": "(1,2)", "topicId": "s"}]),
    );
    extra.insert("after".into(), json!(3));
    let mut parent = Topic::new("p", None);
    parent.extra = extra;
    let p = doc.alloc(parent).unwrap();
    let q = topic(&mut doc, "q");
    let x = topic(&mut doc, "x");
    let kids = ["a", "b", "c", "d"].map(|id| topic(&mut doc, id));
    let [s, s1, n, f] = ["s", "s1", "n", "f"].map(|id| topic(&mut doc, id));
    doc.link(root, Slot::Attached, p).unwrap();
    doc.link(root, Slot::Attached, q).unwrap();
    doc.link(q, Slot::Attached, x).unwrap();
    for k in kids {
        doc.link(p, Slot::Attached, k).unwrap();
    }
    doc.link(p, Slot::Aux("summary".into()), s).unwrap();
    doc.link(s, Slot::Attached, s1).unwrap();
    doc.link(kids[1], Slot::Aux("callout".into()), n).unwrap();
    doc.link(root, Slot::Aux("detached".into()), f).unwrap();
    doc.push_sheet(Sheet {
        id: "sheet".into(),
        title: None,
        root,
        extra: Default::default(),
    })
    .unwrap();
    doc.check().unwrap();
    Map {
        doc,
        root,
        p,
        q,
        kids,
        s,
        s1,
        n,
        f,
    }
}

/// 概要和第一个外框的范围；没有就是 `None`。
fn ranges(doc: &Document, key: TopicKey) -> (Option<String>, Option<String>) {
    let read = |field: &str| {
        let entry = doc.topic(key)?.extra.get(field)?.as_array()?.first()?;
        Some(entry.get("range")?.as_str()?.to_string())
    };
    (read("summaries"), read("boundaries"))
}

fn both(range: &str) -> (Option<String>, Option<String>) {
    (Some(range.into()), Some(range.into()))
}

fn undoes(mut doc: Document, op: Op) -> Document {
    let before = doc.clone();
    let undo = doc.apply(op).unwrap();
    doc.check().unwrap();
    let after = doc.clone();
    let redo = doc.apply(undo).unwrap();
    doc.check().unwrap();
    assert!(doc.content_eq(&before), "撤销没有逐字还原");
    let keys = |d: &Document| -> Vec<Vec<String>> {
        d.walk(d.sheets()[0].root)
            .map(|k| d.topic(k).unwrap().extra.keys().cloned().collect())
            .collect()
    };
    assert_eq!(keys(&doc), keys(&before), "撤销后字段顺序变了");
    doc.apply(redo).unwrap();
    assert!(doc.content_eq(&after), "重做结果不同");
    after
}

fn add(m: &Map, index: usize) -> Document {
    let mut doc = m.doc.clone();
    let new = doc.create(Topic::new("new", None)).unwrap();
    undoes(
        doc,
        Op::Attach {
            topic: new,
            parent: m.p,
            index,
        },
    )
}

#[test]
fn inserting_moves_or_grows_the_ranges() {
    let m = map();
    for (index, expected) in [
        (0, "(2,3)"),
        (1, "(2,3)"),
        (2, "(1,3)"),
        (3, "(1,2)"),
        (4, "(1,2)"),
    ] {
        assert_eq!(ranges(&add(&m, index), m.p), both(expected), "插到 {index}");
    }
    let doc = add(&m, 2);
    let list = &doc.topic(m.p).unwrap().extra["boundaries"];
    assert_eq!(list[0]["rangeStart"], 1, "两套写法一起改");
    assert_eq!(list[0]["rangeEnd"], 3);
    assert_eq!(list[1]["range"], "master");
}

#[test]
fn deleting_shrinks_the_ranges_and_an_emptied_summary_goes_with_the_last_topic() {
    let m = map();
    let [a, b, c, d] = m.kids;
    let del = |doc: Document, topic| undoes(doc, Op::Detach { topic });
    assert_eq!(ranges(&del(m.doc.clone(), a), m.p), both("(0,1)"));
    assert_eq!(ranges(&del(m.doc.clone(), d), m.p), both("(1,2)"));
    let doc = del(m.doc.clone(), b);
    assert_eq!(ranges(&doc, m.p), both("(1,1)"));

    let removal = doc.removal_of(c).unwrap();
    assert_eq!(removal.roots, [c, m.s]);
    assert_eq!(removal.boundaries, ["box"]);
    let doc = del(doc, c);
    assert_eq!(doc.find("s1"), None, "概要连同它的子主题一起删掉");
    let extra = &doc.topic(m.p).unwrap().extra;
    assert!(extra.get("summaries").is_none());
    assert_eq!(extra["boundaries"].as_array().unwrap().len(), 1);
}

#[test]
fn aux_topics_can_be_deleted_and_a_deleted_summary_takes_its_entry() {
    let m = map();
    let doc = undoes(m.doc.clone(), Op::Detach { topic: m.s });
    assert!(doc.topic(m.p).unwrap().extra.get("summaries").is_none());
    assert_eq!(ranges(&doc, m.p).1.as_deref(), Some("(1,2)"));
    for topic in [m.n, m.f] {
        let doc = undoes(m.doc.clone(), Op::Detach { topic });
        assert!(!doc.is_live(topic));
    }
}

#[test]
fn reordering_keeps_members_inside_their_range() {
    let m = map();
    let [a, b, c, _] = m.kids;
    let go = |topic, index| {
        let doc = undoes(
            m.doc.clone(),
            Op::Move {
                topic,
                parent: m.p,
                index,
            },
        );
        ranges(&doc, m.p)
    };
    assert_eq!(go(b, 2), both("(1,2)"), "范围内对调，范围不变");
    assert_eq!(go(c, 1), both("(1,2)"));
    assert_eq!(go(b, 3), both("(1,1)"), "挪到范围外，范围变小");
    assert_eq!(go(b, 0), both("(2,2)"));
    assert_eq!(go(a, 1), both("(0,2)"), "挪进范围中间，范围变大");
    assert_eq!(go(a, 3), both("(0,1)"));
}

#[test]
fn moving_the_last_covered_topic_away_carries_the_summary_and_boundary() {
    let m = map();
    let [_, b, c, _] = m.kids;
    let away = |topic| Op::Move {
        topic,
        parent: m.q,
        index: 0,
    };
    let doc = undoes(m.doc.clone(), away(b));
    assert_eq!(ranges(&doc, m.p), both("(1,1)"));
    let doc = undoes(doc, away(c));
    assert_eq!(ranges(&doc, m.q), both("(0,0)"));
    assert_eq!(doc.topic(m.s).unwrap().parent(), Some(m.q));
    assert!(doc.is_live(m.s1), "移动不能丢内容");
    let list = &doc.topic(m.p).unwrap().extra["boundaries"];
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], "whole");

    // 跟着走的概要不能搬进它自己下面。
    let mut only = undoes(m.doc.clone(), away(b));
    let before = only.clone();
    let refused = only.apply(Op::Move {
        topic: c,
        parent: m.s1,
        index: 0,
    });
    assert_eq!(refused, Err(ModelError::WouldCycle));
    assert!(only.content_eq(&before));
}

#[test]
fn topics_float_and_floating_topics_join_the_tree() {
    let m = map();
    let [_, b, c, _] = m.kids;
    let doc = undoes(m.doc.clone(), Op::Float { topic: b });
    assert_eq!(doc.topic(b).unwrap().slot(), &Slot::Aux("detached".into()));
    assert_eq!(doc.topic(b).unwrap().parent(), Some(m.root));
    assert_eq!(ranges(&doc, m.p), both("(1,1)"));
    let mut doc = doc;
    assert_eq!(
        doc.apply(Op::Float { topic: c }),
        Err(ModelError::SummaryLeftEmpty("s".into()))
    );
    let doc = undoes(
        m.doc.clone(),
        Op::Move {
            topic: m.f,
            parent: m.p,
            index: 2,
        },
    );
    assert_eq!(doc.topic(m.f).unwrap().slot(), &Slot::Attached);
    assert_eq!(ranges(&doc, m.p), both("(1,3)"));
}

#[test]
fn inserting_a_parent_and_dissolving_keep_ranges_in_place() {
    let m = map();
    let [_, b, c, _] = m.kids;
    let mut doc = m.doc.clone();
    let new = doc.create(Topic::new("new", None)).unwrap();
    let doc = undoes(doc, Op::InsertParent { topic: b, new });
    assert_eq!(ids(&doc, m.p), ["a", "new", "c", "d"]);
    assert_eq!(ids(&doc, new), ["b"]);
    assert_eq!(ranges(&doc, m.p), both("(1,2)"));
    let doc = undoes(doc, Op::Dissolve { topic: new });
    assert!(doc.content_eq(&m.doc));

    let doc = undoes(m.doc.clone(), Op::Dissolve { topic: m.p });
    assert_eq!(ids(&doc, m.root), ["a", "b", "c", "d", "q"]);
    assert_eq!(ranges(&doc, m.root), both("(1,2)"));
    assert_eq!(doc.topic(m.s).unwrap().parent(), Some(m.root));
    let boxes = &doc.topic(m.root).unwrap().extra["boundaries"];
    assert_eq!(boxes.as_array().unwrap().len(), 1, "master 外框随主题消失");
    assert!(doc.is_live(c));
}

/// 每个概要主题恰好对应一条记录，范围都落在子主题之内。
fn check_ranges(doc: &Document) {
    for key in doc.walk(doc.sheets()[0].root) {
        let t = doc.topic(key).unwrap();
        let mut owners = HashSet::new();
        for field in ["summaries", "boundaries"] {
            let Some(list) = t.extra.get(field).and_then(Value::as_array) else {
                continue;
            };
            assert!(!list.is_empty(), "不留空列表");
            for entry in list {
                let text = entry["range"].as_str().unwrap();
                if text != "master" {
                    let (a, b) = text[1..text.len() - 1].split_once(',').unwrap();
                    let (a, b): (usize, usize) = (a.parse().unwrap(), b.parse().unwrap());
                    assert!(a <= b && b < t.children().len(), "{text} 超出子主题数");
                }
                if let Some(id) = entry.get("topicId") {
                    owners.insert(id.as_str().unwrap().to_string());
                }
            }
        }
        let summaries: HashSet<String> = t
            .aux()
            .iter()
            .filter(|g| g.kind == "summary")
            .flat_map(|g| &g.items)
            .map(|&k| doc.topic(k).unwrap().id.clone())
            .collect();
        assert_eq!(owners, summaries);
    }
}

#[test]
fn random_edits_keep_ranges_valid_and_undo_exactly() {
    let mut applied = 0;
    for seed in 1..=60 {
        let m = map();
        let mut doc = m.doc.clone();
        let mut rng = Rng(seed);
        let mut back = Vec::new();
        for i in 0..80 {
            let live: Vec<TopicKey> = doc.walk(m.root).collect();
            let pick = live[rng.below(live.len())];
            let parent = live[rng.below(live.len())];
            let len = doc.topic(parent).unwrap().children().len();
            let index = rng.below(len + 1);
            let op = match rng.below(9) {
                0..=2 => {
                    let topic = doc.create(Topic::new(format!("n{i}"), None)).unwrap();
                    Op::Attach {
                        topic,
                        parent,
                        index,
                    }
                }
                3 => Op::Detach { topic: pick },
                4 => Op::Float { topic: pick },
                5 if len > 0 => {
                    let topic = doc.create(Topic::new(format!("n{i}"), None)).unwrap();
                    let start = rng.below(len);
                    Op::AttachSummary {
                        topic,
                        parent,
                        entry_id: format!("e{i}"),
                        start,
                        end: start + rng.below(len - start),
                    }
                }
                6 => {
                    let new = doc.create(Topic::new(format!("n{i}"), None)).unwrap();
                    Op::InsertParent { topic: pick, new }
                }
                7 => Op::Dissolve { topic: pick },
                _ => Op::Move {
                    topic: pick,
                    parent,
                    index,
                },
            };
            let before = doc.clone();
            match doc.apply(op) {
                Ok(undo) => {
                    applied += 1;
                    back.push(undo);
                    check_ranges(&doc);
                }
                Err(_) => assert!(doc.content_eq(&before), "被拒绝的操作留下了修改"),
            }
            doc.check().unwrap();
        }
        let last = doc.clone();
        let redo: Vec<Op> = back
            .into_iter()
            .rev()
            .map(|op| doc.apply(op).unwrap())
            .collect();
        doc.check().unwrap();
        assert!(doc.content_eq(&m.doc), "种子 {seed} 撤销后不一致");
        for op in redo.into_iter().rev() {
            doc.apply(op).unwrap();
        }
        assert!(doc.content_eq(&last), "种子 {seed} 重做后不一致");
    }
    assert!(applied > 2500, "有效操作太少：{applied}");
}
