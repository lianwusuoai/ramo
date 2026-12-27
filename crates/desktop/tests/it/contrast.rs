//! 画布和导出图上「软件自己挑颜色」的文字在各种底色上都要看得清。
//!
//! 不按代码里的取色规则推，而是照画面算：按绘制顺序把文字底下的色块叠起来，
//! 得到文字真正压着的颜色，再算 WCAG 对比度。画布取 egui 的绘制指令，导出取 SVG。

use super::*;
use mm_layout::Color;
use serde_json::{Value, json};
use std::collections::BTreeMap;

mod seen;
use seen::{in_svg, on_canvas};

fn run(h: &mut Harness<'_, App>, id: &str, args: Value) -> Value {
    h.state_mut()
        .run_for_agent(id, args.as_object().unwrap())
        .unwrap()
}

fn id_of(made: &Value) -> String {
    made["id"].as_str().unwrap().to_string()
}

fn add(h: &mut Harness<'_, App>, parent: &str, title: &str) -> String {
    let args = json!({"parent": parent, "title": title});
    id_of(&run(h, "topic.addChild", args))
}

fn paper(h: &mut Harness<'_, App>, value: &str) {
    run(h, "map.background", json!({ "value": value }));
    h.run();
}

/// 各种软件自己配色的文字各来一个，文件里一处文字颜色都不写。
fn decorated() -> Harness<'static, App> {
    let mut h = harness();
    let h_ = &mut h;
    let r = root_id(h_);
    let a = add(h_, &r, "带标签的主分支");
    run(h_, "insert.label", json!({"topic": a, "label": "标签"}));
    let b = add(h_, &r, "任务分支");
    let task = add(h_, &b, "排期任务");
    let day = 86_400_000u64;
    let dates = json!({"topic": task, "start": day * 4, "due": day * 9 - 1});
    run(h_, "insert.task", dates);
    let c = add(h_, &r, "折叠分支");
    for title in ["藏一", "藏二", "藏三"] {
        add(h_, &c, title);
    }
    let pale = json!({"topic": c, "value": "#F4F4F4"});
    run(h_, "style.branchColor", pale);
    run(h_, "topic.setFolded", json!({"topic": c, "folded": true}));
    let rel = id_of(&run(h_, "rel.add", json!({"topic": [a, c]})));
    let title = json!({"relationship": rel, "title": "联系标题"});
    run(h_, "rel.editTitle", title);
    let frame = id_of(&run(h_, "boundary.add", json!({"topic": b})));
    let title = json!({"topic": r, "boundary": frame, "title": "外框标题"});
    run(h_, "boundary.editTitle", title);
    let zone = json!({"title": "专区标题", "x": 700, "y": 700, "width": 200, "height": 100,
        "autoFitContent": false});
    run(h_, "zone.create", zone);
    h.run();
    h
}

/// 矩阵的列表头没有对应主题，颜色也是软件给的。
fn matrix() -> Harness<'static, App> {
    let mut h = harness();
    let r = root_id(&h);
    for title in ["甲", "乙"] {
        let b = add(&mut h, &r, title);
        for (n, label) in [("一", "计划"), ("二", "实际")] {
            let c = add(&mut h, &b, &format!("{title}{n}"));
            run(&mut h, "insert.label", json!({"topic": c, "label": label}));
        }
    }
    let shape = json!({"topic": r, "structure": "spreadsheet"});
    run(&mut h, "structure.set", shape);
    h.run();
    h
}

/// 深色、中间调、鲜艳色。浅色的外观另有测试守着。
const TINTED: [&str; 18] = [
    "#000000", "#1E1E1E", "#0B3D2E", "#3C4A5A", "#50A3B4", "#808080", "#777777", "#A9A9A9",
    "#C0392B", "#E67E22", "#D4A80F", "#2E8B57", "#2670B8", "#7D4CB0", "#FF0000", "#00FF00",
    "#FFFF00", "#FF00FF",
];

const DECORATIONS: [&str; 6] = ["标签", "3", "专区标题", "外框标题", "联系标题", "排期任务"];

/// 对比度不够的，和画布、导出颜色不一样的，逐条列出来。
fn faults(h: &mut Harness<'_, App>, value: &str, wanted: &[&str]) -> Vec<String> {
    paper(h, value);
    let (screen, svg) = (on_canvas(h), in_svg(h));
    for text in wanted {
        assert!(screen.contains_key(*text), "画布上应有 {text}：{screen:?}");
        assert!(svg.contains_key(*text), "导出里应有 {text}：{svg:?}");
    }
    let mut bad = Vec::new();
    for (place, texts) in [("画布", &screen), ("导出", &svg)] {
        for (text, seen) in texts.iter().filter(|(_, s)| s.ratio() < 4.5) {
            bad.push(format!("{value} {place} {text} {:.2}", seen.ratio()));
        }
    }
    for (text, seen) in &screen {
        if svg.get(text).is_some_and(|other| other.ink != seen.ink) {
            bad.push(format!("{value} {text} 画布与导出颜色不同"));
        }
    }
    bad
}

#[test]
fn text_colored_by_the_app_reads_on_any_tinted_canvas() {
    let mut bad = Vec::new();
    let (mut map, mut table) = (decorated(), matrix());
    for value in TINTED {
        bad.extend(faults(&mut map, value, &DECORATIONS));
        bad.extend(faults(&mut table, value, &["计划", "实际", "甲一"]));
    }
    assert!(bad.is_empty(), "{} 处：\n{}", bad.len(), bad.join("\n"));
}
