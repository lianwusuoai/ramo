//! 生长回放：把排好的一张图拆成「从中心主题一枝一枝长出来」的动画。
//!
//! 位置和大小都取自完整布局，长的过程中别的主题不会挪来挪去。给一个时刻就能算出那一帧，
//! 所以窗口里可以来回拖进度，导出的视频和窗口里看到的一样。
//! 播的是排好的顺序，不是当初编辑的过程。

use crate::{Connector, Placed, Rect, Seg, SheetLayout};

/// 收尾看全图的秒数上限。
const OUTRO: f32 = 2.0;
/// 一个主题从冒头到长好最多用几秒。
const GROW: f32 = 0.6;
/// 镜头每秒算几次。
const RATE: f32 = 30.0;
/// 镜头最近能推到多近（布局坐标的宽高）。
const CLOSEST: (f32, f32) = (560.0, 320.0);
/// 整张图不比这个大时镜头不追着走，慢慢拉开就够了。
const SMALL: (f32, f32) = (1500.0, 900.0);

/// 一次回放的全部安排。
#[derive(Clone, Debug)]
pub struct Growth {
    full: SheetLayout,
    seconds: f32,
    /// 第 i 个主题在第 `i * step` 秒开始长。
    step: f32,
    grow: f32,
    /// 每条关系线、每个外框等第几个主题长好才出现。
    relationships: Vec<usize>,
    boundaries: Vec<usize>,
    /// 每 1/[`RATE`] 秒镜头要框住的范围。
    camera: Vec<Rect>,
}

/// 按主题多少给一个看着舒服的时长。
pub fn growth_seconds(topics: usize) -> f32 {
    (4.0 + topics as f32 * 0.3).clamp(6.0, 60.0)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Growth {
    /// `seconds` 是整段时长，太短的按 2 秒算。
    pub fn new(full: SheetLayout, seconds: f32) -> Growth {
        let seconds = if seconds.is_finite() {
            seconds.max(2.0)
        } else {
            growth_seconds(full.nodes.len())
        };
        let outro = OUTRO.min(seconds * 0.3);
        let grow = GROW.min((seconds - outro) * 0.3);
        let last = full.nodes.len().saturating_sub(1);
        let step = if last == 0 {
            0.0
        } else {
            (seconds - outro - grow) / last as f32
        };
        // 端点可能是主题也可能是外框，都按位置找：里面最后长出来的那个主题。
        let inside = |r: &Rect| {
            full.nodes
                .iter()
                .rposition(|n| {
                    let (x, y) = (n.rect.x + n.rect.w / 2.0, n.rect.center_y());
                    x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom()
                })
                .unwrap_or(last)
        };
        let boundaries: Vec<usize> = full.boundaries.iter().map(|b| inside(&b.body)).collect();
        let relationships = full
            .relationships
            .iter()
            .map(|r| {
                let end = |(x, y): (f32, f32)| {
                    let around = Rect {
                        x: x - 1.0,
                        y: y - 1.0,
                        w: 2.0,
                        h: 2.0,
                    };
                    full.nodes
                        .iter()
                        .position(|n| {
                            around.x <= n.rect.right()
                                && around.right() >= n.rect.x
                                && around.y <= n.rect.bottom()
                                && around.bottom() >= n.rect.y
                        })
                        .unwrap_or(last)
                };
                end(r.centers[0]).max(end(r.centers[1]))
            })
            .collect();
        let mut growth = Growth {
            full,
            seconds,
            step,
            grow,
            relationships,
            boundaries,
            camera: Vec::new(),
        };
        growth.camera = growth.plan_camera(outro);
        growth
    }

    pub fn seconds(&self) -> f32 {
        self.seconds
    }

    /// 长完之后的样子。
    pub fn full(&self) -> &SheetLayout {
        &self.full
    }

    /// 到 `t` 秒时已经冒头的主题数，至少有中心主题。
    pub fn shown(&self, t: f32) -> usize {
        let count = self.full.nodes.len();
        if self.step <= 0.0 {
            return count;
        }
        ((t.max(0.0) / self.step) as usize + 1).min(count)
    }

    fn progress(&self, node: usize, t: f32) -> f32 {
        if node == 0 {
            return 1.0;
        }
        ((t - node as f32 * self.step) / self.grow).clamp(0.0, 1.0)
    }

    /// 全部长好了没有。专区、图例这类整张图的东西等到这时才画。
    pub fn finished(&self, t: f32) -> bool {
        self.progress(self.full.nodes.len().saturating_sub(1), t) >= 1.0
    }

    fn plan_camera(&self, outro: f32) -> Vec<Rect> {
        let frames = (self.seconds * RATE).ceil() as usize + 1;
        let bounds = self.full.bounds;
        let small = bounds.w <= SMALL.0 && bounds.h <= SMALL.1;
        let Some(root) = self.full.nodes.first() else {
            return vec![bounds; frames];
        };
        let mut at = at_least(root.occupied());
        // 小图框住已经长出来的全部；大图只框住刚长出来的几个和它们的父主题。
        let mut seen = root.occupied();
        let mut counted = 1;
        let mut out = Vec::with_capacity(frames);
        for frame in 0..frames {
            let t = frame as f32 / RATE;
            // 镜头有惯性，提前半秒往下一处走，主题冒头时正好到位。
            let shown = self.shown(t + 0.5);
            let target = if t >= self.seconds - outro {
                bounds
            } else if small {
                for node in &self.full.nodes[counted.min(shown)..shown] {
                    seen = seen.union(&node.occupied());
                }
                counted = shown;
                seen
            } else {
                // 一次最多看 24 个：主题很多时每帧冒出来的也多，不能越看越远。
                let recent = ((1.2 / self.step.max(0.001)) as usize).clamp(3, 24);
                let mut area: Option<Rect> = None;
                for node in &self.full.nodes[shown.saturating_sub(recent)..shown] {
                    let mut add = |r: Rect| area = Some(area.map_or(r, |a| a.union(&r)));
                    add(node.occupied());
                    if let Some(parent) = node.parent.and_then(|p| self.full.nodes.get(p)) {
                        // 父主题离得太远就不管它，否则跨大半张图时画面会缩成一团。
                        let far = (parent.rect.center_y() - node.rect.center_y()).abs() > SMALL.1;
                        if !far {
                            add(parent.occupied());
                        }
                    }
                }
                area.unwrap_or(seen)
            };
            let target = at_least(target);
            // 收尾要赶在结束前到位，跟随时慢一点，不晃眼。
            let k = if t >= self.seconds - outro { 4.5 } else { 2.6 } / RATE;
            at = Rect {
                x: mix(at.x, target.x, k),
                y: mix(at.y, target.y, k),
                w: mix(at.w, target.w, k),
                h: mix(at.h, target.h, k),
            };
            out.push(at);
        }
        out
    }

    /// `t` 秒时镜头的范围，宽高比正好是 `aspect`（宽除以高）。
    pub fn camera(&self, t: f32, aspect: f32) -> Rect {
        let last = self.camera.len().saturating_sub(1);
        let at = (t.max(0.0) * RATE).min(last as f32);
        let i = at as usize;
        let (Some(a), Some(b)) = (self.camera.get(i), self.camera.get((i + 1).min(last))) else {
            return self.full.bounds;
        };
        let f = at - i as f32;
        let (x, y) = (mix(a.x, b.x, f), mix(a.y, b.y, f));
        // 四周留一成空白。
        let (w, h) = (mix(a.w, b.w, f) * 1.2, mix(a.h, b.h, f) * 1.2);
        let (cx, cy) = (x + w / 2.4, y + h / 2.4);
        let aspect = aspect.clamp(0.1, 10.0);
        let (w, h) = (w.max(h * aspect), h.max(w / aspect));
        Rect {
            x: cx - w / 2.0,
            y: cy - h / 2.0,
            w,
            h,
        }
    }

    /// `t` 秒时的画面：已经冒头的主题和连线，正在长的那几个是半透明的，线只画到一半。
    pub fn frame(&self, t: f32) -> SheetLayout {
        let shown = self.shown(t);
        let full = &self.full;
        let mut nodes = full.nodes[..shown].to_vec();
        for i in (1..shown).rev() {
            let p = self.progress(i, t);
            if p >= 1.0 {
                break;
            }
            // 线先伸过去，主题随后显出来。
            let at = smooth((p - 0.35) / 0.65);
            let from = nodes[i].parent.map(|p| nodes[p].rect);
            sprout(&mut nodes[i], from, at);
        }
        let links = full
            .links
            .iter()
            .filter(|l| l.node < shown)
            .filter_map(|l| {
                let p = self.progress(l.node, t);
                let mut link = l.clone();
                if p < 1.0 {
                    link.shape = partial(&l.shape, smooth(p / 0.6))?;
                }
                Some(link)
            })
            .collect();
        let grown = |node: usize| self.progress(node, t) >= 1.0;
        let pick = |at: &[usize], i: usize| at.get(i).is_some_and(|&n| grown(n));
        SheetLayout {
            texture: full.texture.clone(),
            wallpaper: full.wallpaper.clone(),
            label_book: full.label_book.clone(),
            horizontal: Vec::new(),
            structure: full.structure,
            unsupported_structure: full.unsupported_structure.clone(),
            nodes,
            links,
            relationships: full
                .relationships
                .iter()
                .enumerate()
                .filter(|(i, _)| pick(&self.relationships, *i))
                .map(|(_, r)| r.clone())
                .collect(),
            boundaries: full
                .boundaries
                .iter()
                .enumerate()
                .filter(|(i, _)| pick(&self.boundaries, *i))
                .map(|(_, b)| b.clone())
                .collect(),
            skipped_boundaries: full.skipped_boundaries,
            bounds: full.bounds,
            background: full.background,
            builtin_theme: full.builtin_theme,
            skipped_aux: full.skipped_aux,
            zone_hidden: full.zone_hidden,
            filtered_out: full.filtered_out,
            table_cells: full
                .table_cells
                .iter()
                .filter(|c| grown(c.table) && c.node.is_none_or(grown))
                .cloned()
                .collect(),
            summed: full.summed,
            reuse: Default::default(),
        }
    }
}

/// 范围太小时以它的中心放大到最近的镜头。
fn at_least(r: Rect) -> Rect {
    let (w, h) = (r.w.max(CLOSEST.0), r.h.max(CLOSEST.1));
    Rect {
        x: r.x + (r.w - w) / 2.0,
        y: r.y + (r.h - h) / 2.0,
        w,
        h,
    }
}

/// 刚冒头的主题：从父主题那边滑过来，颜色由淡变实。
fn sprout(node: &mut Placed, from: Option<Rect>, at: f32) {
    if let Some(from) = from {
        let dx = from.x + from.w / 2.0 - (node.rect.x + node.rect.w / 2.0);
        let dy = from.center_y() - node.rect.center_y();
        let far = dx.hypot(dy).max(1.0);
        let slide = (1.0 - at) * 22.0;
        node.rect.x += dx / far * slide;
        node.rect.y += dy / far * slide;
    }
    let fade = |c: &mut crate::Color| c.a = (f32::from(c.a) * at) as u8;
    let style = &mut node.style;
    style.fill.iter_mut().for_each(fade);
    style.border_color.iter_mut().for_each(fade);
    fade(&mut style.text_color);
    fade(&mut style.line_color);
    for span in node.spans.iter_mut().flatten() {
        if let Some(mut color) = span.color.as_deref().and_then(crate::Color::parse) {
            fade(&mut color);
            span.color = Some(color.to_hex());
        }
    }
    // 图片、标记这些没有透明度，等主题快显全了再放上去。
    if at < 0.7 {
        node.markers.clear();
        node.labels.clear();
        node.image = None;
        node.numbering = None;
        node.note = None;
        node.task = None;
        node.highlighted = false;
    }
}

/// 一条线从起点起画到 `at`（0–1）的那一段。还没有长度时没有线。
fn partial(shape: &Connector, at: f32) -> Option<Connector> {
    let lines = shape.flatten();
    let length = |l: &[(f32, f32)]| -> f32 {
        l.windows(2)
            .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
            .sum()
    };
    let mut left = lines.iter().map(|l| length(l)).sum::<f32>() * at;
    if left < 0.5 {
        return None;
    }
    let mut out = Vec::new();
    for line in &lines {
        let Some(first) = line.first() else { continue };
        out.push(Seg::Move(*first));
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let step = (b.0 - a.0).hypot(b.1 - a.1);
            if step >= left {
                let f = left / step.max(0.001);
                out.push(Seg::Line((mix(a.0, b.0, f), mix(a.1, b.1, f))));
                return Some(Connector::Path(out));
            }
            left -= step;
            out.push(Seg::Line(b));
        }
    }
    Some(Connector::Path(out))
}

impl SheetLayout {
    /// 只留下画面 `view` 里看得见的主题和连线。放大看大图的一角时，画起来快得多。
    pub fn cropped(mut self, view: &Rect) -> SheetLayout {
        let touches = |r: &Rect| {
            r.x <= view.right() + 40.0
                && r.right() >= view.x - 40.0
                && r.y <= view.bottom() + 40.0
                && r.bottom() >= view.y - 40.0
        };
        let mut keep: Vec<bool> = self.nodes.iter().map(|n| touches(&n.occupied())).collect();
        self.links.retain(|link| {
            let mut extent: Option<Rect> = None;
            for (x, y) in link.shape.flatten().into_iter().flatten() {
                let point = Rect {
                    x,
                    y,
                    w: 0.0,
                    h: 0.0,
                };
                extent = Some(extent.map_or(point, |e| e.union(&point)));
            }
            let seen = extent.is_some_and(|e| touches(&e));
            if seen && let Some(node) = keep.get_mut(link.node) {
                *node = true;
            }
            seen
        });
        // 连线的画法要看父主题，父主题得一起留下。先序排列，倒着走一遍就够。
        for i in (0..self.nodes.len()).rev() {
            if keep[i]
                && let Some(parent) = self.nodes[i].parent
            {
                keep[parent] = true;
            }
        }
        let mut to = Vec::with_capacity(keep.len());
        let mut next = 0;
        for &kept in &keep {
            to.push(next);
            next += usize::from(kept);
        }
        let mut at = 0;
        self.nodes.retain_mut(|node| {
            let kept = keep[at];
            at += 1;
            node.parent = node.parent.map(|p| to[p]);
            kept
        });
        for link in &mut self.links {
            link.node = to.get(link.node).copied().unwrap_or(usize::MAX);
        }
        // 中心主题的格子一直都在；内嵌表格的标题不在镜头里时，整个表格都不画。
        self.table_cells
            .retain(|c| c.table == 0 || keep.get(c.table) == Some(&true));
        for cell in &mut self.table_cells {
            cell.table = to[cell.table];
            cell.node = cell
                .node
                .filter(|&n| keep.get(n) == Some(&true))
                .map(|n| to[n]);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EstimateMeasurer, Metrics, layout_sheet};
    use mm_model::{Document, Sheet, Slot, Topic, TopicKey};

    fn map(branches: usize, leaves: usize) -> SheetLayout {
        let mut doc = Document::default();
        let mut n = 0;
        let mut add = |doc: &mut Document, parent: Option<TopicKey>| {
            n += 1;
            let key = doc
                .create(Topic::new(format!("t{n}"), Some(format!("主题 {n}"))))
                .unwrap();
            if let Some(parent) = parent {
                doc.link(parent, Slot::Attached, key).unwrap();
            }
            key
        };
        let root = add(&mut doc, None);
        for _ in 0..branches {
            let branch = add(&mut doc, Some(root));
            for _ in 0..leaves {
                add(&mut doc, Some(branch));
            }
        }
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        layout_sheet(&doc, 0, &EstimateMeasurer, &Metrics::default()).unwrap()
    }

    #[test]
    fn starts_with_the_root_and_ends_exactly_like_the_full_map() {
        let full = map(5, 4);
        let growth = Growth::new(full.clone(), 8.0);
        assert_eq!(growth.frame(0.0).nodes.len(), 1);
        assert!(growth.frame(0.0).links.is_empty());
        assert_eq!(
            growth.frame(growth.seconds()),
            SheetLayout {
                horizontal: Vec::new(),
                ..full
            }
        );
        let mut before = 0;
        for i in 0..=80 {
            let frame = growth.frame(i as f32 / 10.0);
            assert!(frame.nodes.len() >= before, "长出来的不会再消失");
            before = frame.nodes.len();
            assert!(frame.links.iter().all(|l| l.node < frame.nodes.len()));
        }
    }

    #[test]
    fn camera_keeps_the_shape_follows_new_topics_and_ends_on_the_whole_map() {
        let full = map(30, 12);
        let bounds = full.bounds;
        let growth = Growth::new(full, 20.0);
        for aspect in [16.0 / 9.0, 9.0 / 16.0] {
            for i in 0..=200 {
                let t = i as f32 / 10.0;
                let view = growth.camera(t, aspect);
                assert!((view.w / view.h - aspect).abs() < 0.01);
                let shown = growth.shown(t);
                if (5.0..17.0).contains(&t) {
                    let newest = &growth.full().nodes[shown - 1].rect;
                    let y = newest.center_y();
                    assert!(
                        y > view.y && y < view.bottom(),
                        "第 {t} 秒镜头没跟上：主题在 {y}，镜头 {view:?}"
                    );
                }
            }
            let end = growth.camera(20.0, aspect);
            assert!(end.x <= bounds.x && end.right() >= bounds.right());
            assert!(end.y <= bounds.y && end.bottom() >= bounds.bottom());
        }
    }

    #[test]
    fn cropping_keeps_what_is_in_view_and_every_index_valid() {
        let full = map(30, 12);
        let target = full.nodes[200].topic;
        let view = full.nodes[200].rect;
        let part = full.clone().cropped(&view);
        assert!(part.nodes.len() < full.nodes.len() / 2);
        assert!(part.nodes.iter().any(|n| n.topic == target));
        for (i, node) in part.nodes.iter().enumerate() {
            assert!(node.parent.is_none_or(|p| p < i));
        }
        for link in &part.links {
            let node = &part.nodes[link.node];
            let same = full
                .links
                .iter()
                .any(|l| full.nodes[l.node].topic == node.topic && l.shape == link.shape);
            assert!(same, "连线接错了主题");
        }
    }
}
