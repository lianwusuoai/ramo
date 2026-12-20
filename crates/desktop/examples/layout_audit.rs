//! 只读逐画布扫描。每行 JSON 对比桌面字体和导出估算下的遮挡，不记录正文。
use eframe::egui;
use mm_layout::{SheetLayout, TextMeasurer};
use mm_session::Session;
use serde_json::json;
use std::path::PathBuf;
fn audit(l: &SheetLayout, doc: &mm_model::Document, sheet: usize) -> serde_json::Value {
    let detail = std::env::var_os("RAMO_GEOMETRY").is_some();
    let mut pairs = 0;
    let mut branches = 0;
    let mut relations = 0;
    let mut manual = 0;
    let explicit: std::collections::HashSet<_> = doc.sheets()[sheet]
        .extra
        .get("relationships")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter(|rel| {
            ["0", "1"]
                .iter()
                .any(|k| rel["controlPoints"][k].get("x").is_some())
        })
        .filter_map(|rel| rel["id"].as_str())
        .collect();
    let mut labels = 0;
    let mut overflow = 0;
    let mut examples = Vec::new();
    let paths: Vec<_> = l
        .links
        .iter()
        .flat_map(|link| link.shape.flatten())
        .collect();
    for (i, n) in l.nodes.iter().enumerate() {
        let r = n.occupied();
        if detail {
            eprintln!(
                "{} parent={:?} depth={} side={:?} grow={:?} aux={:?} rect={:?} structure={:?}",
                i,
                n.parent,
                n.depth,
                n.side,
                n.grow,
                n.aux,
                r,
                doc.topic(n.topic).and_then(|t| t.structure.as_ref())
            );
        }
        for (j, m) in l.nodes[..i].iter().enumerate() {
            if r.intersects(&m.occupied()) {
                pairs += 1;
                if examples.len() < 5 {
                    examples.push((j, i, &m.aux, &n.aux));
                }
            }
        }
        let inside = |(x, y): (f32, f32)| {
            x > r.x + 1. && x < r.right() - 1. && y > r.y + 1. && y < r.bottom() - 1.
        };
        if paths.iter().any(|path| {
            path.windows(2).any(|p| {
                let ((x, y), (u, v)) = (p[0], p[1]);
                if x.max(u) <= r.x
                    || x.min(u) >= r.right()
                    || y.max(v) <= r.y
                    || y.min(v) >= r.bottom()
                {
                    return false;
                }
                (0..=10).any(|s| {
                    let t = s as f32 / 10.;
                    inside((x + t * (u - x), y + t * (v - y)))
                })
            })
        }) {
            if detail {
                eprintln!("分支穿过 {i}");
            }
            branches += 1
        }
        for rel in &l.relationships {
            if (1..100).any(|j| inside(mm_layout::cubic_point(rel.points, j as f32 / 100.))) {
                if detail {
                    eprintln!("关系线穿过 {i} {:?}", rel.points);
                }
                relations += 1;
                manual += usize::from(explicit.contains(rel.id.as_str()));
            }
            if rel.title.as_ref().is_some_and(|(_, a)| r.intersects(a)) {
                labels += 1
            }
        }
        if n.text.right() > n.rect.w + 0.1 || n.text.bottom() > n.rect.h + 0.1 {
            overflow += 1
        }
    }
    json!({
        "nodes":l.nodes.len(), "overlaps":pairs, "branchHits":branches,
        "relationHits":relations, "explicitHits":manual, "labelHits":labels, "overflow":overflow,
        "examples":examples,"unsupported":l.unsupported_structure,"skipped":l.skipped_aux,
        "structure":l.structure.name(),"boundaries":mm_desktop::relzone_canvas::sheet_boundaries(doc,l).len(),
        "markers":l.nodes.iter().map(|n|n.markers.len()).sum::<usize>(),
        "images":l.nodes.iter().filter(|n|n.image.is_some()).count(),
        "floating":l.nodes.iter().skip(1).filter(|n|n.parent.is_none()).count(),
        "summaries":l.nodes.iter().filter(|n|n.aux.as_deref()==Some("summary")).count()
    })
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = egui::Context::default();
    ctx.add_font_provider(std::sync::Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    for arg in std::env::args_os().skip(1) {
        let path = PathBuf::from(arg);
        let s = Session::open(&path)?;
        for sheet in 0..s.doc().sheets().len() {
            let mut out = ctx.run_ui(Default::default(), |_| {
                let check = |m: &dyn TextMeasurer| {
                    mm_layout::layout_sheet(s.doc(), sheet, m, &Default::default())
                        .map(|l| audit(&l, s.doc(), sheet))
                };
                let row = json!({
                    "path":path, "sheet":sheet, "export":check(&mm_layout::EstimateMeasurer),
                    "desktop":check(&mm_desktop::EguiMeasurer::new(&ctx))
                });
                println!("{row}");
            });
            out.textures_delta.clear();
        }
    }
    Ok(())
}
