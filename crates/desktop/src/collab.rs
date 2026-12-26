//! 当前文档的协作面板。仅用户点击时才写剪贴板或采用建议。
use crate::{
    Action, App,
    i18n::{message, tr},
};
use eframe::egui;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Panel {
    epoch: u64,
    tab: usize,
    notes: bool,
    template: usize,
    shallow: bool,
    prompt: String,
    input: String,
    cursor: Option<String>,
    delta: Option<Value>,
    chosen: BTreeSet<usize>,
    preview: Value,
}
impl App {
    pub(super) fn workspace(&mut self, id: &'static str) {
        self.commit_edit();
        if id.starts_with("project.") {
            self.open_project(id);
            return;
        }
        if id.starts_with("knowledge.") {
            self.open_knowledge(id, String::new());
            return;
        }
        if id == "assist.context" {
            if let Some(topic) = self.selected_id()
                && let Some(v) = self.run(id, json!({"topic":topic}))
            {
                self.copy_text = v["text"].as_str().map(str::to_owned);
                self.status = Some(
                    tr(if self.session.private_branch() {
                        "仅复制标题和层级"
                    } else {
                        "已复制分支内容，含纯文本备注和任务"
                    })
                    .into(),
                );
            }
            return;
        }
        let tab = match id {
            "assist.pending" => 1,
            "assist.scope" => 2,
            "assist.log" => 3,
            _ => 0,
        };
        let mut p = self
            .collab
            .take()
            .filter(|p| p.epoch == self.epoch)
            .unwrap_or_else(|| Panel {
                epoch: self.epoch,
                notes: true,
                ..Default::default()
            });
        p.tab = tab;
        self.collab = Some(p);
    }
    pub(super) fn collab_bar(&mut self, ui: &mut egui::Ui) {
        if !self.session.proposed() && self.session.agent_scope().is_none() {
            return;
        }
        egui::Panel::top("assist_pending").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.session.proposed() && ui.button(tr("审阅 AI 建议…")).clicked() {
                    self.perform(Action::Workspace("assist.pending"));
                }
                if self.session.agent_scope().is_some()
                    && ui
                        .button(tr(if self.session.private_branch() {
                            "AI 私密模式"
                        } else {
                            "已限制 AI 写入"
                        }))
                        .clicked()
                {
                    self.perform(Action::Workspace("assist.scope"));
                }
            });
        });
    }
    pub(super) fn collab_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.collab.take().filter(|p| p.epoch == self.epoch) else {
            return;
        };
        let mut open = true;
        egui::Window::new(tr("AI 协作")).id(egui::Id::unique("assist_workspace")).open(&mut open).default_width(510.).show(ctx,|ui|{
            ui.horizontal_wrapped(|ui|{
                for (i,l) in ["分支上下文","修改建议","修改权限","操作记录"].iter().enumerate(){ui.selectable_value(&mut p.tab,i,tr(l));}
            });
            ui.separator();
            let current=self.selected_id();
            match p.tab {
                0=>{
                    let ids=if self.multiple.is_empty(){current.iter().cloned().collect()}else{self.multiple_ids()};
                    ui.strong(message("已选 {} 个主题",&[&ids.len()]));
                    ui.label(tr("选择一个主题，复制该分支及折叠内容。不会自动发送。"));
                    let private=self.session.private_branch();
                    if private {p.notes=false;ui.strong(tr("仅复制标题和层级"));}
                    let changed=ui.add_enabled(!private,egui::Checkbox::new(&mut p.notes,tr("包含纯文本备注"))).changed();
                    let depth_changed=ui.checkbox(&mut p.shallow,tr("只取选中主题和两层下级")).changed();
                    if changed || depth_changed || p.delta.as_ref().is_some_and(|d|d["root"].as_str()!=current.as_deref()){
                        p.cursor=None;p.delta=None;
                    }
                    let prompt_label=ui.label(tr("给助手的要求（可选）"));
                    ui.text_edit_singleline(&mut p.prompt).labelled_by(prompt_label.id);
                    let modes=[("原始数据","outline"),("提炼摘要","summarize"),("制定计划","plan"),("检查遗漏","review"),("整理层级","organize"),("扩写分支","expand")];
                    ui.horizontal_wrapped(|ui|{for (i,(label,_)) in modes.iter().enumerate(){ui.selectable_value(&mut p.template,i,tr(label));}});
                    ui.horizontal_wrapped(|ui|{
                        let mut args=json!({"topic":current,"template":modes[p.template].1,"notes":p.notes,"instruction":p.prompt});
                        if p.shallow {args["depth"]=json!(2);}
                        if ui.add_enabled(current.is_some(),egui::Button::new(tr("复制 AI 上下文"))).clicked()
                            && let Some(v)=self.run("assist.context",args){
                            self.copy_text=v["text"].as_str().map(str::to_owned);
                            p.cursor=v["cursor"].as_str().map(str::to_owned);
                            p.delta=Some(json!({"total":v["total"],"root":v["root"]}));
                        }
                        if ui.add_enabled(p.cursor.is_some(),egui::Button::new(tr("复制上次分支的变化"))).clicked()
                            && let Some(v)=self.run("assist.changes",json!({"since":p.cursor})){
                            self.copy_text=Some(v.to_string());
                            p.cursor=v["cursor"].as_str().map(str::to_owned);
                            p.delta=Some(v);
                        }
                    });
                    if let Some(v)=&p.delta{
                        ui.weak(message("已复制 · 分支共 {} 个主题",&[&v["total"]]));
                        if v["topics"].is_array(){
                            ui.label(message("新增或修改 {} 项，删除 {} 项",&[&v["topics"].as_array().map_or(0,Vec::len),&v["removed"].as_array().map_or(0,Vec::len)]));
                        }
                    }
                }
                1=>self.review_proposal(ui,&mut p),
                2=>{
                    ui.label(tr("私密模式仅对本窗口的 Agent 通道生效，不影响其他进程访问文件。"));
                    if self.session.private_branch(){ui.strong(tr("AI 私密模式"));}
                    ui.label(tr("仅共享授权分支的标题、层级和 ID。隐藏备注与任务，所有改动均需审阅。"));
                    if ui.add_enabled(current.is_some(),egui::Button::new(tr("仅分享分支标题并审阅建议"))).clicked(){
                        self.run("assist.scope",json!({"topic":current,"private":true}));
                        p.cursor=None;p.delta=None;p.notes=false;
                    }
                    ui.separator();
                    if let Some(id)=self.session.agent_scope(){
                        let title=self.session.doc().find(id).and_then(|k|self.session.doc().topic(k)).map_or(id,|t|t.title_str());
                        ui.strong(title);
                        if ui.button(tr("解除写入限制")).clicked(){self.run("assist.scope",json!({}));p.cursor=None;p.delta=None;}
                    }
                    ui.label(tr("仅限制写入时，助手可读整图，能直接修改授权分支的标题和备注、添加子主题。"));
                    if ui.add_enabled(current.is_some(),egui::Button::new(tr("只允许修改选中分支"))).clicked(){self.run("assist.scope",json!({"topic":current}));p.cursor=None;p.delta=None;}
                }
                _=>{
                    ui.weak(tr("最近 100 次文档修改，客户端名称由对方提供。关闭文档后清空。"));
                    if let Some(v)=self.run("assist.log",json!({})){
                        egui::ScrollArea::vertical().max_height(330.).show(ui,|ui|{
                            for entry in v["entries"].as_array().into_iter().flatten().rev(){
                                ui.strong(format!("{} · {} · #{}",entry["client"].as_str().filter(|s|!s.is_empty()).unwrap_or("MCP"),entry["command"].as_str().unwrap_or_default(),entry["revision"]));
                                for line in entry["changes"].as_array().into_iter().flatten(){ui.label(line.as_str().unwrap_or_default());}
                                ui.separator();
                            }
                        });
                    }
                }
            }
        });
        if open {
            self.collab = Some(p);
        }
    }
    fn review_proposal(&mut self, ui: &mut egui::Ui, p: &mut Panel) {
        if !self.session.proposed() {
            ui.label(tr("在此粘贴 JSON 建议数组，或让助手调用 assist.propose。"));
            ui.add(
                egui::TextEdit::multiline(&mut p.input)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .hint_text(r#"[{"kind":"add","topic":"id","title":"…"}]"#),
            );
            if ui.button(tr("导入建议")).clicked() {
                match serde_json::from_str::<Value>(&p.input) {
                    Ok(v) => {
                        if self.run("assist.propose", json!({"items":v})).is_some() {
                            p.input.clear();
                        }
                    }
                    Err(e) => self.status = Some(e.to_string()),
                }
            }
            return;
        }
        let Ok(report) = self.session.run("assist.pending", &Default::default()) else {
            return;
        };
        if p.preview != report["preview"] {
            p.chosen.clear();
            p.preview = report["preview"].clone();
        }
        let stale = report["stale"] == true;
        if stale {
            ui.colored_label(ui.visuals().warn_fg_color, tr("建议已过期，请重新生成"));
        }
        ui.strong(report["client"].as_str().unwrap_or_default());
        ui.weak(tr("只采用勾选项，其余丢弃。新增子项须同时勾选上级。"));
        let items = report["items"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        egui::ScrollArea::vertical()
            .max_height(300.)
            .show(ui, |ui| {
                for (i, row) in items.iter().enumerate() {
                    let mut on = p.chosen.contains(&i);
                    let op = if row["kind"] == "add" { "＋" } else { "→" };
                    let label = format!(
                        "{}  {} {op} {}",
                        i + 1,
                        row["before"].as_str().unwrap_or_default(),
                        row["title"].as_str().unwrap_or_default()
                    );
                    let target = row["topic"].as_str().unwrap_or_default();
                    ui.horizontal_wrapped(|ui| {
                        if ui.checkbox(&mut on, label).on_hover_text(target).changed() {
                            if on {
                                p.chosen.insert(i);
                            } else {
                                p.chosen.remove(&i);
                            }
                        }
                        if !target.is_empty() && ui.small_button(tr("定位")).clicked() {
                            self.jump_to(target);
                        }
                    });
                }
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("全选")).clicked() {
                p.chosen = (0..items.len()).collect();
            }
            if ui
                .add_enabled(
                    !stale && !p.chosen.is_empty() && self.editable(),
                    egui::Button::new(tr("采用选中建议")),
                )
                .clicked()
            {
                self.run(
                    "assist.apply",
                    json!({"indices":p.chosen,"preview":p.preview}),
                );
            } else if ui.button(tr("丢弃建议")).clicked() {
                self.run("assist.dismiss", json!({}));
            }
        });
    }
}
