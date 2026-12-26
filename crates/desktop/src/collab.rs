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
    preset: String,
    instruction: String,
    document: String,
    question: String,
    reply: String,
    reply_request: Option<String>,
    input: String,
    cursor: Option<String>,
    delta: Option<Value>,
    chosen: BTreeSet<usize>,
    preview: Value,
    marks: std::collections::HashMap<mm_model::TopicKey, (usize, bool)>,
    mark_revision: u64,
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
            "assist.question" => 4,
            "assist.intent" => 5,
            "assist.document" => 6,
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
        if !self.session.has_question()
            && !self.session.proposed()
            && self.session.agent_scope().is_none()
        {
            return;
        }
        egui::Panel::top("assist_pending").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.session.has_question() && ui.button(tr("分支问答…")).clicked() {
                    self.perform(Action::Workspace("assist.question"));
                }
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
        if p.tab == 4 && self.session.proposed() && !self.session.has_question() {
            p.tab = 1;
        }
        egui::Window::new(tr("AI 协作")).id(egui::Id::unique("assist_workspace")).open(&mut open).default_width(510.).show(ctx,|ui|{
            ui.horizontal_wrapped(|ui|{
                for (i,l) in ["分支上下文","修改建议","修改权限","操作记录","分支问答","自然语言操作","文档生成导图"].iter().enumerate(){ui.selectable_value(&mut p.tab,i,tr(l));}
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
                    ui.collapsing(tr("常用提示模板"),|ui|self.assist_presets(ui,&mut p,&modes));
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
                4=>self.branch_question(ui,&mut p),
                5|6=>self.compose_branch(ui,&mut p),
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
    fn compose_branch(&mut self, ui: &mut egui::Ui, p: &mut Panel) {
        let document = p.tab == 6;
        let Some(id) = self.selected_id() else {
            ui.weak(tr("请先选择主题"));
            return;
        };
        if let Some(t) = self
            .session
            .doc()
            .find(&id)
            .and_then(|k| self.session.doc().topic(k))
        {
            ui.strong(message(
                "目标分支 · {}",
                &[&crate::listed_title(t.title_str())],
            ));
        }
        if self.session.proposed() {
            if ui.button(tr("审阅 AI 建议…")).clicked() {
                p.tab = 1
            }
            return;
        }
        if self.session.has_question() {
            if ui.button(tr("查看或清除上一个请求")).clicked() {
                p.tab = 4
            }
            return;
        }
        let input = if document {
            &mut p.document
        } else {
            &mut p.instruction
        };
        let label = ui.label(tr(if document {
            "粘贴正文或 Markdown"
        } else {
            "希望怎样调整这条分支？"
        }));
        ui.add(
            egui::TextEdit::multiline(input)
                .desired_rows(if document { 7 } else { 3 })
                .desired_width(f32::INFINITY),
        )
        .labelled_by(label.id);
        ui.weak(tr(if document {
            "离线提取标题、列表和要点。仅生成主题，不保留原文格式。"
        } else {
            "例如：在设计下添加原型、验收；把设计改为交互设计"
        }));
        let available = !input.trim().is_empty() && self.editable();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(available, egui::Button::new(tr("离线生成建议")))
                .clicked()
            {
                let report = if document {
                    self.run("assist.document", json!({"topic":id,"text":input}))
                } else {
                    self.run("assist.intent", json!({"topic":id,"instruction":input}))
                };
                if report.is_some() {
                    p.tab = 1;
                }
            }
            if document
                && ui
                    .add_enabled(self.editable(), egui::Button::new(tr("从文档生成…")))
                    .clicked()
                && let Some(path) = self
                    .dialogs
                    .open_file("TXT / Markdown / Word", &["txt", "md", "markdown", "docx"])
                && self
                    .run("assist.document", json!({"topic":id,"path":path}))
                    .is_some()
            {
                p.tab = 1;
            }
        });
        ui.separator();
        ui.weak(tr(
            "仅将输入框的文字交给已连接的助手。提交后请让助手读取请求，不会自动调用模型。",
        ));
        if ui.add_enabled(available,egui::Button::new(tr("交给助手整理"))).clicked()
            && self.run("assist.ask",json!({"purpose":if document{"document"}else{"edit"},"topic":id,"instruction":input})).is_some(){
                p.tab=4;
        }
    }
    fn branch_question(&mut self, ui: &mut egui::Ui, p: &mut Panel) {
        let label = ui.label(tr("向已连接的助手提问"));
        ui.add(egui::TextEdit::multiline(&mut p.question).desired_rows(2))
            .labelled_by(label.id);
        ui.weak(tr(
            "仅保留最近一组问答。提交后请让助手读取问题，不会自动调用模型。",
        ));
        let Some(data) = self
            .session
            .run("assist.question", &Default::default())
            .ok()
        else {
            return;
        };
        let current = self.selected_id();
        let task = matches!(data["purpose"].as_str(), Some("document" | "edit"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !task && current.is_some() && !p.question.trim().is_empty(),
                    egui::Button::new(tr("提交分支问题")),
                )
                .clicked()
            {
                self.run(
                    "assist.ask",
                    json!({"topic":current,"instruction":p.question}),
                );
            }
            if self.session.has_question() && ui.button(tr("清除问答")).clicked() {
                self.run("assist.ask", json!({"clear":true}));
                p.question.clear();
            }
        });
        let request = data["request"].as_str();
        if request != p.reply_request.as_deref() || !data["answer"].is_null() {
            p.reply.clear();
            p.reply_request = request.map(str::to_owned);
        }
        if data["stale"] == true {
            ui.weak(tr("导图已经修改，请重新提问。"));
            return;
        }
        if let Some(asked) = data["instruction"].as_str() {
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(280.)
                .show(ui, |ui| {
                    ui.strong(asked);
                    if task {
                        ui.weak(tr(
                            "请让已连接的助手读取请求并提交建议，随后在修改建议中审阅。",
                        ));
                    } else if let Some(answer) = data["answer"]["text"].as_str() {
                        ui.label(answer);
                        for source in data["answer"]["sources"].as_array().into_iter().flatten() {
                            if let (Some(id), Some(title)) =
                                (source["topic"].as_str(), source["title"].as_str())
                                && ui
                                    .button(crate::listed_title(title))
                                    .on_hover_text(id)
                                    .clicked()
                            {
                                self.jump_to(id);
                            }
                        }
                    } else {
                        ui.weak(tr("等待助手读取并回答"));
                        let label = ui.label(tr("或在此粘贴回答"));
                        ui.add(egui::TextEdit::multiline(&mut p.reply).desired_rows(2))
                            .labelled_by(label.id);
                        if ui
                            .add_enabled(
                                current.is_some() && !p.reply.trim().is_empty(),
                                egui::Button::new(tr("引用当前选中主题并提交回答")),
                            )
                            .clicked()
                        {
                            self.run(
                                "assist.answer",
                                json!({"request":request,"text":p.reply,"sources":[current]}),
                            );
                        }
                    }
                });
        }
    }
    fn assist_presets(&mut self, ui: &mut egui::Ui, p: &mut Panel, modes: &[(&str, &str)]) {
        ui.weak(tr("仅在本机保存提示、模板和层数。同名更新，不含导图数据。"));
        ui.horizontal(|ui|{
          let label=ui.label(tr("模板名称"));
          ui.text_edit_singleline(&mut p.preset).labelled_by(label.id);
          if ui.add_enabled(!p.preset.trim().is_empty(),egui::Button::new(tr("保存提示模板"))).clicked(){
              self.run("assist.recipe",json!({"name":p.preset,"instruction":p.prompt,"shallow":p.shallow,"template":modes[p.template].1}));
          }
        });
        if let Some(items) = self
            .session
            .preference_value("assistPresets")
            .and_then(Value::as_array)
        {
            egui::ScrollArea::vertical()
                .max_height(90.)
                .id_salt("recipes")
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for v in items {
                            let Some(name) = v["name"].as_str() else {
                                continue;
                            };
                            if ui.button(name).clicked() {
                                p.prompt = v["instruction"].as_str().unwrap_or_default().to_owned();
                                p.preset = name.to_owned();
                                p.template = modes
                                    .iter()
                                    .position(|(_, key)| v["template"] == *key)
                                    .unwrap_or(0);
                                p.shallow = v["shallow"] == true;
                                p.notes = false;
                                p.cursor = None;
                                p.delta = None;
                            }
                        }
                    });
                });
        }
    }
    pub(super) fn proposal_mark(&self, key: mm_model::TopicKey) -> Option<(usize, bool)> {
        let p = self.collab.as_ref()?;
        if p.tab != 1
            || p.epoch != self.epoch
            || !self.session.proposed()
            || p.mark_revision != self.session.doc().revision()
        {
            return None;
        }
        p.marks.get(&key).copied()
    }
    fn review_proposal(&mut self, ui: &mut egui::Ui, p: &mut Panel) {
        p.marks.clear();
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
        ui.weak(tr(
            "绿色为新增，橙色为改名。勾选子项会带上上级，只采用勾选项。",
        ));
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
                                let mut at = i;
                                loop {
                                    p.chosen.insert(at);
                                    let Some(parent) = items[at]["parentIndex"]
                                        .as_u64()
                                        .map(|x| x as usize)
                                        .filter(|v| *v < at)
                                    else {
                                        break;
                                    };
                                    at = parent;
                                }
                            } else {
                                p.chosen.remove(&i);
                                for (child, v) in items.iter().enumerate().skip(i + 1) {
                                    if let Some(parent) = v["parentIndex"].as_u64()
                                        && !p.chosen.contains(&(parent as usize))
                                    {
                                        p.chosen.remove(&child);
                                    }
                                }
                            }
                        }
                        if !target.is_empty() && ui.small_button(tr("定位")).clicked() {
                            self.jump_to(target);
                        }
                    });
                }
            });
        if !stale {
            p.mark_revision = self.session.doc().revision();
            let mut targets = Vec::with_capacity(items.len());
            for (i, row) in items.iter().enumerate() {
                let key = row["topic"]
                    .as_str()
                    .and_then(|id| self.session.doc().find(id))
                    .or_else(|| {
                        row["parentIndex"]
                            .as_u64()
                            .and_then(|j| targets.get(j as usize).copied().flatten())
                    });
                targets.push(key);
                if let Some(k) = key
                    && p.chosen.contains(&i)
                {
                    let mark = p.marks.entry(k).or_default();
                    if row["kind"] == "rename" {
                        mark.1 = true;
                    } else {
                        mark.0 += 1;
                    }
                }
            }
            ui.weak(message(
                "已选 {} 项，涉及 {} 个原主题",
                &[&p.chosen.len(), &p.marks.len()],
            ));
        }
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
