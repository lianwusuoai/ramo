//! 工作台与阅读视图。分屏保留左侧原画布，辅助窗口只读。
use crate::{
    Action, App,
    i18n::{message, tr},
};
use eframe::egui::{self, Vec2};
use serde_json::{Value, json};
use std::collections::HashMap;

fn strval(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn num(v: &Value) -> f32 {
    v.as_f64().unwrap_or_default() as f32
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(super) struct Panel {
    epoch: u64,
    revision: u64,
    mode: &'static str,
    topic: String,
    name: String,
    data: Value,
}
pub(super) struct Reader {
    epoch: u64,
    revision: u64,
    args: Value,
    data: Value,
    geometry: Geometry,
    split: bool,
    linked: bool,
    pan: Vec2,
    scale: f32,
}
impl App {
    pub(super) fn open_project(&mut self, mode: &'static str) {
        let Some(topic) = self.selected_id().or_else(|| {
            let sheet = self.session.doc().sheets().get(self.sheet)?;
            self.session.doc().topic(sheet.root).map(|t| t.id.clone())
        }) else {
            return;
        };
        let name = self
            .session
            .doc()
            .find(&topic)
            .and_then(|k| self.session.doc().topic(k))
            .map(|t| t.title_str().chars().take(48).collect())
            .unwrap_or_default();
        let args = json!({"topic":topic});
        let revision = self.session.doc().revision();
        if matches!(mode, "project.split" | "project.window") {
            if let Some(mut data) = self.run(mode, args.clone()) {
                let reader = Some(Reader {
                    epoch: self.epoch,
                    revision,
                    args,
                    geometry: Geometry::extract(&mut data),
                    split: mode == "project.split",
                    linked: false,
                    data,
                    pan: Vec2::ZERO,
                    scale: 1.,
                });
                if mode == "project.split" {
                    self.compare_reader = reader
                } else {
                    self.branch_reader = reader
                }
            }
            return;
        }
        let data = match mode {
            "project.repeat" | "project.number" => Value::Null,
            "project.progress" => {
                let Some(v) = self.run(mode, args) else {
                    return;
                };
                v
            }
            _ => {
                let Some(v) = self.run(mode, json!({})) else {
                    return;
                };
                v
            }
        };
        self.project = Some(Panel {
            epoch: self.epoch,
            revision,
            mode,
            topic,
            name,
            data,
        });
    }
    pub(super) fn project_window(&mut self, ctx: &egui::Context) {
        self.reader_window(ctx);
        let Some(mut p) = self.project.take().filter(|p| p.epoch == self.epoch) else {
            return;
        };
        let mut open = true;
        let mut end = false;
        let title = match p.mode {
            "project.repeat" => "重复任务",
            "project.week" => "任务周报",
            "project.number" => "分支分级编号",
            "project.views" => "阅读位置",
            "project.progress" => "分支进度",
            "project.criticalPath" => "关键路径",
            "project.risks" => "甘特图风险",
            "project.health" => "导图健康检查",
            _ => "今日工作台",
        };
        if p.revision != self.session.doc().revision() {
            let args = if p.mode == "project.progress" {
                json!({"topic":p.topic})
            } else {
                json!({})
            };
            if !matches!(p.mode, "project.number" | "project.repeat") {
                let Some(v) = self.run(p.mode, args) else {
                    return;
                };
                p.data = v;
            }
            p.revision = self.session.doc().revision();
        }
        egui::Window::new(tr(title))
            .id(egui::Id::unique("project-tools"))
            .default_width(440.)
            .open(&mut open)
            .show(ctx, |ui| {
                end = self.project_controls(ui, &mut p);
            });
        if open && !end {
            self.project = Some(p);
        }
    }

    fn project_controls(&mut self, ui: &mut egui::Ui, p: &mut Panel) -> bool {
        let mut end = false;
        match p.mode {
            "project.repeat" => {
                ui.strong(&p.name);
                ui.label(tr(
                    "完成后生成下一期，沿用截止日、标题和优先级。无截止日从今天开始。",
                ));
                ui.horizontal_wrapped(|ui| {
                    for (key, label) in [
                        ("daily", "每日"),
                        ("weekly", "每周"),
                        ("monthly", "每月"),
                        ("off", "停止重复"),
                    ] {
                        if ui.button(tr(label)).clicked() {
                            end = self
                                .run(p.mode, json!({"topic":p.topic,"frequency":key}))
                                .is_some();
                        }
                    }
                });
            }
            "project.number" => {
                ui.strong(&p.name);
                ui.label(tr("为下级主题设置分级编号，顺序调整后自动更新。"));
                for (b, label) in [(true, "应用分级编号"), (false, "移除下级编号")] {
                    if ui.button(tr(label)).clicked() {
                        end = self
                            .run(p.mode, json!({"topic":p.topic,"enabled":b}))
                            .is_some();
                    }
                }
            }
            "project.week" => {
                if ui.button(tr("复制周报")).clicked() {
                    self.copy_text = Some(strval(&p.data["markdown"]).into());
                    end = true;
                }
                egui::ScrollArea::vertical()
                    .max_height(390.)
                    .show(ui, |ui| {
                        ui.label(strval(&p.data["markdown"]));
                    });
            }
            "project.views" => {
                let save = ui
                    .horizontal(|ui| {
                        let label = ui.label(tr("名称"));
                        ui.text_edit_singleline(&mut p.name).labelled_by(label.id);
                        ui.button(tr("保存阅读位置")).clicked()
                    })
                    .inner;
                if save {
                    let item = json!({
                        "topic":self.selected_id().unwrap_or_else(||p.topic.clone()), "name":p.name,
                        "x":self.view.pan.x,"y":self.view.pan.y,"zoom":self.view.zoom
                    });
                    if self.run("project.saveView", item).is_some() {
                        p.data = self.run("project.views", json!({})).unwrap_or_default();
                    }
                }
                ui.weak(tr("同名位置将更新为当前视图。"));
                egui::ScrollArea::vertical()
                    .max_height(320.)
                    .show(ui, |ui| {
                        for v in list(&p.data["items"]) {
                            if ui.button(strval(&v["name"])).clicked()
                                && let Some(row) =
                                    self.run("project.restoreView", json!({"name":v["name"]}))
                            {
                                self.leave_branch();
                                self.jump_to(strval(&row["topic"]));
                                self.view.pan = egui::vec2(num(&row["x"]), num(&row["y"]));
                                self.view.zoom = num(&row["zoom"]);
                                self.session.sync_zoom(self.view.zoom);
                                self.view.fit_requested = false;
                                self.center_root = false;
                                self.reveal = None;
                                end = true;
                            }
                        }
                    });
            }
            _ => {
                if p.mode == "project.progress" {
                    ui.strong(&p.name);
                    ui.add(
                        egui::ProgressBar::new(num(&p.data["percent"]) / 100.).text(message(
                            "完成 {} / {} · 平均进度 {}%",
                            &[&p.data["done"], &p.data["count"], &p.data["percent"]],
                        )),
                    );
                }
                if p.mode == "project.criticalPath" {
                    let days = num(&p.data["durationMs"]) / 86_400_000.;
                    ui.strong(format!("{}  {days:.2}", tr("时长（天）")));
                    ui.weak(tr(
                        "按工时和依赖计算，不计固定日期和休息日。缺少工时按一天算。",
                    ));
                    if p.data["ignored"] != 0 {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            message("未计入的依赖 {}", &[&p.data["ignored"]]),
                        );
                    }
                }
                if p.mode == "project.today" || p.mode == "project.risks" {
                    ui.horizontal(|ui| {
                        ui.heading(strval(&p.data["date"]));
                        if !self.session.view().gantt_open && ui.button(tr("打开甘特图")).clicked()
                        {
                            self.perform(Action::Gantt);
                            end = true;
                        }
                    });
                }
                let rows = list(&p.data["items"]);
                if rows.is_empty() {
                    ui.weak(tr("没有匹配结果"));
                }
                egui::ScrollArea::vertical()
                    .max_height(360.)
                    .show(ui, |ui| {
                        for (index, row) in rows.iter().enumerate() {
                            ui.push_id(index, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if p.mode == "project.criticalPath" {
                                        let days = |k: &str| num(&row[k]) / 86_400_000.;
                                        ui.monospace(format!(
                                            "{:.2} → {:.2}",
                                            days("startMs"),
                                            days("finishMs")
                                        ));
                                    }
                                    if row["late"] == true {
                                        ui.colored_label(ui.visuals().warn_fg_color, tr("逾期"));
                                    }
                                    if let Some(d) = row["due"].as_str() {
                                        ui.weak(d);
                                    }
                                    if let Some(k) = row["kind"].as_str() {
                                        ui.label(tr(match k {
                                            "empty" => "空标题",
                                            "position" => "坐标异常",
                                            "resource" => "缺少附件",
                                            "overlap" => "位置重合",
                                            _ => "失效链接",
                                        }));
                                    }
                                    let label = strval(&row["title"]);
                                    if ui
                                        .button(if label.trim().is_empty() {
                                            tr("定位主题")
                                        } else {
                                            label
                                        })
                                        .clicked()
                                    {
                                        self.jump_to(strval(&row["topic"]));
                                        end = true;
                                    }
                                    if row["done"] == true {
                                        ui.label("✓");
                                    } else if p.mode == "project.today"
                                        && self.editable()
                                        && ui.button(tr("标记完成")).clicked()
                                    {
                                        self.run("todo.check", json!({"topic":row["topic"]}));
                                    }
                                });
                                let waiting = list(&row["waiting"]);
                                if !waiting.is_empty() {
                                    ui.weak(message(
                                        "前置任务未完成或不存在 · {}",
                                        &[&waiting
                                            .iter()
                                            .map(strval)
                                            .collect::<Vec<_>>()
                                            .join("、")],
                                    ));
                                }
                            });
                        }
                        if p.mode == "project.today" {
                            ui.separator();
                            ui.strong(tr("最近编辑"));
                            for v in list(&p.data["recent"]) {
                                ui.weak(tr(strval(v)));
                            }
                        }
                    });
            }
        }
        end
    }
    fn update_reader(&mut self, r: &mut Reader) -> bool {
        let rev = self.session.doc().revision();
        if r.revision != rev && r.args["path"].is_null() {
            let Some(mut v) = self.run("project.split", r.args.clone()) else {
                return false;
            };
            r.geometry = Geometry::extract(&mut v);
            r.data = v;
            r.revision = rev;
        }
        true
    }
    pub(super) fn compare_panel(&mut self, ui: &mut egui::Ui) {
        let Some(mut r) = self.compare_reader.take().filter(|r| r.epoch == self.epoch) else {
            return;
        };
        if !self.update_reader(&mut r) {
            return;
        }
        let mut close = false;
        egui::Panel::right("compare-reader")
            .default_size(410.)
            .size_range(220.0..=900.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr("打开对照导图…")).clicked()
                        && let Some(path) = self.dialogs.open()
                    {
                        self.replace_reader(&mut r, json!({"path":path}));
                    }
                    if ui.button(tr("关闭对照")).clicked() {
                        close = true;
                    }
                });
                if let Some(path) = r.args["path"].as_str() {
                    ui.weak(
                        std::path::Path::new(path)
                            .file_name()
                            .and_then(|v| v.to_str())
                            .unwrap_or(path),
                    );
                    let mut args = r.args.clone();
                    let count = r.data["sheets"].as_u64().unwrap_or(1);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr("重新加载")).clicked() {
                            self.replace_reader(&mut r, args.clone())
                        }
                        if count > 1 {
                            let mut page = r.data["sheet"].as_u64().unwrap_or_default() + 1;
                            if ui
                                .add(egui::DragValue::new(&mut page).range(1..=count))
                                .changed()
                            {
                                args["sheet"] = json!(page - 1);
                                self.replace_reader(&mut r, args);
                            }
                            ui.label(format!("/ {count}"));
                        }
                    });
                }
                ui.checkbox(&mut r.linked, tr("同步缩放"));
                let linked = r.linked.then_some(self.view.zoom);
                let response = r.draw(ui, linked);
                if r.linked && (response.zoom - self.view.zoom).abs() > 0.0001 {
                    self.view.set_zoom(response.zoom, None);
                    self.view.fit_requested = false;
                    self.session.sync_zoom(self.view.zoom);
                }
                if r.args["path"].is_null()
                    && let Some((id, double)) = response.selected
                {
                    self.commit_edit();
                    self.jump_to(&id);
                    if double && self.editable() {
                        self.start_edit(&id, None);
                    }
                }
            });
        if !close {
            self.compare_reader = Some(r)
        }
    }
    fn replace_reader(&mut self, r: &mut Reader, args: Value) {
        if let Some(mut data) = self.run("project.split", args.clone()) {
            r.args = args;
            r.geometry = Geometry::extract(&mut data);
            r.data = data;
            r.scale = 1.;
            r.pan = Vec2::ZERO;
        }
    }
    fn reader_window(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.branch_reader.take().filter(|r| r.epoch == self.epoch) else {
            return;
        };
        if !self.update_reader(&mut r) {
            return;
        }
        let mut open = true;
        let title = tr("分支独立窗口");
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("branch-reader"),
            egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size([680., 480.]),
            |ui, class| {
                if class == egui::ViewportClass::EmbeddedWindow {
                    egui::Window::new(title)
                        .default_size([480., 320.])
                        .open(&mut open)
                        .show(ui.ctx(), |ui| r.draw(ui, None));
                } else {
                    open = !ui.input(|i| i.viewport().close_requested());
                    egui::CentralPanel::default().show(ui, |ui| r.draw(ui, None));
                }
            },
        );
        if open {
            self.branch_reader = Some(r)
        }
    }
}
struct ReaderHit {
    zoom: f32,
    selected: Option<(String, bool)>,
}
struct NodeBox {
    id: String,
    title: String,
    center: Vec2,
    size: Vec2,
}
struct Geometry {
    nodes: Vec<NodeBox>,
    lines: Vec<(Vec2, Vec2)>,
}
impl Geometry {
    // 仅布局更新时解析一次。拖动画布时不再解析 JSON 或重建父节点索引。
    fn extract(data: &mut Value) -> Self {
        let rows = data["nodes"].take();
        let nodes = list(&rows)
            .iter()
            .map(|n| NodeBox {
                id: strval(&n["id"]).to_owned(),
                title: strval(&n["title"]).to_owned(),
                center: egui::vec2(num(&n["x"]), num(&n["y"])),
                size: egui::vec2(num(&n["width"]), num(&n["height"])),
            })
            .collect::<Vec<_>>();
        let positions = nodes
            .iter()
            .map(|n| (n.id.as_str(), n.center))
            .collect::<HashMap<_, _>>();
        let lines = list(&rows)
            .iter()
            .zip(&nodes)
            .filter_map(|(n, node)| {
                let p = positions.get(n["parent"].as_str()?)?;
                Some((*p, node.center))
            })
            .collect();
        Self { nodes, lines }
    }
}
impl Reader {
    fn draw(&mut self, ui: &mut egui::Ui, linked: Option<f32>) -> ReaderHit {
        let mut fit = false;
        let original = self.scale;
        ui.horizontal_wrapped(|ui| {
            if ui.button("−").clicked() {
                self.scale /= 1.25;
            }
            if ui.button("+").clicked() {
                self.scale *= 1.25;
            }
            if ui.button(tr("适应分支")).clicked() {
                fit = true;
                self.scale = 1.;
                self.pan = Vec2::ZERO;
            }
            ui.weak(tr(if self.args["path"].is_null() && self.split {
                "单击定位，双击编辑标题"
            } else {
                "只读 · 拖动平移，滚轮缩放"
            }));
        });
        let (area, sense) = ui.allocate_exact_size(
            ui.available_size().max(egui::vec2(80., 80.)),
            egui::Sense::click_and_drag(),
        );
        self.pan += sense.drag_delta();
        if sense.hovered() {
            let factor = ui.input(|i| (i.smooth_scroll_delta.y * 0.003).exp() * i.zoom_delta());
            let prev = self.scale;
            self.scale = (self.scale * factor).clamp(0.1, 1024.);
            if let Some(at) = sense.hover_pos() {
                self.pan += (at - area.center() - self.pan) * (1. - self.scale / prev);
            }
        }
        self.scale = self.scale.clamp(0.1, 1024.);
        let painter = ui.painter_at(area);
        let map = &self.data;
        let base = ((area.width() - 16.) / num(&map["width"]).max(1.))
            .min((area.height() - 16.) / num(&map["height"]).max(1.))
            .clamp(0.00001, 1.5);
        let zoom = if let Some(prev) = linked {
            let z = if fit {
                base
            } else {
                prev * (self.scale / original)
            };
            self.scale = 1.;
            z.clamp(0.1, 4.)
        } else {
            base * self.scale
        };
        let origin = area.center() + self.pan - egui::vec2(num(&map["x"]), num(&map["y"])) * zoom;
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
        for &(a, b) in &self.geometry.lines {
            let points = [origin + a * zoom, origin + b * zoom];
            if area.intersects(egui::Rect::from_two_pos(points[0], points[1])) {
                painter.line_segment(points, stroke);
            }
        }
        let mut selected = None;
        for n in &self.geometry.nodes {
            let block = egui::Rect::from_center_size(origin + n.center * zoom, n.size * zoom);
            if !area.intersects(block) {
                continue;
            }
            if sense.clicked()
                && sense
                    .interact_pointer_pos()
                    .is_some_and(|p| block.contains(p))
            {
                selected = Some((n.id.clone(), sense.double_clicked()));
            }
            painter.rect_filled(block, 5., ui.visuals().faint_bg_color);
            painter.rect_stroke(
                block,
                5.,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
            if zoom > 0.22 {
                let title = n.title.as_str();
                let font = egui::FontId::proportional((13. * zoom).clamp(4., 64.));
                let galley = painter.layout(
                    title.into(),
                    font,
                    ui.visuals().text_color(),
                    (block.width() - 4.).max(1.),
                );
                painter.with_clip_rect(block.intersect(area)).galley(
                    block.center() - galley.size() / 2.,
                    galley,
                    ui.visuals().text_color(),
                );
            }
        }
        ReaderHit { zoom, selected }
    }
}
