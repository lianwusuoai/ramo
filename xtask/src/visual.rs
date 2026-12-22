//! 给画面打分，防止改着改着和原版越来越不像。
//!
//! 标准答案是原版存在文件里的缩略图。两边都裁到有内容的范围，缩成同样大小的格子，
//! 比三件事：宽高比差多少、哪些格子有东西（墨迹分布）像不像、底色差多少。
//! 缩略图小，字体也不一样，分数到不了满分，只用来看有没有退步。
//!
//! 每份样本的底线记在 `conformance/visual.json`。

use crate::{Result, compare};
use resvg::tiny_skia::{Pixmap, Transform};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const LOCK: &str = "conformance/visual.json";
const COLS: usize = 48;
const ROWS: usize = 30;
/// 各平台字体不同，分数会有小幅浮动，超过这个数才算退步。
const SLACK: f64 = 0.06;
/// 渲染时长边的像素数。够分辨格子就行，不用画得很细。
const SIDE: f32 = 960.0;

#[derive(Clone, Copy, Debug)]
struct Score {
    /// 我们的宽高比除以原版的，取对数的绝对值。0 为一样。
    aspect: f64,
    /// 墨迹分布的相关系数，1 为一样。
    ink: f64,
    /// 底色差，0–1。
    background: f64,
}

impl Score {
    fn total(self) -> f64 {
        self.ink.max(0.0) * (-self.aspect).exp() * (1.0 - self.background)
    }
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if let Some(bad) = args
        .iter()
        .find(|a| a.starts_with("--") && !matches!(a.as_str(), "--check" | "--lock"))
    {
        return Err(format!("不认识的选项 {bad}").into());
    }
    let folders: Vec<PathBuf> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .collect();
    let own = folders.is_empty();
    let mut files = Vec::new();
    for folder in if own {
        vec![root.join("corpus/real")]
    } else {
        folders
    } {
        files.extend(
            std::fs::read_dir(&folder)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "xmind")),
        );
    }
    files.sort();

    let scores = score_all(root, &files)?;
    if scores.is_empty() {
        return Err("没有能打分的文件：都没有原版缩略图".into());
    }
    if !own {
        summarize(&scores, files.len());
        return Ok(());
    }

    let lock_path = root.join(LOCK);
    if has("--lock") {
        let table: serde_json::Map<String, Value> = scores
            .iter()
            .map(|(name, s)| (name.clone(), json!((s.total() * 1000.0).round() / 1000.0)))
            .collect();
        std::fs::write(
            &lock_path,
            format!("{}\n", serde_json::to_string_pretty(&table)?),
        )?;
        println!("✓ 记下 {} 份样本的底线：{LOCK}", scores.len());
        return Ok(());
    }
    let locked: Value = match std::fs::read(&lock_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(_) => json!({}),
    };
    let mut worse = Vec::new();
    for (name, score) in &scores {
        let floor = locked[name].as_f64();
        println!(
            "{:.3}（底线 {}） 宽高比差 {:>4.0}%  墨迹 {:.2}  {name}",
            score.total(),
            floor.map_or("无".into(), |f| format!("{f:.3}")),
            (score.aspect.exp() - 1.0) * 100.0,
            score.ink,
        );
        if floor.is_some_and(|f| score.total() < f - SLACK) {
            worse.push(name.clone());
        }
    }
    // 锁过的样本打不出分，说明打不开或画不出来了，同样算退步。
    for name in locked.as_object().into_iter().flat_map(|t| t.keys()) {
        if !scores.iter().any(|(n, _)| n == name) {
            worse.push(format!("{name}（画不出来）"));
        }
    }
    if has("--check") && !worse.is_empty() {
        return Err(format!(
            "和原版的画面比以前更不像：{}。用 cargo xtask compare 看并排图",
            worse.join("、")
        )
        .into());
    }
    println!("✓ 画面打分：{} 份，没有退步", scores.len());
    Ok(())
}

fn summarize(scores: &[(String, Score)], files: usize) {
    let n = scores.len();
    let share = |limit: f64| {
        let close = scores
            .iter()
            .filter(|(_, s)| s.aspect <= limit.ln_1p())
            .count();
        println!("  宽高比相差 {:.0}% 以内：{close}", limit * 100.0);
    };
    let mut totals: Vec<f64> = scores.iter().map(|(_, s)| s.total()).collect();
    totals.sort_by(f64::total_cmp);
    println!("共 {files} 份，{n} 份有原版缩略图");
    share(0.05);
    share(0.1);
    share(0.25);
    println!("  总分中位数 {:.3}", totals[n / 2]);
    println!("  最不像的 15 份：");
    let mut order: Vec<&(String, Score)> = scores.iter().collect();
    order.sort_by(|a, b| a.1.total().total_cmp(&b.1.total()));
    for (name, s) in order.iter().take(15) {
        println!(
            "    {:.3}  宽高比差 {:.0}%  墨迹 {:.2}  {name}",
            s.total(),
            (s.aspect.exp() - 1.0) * 100.0,
            s.ink
        );
    }
}

fn score_all(root: &Path, files: &[PathBuf]) -> Result<Vec<(String, Score)>> {
    let out = root.join("tmp/visual");
    std::fs::create_dir_all(&out)?;
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().min(6));
    std::thread::scope(|scope| {
        for worker in 0..workers {
            let (next, found, out) = (&next, &found, &out);
            scope.spawn(move || {
                let svg = out.join(format!("{worker}.svg"));
                while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Ok(Some(score)) = score(path, &svg) {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if let Ok(mut list) = found.lock() {
                            list.push((name, score));
                        }
                    }
                }
            });
        }
    });
    let mut scores = found.into_inner().map_err(|_| "打分线程出错")?;
    scores.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(scores)
}

/// 没有缩略图、缩略图是占位图标时返回 `None`。
fn score(path: &Path, svg: &Path) -> Result<Option<Score>> {
    let pair = compare::load_pair(path, None, svg)?;
    let Some(theirs) = pair.thumbnail.as_ref().and_then(Ink::of) else {
        return Ok(None);
    };
    let size = pair.tree.size();
    let scale = SIDE / size.width().max(size.height()).max(1.0);
    let mut pixmap = Pixmap::new(
        (size.width() * scale).ceil().max(1.0) as u32,
        (size.height() * scale).ceil().max(1.0) as u32,
    )
    .ok_or("画布尺寸无效")?;
    resvg::render(
        &pair.tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let Some(ours) = Ink::of(&pixmap) else {
        return Ok(None);
    };
    let background = theirs
        .background
        .iter()
        .zip(ours.background)
        .map(|(a, b)| f64::from(a.abs_diff(b)))
        .sum::<f64>()
        / 765.0;
    Ok(Some(Score {
        aspect: (ours.aspect / theirs.aspect).ln().abs(),
        ink: correlation(&theirs.cells, &ours.cells),
        background,
    }))
}

/// 一张图裁到有内容的范围后，每个格子有多少笔墨。
struct Ink {
    background: [u8; 3],
    aspect: f64,
    cells: Vec<f64>,
}

impl Ink {
    fn of(image: &Pixmap) -> Option<Ink> {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let pixels: Vec<[u8; 3]> = image
            .pixels()
            .iter()
            .map(|p| {
                // 透明的地方当白底。
                let white = 255 - p.alpha();
                [p.red() + white, p.green() + white, p.blue() + white]
            })
            .collect();
        // 出现最多的颜色就是底色。
        let mut counts = std::collections::HashMap::new();
        for p in &pixels {
            *counts.entry(*p).or_insert(0usize) += 1;
        }
        let background = *counts.iter().max_by_key(|(c, n)| (**n, **c))?.0;
        let ink = |p: &[u8; 3]| -> f64 {
            p.iter()
                .zip(background)
                .map(|(a, b)| f64::from(a.abs_diff(b)))
                .fold(0.0, f64::max)
                / 255.0
        };
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (i, p) in pixels.iter().enumerate() {
            if ink(p) > 0.12 {
                let (x, y) = (i % w, i / w);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (cw, ch) = (x1 - x0, y1 - y0);
        let mut sums = vec![(0.0, 0usize); COLS * ROWS];
        for y in y0..y1 {
            for x in x0..x1 {
                let cell = (y - y0) * ROWS / ch * COLS + (x - x0) * COLS / cw;
                sums[cell].0 += ink(&pixels[y * w + x]).min(0.5);
                sums[cell].1 += 1;
            }
        }
        let cells: Vec<f64> = sums.iter().map(|(s, n)| s / (*n).max(1) as f64).collect();
        Some(Ink {
            background,
            aspect: cw as f64 / ch as f64,
            cells: blur(&cells),
        })
    }
}

/// 和相邻格子平均一下，字体差异挪动半格不至于算成完全不同。
fn blur(cells: &[f64]) -> Vec<f64> {
    (0..cells.len())
        .map(|i| {
            let (x, y) = (i % COLS, i / COLS);
            let (mut sum, mut n) = (0.0, 0.0);
            for v in y.saturating_sub(1)..=(y + 1).min(ROWS - 1) {
                for u in x.saturating_sub(1)..=(x + 1).min(COLS - 1) {
                    sum += cells[v * COLS + u];
                    n += 1.0;
                }
            }
            sum / n
        })
        .collect()
}

fn correlation(a: &[f64], b: &[f64]) -> f64 {
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (ma, mb) = (mean(a), mean(b));
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma).powi(2);
        bb += (y - mb).powi(2);
    }
    if aa * bb <= f64::EPSILON {
        return 0.0;
    }
    ab / (aa * bb).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::tiny_skia::{Color, Paint, Rect};

    fn picture(boxes: &[(f32, f32, f32, f32)]) -> Ink {
        let mut image = Pixmap::new(400, 300).unwrap();
        image.fill(Color::from_rgba8(250, 250, 250, 255));
        let mut paint = Paint::default();
        paint.set_color_rgba8(20, 60, 120, 255);
        for &(x, y, w, h) in boxes {
            let rect = Rect::from_xywh(x, y, w, h).unwrap();
            image.fill_rect(rect, &paint, Transform::identity(), None);
        }
        Ink::of(&image).unwrap()
    }

    #[test]
    fn same_picture_scores_full_and_a_moved_branch_scores_lower() {
        let base = [
            (20., 130., 80., 40.),
            (200., 20., 90., 20.),
            (200., 240., 120., 20.),
        ];
        let moved = [
            (20., 130., 80., 40.),
            (200., 20., 90., 20.),
            (100., 240., 120., 20.),
        ];
        let (a, b) = (picture(&base), picture(&moved));
        assert!(correlation(&a.cells, &a.cells) > 0.999);
        assert!(correlation(&a.cells, &b.cells) < 0.8);
        assert_eq!(a.background, [250, 250, 250]);
    }
}
