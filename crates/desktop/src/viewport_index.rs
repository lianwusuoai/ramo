//! 布局更新时按原始绘制顺序分块。用文档坐标裁剪，平移、缩放无需重建。
use crate::relzone_canvas::{BoundaryGeo, sheet_boundaries};
use eframe::egui::{Rect, pos2};
use mm_layout::{Connector, Seg, SheetLayout};
use mm_model::Document;
use std::sync::Arc;

const BLOCK: usize = 64;

#[derive(Default)]
pub(crate) struct ViewportIndex {
    nodes: Vec<Rect>,
    links: Vec<Rect>,
    pub boundaries: Arc<[BoundaryGeo]>,
    pub images: Vec<usize>,
    pub hidden_topics: usize,
}

fn extent(shape: &Connector) -> Rect {
    let mut bounds = Rect::NOTHING;
    let mut add = |(x, y)| bounds.extend_with(pos2(x, y));
    match shape {
        Connector::Curve(points) => points.iter().copied().for_each(add),
        Connector::Polyline { points, .. } => points.iter().copied().for_each(add),
        Connector::Path(parts) => {
            for part in parts {
                match *part {
                    Seg::Move(p) | Seg::Line(p) => add(p),
                    Seg::Quad(c, p) => {
                        add(c);
                        add(p);
                    }
                }
            }
        }
    }
    bounds
}

impl ViewportIndex {
    pub fn build(doc: &Document, layout: &SheetLayout) -> Self {
        let mut has_boundaries = false;
        let mut images = Vec::new();
        let mut hidden_topics = layout.skipped_aux + layout.zone_hidden;
        let nodes = layout
            .nodes
            .chunks(BLOCK)
            .enumerate()
            .map(|(chunk, items)| {
                let mut bounds = Rect::NOTHING;
                for (i, node) in items.iter().enumerate() {
                    hidden_topics += node.hidden;
                    if node.image.is_some() {
                        images.push(chunk * BLOCK + i);
                    }
                    has_boundaries |= doc
                        .topic(node.topic)
                        .is_some_and(|t| t.extra.contains_key("boundaries"));
                    let r = node.occupied();
                    bounds.extend_with(pos2(r.x, r.y));
                    bounds.extend_with(pos2(r.right(), r.bottom()));
                }
                bounds.expand(24.)
            })
            .collect();
        let links = layout
            .links
            .chunks(BLOCK)
            .map(|items| {
                items
                    .iter()
                    .fold(Rect::NOTHING, |r, l| r.union(extent(&l.shape)))
            })
            .collect();
        let boundaries = if has_boundaries {
            sheet_boundaries(doc, layout).into()
        } else {
            Arc::default()
        };
        Self {
            nodes,
            links,
            boundaries,
            images,
            hidden_topics,
        }
    }

    pub fn nodes(&self, area: Rect, len: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
        candidates(&self.nodes, area, len)
    }

    pub fn links(&self, area: Rect, len: usize) -> impl DoubleEndedIterator<Item = usize> + '_ {
        candidates(&self.links, area, len)
    }
}

fn candidates(
    bounds: &[Rect],
    area: Rect,
    len: usize,
) -> impl DoubleEndedIterator<Item = usize> + '_ {
    bounds
        .iter()
        .enumerate()
        .filter(move |(_, b)| b.intersects(area))
        .flat_map(move |(i, _)| i * BLOCK..((i + 1) * BLOCK).min(len))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_blocks_keep_paint_and_reverse_hit_order() {
        let a = Rect::from_two_pos(pos2(2., 3.), pos2(4., 5.));
        let b = a.translate(eframe::egui::vec2(100., 0.));
        let bounds = [a, b, a];
        let ids: Vec<_> = candidates(&bounds, a, 130).collect();
        assert_eq!(ids.len(), 66);
        assert_eq!(ids[64], 128);
        assert_eq!(candidates(&bounds, a, 130).next_back(), Some(129));
    }
    #[test]
    fn includes_bezier_control_points_outside_endpoint_box() {
        let c = Connector::Curve([(1., 2.), (0., 50.), (-100., 80.), (5., 3.)]);
        assert!(extent(&c).contains(pos2(-40., 55.)));
    }
}
