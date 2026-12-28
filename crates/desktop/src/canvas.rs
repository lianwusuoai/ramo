//! 画布：把布局结果画出来，处理选中、拖动、缩放和就地编辑。

use crate::i18n::{message, tr};
use crate::spelling;
use crate::{Action, App, MenuItem};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use mm_format_xmind::Access;
use mm_layout::{Placed, SheetLayout};
use serde_json::{Value, json};

pub(crate) const SELECTION: Color32 = Color32::from_rgb(0x2f, 0x7b, 0xf6);
/// 一级分支及其子树的配色，按分支轮换。和 SVG 导出用的是同一组。
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 4.0;
const BADGE_RADIUS: f32 = 7.0;
const BADGE_GAP: f32 = 11.0;

/// 画布的平移和缩放。屏幕坐标 = 画布中心 + `pan` + 文档坐标 × `zoom`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub pan: Vec2,
    pub zoom: f32,
    pub(crate) fit_requested: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            pan: Vec2::ZERO,
            zoom: 1.0,
            fit_requested: false,
        }
    }
}

impl View {
    /// 缩放。`anchor` 是相对画布中心的屏幕位置，缩放前后它指向文档里的同一点。
    pub fn zoom_by(&mut self, factor: f32, anchor: Option<Vec2>) {
        self.set_zoom(self.zoom * factor, anchor);
    }
    pub(crate) fn set_zoom(&mut self, zoom: f32, anchor: Option<Vec2>) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let anchor = anchor.unwrap_or(Vec2::ZERO);
        self.pan = anchor - (anchor - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    pub(crate) fn to_screen(self, center: Pos2, rect: mm_layout::Rect) -> Rect {
        Rect::from_min_size(
            center + self.pan + Vec2::new(rect.x, rect.y) * self.zoom,
            Vec2::new(rect.w, rect.h) * self.zoom,
        )
    }
}

/// 拖动主题时，松手会落在哪里。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drop {
    Child(usize),
    Before(usize),
    After(usize),
}

pub(crate) enum Drag {
    Pan,
    BoxSelect {
        origin: Pos2,
    },
    Topic {
        node: usize,
        key: mm_model::TopicKey,
        origin: Vec2,
        hover: Option<(mm_model::TopicKey, f64)>,
    },
    /// W8：拖拽创建专区（文档坐标）。
    ZoneCreate {
        origin: (f32, f32),
        current: (f32, f32),
    },
    /// W8：拖动专区手柄调整大小（文档坐标）。
    ZoneResize {
        zone: String,
        handle: crate::relzone_canvas::ZoneHandle,
        /// 锁定的纵横比（lockRatio 开启时的原宽高比）。
        ratio: Option<f32>,
        current: (f32, f32, f32, f32),
    },
    /// W8：拖动关系线控制点（文档坐标）。
    RelControl {
        rel: String,
        point: &'static str,
        anchor: (f32, f32),
        live: (f32, f32),
    },
    /// 拖动树型表格的竖格线，`live` 是格线现在的横坐标（文档坐标）。
    Column {
        edge: crate::column_drag::ColumnEdge,
        live: f32,
    },
    /// W8：拖动外框范围手柄。
    BoundaryEdge {
        parent: mm_model::TopicKey,
        parent_id: String,
        boundary: String,
        is_start: bool,
    },
}

/// 概要范围的两个拖动手柄：一个改起点，一个改终点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SummaryEdge {
    Start,
    End,
}

/// 还没松手的一次概要范围拖动。`start`/`end` 是手指当前位置对应的范围。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SummaryEdgeDrag {
    pub summary: mm_model::TopicKey,
    pub edge: SummaryEdge,
    pub start: usize,
    pub end: usize,
}

/// 概要范围手柄的几何。坐标都是文档坐标。
/// `vertical` 为真表示被覆盖的子主题竖着排（左右生长的结构），括号线是一条竖线。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SummaryGeometry {
    pub start: usize,
    pub end: usize,
    pub vertical: bool,
    /// 括号线：竖线时是 x，横线时是 y。
    pub bar: f32,
    /// 被覆盖子主题分支盒靠括号一侧的边。
    pub near: f32,
    /// 沿子主题排列方向的两端（竖排时是上下，横排时是左右）。
    pub low: f32,
    pub high: f32,
}

impl SummaryGeometry {
    /// 起点手柄（按子主题顺序的第一个）的文档坐标。
    pub(crate) fn start_point(self) -> (f32, f32) {
        if self.vertical {
            (self.bar, self.low)
        } else {
            (self.low, self.bar)
        }
    }

    /// 终点手柄（按子主题顺序的最后一个）的文档坐标。
    pub(crate) fn end_point(self) -> (f32, f32) {
        if self.vertical {
            (self.bar, self.high)
        } else {
            (self.high, self.bar)
        }
    }
}

/// 画在画布上的概要范围手柄半径（文档坐标，随缩放一起变）。
pub(crate) const SUMMARY_HANDLE_RADIUS: f32 = 6.0;

/// 按布局给的图元画一个标记。`origin` 是方格的左上角，`cell` 是它的边长。
pub(crate) fn paint_marker(painter: &egui::Painter, origin: Pos2, cell: f32, id: &str) {
    paint_prims(painter, origin, cell, mm_layout::marker_art(id).prims);
}

fn paint_prims(painter: &egui::Painter, origin: Pos2, cell: f32, prims: Vec<mm_layout::Prim>) {
    use mm_layout::Prim;
    let at = |p: (f32, f32)| origin + Vec2::new(p.0, p.1) * cell;
    for prim in prims {
        match prim {
            Prim::Circle {
                center,
                radius,
                fill,
                stroke,
            } => {
                painter.circle(
                    at(center),
                    radius * cell,
                    fill.map_or(Color32::TRANSPARENT, color32),
                    stroke.map_or(Stroke::NONE, |(c, w)| Stroke::new(w * cell, color32(c))),
                );
            }
            Prim::Polygon { points, fill } => {
                painter.add(egui::Shape::convex_polygon(
                    points.into_iter().map(at).collect(),
                    color32(fill),
                    Stroke::NONE,
                ));
            }
            Prim::Line {
                from,
                to,
                color,
                width,
            } => {
                painter.line_segment(
                    [at(from), at(to)],
                    Stroke::new(width * cell, color32(color)),
                );
            }
            Prim::Text { text, size, color } => {
                if size * cell >= 3.0 {
                    crate::topic_text::canvas_text(
                        painter,
                        at((0.5, 0.5)),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(size * cell),
                        color32(color),
                    );
                }
            }
        }
    }
}

fn color32(color: mm_layout::Color) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

fn from32(color: Color32) -> mm_layout::Color {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    mm_layout::Color { r, g, b, a }
}

impl App {
    /// 画面里（含半屏余量）看得见的图片按屏幕尺寸排进后台解码，见 image_loader。
    pub(crate) fn request_images(&mut self, ctx: &egui::Context, layout: &SheetLayout, area: Rect) {
        if self.images_epoch != self.epoch {
            self.images.reset();
            self.images_epoch = self.epoch;
        }
        let view = self.view;
        let center = area.center();
        let world = |p: Pos2| Pos2::ZERO + (p - center - view.pan) / view.zoom;
        let margin = area.size().max_elem() * 0.5 / view.zoom;
        let viewport = Rect::from_two_pos(world(area.min), world(area.max)).expand(margin);
        let ppp = ctx.pixels_per_point();
        for &i in &self.viewport_index.images {
            let Some(node) = layout.nodes.get(i) else {
                continue;
            };
            let Some(picture) = &node.image else {
                continue;
            };
            let Some(entry) = picture.entry() else {
                continue;
            };
            let r = node.absolute(picture.rect);
            let rect = Rect::from_min_size(Pos2::new(r.x, r.y), Vec2::new(r.w, r.h));
            if !viewport.intersects(rect) {
                continue;
            }
            let side = crate::image_loader::side_for(r.w.max(r.h) * view.zoom * ppp);
            self.images.want(entry, side);
        }
        if let Some(paper) = &layout.wallpaper {
            self.want_wallpaper(ctx, paper, area);
        }
        let package = self.session.package();
        self.images
            .dispatch(ctx, |entry| package.entry_bytes(entry).ok().flatten());
    }

    pub(crate) fn canvas(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        self.canvas_area = area;
        // 生长回放时画布只看不动。
        let sense = if self.growth.is_some() {
            Sense::hover()
        } else {
            Sense::click_and_drag()
        };
        let response = ui.allocate_rect(area, sense);
        let painter = ui.painter_at(area);
        let Some(layout) = self.layout.take() else {
            painter.rect_filled(area, 0.0, Color32::WHITE);
            return;
        };
        // W8：关系线/专区/外框的画布几何（与导出同规则，纯读文档与布局）。
        let mut rz_rels =
            crate::relzone_canvas::sheet_relationships(self.session.doc(), self.sheet, &layout);
        let around = self.selected_topics();
        let part = self.session.view().some_rels();
        if part {
            let mut routes = layout.relationships.iter();
            rz_rels.retain(|_| routes.next().is_some_and(|r| self.shows_rel(r, &around)));
            self.refresh_jumps(&layout, &around);
        }
        let rz_zones = crate::relzone_canvas::sheet_zones(self.session.doc(), self.sheet);
        let rz_boundaries = self.viewport_index.boundaries.clone();
        self.images.receive(ui.ctx());
        let center = area.center();

        self.place_view(&layout, area);
        let overview = self.session.view().zen.is_none()
            && self.session.view().overview
            && self.growth.is_none();
        if overview
            && let Some(map) = crate::overview::Overview::new(area, layout.bounds, self.view)
        {
            map.navigate(ui, &mut self.view);
        }
        let editable = matches!(self.session.access(), Access::Editable);
        let pointer = ui
            .input(|i| i.pointer.interact_pos())
            .filter(|pos| area.contains(*pos));
        // 滚动平移，捏合或按住 Command 滚动缩放。
        if response.hovered() && self.growth.is_none() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            if scroll.is_finite() {
                self.view.pan += scroll;
            }
            if zoom.is_finite() && zoom > 0. && (zoom - 1.0).abs() > f32::EPSILON {
                self.view.zoom_by(zoom, pointer.map(|pos| pos - center));
            }
        }

        // 命中、连线和文字在手势当帧使用同一组最新的画布坐标。
        let view = self.view;
        let hit = pointer.and_then(|pos| {
            let world = ((pos - center - view.pan) / view.zoom).to_pos2();
            self.viewport_index
                .nodes(Rect::from_min_max(world, world), layout.nodes.len())
                .rfind(|&i| {
                    let r = layout.nodes[i].rect;
                    world.x >= r.x
                        && world.x <= r.right()
                        && world.y >= r.y
                        && world.y <= r.bottom()
                })
        });
        let on_badge = pointer.and_then(|pos| self.hit_badge(&layout, view, center, pos));
        let summary_hit = if editable {
            pointer.and_then(|pos| self.summary_handle_at(&layout, view, center, pos))
        } else {
            None
        };
        if summary_hit.is_some() && self.summary_edge_drag.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        // 树型表格的竖格线：拖动改列宽，双击回到自动。
        let column = |pos: Pos2| {
            let at = world_at(center, view, pos);
            crate::column_drag::edge_at(&layout, (at.x, at.y), view.zoom).filter(|_| editable)
        };
        let on_column = pointer
            .filter(|_| on_badge.is_none() && summary_hit.is_none())
            .and_then(column);
        if on_column.is_some() || matches!(self.drag, Some(Drag::Column { .. })) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        // 主题右侧的笔记、链接、附件图标：悬停看内容，点一下打开。
        let on_icon = pointer.filter(|_| on_badge.is_none()).and_then(|pos| {
            let node = &layout.nodes[hit?];
            let review = self.session.view().review.as_ref();
            if review.is_some_and(|r| r.covers(node.topic)) {
                return None;
            }
            let w = world_at(center, view, pos);
            let icon = match crate::links::icon_at(node, w.x, w.y) {
                Some(icon) => icon.to_owned(),
                None => {
                    // 标题里带链接的字：按住 Ctrl 才打开，平时点它仍是选中主题。
                    let url = crate::title_format::link_at(node, w.x, w.y)?;
                    if !ui.input(|i| i.modifiers.command) {
                        let hint = crate::title_format::link_hint(url);
                        response.clone().on_hover_text_at_pointer(hint);
                        return None;
                    }
                    format!("url:{url}")
                }
            };
            Some((node.topic, self.id_of(node.topic)?, icon))
        });
        if let Some((topic, _, icon)) = &on_icon {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(hint) = self.info_hint(*topic, icon) {
                response.clone().on_hover_text_at_pointer(hint);
            }
        }

        // 停在写了笔记的联系线上，看笔记。
        if hit.is_none()
            && let Some(pos) = pointer.filter(|_| on_badge.is_none())
            && layout.relationships.iter().any(|r| r.note.is_some())
        {
            let at = world_at(center, view, pos);
            let shown = |r: &mm_layout::Relationship| self.shows_rel(r, &around);
            let near = 6.0 / view.zoom;
            let found = crate::relzone_canvas::relationship_at(&layout, (at.x, at.y), near, shown);
            let mut lines = layout.relationships.iter();
            if let Some(id) = found
                && let Some((note, _)) = lines.find(|r| r.id == id).and_then(|r| r.note.as_ref())
            {
                response.clone().on_hover_text_at_pointer(note);
            }
        }

        // 复习时遮着的主题：点一下看答案，不选中、不打开链接。
        let covered = hit.map(|i| layout.nodes[i].topic).filter(|key| {
            self.session
                .view()
                .review
                .as_ref()
                .is_some_and(|r| r.covers(*key))
        });
        let icon_clicked = (on_icon.is_some() || covered.is_some()) && response.clicked();
        if let Some(id) = covered
            .filter(|_| response.clicked() || response.secondary_clicked())
            .and_then(|key| self.id_of(key))
        {
            self.review_step("review.reveal", json!({ "topic": id }));
        } else if let Some((_, id, icon)) = on_icon.filter(|_| response.clicked()) {
            self.commit_edit();
            self.open_info(&id, &icon);
        } else if response.clicked() || response.secondary_clicked() {
            self.commit_edit();
            if let (Some(index), true) = (on_badge, response.clicked()) {
                if let Some(id) = self.id_of(layout.nodes[index].topic) {
                    self.run("topic.setFolded", json!({ "topic": id }));
                }
            } else if self.linking_from().is_some() && response.clicked() {
                // 插入联系：起点已选，这一下点的是终点（点空白取消）。
                let target = hit.and_then(|index| self.id_of(layout.nodes[index].topic));
                self.finish_link(target);
            } else if summary_hit.is_none() {
                let next = hit.and_then(|index| self.id_of(layout.nodes[index].topic));
                let reclicked = self.session.floating_toolbar_mode() == "reclick"
                    && response.clicked()
                    && !response.double_clicked()
                    && next.is_some()
                    && self.selected() == next.as_deref();
                // W8：未命中主题时按层序命中专区（标题框或本体），选中用于显示手柄。
                // 画在上面的先命中：联系、外框、专区。
                let blank = pointer
                    .filter(|_| next.is_none())
                    .map(|pos| (pos - center - view.pan) / view.zoom);
                let line = blank.and_then(|w| {
                    let shown = |r: &_| self.shows_rel(r, &around);
                    let tol = 7. / view.zoom;
                    crate::relzone_canvas::relationship_at(&layout, (w.x, w.y), tol, shown)
                });
                let frame = blank.filter(|_| line.is_none()).and_then(|w| {
                    crate::relzone_canvas::boundary_at(&rz_boundaries, w.x, w.y)
                        .and_then(|b| Some((self.id_of(b.parent)?, b.file_id.clone())))
                });
                self.zone_selected = blank
                    .filter(|_| line.is_none() && frame.is_none())
                    .and_then(|w| {
                        crate::relzone_canvas::zone_hit_at(&rz_zones, w.x, w.y).map(|(id, _)| id)
                    });
                if response.clicked()
                    && self.focus_branch.is_some()
                    && let Some(id) = &next
                    && !self.focused_on(id)
                {
                    self.run("view.focusBranch", serde_json::json!({"topic":id}));
                }
                self.select_one(next);
                self.relationships.extend(line);
                self.boundary_selected = frame;
                self.toolbar_reclicked = reclicked;
            }
        }
        if response.double_clicked()
            && let Some(edge) = on_column
        {
            self.commit_edit();
            self.set_column_width(edge, None);
        } else if response.double_clicked()
            && self.session.view().review.is_none()
            && !icon_clicked
            && let Some(index) = hit
            && let Some(id) = self.id_of(layout.nodes[index].topic)
        {
            // 双击小表格里的一格，直接改那一格。
            let node = &layout.nodes[index];
            let cell = pointer.zip(node.grid.as_ref()).and_then(|(pos, grid)| {
                let at = world_at(center, view, pos);
                grid.cell_at(at.x - node.rect.x, at.y - node.rect.y)
            });
            match cell {
                Some(cell) => self.open_grid(&id, Some(cell)),
                None => self.start_edit(&id, None),
            }
        }

        // 从按下点判断手势，越过拖动阈值时指针可能已移到另一个主题上。
        if response.drag_started()
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            let node = hit_node(&layout, view, center, pos);
            let summary = if editable && response.drag_started_by(egui::PointerButton::Primary) {
                self.summary_handle_at(&layout, view, center, pos)
                    .zip(self.selected_key())
                    .and_then(|(edge, summary)| {
                        let (_, _, start, end) = self.session.doc().summary_range(summary).ok()?;
                        Some(SummaryEdgeDrag {
                            summary,
                            edge,
                            start,
                            end,
                        })
                    })
            } else {
                None
            };
            if let Some(moved) = &mut self.space {
                *moved = true;
                self.drag = Some(Drag::Pan);
            } else if summary.is_some() {
                self.summary_edge_drag = summary;
                self.commit_edit();
            } else if response.drag_started_by(egui::PointerButton::Primary)
                && self.hit_badge(&layout, view, center, pos).is_none()
                && let Some(edge) = column(pos)
            {
                self.commit_edit();
                self.drag = Some(Drag::Column { edge, live: edge.x });
            } else if response.drag_started_by(egui::PointerButton::Primary)
                && ui.input(|i| i.modifiers.shift)
                && node.is_none()
                && self.hit_badge(&layout, view, center, pos).is_none()
            {
                if !self.is_typing() && !self.typing_text(ui.ctx()) {
                    self.drag = Some(Drag::BoxSelect { origin: pos });
                }
            } else {
                // W8：relzone 手势判定（纯加法）——优先级：控制点 > 选中专区手柄 > 外框手柄 > 专区工具创建。
                // 全部换算成文档坐标判定；命中其一就不再落入主题拖动/平移。
                let wpos = (pos - center - view.pan) / view.zoom;
                let wp = (wpos.x, wpos.y);
                let primary = response.drag_started_by(egui::PointerButton::Primary);
                let rel_drag = (editable && primary)
                    .then(|| crate::relzone_canvas::rel_control_handle_at(&rz_rels, wp.0, wp.1))
                    .flatten()
                    .and_then(|(rel, point)| {
                        let route = layout.relationships.iter().find(|r| r.id == rel)?;
                        let anchor = route.centers[usize::from(point == "1")];
                        Some(Drag::RelControl {
                            rel,
                            point,
                            anchor,
                            live: wp,
                        })
                    });
                let zone_resize_drag = rel_drag
                    .is_none()
                    .then(|| {
                        if !(editable && primary) || node.is_some() {
                            return None;
                        }
                        let zsel = self.zone_selected.as_deref()?;
                        let zone = rz_zones.iter().find(|z| z.id == zsel)?;
                        let (hit_id, handle) = crate::relzone_canvas::zone_handle_at(
                            std::slice::from_ref(zone),
                            wp.0,
                            wp.1,
                        )?;
                        if hit_id != zsel {
                            return None;
                        }
                        let ratio = self
                            .session
                            .doc()
                            .sheets()
                            .get(self.sheet)?
                            .extra
                            .get("zones")?
                            .as_array()?
                            .iter()
                            .find(|z| z.get("id").and_then(serde_json::Value::as_str) == Some(zsel))
                            .and_then(|z| z.get("lockRatio"))
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false)
                            .then_some(zone.body.w / zone.body.h.max(0.001));
                        let geo = crate::relzone_canvas::zone_resize_geometry(
                            zone.body,
                            handle,
                            wp,
                            ratio.is_some(),
                        );
                        Some(Drag::ZoneResize {
                            zone: zsel.to_string(),
                            handle,
                            ratio,
                            current: geo,
                        })
                    })
                    .flatten();
                let boundary_drag = (rel_drag.is_none()
                    && zone_resize_drag.is_none()
                    && editable
                    && primary)
                    .then(|| crate::relzone_canvas::boundary_handle_at(&rz_boundaries, wp.0, wp.1))
                    .flatten()
                    .and_then(|(parent, boundary, is_start)| {
                        let parent_id = self.id_of(parent)?;
                        Some(Drag::BoundaryEdge {
                            parent,
                            parent_id,
                            boundary,
                            is_start,
                        })
                    });
                let zone_create_drag = (rel_drag.is_none()
                    && zone_resize_drag.is_none()
                    && boundary_drag.is_none()
                    && editable
                    && primary
                    && self.zone_tool
                    && node.is_none())
                .then_some(Drag::ZoneCreate {
                    origin: wp,
                    current: wp,
                });

                if let Some(drag) = rel_drag
                    .or(zone_resize_drag)
                    .or(boundary_drag)
                    .or(zone_create_drag)
                {
                    self.commit_edit();
                    self.drag = Some(drag);
                } else {
                    self.commit_edit();
                    self.drag = Some(match node {
                        Some(node)
                            if node > 0
                                && editable
                                && response.drag_started_by(egui::PointerButton::Primary) =>
                        {
                            Drag::Topic {
                                node,
                                key: layout.nodes[node].topic,
                                hover: None,
                                origin: (pos - center - view.pan) / view.zoom,
                            }
                        }
                        _ => Drag::Pan,
                    });
                }
            }
        }
        let mut drop = None;
        let mut preview = None;
        let mut marquee = None;
        // 画布开了主分支自由定位（map.freeBranch）时，主分支拖到空白处按位移移动。
        let free_canvas = self
            .session
            .doc()
            .sheets()
            .get(self.sheet)
            .and_then(|s| s.extra.get("topicPositioning"))
            .and_then(|v| v.as_str())
            == Some("free");
        match &mut self.drag {
            Some(Drag::BoxSelect { origin }) => {
                marquee = response
                    .interact_pointer_pos()
                    .map(|p| Rect::from_two_pos(*origin, area.clamp(p)));
            }
            Some(Drag::Pan) => self.view.pan += response.drag_delta(),
            Some(Drag::Topic {
                node, key, origin, ..
            }) => {
                // 展开上方的分支可能让拖动源换下标，不能把同一位置的新主题拖走。
                if layout.nodes.get(*node).is_none_or(|n| n.topic != *key)
                    && let Some(i) = layout.nodes.iter().position(|n| n.topic == *key)
                {
                    *node = i;
                }
                if let Some(pos) = pointer
                    && let Some(source) = layout.nodes.get(*node).filter(|n| n.topic == *key)
                {
                    let delta = (pos - center - self.view.pan) / self.view.zoom - *origin;
                    // 先序布局中除了中心主题，只有自由分支的根没有连向父级的线。
                    let floating = source.parent.is_none();
                    if !floating {
                        drop = drop_target(&layout, self.view, center, pos, *node);
                    }
                    let free_main = free_canvas
                        && source.parent == Some(0)
                        && source.aux.is_none()
                        && drop.is_none();
                    preview = Some((*node, delta, floating || free_main));
                }
            }
            // W8：拖动过程中的实时状态更新（预览在绘制阶段按状态画出）。
            Some(Drag::ZoneCreate { origin: _, current }) => {
                if let Some(pos) = pointer {
                    let w = (pos - center - self.view.pan) / self.view.zoom;
                    *current = (w.x, w.y);
                }
            }
            Some(Drag::ZoneResize {
                zone,
                handle,
                ratio,
                current,
            }) => {
                if let Some(pos) = pointer
                    && let Some(z) = rz_zones.iter().find(|z| z.id == *zone)
                {
                    let w = (pos - center - self.view.pan) / self.view.zoom;
                    *current = crate::relzone_canvas::zone_resize_geometry(
                        z.body,
                        *handle,
                        (w.x, w.y),
                        ratio.is_some(),
                    );
                }
            }
            Some(Drag::RelControl { live, .. }) => {
                if let Some(pos) = pointer {
                    let w = (pos - center - self.view.pan) / self.view.zoom;
                    *live = (w.x, w.y);
                }
            }
            Some(Drag::Column { live, .. }) => {
                if let Some(pos) = pointer {
                    *live = world_at(center, self.view, pos).x;
                }
            }
            Some(Drag::BoundaryEdge { .. }) => {}
            None => {}
        }
        // 仅悬停在折叠主题的中间区域才展开，在同级之间调整顺序时不触发。
        if let Some(Drag::Topic { hover, .. }) = &mut self.drag {
            let target = match drop {
                Some(Drop::Child(index))
                    if editable && response.dragged_by(egui::PointerButton::Primary) =>
                {
                    layout
                        .nodes
                        .get(index)
                        .filter(|n| n.hidden > 0)
                        .map(|n| n.topic)
                }
                _ => None,
            };
            if let Some(key) = unfold_after_hover(ui.ctx(), hover, target)
                && self.session.doc().topic(key).is_some_and(|t| t.folded)
                && let Some(id) = self.id_of(key)
            {
                self.run("topic.setFolded", json!({"topic": id, "folded": false}));
                ui.ctx().request_repaint();
            }
        }
        if let Some(drag) = self.summary_edge_drag.as_mut()
            && let Some(pos) = pointer
            && let Some(index) = summary_child_at(
                self.session.doc(),
                &layout,
                drag.summary,
                world_at(center, self.view, pos),
            )
        {
            match drag.edge {
                SummaryEdge::Start => drag.start = index.min(drag.end),
                SummaryEdge::End => drag.end = index.max(drag.start),
            }
        }
        // 未经原版确认：拖到对侧空白处调整分界，落在主题上仍按原来的拖放规则处理。
        let side_count = preview.and_then(|(node, _, floating)| {
            if floating || hit.is_some() || on_badge.is_some() {
                return None;
            }
            self.side_drop(
                &layout,
                node,
                view.to_screen(center, layout.nodes.first()?.rect),
                pointer?,
            )
        });
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some((node, delta, floating)) = preview.take()
        {
            if floating && let Some(id) = self.id_of(layout.nodes[node].topic) {
                if self
                    .run("topic.move", json!({"topic":id,"dx":delta.x,"dy":delta.y}))
                    .is_some()
                {
                    self.select_one(Some(id));
                    ui.ctx().request_repaint();
                }
            } else if let Some(target) = drop.take() {
                self.move_topic(&layout, node, target);
            } else if let Some(count) = side_count {
                self.run(
                    "structure.unbalancedRightCount",
                    json!({"sheet":self.sheet,"count":count}),
                );
                ui.ctx().request_repaint();
            }
        }
        // 松手后走和滑杆同一条命令，撤销重做照样生效。必须在清空拖动状态之前处理。
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some(drag) = self.summary_edge_drag.take()
            && let Some(id) = self.id_of(drag.summary)
        {
            self.run(
                "summary.resize",
                json!({"topic": id, "start": drag.start, "end": drag.end}),
            );
            ui.ctx().request_repaint();
        }
        // W8：relzone 拖动的松手执行（纯加法）——全部走命令注册表，撤销重做一致。
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            match self.drag.take() {
                Some(Drag::ZoneCreate { origin, current }) => {
                    if let Some(mut args) =
                        crate::relzone_canvas::zone_drag_create_args(origin, current)
                    {
                        // 成员 = 中心落入矩形的主题（纯函数换算，与布局一致）。
                        let items = crate::relzone_canvas::topics_in_rect(
                            self.session.doc(),
                            &layout,
                            (origin.0, origin.1, current.0, current.1),
                        );
                        if let Some(obj) = args.as_object_mut() {
                            obj.insert("items".into(), serde_json::json!(items));
                        }
                        let ran = self.run("zone.createByDrag", args);
                        if ran.is_some() {
                            self.zone_tool = false;
                            ui.ctx().request_repaint();
                        }
                    } else {
                        // 形不成有效矩形：恢复拖动状态机为空。
                    }
                }
                Some(Drag::ZoneResize { zone, current, .. }) => {
                    let args = crate::relzone_canvas::zone_resize_args(&zone, current);
                    if self.run("zone.resize", args).is_some() {
                        ui.ctx().request_repaint();
                    }
                }
                Some(Drag::RelControl {
                    rel,
                    point,
                    anchor,
                    live,
                }) => {
                    let args = crate::relzone_canvas::rel_drag_control_point_args(
                        &rel, point, anchor, live,
                    );
                    if self.run("rel.dragControlPoint", args).is_some() {
                        ui.ctx().request_repaint();
                    }
                }
                Some(Drag::Column { edge, live }) => {
                    self.set_column_width(edge, Some(live));
                    ui.ctx().request_repaint();
                }
                Some(Drag::BoundaryEdge {
                    parent,
                    parent_id,
                    boundary,
                    is_start,
                }) => {
                    if let Some(pos) = pointer {
                        let w = (pos - center - view.pan) / view.zoom;
                        if let Some(index) = crate::relzone_canvas::boundary_drag_index(
                            self.session.doc(),
                            &layout,
                            parent,
                            (w.x, w.y),
                        ) {
                            // 读当前范围，只改被拖的一端。
                            if let Some(b) = rz_boundaries.iter().find(|b| b.file_id == boundary)
                                && let Some((cur_start, cur_end)) = b.range
                            {
                                let (start, end) = if is_start {
                                    (index.min(cur_end), cur_end)
                                } else {
                                    (cur_start, index.max(cur_start))
                                };
                                let args = crate::relzone_canvas::boundary_resize_args(
                                    &parent_id, &boundary, start, end,
                                );
                                if self.run("boundary.resize", args).is_some() {
                                    ui.ctx().request_repaint();
                                }
                            }
                        }
                    }
                }
                other => {
                    // 非 relzone 拖动：物归原主（后续逻辑不依赖它，平移/框选无需处理）。
                    self.drag = other;
                }
            }
        }
        if !response.dragged() {
            self.drag = None;
            self.summary_edge_drag = None;
        }

        // egui 的连续点击计数跨画布共享，必须确认两次都命中同页空白。
        let mut insert_at = None;
        if ui.input(|i| i.pointer.any_click()) {
            let previous = self.blank_click.take();
            if editable
                && response.clicked()
                && hit.is_none()
                && on_badge.is_none()
                && let Some(pointer) = pointer
            {
                if response.double_clicked()
                    && previous.is_some_and(|(prev_epoch, prev_sheet, prev_pos)| {
                        prev_epoch == self.epoch
                            && prev_sheet == self.sheet
                            && prev_pos.distance(pointer) <= 6.0
                    })
                {
                    insert_at = Some(pointer);
                } else {
                    self.blank_click = Some((self.epoch, self.sheet, pointer));
                }
            }
        }
        response.context_menu(|ui| {
            let mut chosen = None;
            let has = self.selected.is_some();
            self.highlight_controls(ui);
            let menus = self.menus();
            // 右键菜单按选中的对象给出常用操作；每一项都取自菜单栏里的同一项，
            // 可用与否和菜单栏一致。动作分组给出，组与组之间画分隔线。
            let pick = |groups: &[&[Action]]| -> Vec<MenuItem> {
                let mut items = Vec::new();
                for group in groups {
                    if !items.is_empty() {
                        items.push(MenuItem::Separator);
                    }
                    items.extend(group.iter().filter_map(|action| {
                        menus
                            .iter()
                            .flat_map(|m| m.entries())
                            .find(|e| e.action == *action)
                            .map(|e| MenuItem::Entry(e.clone()))
                    }));
                }
                items
            };
            let submenu = |title: &str| {
                menus
                    .iter()
                    .flat_map(|m| m.items.iter())
                    .find(|item| matches!(item, MenuItem::Submenu(t, _) if *t == title))
                    .cloned()
            };
            // 自己组一个二级菜单：标题加若干菜单栏里已有的项（与原版右键菜单的「插入 ▸」一致）。
            let gather = |title: &'static str, actions: &[Action]| -> Option<MenuItem> {
                let entries: Vec<MenuItem> = actions
                    .iter()
                    .filter_map(|action| {
                        menus
                            .iter()
                            .flat_map(|m| m.entries())
                            .find(|e| e.action == *action)
                            .map(|e| MenuItem::Entry(e.clone()))
                    })
                    .collect();
                (!entries.is_empty()).then_some(MenuItem::Submenu(title, entries))
            };
            let items: Vec<MenuItem> = if self.relationships.len() == 1 && !has {
                pick(&[
                    &[
                        Action::EditRelationship,
                        Action::Run("rel.note"),
                        Action::Run("rel.endTexts"),
                    ],
                    &[Action::SelectRelationships],
                ])
            } else if has {
                let mut items: Vec<MenuItem> = gather(
                    tr("插入"),
                    &[
                        Action::RunWith(
                            "topic.floatingToolbar",
                            r#"{"topic":"$selected","action":"note"}"#,
                        ),
                        Action::Run("insert.label"),
                        Action::Run("insert.todo"),
                        Action::Run("insert.task"),
                        Action::Run("insert.webLink"),
                        Action::Run("insert.topicLink"),
                        Action::LinkMap,
                        Action::Run("insert.fileLink"),
                        Action::Run("insert.localImage"),
                        Action::Run("insert.attachment"),
                        Action::Run("insert.sticker"),
                        Action::Run("insert.illustration"),
                        Action::Run("insert.equation"),
                    ],
                )
                .into_iter()
                .collect();
                items.extend(pick(&[&[
                    Action::FocusBranch,
                    Action::CopyTopicPath,
                    Action::Workspace("assist.context"),
                    Action::TitleAffixes,
                ]]));
                items.extend(submenu(tr("标记")));
                items.push(MenuItem::Separator);
                items.extend(pick(&[
                    &[
                        Action::AddChild,
                        Action::AddSibling { before: false },
                        Action::AddSibling { before: true },
                        Action::AddParent,
                    ],
                    &[
                        Action::Run("rel.add"),
                        Action::Run("topic.addSummary"),
                        Action::Run("boundary.add"),
                        Action::Run("topic.addCallout"),
                        Action::Run("zone.fromSelection"),
                    ],
                ]));
                items.push(MenuItem::Separator);
                items.extend(submenu(tr("编号")));
                items.extend(submenu(tr("快速样式")));
                items.extend(submenu(tr("结构")));
                items.extend(submenu(tr("排列")));
                items.extend(submenu(tr("排序子主题")));
                items.push(MenuItem::Separator);
                items.extend(pick(&[
                    &[Action::OpenLink, Action::Mentions],
                    &[
                        Action::RunWith("bookmark.set", r#"{"topic":"$selected"}"#),
                        Action::Formula,
                        Action::Branches,
                        Action::SplitMap,
                    ],
                    &[Action::Variants, Action::Decide],
                    &[
                        Action::StartEdit,
                        Action::ToggleFold,
                        Action::Cut,
                        Action::Copy,
                        Action::Paste,
                        Action::CopyStyle,
                        Action::PasteStyle,
                    ],
                    &[
                        Action::Run("topic.newSheetFromTopic"),
                        Action::Run("export.branch"),
                        Action::RunWith(
                            "export.copyAsImage",
                            r#"{"format":"png","topic":"$selected"}"#,
                        ),
                    ],
                ]));
                items.extend(submenu(tr("移除")));
                items.extend(submenu(tr("待办状态")));
                items.push(MenuItem::Separator);
                items.extend(pick(&[&[Action::Delete]]));
                items
            } else {
                let mut items = pick(&[
                    &[Action::Paste],
                    &[Action::Run("zone.create"), Action::Run("rel.add")],
                    &[
                        Action::ToggleFoldAll,
                        Action::GoToCentral,
                        Action::FitScreen,
                    ],
                ]);
                items.extend(submenu(tr("选择")));
                items.push(MenuItem::Separator);
                items.extend(pick(&[
                    &[Action::MapPanel, Action::ColorThemePanel],
                    &[
                        Action::Run("export.pdf"),
                        Action::RunWith("export.copyAsImage", r#"{"format":"png"}"#),
                        Action::AgentReview,
                    ],
                ]));
                items
            };
            if !has && editable && ui.button(tr("插入自由主题")).clicked() {
                insert_at = egui::Popup::position_of_id(
                    ui.ctx(),
                    egui::Popup::context_menu(&response).get_id(),
                );
                ui.close();
            }
            if editable
                && self
                    .selected_topic()
                    .and_then(mm_session::commands::attachment_entry)
                    .is_some()
            {
                for (label, action) in [
                    (tr("另存附件…"), Action::SaveAttachment),
                    (tr("移除附件"), Action::RemoveAttachment),
                ] {
                    if ui.button(label).clicked() {
                        chosen = Some(action);
                        ui.close();
                    }
                }
            }
            if self
                .selected_topic()
                .and_then(mm_session::commands::topic_image_entry)
                .is_some()
                && ui.button(tr("预览图片")).clicked()
            {
                chosen = Some(Action::PreviewImage);
                ui.close();
            }
            if editable
                && self
                    .selected_topic()
                    .and_then(mm_session::commands::topic_image_entry)
                    .is_some()
                && ui.button(tr("另存主题图片…")).clicked()
            {
                chosen = Some(Action::SaveTopicImage);
                ui.close();
            }
            crate::menu_items(ui, &items, &mut chosen);
            if let Some(action) = chosen {
                self.perform(action);
            }
        });

        self.request_images(ui.ctx(), &layout, area);
        let lines = crate::relzone_canvas::RelLines {
            rels: &rz_rels,
            jumps: match &self.viewport_index.jumps {
                Some((_, cuts)) if part => Some(cuts),
                _ => None,
            },
            selection: &self.relationships,
            live: match &self.drag {
                Some(Drag::RelControl {
                    rel, point, live, ..
                }) => Some((rel.as_str(), *point, *live)),
                _ => None,
            },
        };
        self.paint(ui, &painter, &layout, area, drop, lines);
        if let Some(Drag::Column { edge, live }) = &self.drag {
            crate::column_drag::paint(&painter, &layout, *edge, *live, |x, y| {
                center + self.view.pan + Vec2::new(x, y) * self.view.zoom
            });
        }
        // W8：关系线 + 控制点/手柄 + 拖动预览画在主题节点之上。
        {
            let point = |x: f32, y: f32| center + self.view.pan + Vec2::new(x, y) * self.view.zoom;
            let create_preview = match &self.drag {
                Some(Drag::ZoneCreate { origin, current }) => {
                    let r = crate::relzone_canvas::zone_drag_preview_rect(*origin, *current);
                    Some(egui::Rect::from_min_max(
                        point(r.x, r.y),
                        point(r.right(), r.bottom()),
                    ))
                }
                _ => None,
            };
            let resize_preview = match &self.drag {
                Some(Drag::ZoneResize { current, .. }) => Some(*current),
                _ => None,
            };
            if self.zen_colors().is_none() {
                crate::relzone_canvas::paint_overlay(
                    &painter,
                    self.session.doc(),
                    self.sheet,
                    &layout,
                    point,
                    self.view.zoom,
                    &crate::relzone_canvas::OverlayState {
                        boundaries: &rz_boundaries,
                        zone_selection: self.zone_selected.as_deref(),
                        boundary_selection: self
                            .boundary_selected
                            .as_ref()
                            .map(|(_, id)| id.as_str()),
                        lines,
                        drag_preview: create_preview,
                        resize_preview,
                    },
                );
            }
        }
        let summary_preview = self.summary_edge_drag.and_then(|drag| {
            summary_geometry(
                self.session.doc(),
                &layout,
                drag.summary,
                drag.start,
                drag.end,
            )
        });
        self.paint_summary_handles(ui, &layout, area, summary_preview);
        if let Some((idx, delta, floating)) = preview {
            let source = &layout.nodes[idx];
            let moving = self
                .view
                .to_screen(center, source.rect)
                .translate(delta * self.view.zoom);
            if floating {
                painter.rect_stroke(moving, 4.0, Stroke::new(1.5, SELECTION), StrokeKind::Inside);
            }
            if self.session.show_guideline() {
                // 先序排列，排除随拖动一起移动的整棵子树。
                let rest = layout.nodes[idx + 1..]
                    .iter()
                    .skip_while(|n| n.depth > source.depth);
                let targets = layout.nodes[..idx]
                    .iter()
                    .chain(rest)
                    .map(|n| self.view.to_screen(center, n.rect))
                    .filter(|r| area.intersects(*r));
                for line in guide_lines(moving, targets) {
                    painter.line_segment(line, Stroke::new(1.0, Color32::from_rgb(212, 57, 145)));
                }
            }
        }
        if let (Some(count), Some(pos)) = (side_count, pointer) {
            painter.text(
                pos + egui::vec2(0.0, -20.0),
                egui::Align2::CENTER_BOTTOM,
                message("右侧 {count} 个主分支", &[&count]),
                egui::FontId::proportional(14.0),
                color32(
                    mm_layout::Backdrop::new(&layout, layout.background)
                        .ink(from32(SELECTION), (0.0, 0.0)),
                ),
            );
        }
        if let Some(rect) = marquee {
            painter.rect(
                rect,
                0.0,
                SELECTION.gamma_multiply(0.12),
                Stroke::new(1.0, SELECTION),
                StrokeKind::Inside,
            );
        }
        self.title_editor(ui, &layout, center);
        self.floating_toolbar(ui, &layout, area);
        if self.session.add_topic_button() {
            self.add_button(ui, &layout, area);
        }
        // 缩放或平移后按本帧的视口重算，保持指示框和画布同步。
        if overview
            && let Some(map) = crate::overview::Overview::new(area, layout.bounds, self.view)
        {
            map.paint(ui, &layout);
        }
        self.layout = Some(layout);
        // 等本帧旧布局的标题编辑器结束，再开始编辑新主题。
        if let Some(at) = insert_at {
            self.add_floating(at);
            ui.ctx().request_repaint();
        }
        // 布局归还后再调用命令，使用实际量字的主题边界。
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some(rect) = marquee.filter(Rect::is_positive)
        {
            let a = (rect.min - center - view.pan) / view.zoom;
            let b = (rect.max - center - view.pan) / view.zoom;
            self.run(
                "select.boxSelect",
                json!({"x1":a.x,"y1":a.y,"x2":b.x,"y2":b.y}),
            );
            ui.ctx().request_repaint();
        }
    }

    /// 菜单等本帧排版后执行，连接窗口的命令使用已显示的布局。
    pub(crate) fn fit_map(
        &mut self,
        bounds: mm_layout::Rect,
        area: Rect,
    ) -> Result<Value, mm_session::CommandError> {
        let mut args = mm_session::commands::Args::new();
        args.insert("sheet".into(), json!(self.sheet));
        args.insert("width".into(), json!(area.width().floor() as u64));
        args.insert("height".into(), json!(area.height().floor() as u64));
        args.insert("contentWidth".into(), json!(bounds.w.ceil() as u64));
        args.insert("contentHeight".into(), json!(bounds.h.ceil() as u64));
        let value = self.session.run("view.fitMap", &args)?;
        let zoom = value["zoom"]
            .as_f64()
            .ok_or_else(|| mm_session::CommandError::Internal(tr("适应画布未返回比例").into()))?
            as f32;
        self.view.zoom = zoom;
        self.view.pan = -Vec2::new(bounds.x + bounds.w / 2.0, bounds.y + bounds.h / 2.0) * zoom;
        self.view.fit_requested = false;
        self.center_root = false;
        self.reveal = None;
        Ok(value)
    }

    /// 处理「居中」「适应窗口」「把某个主题移进画面」这几种一次性的视图调整。
    fn place_view(&mut self, layout: &SheetLayout, area: Rect) {
        if self.growth_camera(area) {
            return;
        }
        if self.view.fit_requested {
            self.view.fit_requested = false;
            if let Err(error) = self.fit_map(layout.bounds, area) {
                self.status = Some(crate::i18n::explain(&error.to_string()));
            }
        }
        if self.center_root
            && let Some(root) = layout.nodes.first()
        {
            self.center_root = false;
            self.view.pan = -Vec2::new(
                root.rect.x + root.rect.w / 2.0,
                root.rect.y + root.rect.h / 2.0,
            ) * self.view.zoom;
            // 右向逻辑图首次打开时利用左侧留白。仅移动溢出的距离，
            // 给根主题和左侧的自由主题留边；显式“回到中心”仍严格居中。
            if layout.structure == mm_layout::Structure::LogicRight
                && self.selected.is_none()
                && self.session.path().is_some()
            {
                let visible = self.view.to_screen(area.center(), layout.bounds);
                let spare = (visible.left() - area.left() - 32.).max(0.);
                let overflow = (visible.right() - area.right() + 32.).max(0.);
                self.view.pan.x -= spare.min(overflow);
            }
        }
        if let Some(id) = self.reveal.take()
            && let Some(key) = self.session.doc().find(&id)
            && let Some(node) = layout.nodes.iter().find(|n| n.topic == key)
        {
            let on_screen = self.view.to_screen(area.center(), node.rect);
            if !area.shrink(24.0).contains_rect(on_screen) {
                self.view.pan = -Vec2::new(
                    node.rect.x + node.rect.w / 2.0,
                    node.rect.y + node.rect.h / 2.0,
                ) * self.view.zoom;
            }
        }
    }

    fn floating_toolbar(&mut self, ui: &mut egui::Ui, layout: &SheetLayout, area: Rect) {
        let mode = self.session.floating_toolbar_mode();
        if mode == "never" || (mode == "reclick" && !self.toolbar_reclicked) {
            return;
        }

        if self.selection_count() != 1
            || self.editing.is_some()
            || self.drag.is_some()
            || !matches!(self.session.access(), Access::Editable)
        {
            return;
        }

        let Some(key) = self.selected_key() else {
            return;
        };
        let Some(id) = self.id_of(key) else { return };

        let Some(node) = layout.nodes.iter().find(|n| n.topic == key) else {
            return;
        };

        let node_screen = self.view.to_screen(area.center(), node.rect);

        // 概览面板打开时计算避让区域
        let mut avoid = Rect::NOTHING;
        if self.session.view().zen.is_none()
            && self.session.view().overview
            && let Some(o) = crate::overview::Overview::new(area, layout.bounds, self.view)
        {
            avoid = o.frame;
        }

        const BAR_W: f32 = 216.0;
        const BAR_H: f32 = 32.0;
        const GAP: f32 = 26.0;

        if !area.intersects(node_screen) || area.width() < BAR_W {
            return;
        }
        let x = node_screen
            .center()
            .x
            .max(area.left() + BAR_W / 2.)
            .min(area.right() - BAR_W / 2.);
        let Some(bar_rect) = [node_screen.top() - GAP - BAR_H, node_screen.bottom() + GAP]
            .into_iter()
            .map(|y| Rect::from_min_size(egui::pos2(x - BAR_W / 2., y), Vec2::new(BAR_W, BAR_H)))
            .find(|r| {
                area.contains_rect(*r)
                    && !r.intersects(avoid)
                    && !layout
                        .nodes
                        .iter()
                        .any(|n| self.view.to_screen(area.center(), n.rect).intersects(*r))
            })
        else {
            return;
        };
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("floating_toolbar", key))
                .max_rect(bar_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );

        // 绘制浮条背景
        child.painter().rect(
            bar_rect,
            6.0,
            child.visuals().panel_fill,
            child.visuals().window_stroke,
            StrokeKind::Inside,
        );

        let buttons: [(&str, &str); 3] = [
            (tr("快捷样式"), "style"),
            (tr("快捷图标"), "marker"),
            (tr("快捷笔记"), "note"),
        ];

        child.spacing_mut().item_spacing.x = 3.;
        for (label, action) in buttons {
            if child
                .add_sized([69., 28.], egui::Button::new(label))
                .clicked()
            {
                self.run(
                    "topic.floatingToolbar",
                    json!({ "topic": id, "action": action }),
                );
            }
        }
    }
    fn add_button(&mut self, ui: &mut egui::Ui, layout: &SheetLayout, area: Rect) {
        if !matches!(self.session.access(), Access::Editable)
            || self.selection_count() != 1
            || self.editing.is_some()
            || self.drag.is_some()
            || self.selected_topic().is_none_or(|t| t.order_locked)
        {
            return;
        }
        let Some(parent_key) = self.selected_key() else {
            return;
        };
        let Some(node) = layout.nodes.iter().find(|n| n.topic == parent_key) else {
            return;
        };
        let screen_rect = self.view.to_screen(area.center(), node.rect);

        // 小地图区域（仅当概览开启时参与碰撞检测）
        let overview_frame: Option<egui::Rect> =
            if self.session.view().zen.is_none() && self.session.view().overview {
                crate::overview::Overview::new(area, layout.bounds, self.view).map(|o| o.frame)
            } else {
                None
            };

        // 候选位置：右上、左上、右下、左下
        let candidates = [
            egui::pos2(screen_rect.right() + 12.0, screen_rect.top() - 12.0),
            egui::pos2(screen_rect.left() - 12.0, screen_rect.top() - 12.0),
            egui::pos2(screen_rect.right() + 12.0, screen_rect.bottom() + 12.0),
            egui::pos2(screen_rect.left() - 12.0, screen_rect.bottom() + 12.0),
        ];

        let Some(btn_rect) = candidates
            .iter()
            .map(|&c| Rect::from_center_size(c, Vec2::splat(20.0)))
            .find(|r| {
                area.contains_rect(*r)
                    && overview_frame.is_none_or(|o| !o.intersects(*r))
                    && !layout.nodes.iter().any(|n| {
                        let (x, y) = n.badge_center(BADGE_GAP);
                        let badge =
                            area.center() + self.view.pan + Vec2::new(x, y) * self.view.zoom;
                        self.view.to_screen(area.center(), n.rect).intersects(*r)
                            || ((n.hidden > 0 || (n.topic == parent_key && self.has_children(n)))
                                && r.expand((BADGE_RADIUS + 2.) * self.view.zoom)
                                    .contains(badge))
                    })
            })
        else {
            return;
        };
        let center = btn_rect.center();
        let painter = ui.painter_at(area);
        let response = ui
            .interact(
                btn_rect,
                ui.scope_id().with(("topic_add_button", parent_key)),
                Sense::click_and_drag(),
            )
            .on_hover_text(tr("追加子主题"));
        painter.circle_filled(center, 10.0, SELECTION);
        for delta in [Vec2::X * 5., Vec2::Y * 5.] {
            painter.line_segment(
                [center - delta, center + delta],
                Stroke::new(2.0, Color32::WHITE),
            );
        }
        if response.clicked()
            && let Some(parent) = self.selected.as_ref()
            && let Some(result) = self.run("topic.addByButton", json!({"parent":parent}))
        {
            self.edit_new(&result);
        }
    }

    fn has_children(&self, node: &Placed) -> bool {
        self.foldable(node.topic)
    }

    pub(crate) fn hit_badge(
        &self,
        layout: &SheetLayout,
        view: View,
        center: Pos2,
        pos: Pos2,
    ) -> Option<usize> {
        let world = (pos - center - view.pan) / view.zoom;
        self.viewport_index
            .nodes(
                Rect::from_min_max(world.to_pos2(), world.to_pos2()),
                layout.nodes.len(),
            )
            .find(|&i| {
                let node = &layout.nodes[i];
                let (x, y) = node.badge_center(BADGE_GAP);
                (world.x - x).abs() <= BADGE_RADIUS + 2.0
                    && (world.y - y).abs() <= BADGE_RADIUS + 2.0
                    && self.has_children(node)
            })
    }

    fn side_drop(
        &self,
        layout: &SheetLayout,
        node: usize,
        root_rect: Rect,
        pos: Pos2,
    ) -> Option<usize> {
        let source = layout.nodes.get(node)?;
        if source.parent != Some(0) {
            return None;
        }
        let root = self.session.doc().topic(layout.nodes.first()?.topic)?;
        mm_session::commands::auto_balance(root)?;
        let i = root.children().iter().position(|c| *c == source.topic)?;
        let cuts = mm_layout::map_cuts(root);
        match source.side {
            mm_layout::Side::Right if pos.x < root_rect.left() => {
                cuts.iter().rev().copied().find(|&c| c <= i)
            }
            mm_layout::Side::Left if pos.x > root_rect.right() => {
                cuts.iter().copied().find(|&c| c > i)
            }
            _ => None,
        }
    }

    fn move_topic(&mut self, layout: &SheetLayout, node: usize, target: Drop) {
        let id_at = |index: usize| layout.nodes.get(index).and_then(|n| self.id_of(n.topic));
        let Some(topic) = id_at(node) else { return };
        let args = match target {
            Drop::Child(parent) => {
                id_at(parent).map(|parent| json!({ "topic": topic, "parent": parent }))
            }
            Drop::Before(sibling) | Drop::After(sibling) => {
                let parent = layout
                    .nodes
                    .get(sibling)
                    .and_then(|n| n.parent)
                    .and_then(id_at);
                let key = if matches!(target, Drop::Before(_)) {
                    "before"
                } else {
                    "after"
                };
                parent.zip(id_at(sibling)).map(
                    |(parent, sibling)| json!({ "topic": topic, "parent": parent, key: sibling }),
                )
            }
        };
        if let Some(args) = args {
            self.run("topic.move", args);
            self.select_one(Some(topic));
        }
    }

    pub(crate) fn paint(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        layout: &SheetLayout,
        area: Rect,
        drop: Option<Drop>,
        lines: crate::relzone_canvas::RelLines<'_>,
    ) {
        let view = self.view;
        let center = area.center();
        let doc = self.session.doc();
        let point = |x: f32, y: f32| center + view.pan + Vec2::new(x, y) * view.zoom;
        crate::topic_text::observe_zoom(ui.ctx(), view.zoom);
        let line = (1.5 * view.zoom).clamp(0.6, 3.0);
        let selected = self.selected_key();
        let editing = self.editing.as_ref().and_then(|edit| doc.find(&edit.topic));

        let zen = self.zen_colors();
        painter.rect_filled(area, 0.0, zen.map_or(color32(layout.background), |p| p[0]));
        if let Some(paper) = layout.wallpaper.as_ref().filter(|_| zen.is_none()) {
            self.paint_wallpaper(painter, paper, area, point(0.0, 0.0));
        }
        // 背景纹理（与导出同一份几何：布局原点对齐）。格子太密时不画。
        if let Some(t) = layout.texture.as_ref().filter(|_| zen.is_none()) {
            let step = t.spacing * view.zoom;
            if step >= 5.0 {
                let ink = Color32::from_rgba_unmultiplied(
                    t.color.r,
                    t.color.g,
                    t.color.b,
                    (t.opacity * 255.0) as u8,
                );
                let origin = point(0.0, 0.0);
                let first = |lo: f32, o: f32| o - ((o - lo) / step).floor() * step;
                let (x0, y0) = (first(area.left(), origin.x), first(area.top(), origin.y));
                let cols = ((area.width() / step) as usize + 2).min(800);
                let rows = ((area.height() / step) as usize + 2).min(800);
                if t.dots {
                    // 点阵过密（超过四万个点）时不画，免得拖慢每一帧。
                    let (cols, rows) = if cols * rows > 40_000 {
                        (0, 0)
                    } else {
                        (cols, rows)
                    };
                    for i in 0..cols {
                        for j in 0..rows {
                            let at = Pos2::new(x0 + i as f32 * step, y0 + j as f32 * step);
                            painter.circle_filled(at, (1.2 * view.zoom).clamp(0.6, 2.5), ink);
                        }
                    }
                } else {
                    let stroke = Stroke::new(0.6, ink);
                    for i in 0..cols {
                        let x = x0 + i as f32 * step;
                        painter.line_segment(
                            [Pos2::new(x, area.top()), Pos2::new(x, area.bottom())],
                            stroke,
                        );
                    }
                    for j in 0..rows {
                        let y = y0 + j as f32 * step;
                        painter.line_segment(
                            [Pos2::new(area.left(), y), Pos2::new(area.right(), y)],
                            stroke,
                        );
                    }
                }
            }
        }
        let to_pos = |p: (f32, f32)| point(p.0, p.1);
        // 软件自己配色的文字按身后的颜色取色，和导出同一套规则。
        let zones = if zen.is_some() || self.growth_unfinished() {
            Vec::new()
        } else {
            crate::relzone_canvas::sheet_zones(doc, self.sheet)
        };
        let boundaries = match zen {
            Some(_) => &[],
            None => &self.viewport_index.boundaries[..],
        };
        let paper = match (zen, &layout.wallpaper) {
            (Some(p), _) => from32(p[0]),
            (None, Some(picture)) => picture.tint(layout.background),
            (None, None) => layout.background,
        };
        let behind = crate::relzone_canvas::backdrop(layout, paper, &zones, boundaries);
        // W8：专区（按层序）与外框体画在最底层，主题节点之前（与 SVG 导出同序）。
        if zen.is_none() {
            crate::relzone_canvas::paint_underlay(
                painter, &zones, boundaries, &behind, point, view.zoom,
            );
        }

        // 表格类结构的格线在最底层，分支线和主题画在它上面。
        crate::topic_text::paint_table_cells(painter, layout, &behind, view.zoom, |r| {
            view.to_screen(center, r)
        });

        // 联系线在分支线和主题下面，与 SVG 导出同序。
        if zen.is_none() {
            lines.paint_under(painter, layout, &point, view.zoom);
        }

        // 标注引线和概要均由布局层提供，避免重复画到父主题中心。
        let world = |p| Pos2::ZERO + (p - center - view.pan) / view.zoom;
        let viewport = Rect::from_two_pos(world(area.min), world(area.max)).expand(8.0 / view.zoom);
        let path = self.highlighted_path();
        for idx in self.viewport_index.links(viewport, layout.links.len()) {
            let link = &layout.links[idx];
            // 标出到中心的路：在分支线下面垫一条宽的强调色。
            let child = layout.nodes.get(link.node).map(|n| n.topic);
            if child.is_some_and(|k| path.contains(&k)) {
                let width = (link.width * view.zoom).clamp(0.6, 12.0) + 5.0;
                let glow = Stroke::new(width, SELECTION.gamma_multiply(0.45));
                for line in link.shape.flatten() {
                    let line = line.into_iter().map(to_pos).collect();
                    painter.add(egui::Shape::line(line, glow));
                }
            }
            let stroke = Stroke::new(
                (link.width * view.zoom).clamp(0.6, 12.0),
                zen.map_or(color32(link.color), |p| p[3]),
            );
            if let Some(arrow) = link.end_arrow(&layout.nodes) {
                painter.add(egui::Shape::convex_polygon(
                    arrow.map(to_pos).to_vec(),
                    stroke.color,
                    Stroke::NONE,
                ));
            }
            // 渐细分支线（与导出同一轮廓）。轮廓不一定是凸的，按相邻两点切成小四边形填。
            if let Some(outline) = link.taper_outline(&layout.nodes) {
                let n = outline.len() / 2;
                let points: Vec<Pos2> = outline.into_iter().map(to_pos).collect();
                if area.intersects(Rect::from_points(&points).expand(2.0)) {
                    for i in 0..n.saturating_sub(1) {
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                points[i],
                                points[i + 1],
                                points[2 * n - 2 - i],
                                points[2 * n - 1 - i],
                            ],
                            stroke.color,
                            Stroke::NONE,
                        ));
                    }
                }
                continue;
            }
            match link.pattern {
                mm_layout::LinePattern::None => continue,
                mm_layout::LinePattern::Solid => {}
                pattern => {
                    draw_patterned_link(painter, &area, link, pattern, stroke, to_pos);
                    continue;
                }
            }
            match &link.shape {
                mm_layout::Connector::Curve(points) => {
                    let points = points.map(to_pos);
                    // 两端都在画面外同一侧的连线不用画。
                    if !area.intersects(Rect::from_points(&points).expand(8.0)) {
                        continue;
                    }
                    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                        points,
                        false,
                        Color32::TRANSPARENT,
                        stroke,
                    ));
                }
                mm_layout::Connector::Polyline { points, .. } => {
                    let points: Vec<Pos2> = points.iter().copied().map(to_pos).collect();
                    if !area.intersects(Rect::from_points(&points).expand(2.0)) {
                        continue;
                    }
                    painter.add(egui::Shape::line(points, stroke));
                }
                mm_layout::Connector::Path(segments) => {
                    let mut at = Pos2::ZERO;
                    for segment in segments {
                        match *segment {
                            mm_layout::Seg::Move(p) => at = to_pos(p),
                            mm_layout::Seg::Line(p) => {
                                let to = to_pos(p);
                                painter.line_segment([at, to], stroke);
                                at = to;
                            }
                            mm_layout::Seg::Quad(control, p) => {
                                let to = to_pos(p);
                                painter.add(
                                    egui::epaint::QuadraticBezierShape::from_points_stroke(
                                        [at, to_pos(control), to],
                                        false,
                                        Color32::TRANSPARENT,
                                        stroke,
                                    ),
                                );
                                at = to;
                            }
                        }
                    }
                }
            }
        }

        let review = self.session.view().review.as_ref();
        let covered = review.map(|r| r.covered()).unwrap_or_default();
        let asking = review.and_then(|r| r.current());
        let mut faded = painter.clone();
        faded.multiply_opacity(0.28);
        for idx in self.viewport_index.nodes(viewport, layout.nodes.len()) {
            let node = &layout.nodes[idx];
            let rect = view.to_screen(center, node.rect);
            if !area.intersects(
                view.to_screen(center, node.occupied())
                    .expand(24.0 * view.zoom),
            ) {
                continue;
            }
            let painter = if self.is_dimmed(node.topic) {
                &faded
            } else {
                painter
            };
            let style = &node.style;
            if node.highlighted {
                crate::topic_text::paint_highlight(painter, rect, view.zoom);
            }
            let fill = zen.map_or_else(
                || style.fill.map_or(Color32::TRANSPARENT, color32),
                |p| p[1],
            );
            let border = match style.border_color {
                Some(border) if style.border_width > 0.0 => Stroke::new(
                    (style.border_width * view.zoom).clamp(0.6, 12.0),
                    zen.map_or(color32(border), |p| p[3]),
                ),
                _ => Stroke::NONE,
            };
            let underline = match style.underline_stroke() {
                (_, width) if width <= 0.0 => Stroke::NONE,
                (line, width) => Stroke::new(
                    (width * view.zoom).clamp(0.6, 12.0),
                    zen.map_or(color32(line), |p| p[3]),
                ),
            };
            let mut radius = 8.0 * view.zoom;
            if let Some(figure) = mm_layout::figure(style, node.rect) {
                // 双下划线、手绘下划线。
                let edge = if figure.faces.is_empty() {
                    underline
                } else {
                    border
                };
                paint_figure(painter, &figure, to_pos, fill, edge, style.border_pattern);
            } else {
                match mm_layout::outline(style.shape, node.rect) {
                    mm_layout::Outline::RoundRect { radius: r } => {
                        radius = r * view.zoom;
                        painter.rect(rect, radius, fill, border, StrokeKind::Inside);
                    }
                    mm_layout::Outline::Ellipse => {
                        painter.add(egui::epaint::EllipseShape {
                            center: rect.center(),
                            radius: rect.size() / 2.0,
                            fill,
                            stroke: border,
                            angle: 0.0,
                        });
                    }
                    mm_layout::Outline::Polygon(points) => {
                        painter.add(egui::Shape::convex_polygon(
                            points.into_iter().map(to_pos).collect(),
                            fill,
                            border,
                        ));
                    }
                    mm_layout::Outline::Underline => {
                        painter.line_segment([rect.left_bottom(), rect.right_bottom()], underline);
                    }
                }
            }
            let ink = zen.map_or_else(|| behind.title(node), |p| from32(p[2]));
            let text_color = color32(ink);
            if asking == Some(node.topic) {
                painter.rect_stroke(
                    rect.expand(3.0),
                    radius + 3.0,
                    Stroke::new(2.0, SELECTION),
                    StrokeKind::Outside,
                );
            }
            // 复习：盖住字、图和标记，只留盒子。
            if covered.contains(&node.topic) {
                painter.rect_filled(
                    rect.shrink2(Vec2::new(rect.width() * 0.12, rect.height() * 0.28)),
                    4.0 * view.zoom,
                    text_color.gamma_multiply(0.22),
                );
                continue;
            }

            let font = node.font_size * view.zoom;
            if font >= 3.0
                && editing != Some(node.topic)
                && let Some(topic) = doc.topic(node.topic)
            {
                let place = crate::topic_text::TitlePlace {
                    slot: view.to_screen(center, node.absolute(node.text)),
                    box_min: rect.min,
                    zoom: view.zoom,
                    text_color,
                    plain_color: zen.is_some(),
                };
                crate::topic_text::paint_title(painter, node, topic.title_str(), &place);
            }

            if let Some(picture) = &node.image {
                let slot = view.to_screen(center, node.absolute(picture.rect));
                let side = crate::image_loader::side_for(
                    slot.width().max(slot.height()) * painter.ctx().pixels_per_point(),
                );
                let texture = picture
                    .entry()
                    .and_then(|entry| self.images.best(entry, side));
                match texture {
                    Some(texture) => {
                        // 等比放进给它的位置里。
                        let size = texture.resolution_vec2();
                        let scale = (slot.width() / size.x).min(slot.height() / size.y);
                        painter.image(
                            texture.id(),
                            Rect::from_center_size(slot.center(), size * scale),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        painter.rect_stroke(
                            slot,
                            2.0,
                            Stroke::new(1.0, text_color.gamma_multiply(0.3)),
                            StrokeKind::Inside,
                        );
                    }
                }
                if picture.video {
                    let at = mm_layout::Rect {
                        x: slot.left(),
                        y: slot.top(),
                        w: slot.width(),
                        h: slot.height(),
                    };
                    let ((x, y), r, mark) = mm_layout::PlacedImage::play_mark(at);
                    painter.circle_filled(Pos2::new(x, y), r, Color32::from_black_alpha(140));
                    painter.add(egui::Shape::convex_polygon(
                        mark.map(|(x, y)| Pos2::new(x, y)).to_vec(),
                        Color32::WHITE,
                        Stroke::NONE,
                    ));
                }
            }
            // 排在前面的标记画在上层，所以倒着画。
            for marker in node.markers.iter().rev() {
                let cell = marker.size * view.zoom;
                let origin = rect.min + Vec2::new(marker.x, marker.y) * view.zoom;
                match mm_layout::topic_info_art(&marker.id, ink, doc, node.topic) {
                    Some(prims) => paint_prims(painter, origin, cell, prims),
                    None => paint_marker(painter, origin, cell, &marker.id),
                }
            }
            crate::topic_text::paint_note_and_task(
                painter,
                node,
                &behind,
                zen.map_or(style.fill, |p| {
                    let boxed = !matches!(
                        style.shape,
                        mm_layout::Shape::Underline
                            | mm_layout::Shape::Glyph(mm_layout::Glyph::DoubleUnderline)
                    );
                    boxed.then(|| from32(p[1]))
                }),
                rect.min,
                view.zoom,
            );

            if selected == Some(node.topic) || self.multiple.contains(&node.topic) {
                painter.rect_stroke(
                    rect.expand(3.0),
                    radius + 3.0,
                    Stroke::new(2.0, SELECTION),
                    StrokeKind::Outside,
                );
            }

            if let Some((added, rename)) = self.proposal_mark(node.topic) {
                let mut at = rect.left_top() - egui::vec2(0., 4.);
                for (visible, color, text) in [
                    (rename, Color32::from_rgb(174, 76, 15), "→".to_owned()),
                    (
                        added > 0,
                        Color32::from_rgb(12, 116, 81),
                        format!("+{added}"),
                    ),
                ] {
                    if visible {
                        let galley = painter.layout_no_wrap(
                            text,
                            egui::FontId::proportional(12.),
                            Color32::WHITE,
                        );
                        let size = galley.size() + egui::vec2(8., 4.);
                        let badge = Rect::from_min_size(at - egui::vec2(0., size.y), size);
                        painter.rect_filled(badge, 4., color);
                        painter.galley(badge.min + egui::vec2(4., 2.), galley, Color32::WHITE);
                        at.x += size.x + 2.;
                    }
                }
            }
            // 折叠标记：折叠时显示藏起来的数量，展开时只在选中的主题上显示。
            let folded = node.hidden > 0;
            if folded || (selected == Some(node.topic) && self.has_children(node)) {
                let (x, y) = node.badge_center(BADGE_GAP);
                let at = point(x, y);
                let r = BADGE_RADIUS * view.zoom;
                let color = zen.map_or(color32(style.line_color), |p| p[3]);
                painter.circle(at, r, Color32::WHITE, Stroke::new(line.min(1.5), color));
                let label = if folded {
                    node.hidden.to_string()
                } else {
                    "−".to_string()
                };
                if r >= 4.0 {
                    crate::topic_text::canvas_text(
                        painter,
                        at,
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(r * 1.2),
                        color32(behind.badge(from32(color))),
                    );
                }
            }
        }

        // 标记图例（#263）画在主题之上，几何与导出共用 mm_layout::legend_layout。
        if zen.is_none() && !self.growth_unfinished() {
            crate::topic_text::paint_legend(painter, doc, self.sheet, layout, view.zoom, |r| {
                view.to_screen(center, r)
            });
        }

        if let Some(drop) = drop {
            let stroke = Stroke::new(2.5, SELECTION);
            match drop {
                Drop::Child(index) => {
                    if let Some(node) = layout.nodes.get(index) {
                        painter.rect_stroke(
                            view.to_screen(center, node.rect).expand(4.0),
                            10.0 * view.zoom,
                            stroke,
                            StrokeKind::Outside,
                        );
                    }
                }
                Drop::Before(index) | Drop::After(index) => {
                    if let Some(node) = layout.nodes.get(index) {
                        let rect = view.to_screen(center, node.rect);
                        let y = if matches!(drop, Drop::Before(_)) {
                            rect.top() - 5.0
                        } else {
                            rect.bottom() + 5.0
                        };
                        painter.line_segment(
                            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                            stroke,
                        );
                    }
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }

    /// 指针是否落在选中概要的起点或终点拖动手柄上。
    fn summary_handle_at(
        &self,
        layout: &SheetLayout,
        view: View,
        center: Pos2,
        pos: Pos2,
    ) -> Option<SummaryEdge> {
        let summary = self.selected_key()?;
        let (_, _, start, end) = self.session.doc().summary_range(summary).ok()?;
        let geometry = summary_geometry(self.session.doc(), layout, summary, start, end)?;
        let world = world_at(center, view, pos);
        let within = |(x, y): (f32, f32)| {
            let (dx, dy) = (world.x - x, world.y - y);
            dx * dx + dy * dy <= (SUMMARY_HANDLE_RADIUS + 4.0).powi(2)
        };
        if within(geometry.start_point()) {
            Some(SummaryEdge::Start)
        } else if within(geometry.end_point()) {
            Some(SummaryEdge::End)
        } else {
            None
        }
    }

    /// 在概要范围的两端画拖动手柄。正在拖时按 `preview` 的临时范围画。
    fn paint_summary_handles(
        &self,
        ui: &egui::Ui,
        layout: &SheetLayout,
        area: Rect,
        preview: Option<SummaryGeometry>,
    ) {
        if !matches!(self.session.access(), Access::Editable) {
            return;
        }
        let Some(summary) = self.selected_key() else {
            return;
        };
        let geometry = match preview {
            Some(geometry) => geometry,
            None => {
                let Ok((_, _, start, end)) = self.session.doc().summary_range(summary) else {
                    return;
                };
                match summary_geometry(self.session.doc(), layout, summary, start, end) {
                    Some(geometry) => geometry,
                    None => return,
                }
            }
        };
        let center = area.center();
        let view = self.view;
        let at = |x: f32, y: f32| center + view.pan + Vec2::new(x, y) * view.zoom;
        let stroke = Stroke::new((1.5 * view.zoom).clamp(1.0, 3.0), SELECTION);
        let (sx, sy) = geometry.start_point();
        let (ex, ey) = geometry.end_point();
        // 括号：从被覆盖子主题的边缘伸到括号线，沿括号线连到另一端，再伸回去。
        let points = if geometry.vertical {
            vec![
                at(geometry.near, sy),
                at(geometry.bar, sy),
                at(geometry.bar, ey),
                at(geometry.near, ey),
            ]
        } else {
            vec![
                at(sx, geometry.near),
                at(sx, geometry.bar),
                at(ex, geometry.bar),
                at(ex, geometry.near),
            ]
        };
        ui.painter().add(egui::Shape::line(points, stroke));
        let radius = SUMMARY_HANDLE_RADIUS * view.zoom;
        for point in [at(sx, sy), at(ex, ey)] {
            ui.painter()
                .circle(point, radius, SELECTION, Stroke::new(1.5, Color32::WHITE));
        }
    }

    /// 正在编辑标题时，在主题的位置放一个输入框。中文输入法通过它工作。
    fn title_editor(&mut self, ui: &mut egui::Ui, layout: &SheetLayout, center: Pos2) {
        let Some(mut edit) = self.editing.take() else {
            return;
        };
        let node = self
            .session
            .doc()
            .find(&edit.topic)
            .and_then(|key| layout.nodes.iter().find(|n| n.topic == key));
        let Some(node) = node else {
            // 主题不在画面上（比如在折叠的分支里），放弃这次编辑。
            return;
        };
        use egui::{Key, KeyboardShortcut, Modifiers};
        let view = self.view;
        let rect = view.to_screen(center, node.rect);

        // 这几个键要赶在输入框之前拿走。Shift+Enter 留给输入框换行。
        let convert = ui.input_mut(|i| i.consume_key(Modifiers::ALT, Key::Enter));
        let (enter, escape, tab) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
                i.consume_key(Modifiers::NONE, Key::Tab),
            )
        });

        let width = rect.width().max(140.0 * view.zoom);
        let font = egui::FontId::proportional(node.font_size * view.zoom);
        let color = ui.visuals().text_color();
        let caret = edit.selection.as_ref().map(|s| s.end);
        let wrong = self.spelling.wrong(&self.session, &edit.text, caret);
        let mut placed = None;
        let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, width: f32| {
            // 这一帧刚打的字还没查过，位置可能对不上，先按没有错字排。
            let marks = if spelling::fits(buffer.as_str(), &wrong) {
                &wrong[..]
            } else {
                &[]
            };
            let job = spelling::job(buffer.as_str(), marks, &font, color, width);
            let galley = ui.painter().layout_job(job);
            placed = Some(galley.clone());
            galley
        };
        let margin = Vec2::new(node.pad_x, node.pad_y) * view.zoom;
        let editor = egui::TextEdit::multiline(&mut edit.text)
            .id_salt(("canvas-title", &edit.topic))
            .font(font.clone())
            .layouter(&mut layouter)
            .desired_rows(1)
            .desired_width(width)
            .margin(margin)
            // 编辑框用界面底色，不能沿用深色主题上的白字。提交后仍按导图样式绘制。
            .text_color(color)
            .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
            .lock_focus(true);
        let place = Rect::from_min_size(rect.min, Vec2::new(width, rect.height()));
        let response = ui.put(place, editor);
        // 给读屏软件一个名称。
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label(tr("主题标题")));
        if edit.focus {
            response.request_focus();
            edit.focus = false;
        }
        let previous = edit.selection.clone();
        edit.apply_caret(ui.ctx(), response.id);
        let picked = self.spelling.menu(
            &self.session,
            &response,
            &edit.text,
            placed.as_ref(),
            response.rect.min + margin,
        );
        // 右键菜单会拿走焦点，等它关了再把焦点还回来，不算编辑结束。
        let menu_open = self.spelling.menu_open();
        if let Some(picked) = picked {
            if let Some((range, word)) = self.spelling.apply(&mut self.session, picked)
                && edit.text.get(range.clone()).is_some()
            {
                edit.text.replace_range(range, &word);
            }
            edit.focus = true;
        }
        let part = edit
            .selection
            .clone()
            .filter(|r| !r.is_empty())
            .or(previous.filter(|r| !r.is_empty()));
        let part = part.filter(|_| !edit.markdown && !menu_open);
        let mut on_bar = false;
        if let Some(range) = part {
            let (format, over) = crate::title_format::bar(ui, response.rect);
            on_bar = over;
            if over {
                edit.selection = Some(range.clone());
            }
            if let Some(format) = format {
                let topic = edit.topic.clone();
                self.editing = Some(edit);
                self.format_part(&topic, range, format);
                return;
            }
        }
        // 正在点上面的格式按钮，不算编辑结束。
        if on_bar && response.lost_focus() {
            edit.focus = true;
        }
        let lost = response.lost_focus() && !menu_open && !edit.focus;
        if !escape
            && ((edit.text == "[["
                && (response.changed()
                    || self.selected_topic().is_some_and(|t| t.title_str() != "[[")))
                || (enter && edit.text.starts_with("[[") && edit.text.ends_with("]]")))
        {
            self.select_one(Some(edit.topic));
            self.open_knowledge(
                "knowledge.links",
                edit.text
                    .trim_start_matches("[[")
                    .trim_end_matches("]]")
                    .to_owned(),
            );
            return;
        }
        if !escape && mm_session::commands::title_tags::suffix(&edit.text).is_some() {
            if convert {
                let (command, field) = if edit.markdown {
                    ("topic.markdown", "markdown")
                } else {
                    ("topic.setTitle", "title")
                };
                if self
                    .run(
                        command,
                        serde_json::json!({"topic":edit.topic,(field):edit.text,"parseTags":true}),
                    )
                    .is_none()
                {
                    edit.focus = true;
                    self.editing = Some(edit);
                }
                return;
            }
            let note = tr("Alt + 回车添加 @负责人 和 #标签");
            let hint = ui.painter().layout_no_wrap(
                note.to_owned(),
                egui::FontId::proportional(12.),
                color,
            );
            let size = hint.size() + Vec2::new(12., 6.);
            let mut p = response.rect.left_bottom() + Vec2::new(0., 3.);
            let clip = ui.clip_rect();
            if p.y + size.y > clip.bottom() {
                p.y = response.rect.top() - size.y - 3.;
            }
            p.x = p.x.min(clip.right() - size.x).max(clip.left());
            let panel = Rect::from_min_size(p, size);
            ui.painter()
                .rect_filled(panel, 3., ui.visuals().window_fill());
            ui.painter().galley(p + Vec2::new(6., 3.), hint, color);
        }
        self.editing = Some(edit);

        if escape {
            self.cancel_edit();
        } else if tab {
            self.perform(Action::AddChild);
        } else if enter || lost {
            self.commit_edit();
        }
    }
}

pub(crate) fn hit_node(layout: &SheetLayout, view: View, center: Pos2, pos: Pos2) -> Option<usize> {
    let world = (pos - center - view.pan) / view.zoom;
    layout.nodes.iter().rposition(|node| {
        let r = node.rect;
        world.x >= r.x && world.x <= r.right() && world.y >= r.y && world.y <= r.bottom()
    })
}

fn world_at(center: Pos2, view: View, pos: Pos2) -> Vec2 {
    (pos - center - view.pan) / view.zoom
}

/// 被概要 `summary` 覆盖的普通子主题在布局里的下标，按文档顺序。
fn summary_child_nodes(
    doc: &mm_model::Document,
    layout: &SheetLayout,
    summary: mm_model::TopicKey,
) -> Option<Vec<usize>> {
    let (parent, _index, _, _) = doc.summary_range(summary).ok()?;
    let children = doc.topic(parent)?.children();
    children
        .iter()
        .map(|key| layout.nodes.iter().position(|node| node.topic == *key))
        .collect()
}

/// 一个主题连同它可见后代的并框：(min_x, min_y, max_x, max_y)。
fn subtree_bounds(layout: &SheetLayout, index: usize) -> (f32, f32, f32, f32) {
    let node = &layout.nodes[index];
    let mut bounds = (
        node.rect.x,
        node.rect.y,
        node.rect.x + node.rect.w,
        node.rect.y + node.rect.h,
    );
    for next in &layout.nodes[index + 1..] {
        if next.depth <= node.depth {
            break;
        }
        bounds.0 = bounds.0.min(next.rect.x);
        bounds.1 = bounds.1.min(next.rect.y);
        bounds.2 = bounds.2.max(next.rect.x + next.rect.w);
        bounds.3 = bounds.3.max(next.rect.y + next.rect.h);
    }
    bounds
}

/// 概要 `summary` 覆盖 `start..=end` 这些子主题时，画布上括号和手柄的几何。
/// 范围越界，或子主题不在布局里（比如父主题被折叠）时返回 `None`。
pub(crate) fn summary_geometry(
    doc: &mm_model::Document,
    layout: &SheetLayout,
    summary: mm_model::TopicKey,
    start: usize,
    end: usize,
) -> Option<SummaryGeometry> {
    let nodes = summary_child_nodes(doc, layout, summary)?;
    if start > end || end >= nodes.len() {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &index in &nodes[start..=end] {
        let (x0, y0, x1, y1) = subtree_bounds(layout, index);
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
    }
    let side = layout.nodes[*nodes.get(start)?].side;
    let (vertical, bar, near) = match side {
        mm_layout::Side::Left => (true, min_x - 10.0, min_x),
        mm_layout::Side::Right => (true, max_x + 10.0, max_x),
        mm_layout::Side::Up => (false, min_y - 10.0, min_y),
        mm_layout::Side::Down => (false, max_y + 10.0, max_y),
        mm_layout::Side::Center => (true, max_x + 10.0, max_x),
    };
    let (low, high) = if vertical {
        (min_y, max_y)
    } else {
        (min_x, max_x)
    };
    Some(SummaryGeometry {
        start,
        end,
        vertical,
        bar,
        near,
        low,
        high,
    })
}

/// 指针在世界坐标 `world` 指向的第几个普通子主题：取分支盒中线离得最近的那个。
fn summary_child_at(
    doc: &mm_model::Document,
    layout: &SheetLayout,
    summary: mm_model::TopicKey,
    world: Vec2,
) -> Option<usize> {
    let nodes = summary_child_nodes(doc, layout, summary)?;
    let side = layout.nodes[*nodes.first()?].side;
    let vertical = matches!(
        side,
        mm_layout::Side::Left | mm_layout::Side::Right | mm_layout::Side::Center
    );
    let mut best: Option<(usize, f32)> = None;
    for (index, &node) in nodes.iter().enumerate() {
        let (x0, y0, x1, y1) = subtree_bounds(layout, node);
        let distance = if vertical {
            (world.y - (y0 + y1) / 2.0).abs()
        } else {
            (world.x - (x0 + x1) / 2.0).abs()
        };
        if best.is_none_or(|(_, nearest)| distance < nearest) {
            best = Some((index, distance));
        }
    }
    best.map(|(index, _)| index)
}

/// 指针离开后清掉计时，停够 600 毫秒才展开目标。
fn unfold_after_hover(
    ctx: &egui::Context,
    hover: &mut Option<(mm_model::TopicKey, f64)>,
    target: Option<mm_model::TopicKey>,
) -> Option<mm_model::TopicKey> {
    let Some(key) = target else {
        *hover = None;
        return None;
    };
    let now = ctx.input(|i| i.time);
    if hover.is_none_or(|(previous, _)| previous != key) {
        *hover = Some((key, now + 0.6));
    }
    let (_, deadline) = (*hover)?;
    if now < deadline {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(deadline - now));
        return None;
    }
    *hover = None;
    Some(key)
}

/// 拖着第 `dragged` 个主题、指针在 `pos` 时会落到哪里。落在自己或自己的子树上无效。
fn drop_target(
    layout: &SheetLayout,
    view: View,
    center: Pos2,
    pos: Pos2,
    dragged: usize,
) -> Option<Drop> {
    let target = hit_node(layout, view, center, pos)?;
    let mut ancestor = Some(target);
    while let Some(index) = ancestor {
        if index == dragged {
            return None;
        }
        ancestor = layout.nodes.get(index)?.parent;
    }
    let node = layout.nodes.get(target)?;
    if node.parent.is_none() {
        return Some(Drop::Child(target));
    }
    let world_y = (pos.y - center.y - view.pan.y) / view.zoom;
    let fraction = (world_y - node.rect.y) / node.rect.h.max(1.0);
    Some(if fraction < 0.25 {
        Drop::Before(target)
    } else if fraction > 0.75 {
        Drop::After(target)
    } else {
        Drop::Child(target)
    })
}

fn guide_lines(moving: Rect, targets: impl Iterator<Item = Rect>) -> Vec<[Pos2; 2]> {
    let mut best = [None; 2];
    let mut distance = [f32::INFINITY; 2];
    for t in targets {
        for (axis, pairs) in [
            [
                (moving.center().x, t.center().x),
                (moving.left(), t.left()),
                (moving.right(), t.right()),
            ],
            [
                (moving.center().y, t.center().y),
                (moving.top(), t.top()),
                (moving.bottom(), t.bottom()),
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for (me, other) in pairs {
                let d = (me - other).abs();
                if d <= 4.0 && d < distance[axis] {
                    let span = moving.union(t);
                    distance[axis] = d;
                    best[axis] = Some(if axis == 0 {
                        [
                            Pos2::new(other, span.top()),
                            Pos2::new(other, span.bottom()),
                        ]
                    } else {
                        [
                            Pos2::new(span.left(), other),
                            Pos2::new(span.right(), other),
                        ]
                    });
                }
            }
        }
    }
    best.into_iter().flatten().collect()
}

/// 画虚线、点线等非实线的分支线：先把连线展平成折线，再按线样式切段。
fn draw_patterned_link(
    painter: &egui::Painter,
    area: &Rect,
    link: &mm_layout::Link,
    pattern: mm_layout::LinePattern,
    stroke: Stroke,
    to_pos: impl Fn((f32, f32)) -> Pos2,
) {
    for path in link.shape.flatten() {
        let points: Vec<Pos2> = path.into_iter().map(&to_pos).collect();
        if points.len() < 2 || !area.intersects(Rect::from_points(&points).expand(2.0)) {
            continue;
        }
        painter.extend(patterned(&points, pattern, stroke));
    }
}

/// 照 [`mm_layout::Figure`] 画：铺底、纹理、描线。凹形的面先切成三角形。
pub(crate) fn paint_figure(
    painter: &egui::Painter,
    figure: &mm_layout::Figure,
    to_pos: impl Fn((f32, f32)) -> Pos2,
    fill: Color32,
    stroke: Stroke,
    pattern: mm_layout::LinePattern,
) {
    let place = |points: &[(f32, f32)]| points.iter().map(|&p| to_pos(p)).collect::<Vec<Pos2>>();
    let edge = |points: Vec<Pos2>| {
        if stroke.width > 0.0 && pattern != mm_layout::LinePattern::None {
            painter.extend(patterned(&points, pattern, stroke));
        }
    };
    for face in &figure.faces {
        let mut points = place(face);
        if fill != Color32::TRANSPARENT && figure.hatch.is_empty() {
            let mut mesh = egui::Mesh::default();
            for &p in &points {
                mesh.colored_vertex(p, fill);
            }
            for t in mm_layout::triangulate(face) {
                mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
            }
            painter.add(mesh);
        }
        points.extend(points.first().copied());
        if figure.stroke_faces && stroke.width > 0.0 {
            edge(points);
        } else if figure.hatch.is_empty() && fill.a() == 255 {
            // 三角形的边没有抗锯齿，描一道同色细线盖住毛边。
            painter.add(egui::Shape::line(points, Stroke::new(1.0, fill)));
        }
    }
    let texture = Stroke::new((1.2 * stroke_zoom(&to_pos)).max(0.5), fill);
    for line in &figure.hatch {
        painter.add(egui::Shape::line(place(line), texture));
    }
    for line in &figure.lines {
        edge(place(line));
    }
}

/// 布局坐标里的一个单位在屏幕上有多长。
fn stroke_zoom(to_pos: impl Fn((f32, f32)) -> Pos2) -> f32 {
    to_pos((1.0, 0.0)).x - to_pos((0.0, 0.0)).x
}

/// 沿折线画虚线、点线等线型。
pub(crate) fn patterned(
    points: &[Pos2],
    pattern: mm_layout::LinePattern,
    stroke: Stroke,
) -> Vec<egui::Shape> {
    let dashes = pattern.dashes(stroke.width);
    if pattern == mm_layout::LinePattern::RoundDot {
        let spacing = dashes.get(1).copied().unwrap_or(2.5 * stroke.width);
        return egui::Shape::dotted_line(points, stroke.color, spacing, stroke.width / 2.0);
    }
    let lengths: Vec<f32> = dashes.iter().step_by(2).copied().collect();
    let gaps: Vec<f32> = dashes.iter().skip(1).step_by(2).copied().collect();
    if lengths.is_empty() || lengths.len() != gaps.len() {
        return vec![egui::Shape::line(points.to_vec(), stroke)];
    }
    egui::Shape::dashed_line_with_offset(points, stroke, &lengths, &gaps, 0.0)
}

#[cfg(test)]
mod guideline_tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect {
            min: Pos2 { x: x0, y: y0 },
            max: Pos2 { x: x1, y: y1 },
        }
    }

    #[test]
    fn no_targets_no_lines() {
        let m = rect(10.0, 10.0, 50.0, 50.0);
        let lines = guide_lines(m, std::iter::empty());
        assert!(lines.is_empty());
    }

    #[test]
    fn vertical_alignment() {
        let m = rect(100.0, 50.0, 140.0, 90.0);
        let t = rect(100.0, 200.0, 160.0, 240.0);
        let lines = guide_lines(m, [t].into_iter());
        assert_eq!(lines.len(), 1);
        assert!((lines[0][0].x - 100.0).abs() < 0.01);
    }

    #[test]
    fn horizontal_alignment() {
        let m = rect(50.0, 100.0, 90.0, 140.0);
        let t = rect(200.0, 100.0, 240.0, 160.0);
        let lines = guide_lines(m, [t].into_iter());
        assert_eq!(lines.len(), 1);
        assert!((lines[0][0].y - 100.0).abs() < 0.01);
    }

    #[test]
    fn both_axes_two_lines() {
        let m = rect(100.0, 100.0, 140.0, 140.0);
        let t = rect(100.0, 200.0, 160.0, 240.0);
        let other = rect(300.0, 103.0, 380.0, 175.0);
        let lines = guide_lines(m, [t, other].into_iter());
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn beyond_threshold_no_line() {
        let m = rect(100.0, 50.0, 140.0, 90.0);
        let t = rect(110.0, 200.0, 160.0, 240.0);
        let lines = guide_lines(m, [t].into_iter());
        assert!(lines.is_empty());
    }

    #[test]
    fn center_alignment() {
        let m = rect(100.0, 50.0, 140.0, 90.0);
        let t = rect(80.0, 200.0, 160.0, 240.0);
        let lines = guide_lines(m, [t].into_iter());
        assert_eq!(lines.len(), 1);
        assert!((lines[0][0].x - 120.0).abs() < 0.01);
    }
}
