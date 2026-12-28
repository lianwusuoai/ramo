//! 同一份导图的附加视图：主画布右边的分屏，和可以同时开几个的分支窗口。
//!
//! 每个视图有自己的根主题、位置、缩放和过滤，画法和主画布是同一套。文档、选区和折叠是共用的，
//! 改标题、拖动这些编辑回到主画布上做。

use crate::canvas::{SELECTION, hit_node};
use crate::filtering::Filtering;
use crate::i18n::{message, tr};
use crate::topic_text::{Zooming, swap_zooming};
use crate::viewport_index::ViewportIndex;
use crate::{App, View, measure, relzone_canvas};
use eframe::egui::{self, Pos2, Rect, Vec2};
use mm_layout::{Metrics, Only, SheetLayout, layout_only};
use mm_session::commands::{Filter, Shown};
use serde_json::json;
use std::sync::Arc;

/// 同时开着的分支窗口上限。每个窗口都要跟着编辑重新排版。
const MAX_WINDOWS: usize = 8;

/// 排版依据：文档版本、画布、预热帧、过滤要用的时间。
type Stamp = (u64, usize, u64, u64);

pub(crate) struct ExtraView {
    id: u64,
    epoch: u64,
    /// 当作根的主题。
    topic: String,
    view: View,
    fit: bool,
    layout: Option<SheetLayout>,
    index: ViewportIndex,
    stamp: Option<Stamp>,
    filter: Option<Filter>,
    shown: Option<Arc<Shown>>,
    zooming: Option<Zooming>,
    /// 缩放和主画布保持一样。
    linked: bool,
    /// 主画布换了选中的主题，这里跟着移过去。
    follow: bool,
    followed: Option<String>,
    /// 上一帧画在哪里。
    area: Rect,
}

/// 视图上点到了什么，由主画布接着处理。
#[derive(Default)]
struct Clicked {
    topic: Option<String>,
    edit: bool,
    fold: Option<String>,
}

impl App {
    /// 主题在附加视图里画在什么位置：先是右边的分屏，再是各个分支窗口。没画出来的不算。
    pub fn topic_in_views(&self, id: &str) -> Vec<Option<Rect>> {
        let key = self.session.doc().find(id);
        self.split_view
            .iter()
            .chain(&self.branch_views)
            .map(|v| {
                let nodes = &v.layout.as_ref()?.nodes;
                let node = nodes.iter().find(|n| Some(n.topic) == key)?;
                Some(v.view.to_screen(v.area.center(), node.rect))
            })
            .collect()
    }

    /// 以这个主题为根打开附加视图：`docked` 放在主画布右边，否则单开一个窗口。
    pub(crate) fn open_view(&mut self, topic: String, docked: bool) {
        if !docked && self.branch_views.len() >= MAX_WINDOWS {
            self.status = Some(message("最多同时开 {} 个分支窗口", &[&MAX_WINDOWS]));
            return;
        }
        // 编号只求和开着的不同，关掉的可以再用，窗口位置也就沿用下来。
        let id = (1..)
            .find(|id| self.branch_views.iter().all(|v| v.id != *id))
            .unwrap_or_default();
        let next = ExtraView {
            id,
            epoch: self.epoch,
            topic,
            view: View::default(),
            fit: true,
            layout: None,
            index: ViewportIndex::default(),
            stamp: None,
            filter: None,
            shown: None,
            zooming: None,
            linked: false,
            follow: false,
            followed: self.selected.clone(),
            area: Rect::NOTHING,
        };
        if docked {
            self.compare_reader = None;
            self.split_view = Some(next);
        } else {
            self.branch_views.push(next);
        }
    }

    /// 文档或过滤变了就重新排这个视图。根主题已经不在时返回假。
    fn refresh_view(&self, ctx: &egui::Context, v: &mut ExtraView) -> bool {
        let doc = self.session.doc();
        let Some(root) = doc.find(&v.topic).filter(|_| v.epoch == self.epoch) else {
            return false;
        };
        let Some(sheet) = doc.sheet_of(root) else {
            return false;
        };
        let warmup = match self.dimensions {
            Some(_) => 0,
            None => self.frames.min(8),
        };
        // 条件里可能有「几天内」，过滤时每分钟重算一次。
        let minute = match v.filter {
            Some(_) => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.as_secs() / 60),
            None => mm_layout::dates::today(),
        };
        let stamp = (doc.revision(), sheet, warmup, minute);
        if v.stamp == Some(stamp) && v.layout.is_some() {
            return true;
        }
        let direct = measure::EguiMeasurer::new(ctx);
        let measurer: &dyn mm_layout::TextMeasurer = match &self.dimensions {
            Some(m) => m,
            None => &direct,
        };
        if v.filter.is_none()
            && let Some(before) = v.stamp
            && (before.1, before.2, before.3) == (stamp.1, stamp.2, stamp.3)
            && let Some(layout) = v.layout.as_mut()
            && let Some(changed) = layout.refresh_edit(doc, sheet, before.0, measurer)
        {
            v.stamp = Some(stamp);
            if changed && let Some(layout) = &v.layout {
                v.index = ViewportIndex::build(layout);
            }
            return true;
        }
        v.shown = v.filter.as_ref().and_then(|f| {
            let mut shown = self.session.filter_with(sheet, f)?;
            // 当根的主题不符合条件也要留着，否则整个视图是空的。
            if !shown.kept.contains(&root) {
                shown = shown.with(doc, &[root]);
                shown.bridges.insert(root);
            }
            Some(Arc::new(shown))
        });
        let hide = v.filter.as_ref().is_some_and(|f| f.hide);
        let whole = doc.sheets().get(sheet).is_some_and(|s| s.root == root);
        v.layout = layout_only(
            doc,
            sheet,
            (!whole).then_some(root),
            measurer,
            &Metrics::default(),
            v.layout.take(),
            v.shown.as_deref().filter(|_| hide).map(|s| Only {
                kept: &s.kept,
                open: &s.open,
            }),
        );
        v.index = v
            .layout
            .as_ref()
            .map(ViewportIndex::build)
            .unwrap_or_default();
        v.stamp = Some(stamp);
        v.layout.is_some()
    }

    /// 主画布右边的分屏。
    pub(crate) fn split_panel(&mut self, ui: &mut egui::Ui) {
        let Some(mut v) = self.split_view.take() else {
            return;
        };
        if !self.refresh_view(ui.ctx(), &mut v) {
            return;
        }
        let mut close = false;
        let mut other = None;
        let mut clicked = Clicked::default();
        egui::Panel::right("split-view")
            .default_size(410.)
            .size_range(220.0..=900.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("打开对照导图…")).clicked() {
                        other = self.dialogs.open();
                    }
                    close = ui.button(tr("关闭对照")).clicked();
                    ui.checkbox(&mut v.linked, tr("同步缩放"));
                });
                if v.linked {
                    v.view.set_zoom(self.view.zoom, None);
                }
                let before = v.view.zoom;
                clicked = self.view_body(ui, &mut v);
                if v.linked && (v.view.zoom - before).abs() > 0.0001 {
                    self.view.set_zoom(v.view.zoom, None);
                    self.view.fit_requested = false;
                    self.session.sync_zoom(self.view.zoom);
                }
            });
        if !close {
            self.split_view = Some(v);
        }
        if let Some(path) = other {
            self.compare_file(path);
        }
        self.view_clicked(clicked);
    }

    /// 全部分支窗口。
    pub(crate) fn branch_windows(&mut self, ctx: &egui::Context) {
        for mut v in std::mem::take(&mut self.branch_views) {
            if !self.refresh_view(ctx, &mut v) {
                continue;
            }
            let mut open = true;
            let mut clicked = Clicked::default();
            let name = self.view_name(&v);
            let title = format!("{name} · {}", tr("分支独立窗口"));
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of(("branch-view", v.id)),
                egui::ViewportBuilder::default()
                    .with_title(&title)
                    .with_inner_size([680., 480.]),
                |ui, class| {
                    if class == egui::ViewportClass::EmbeddedWindow {
                        // 系统不给开新窗口时，框架已经在主窗口里套好了一层。
                        open = !ui.button(tr("关闭")).clicked();
                        clicked = self.view_body(ui, &mut v);
                    } else {
                        open = !ui.input(|i| i.viewport().close_requested());
                        egui::CentralPanel::default()
                            .show(ui, |ui| clicked = self.view_body(ui, &mut v));
                    }
                },
            );
            if open {
                self.branch_views.push(v);
            }
            self.view_clicked(clicked);
        }
    }

    fn view_name(&self, v: &ExtraView) -> String {
        let doc = self.session.doc();
        doc.find(&v.topic)
            .and_then(|k| doc.topic(k))
            .map(|t| crate::listed_title(t.title_str()))
            .unwrap_or_default()
    }

    fn view_clicked(&mut self, clicked: Clicked) {
        if let Some(id) = clicked.fold {
            self.commit_edit();
            self.run("topic.setFolded", json!({ "topic": id }));
        }
        if let Some(id) = clicked.topic {
            self.commit_edit();
            self.jump_to(&id);
            // 这一下就是从视图里点的，不用再把视图移过去。
            for v in self.branch_views.iter_mut().chain(&mut self.split_view) {
                v.followed = Some(id.clone());
            }
            if clicked.edit && self.editable() {
                self.pending_front = true;
                self.start_edit(&id, None);
            }
        }
    }

    /// 一个视图的工具条和画布。
    fn view_body(&mut self, ui: &mut egui::Ui, v: &mut ExtraView) -> Clicked {
        ui.horizontal_wrapped(|ui| {
            for (label, factor) in [("−", 0.8), ("+", 1.25)] {
                if ui.button(label).clicked() {
                    v.view.zoom_by(factor, None);
                }
            }
            v.fit |= ui.button(tr("适应分支")).clicked();
            let selected = self.selected_id().filter(|id| *id != v.topic);
            let root = ui.add_enabled(selected.is_some(), egui::Button::new(tr("看选中的分支")));
            if root.clicked()
                && let Some(id) = selected
            {
                v.topic = id;
                v.filter = None;
                v.stamp = None;
                v.fit = true;
            }
            if v.filter.is_some() {
                if ui.button(tr("取消这里的过滤")).clicked() {
                    v.filter = None;
                    v.stamp = None;
                }
            } else {
                let doc = self.session.doc();
                let sheet = v.stamp.and_then(|s| doc.sheets().get(s.1)).map(|s| &s.id);
                let now = self.session.view().filter.as_ref();
                let now = now.filter(|f| Some(&f.sheet) == sheet).cloned();
                let button = egui::Button::new(tr("沿用当前过滤"));
                let hint = tr("把主画布现在的过滤条件留在这个视图里，之后两边互不影响");
                if ui
                    .add_enabled(now.is_some(), button)
                    .on_hover_text(hint)
                    .on_disabled_hover_text(hint)
                    .clicked()
                {
                    v.filter = now;
                    v.stamp = None;
                }
            }
            ui.checkbox(&mut v.follow, tr("跟着选中走"));
            ui.weak(tr("单击定位，双击编辑标题"));
        });
        if v.stamp.is_none() && !self.refresh_view(ui.ctx(), v) {
            return Clicked::default();
        }
        self.view_canvas(ui, v)
    }

    fn view_canvas(&mut self, ui: &mut egui::Ui, v: &mut ExtraView) -> Clicked {
        let mut clicked = Clicked::default();
        let size = ui.available_size().max(egui::vec2(80., 80.));
        let (area, sense) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let (Some(layout), Some((_, sheet, ..))) = (v.layout.take(), v.stamp) else {
            return clicked;
        };
        v.area = area;
        let center = area.center();
        if std::mem::take(&mut v.fit) {
            let b = layout.bounds;
            let zoom = ((area.width() - 32.) / b.w.max(1.))
                .min((area.height() - 32.) / b.h.max(1.))
                .min(1.5);
            v.view.set_zoom(zoom, None);
            v.view.pan = -egui::vec2(b.x + b.w / 2., b.y + b.h / 2.) * v.view.zoom;
        }
        if v.followed != self.selected {
            v.followed.clone_from(&self.selected);
            let node = self
                .selected_key()
                .filter(|_| v.follow)
                .and_then(|key| layout.nodes.iter().find(|n| n.topic == key));
            if let Some(r) = node.map(|n| n.rect)
                && !area.shrink(24.).contains_rect(v.view.to_screen(center, r))
            {
                v.view.pan = -egui::vec2(r.x + r.w / 2., r.y + r.h / 2.) * v.view.zoom;
            }
        }
        v.view.pan += sense.drag_delta();
        if sense.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            if scroll.is_finite() {
                v.view.pan += scroll;
            }
            if zoom.is_finite() && zoom > 0. && zoom != 1. {
                let at = sense.hover_pos().map(|p| p - center);
                v.view.zoom_by(zoom, at);
            }
        }

        // 主画布的画法全靠下面这几样状态，画这个视图时换上它自己的，画完换回来。
        let filtering = Filtering::fixed(v.filter.clone(), v.shown.clone());
        let filtering = std::mem::replace(&mut self.filtering, filtering);
        let main_view = std::mem::replace(&mut self.view, v.view);
        let main_sheet = std::mem::replace(&mut self.sheet, sheet);
        std::mem::swap(&mut self.viewport_index, &mut v.index);
        let (focus, editing) = (self.focus_branch.take(), self.editing.take());
        let zooming = swap_zooming(ui.ctx(), v.zooming.take());

        let painter = ui.painter_at(area);
        self.view_paint(ui, &painter, &layout, area);
        if let Some(pos) = sense.interact_pointer_pos().filter(|_| sense.clicked()) {
            let name = |i: usize| self.id_of(layout.nodes.get(i)?.topic);
            clicked.fold = self.hit_badge(&layout, v.view, center, pos).and_then(name);
            if clicked.fold.is_none() {
                clicked.topic = hit_node(&layout, v.view, center, pos).and_then(name);
                clicked.edit = sense.double_clicked();
            }
        }
        if sense.has_focus() {
            let stroke = egui::Stroke::new(1.5, SELECTION);
            painter.rect_stroke(area, 0., stroke, egui::StrokeKind::Inside);
        }

        v.zooming = swap_zooming(ui.ctx(), zooming);
        (self.focus_branch, self.editing) = (focus, editing);
        std::mem::swap(&mut self.viewport_index, &mut v.index);
        self.sheet = main_sheet;
        self.view = main_view;
        self.filtering = filtering;
        v.layout = Some(layout);
        clicked
    }

    fn view_paint(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        layout: &SheetLayout,
        area: Rect,
    ) {
        self.images.receive(ui.ctx());
        self.request_images(ui.ctx(), layout, area);
        let doc = self.session.doc();
        let mut rels = relzone_canvas::sheet_relationships(doc, self.sheet, layout);
        if self.session.view().rel_view != "all" {
            let around = self.selected_topics();
            let mut routes = layout.relationships.iter();
            rels.retain(|_| routes.next().is_some_and(|r| self.shows_rel(r, &around)));
        }
        let lines = relzone_canvas::RelLines {
            rels: &rels,
            jumps: None,
            selection: &[],
            live: None,
        };
        self.paint(ui, painter, layout, area, None, lines);
        if self.zen_colors().is_some() {
            return;
        }
        let origin: Pos2 = area.center() + self.view.pan;
        let zoom = self.view.zoom;
        relzone_canvas::paint_overlay(
            painter,
            doc,
            self.sheet,
            layout,
            |x, y| origin + Vec2::new(x, y) * zoom,
            zoom,
            &relzone_canvas::OverlayState {
                boundaries: &self.viewport_index.boundaries,
                zone_selection: None,
                boundary_selection: None,
                lines,
                drag_preview: None,
                resize_preview: None,
            },
        );
    }
}
