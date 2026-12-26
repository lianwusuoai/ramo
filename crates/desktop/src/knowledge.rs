//! 知识工具。目录扫描后台执行，关闭窗口时中断。
use crate::{
    App,
    i18n::{message, tr},
};
use eframe::egui;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
};

struct Worker {
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<Value, String>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
pub(super) struct Panel {
    epoch: u64,
    revision: u64,
    mode: &'static str,
    source: Option<String>,
    folder: Option<PathBuf>,
    worker: Option<Worker>,
    result: Value,
    versions: Vec<Value>,
    version: Option<String>,
    name: String,
    label: String,
    query: String,
    state: usize,
    incoming: bool,
    notes: bool,
    vectors: Option<PathBuf>,
    focus: bool,
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
impl App {
    pub(super) fn open_knowledge(&mut self, id: &'static str, query: String) {
        let mut p = Panel {
            epoch: self.epoch,
            revision: self.session.doc().revision(),
            mode: id,
            source: self.selected_id(),
            folder: None,
            worker: None,
            result: Value::Null,
            versions: Vec::new(),
            version: None,
            name: String::new(),
            label: String::new(),
            query,
            state: 0,
            incoming: false,
            notes: false,
            vectors: None,
            focus: true,
        };
        self.refresh_knowledge(&mut p);
        self.knowledge = Some(p);
    }
    fn refresh_knowledge(&mut self, p: &mut Panel) {
        p.revision = self.session.doc().revision();
        p.result = Value::Null;
        let semantic = matches!(p.mode, "knowledge.semantic" | "knowledge.recommend");
        if p.mode == "knowledge.semantic" && p.query.trim().is_empty() {
            p.worker = None;
            return;
        }
        if semantic || matches!(p.mode, "knowledge.graph" | "knowledge.similar") {
            let related = p.mode == "knowledge.recommend";
            let args = json!({"topic":p.source,"query":p.query,"folder":p.folder,"notes":p.notes,"vectors":p.vectors});
            let doc = self.session.doc().clone();
            let path = self.session.path().map(PathBuf::from);
            let root = if p.mode == "knowledge.similar" {
                p.source.clone()
            } else {
                None
            };
            let dir = p.folder.clone();
            let (tx, rx) = channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let stop = cancel.clone();
            let start = std::thread::Builder::new()
                .name("knowledge".into())
                .spawn(move || {
                    let output = if semantic && let Some(args) = args.as_object() {
                        mm_session::scan_semantic(&doc, path.as_deref(), args, related, &|| {
                            stop.load(Ordering::Relaxed)
                        })
                    } else {
                        mm_session::scan_knowledge(
                            &doc,
                            path.as_deref(),
                            dir.as_deref(),
                            root.as_deref(),
                            &|| stop.load(Ordering::Relaxed),
                        )
                    };
                    let _ = tx.send(output.map_err(|e| e.to_string()));
                });
            if let Err(e) = start {
                self.status = Some(e.to_string());
                return;
            }
            p.worker = Some(Worker { cancel, result: rx });
            return;
        }
        let args = match p.mode {
            "knowledge.index" => {
                let mut args = json!({"query":p.query});
                if p.incoming && p.source.is_some() {
                    args["target"] = json!(p.source);
                }
                if !p.label.is_empty() {
                    args["label"] = json!(p.label);
                }
                if p.state > 0 {
                    args["state"] = json!(["", "todo", "done"][p.state]);
                }
                args
            }
            "knowledge.history" => json!({"topic":p.source}),
            "knowledge.links" => json!({"query":p.query}),
            "knowledge.collection" if !p.name.is_empty() => json!({"name":p.name}),
            _ => json!({}),
        };
        if let Some(v) = self.run(p.mode, args) {
            if p.mode == "knowledge.history" {
                p.versions = list(&v["versions"]).to_vec();
                p.version = None;
            }
            p.result = v;
        }
    }
    pub(super) fn knowledge_window(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.knowledge.take().filter(|v| v.epoch == self.epoch) else {
            return;
        };
        let mut open = true;
        let mut finish = false;
        if let Some(w) = p.worker.take() {
            match w.result.try_recv() {
                Ok(Ok(report)) => p.result = report,
                Ok(Err(e)) => self.status = Some(e),
                Err(TryRecvError::Empty) => {
                    p.worker = Some(w);
                    ctx.request_repaint_after(std::time::Duration::from_millis(75));
                }
                Err(_) => self.status = Some(tr("未能检查").into()),
            }
        }
        let title = match p.mode {
            "knowledge.index" => "标签与组合搜索…",
            "knowledge.semantic" => "跨图语义搜索…",
            "knowledge.recommend" => "智能知识关联…",
            "knowledge.graph" => "导图关系图谱…",
            "knowledge.similar" => "相似主题…",
            "knowledge.collection" => "智能收藏…",
            "knowledge.links" => "双链搜索…",
            "knowledge.history" => "分支历史…",
            _ => "孤立主题…",
        };
        egui::Window::new(tr(title)).id(egui::Id::unique("knowledge")).default_width(500.).open(&mut open).show(ctx,|ui|{
            if p.revision!=self.session.doc().revision(){
                if matches!(p.mode,"knowledge.collection"|"knowledge.index") {self.refresh_knowledge(&mut p);}
                else {if ui.button(tr("导图已修改，请重新检查")).clicked(){self.refresh_knowledge(&mut p);} return;}
            }
            match p.mode{
                "knowledge.semantic"|"knowledge.recommend"=>{
                    self.semantic_controls(ui,&mut p);
                    if p.worker.is_some(){ui.spinner();return}
                }
                "knowledge.similar"|"knowledge.graph"=>{
                    ui.horizontal(|ui|{
                        if ui.button(tr("另查文件夹…")).clicked() && let Some(dir)=self.dialogs.pick_folder(){
                            p.folder=Some(dir);self.refresh_knowledge(&mut p);
                        }
                        if ui.button(tr("重新检查")).clicked(){self.refresh_knowledge(&mut p);}
                    });
                    if let Some(dir)=&p.folder{ui.weak(dir.display().to_string());}
                    if p.worker.is_some(){ui.spinner();return;}
                    let failed=list(&p.result["unreadable"]);
                    if !failed.is_empty(){ui.colored_label(ui.visuals().warn_fg_color,message("未能检查 {} 份文件",&[&failed.len()])).on_hover_text(failed.iter().map(string).collect::<Vec<_>>().join("\n"));}
                    if p.mode=="knowledge.graph"{
                        draw_graph(ui,&p.result);
                    }else{ui.weak(tr("按标题相似度排列，只列出前 200 条。"));}
                }
                "knowledge.index"=>self.index_controls(ui,&mut p),
                "knowledge.collection"=>self.collection_controls(ui,&mut p),
                "knowledge.links"=>{
                    let prompt=ui.weak(tr("选择目标建立双向链接。已有链接不会被覆盖。"));
                    let field=ui.text_edit_singleline(&mut p.query).labelled_by(prompt.id);
                    if std::mem::take(&mut p.focus){field.request_focus();}
                    if field.changed(){self.refresh_knowledge(&mut p);}
                }
                "knowledge.history"=>{
                    ui.weak(tr("选一个本地版本查看分支，恢复时保留当前内容。"));
                    if p.versions.is_empty(){ui.label(tr("暂无本地版本"));}
                    ui.horizontal_wrapped(|ui|{
                        for (i,v) in p.versions.iter().enumerate(){
                            let day=mm_session::day_text(v["time"].as_i64().unwrap_or_default()/86400);
                            if ui.selectable_label(p.version.as_deref()==v["id"].as_str(),format!("{} · {day} UTC",i+1)).clicked(){
                                p.version=v["id"].as_str().map(str::to_owned);
                                p.result=self.run("knowledge.history",json!({"topic":p.source,"version":p.version})).unwrap_or_default();
                            }
                        }
                    });
                    if p.result["present"]==false{ui.label(tr("该版本没有此分支"));}
                    if p.result["present"]==true && self.editable() && ui.button(tr("恢复分支副本")).clicked()
                        && let Some(v)=self.run("knowledge.restore",json!({"topic":p.source,"version":p.version})){
                        self.jump_to(string(&v["topic"]));finish=true;
                    }
                }
                _=>{ui.weak(tr("列出没有链接、关系线、笔记、任务或标签的叶子主题，供人工检查。"));}
            }
            if p.result["incomplete"]==true{ui.weak(tr("未全部列出，请缩小检查范围"));}
            let rows=if p.mode=="knowledge.graph"{list(&p.result["edges"])}else{list(&p.result["items"])};
            if rows.is_empty() && p.result.is_object() && p.result["versions"].is_null() && p.result["rules"].is_null(){ui.weak(tr("没有匹配结果"));}
            egui::ScrollArea::vertical().max_height(265.).show(ui,|ui|{
                for (i,row) in rows.iter().enumerate(){
                    let id=string(&row["topic"]);
                    let path=string(&row["source"]);
                    let target=string(&row["path"]);
                    if p.mode=="knowledge.links" && Some(id)==p.source.as_deref(){continue;}
                    ui.push_id(i,|ui|{
                        let title=crate::listed_title(string(&row["title"]));
                        let name=|s:&str|Path::new(s).file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        let context=if !target.is_empty(){format!("{} → {}",name(path),name(target))}
                            else{format!("{}  {}  {}",name(path),string(&row["sheet"]),string(&row["under"]))};
                        ui.horizontal_wrapped(|ui|{
                            if let Some(score)=row["score"].as_u64(){
                                if row["reason"].is_string(){ui.strong(score.to_string());}else{ui.strong(format!("{score}%"));}
                            }
                            if p.mode=="knowledge.history"{ui.label(title);}
                            else if p.mode=="knowledge.links"{
                                let clear=|id:&str|self.session.doc().find(id).and_then(|k|self.session.doc().topic(k)).is_some_and(|t|!t.extra.contains_key("href"));
                                let enabled=self.editable() && clear(id) && p.source.as_deref().is_some_and(clear);
                                if ui.add_enabled(enabled,egui::Button::new(title)).on_hover_text(id).clicked(){
                                    finish=self.run("insert.topicLink",json!({"topic":p.source,"target":id,"backlink":true})).is_some();
                                }
                            }else if ui.button(title).on_hover_text(id).clicked(){
                                if row["current"]==false{self.go_to(path.into(),Some(id.into()));}
                                else{self.jump_to(id);}
                                finish=true;
                            }
                            ui.weak(context).on_hover_text(format!("{path}\n{target}"));
                            if let Some(reason)=row["reason"].as_str(){
                                ui.weak(reason);
                                if p.mode=="knowledge.recommend" && let Some(source)=p.source.as_deref(){
                                    let clear=|id:&str|self.session.doc().find(id).and_then(|k|self.session.doc().topic(k)).is_some_and(|t|!t.extra.contains_key("href"));
                                    let other=row["current"]==false;
                                    let enabled=self.editable()&&clear(source)&&(other||clear(id));
                                    if ui.add_enabled(enabled,egui::Button::new(tr(if other{"跨图链接"}else{"建立双链"}))).on_disabled_hover_text(tr("已有链接不会被覆盖")).clicked(){
                                        finish=if other{self.run("insert.mapLink",json!({"topic":source,"path":path,"target":id})).is_some()}
                                            else{self.run("insert.topicLink",json!({"topic":source,"target":id,"backlink":true})).is_some()};
                                    }
                                }
                            }
                        });
                    });
                }
            });
        });
        if open && !finish {
            self.knowledge = Some(p);
        }
    }
    fn semantic_controls(&mut self, ui: &mut egui::Ui, p: &mut Panel) {
        let related = p.mode == "knowledge.recommend";
        let mut search = false;
        if related {
            if let Some(t) = p
                .source
                .as_deref()
                .and_then(|id| self.session.doc().find(id))
                .and_then(|k| self.session.doc().topic(k))
            {
                ui.strong(message(
                    "参考主题 · {}",
                    &[&crate::listed_title(t.title_str())],
                ));
            }
        } else {
            let label = ui.label(tr("输入概念或短语，如“项目预算”"));
            let field = ui.text_edit_singleline(&mut p.query).labelled_by(label.id);
            if std::mem::take(&mut p.focus) {
                field.request_focus();
            }
            if field.changed() {
                p.result = Value::Null;
                p.worker = None;
            }
            search = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("另查文件夹…")).clicked()
                && let Some(dir) = self.dialogs.pick_folder()
            {
                p.folder = Some(dir);
                search = true;
            }
            if p.folder.is_some() && ui.button(tr("仅当前导图")).clicked() {
                p.folder = None;
                search = true;
            }
            if ui.checkbox(&mut p.notes, tr("同时检索备注")).changed() {
                search = true;
            }
            if ui
                .add_enabled(
                    related || !p.query.trim().is_empty(),
                    egui::Button::new(tr(if related {
                        "重新推荐"
                    } else {
                        "查找相关主题"
                    })),
                )
                .clicked()
            {
                search = true;
            }
        });
        if let Some(dir) = &p.folder {
            ui.weak(dir.display().to_string());
        }
        ui.collapsing(tr("本地词向量（可选）"), |ui| {
            if ui.button(tr("选择 .vec 文件…")).clicked()
                && let Some(f) = self.dialogs.open_file("Word2Vec", &["vec"])
            {
                p.vectors = Some(f);
                search = true;
            }
            if let Some(f) = &p.vectors {
                ui.weak(f.display().to_string());
            }
            if p.vectors.is_some() && ui.button(tr("停用词向量")).clicked() {
                p.vectors = None;
                search = true;
            }
        });
        if search {
            self.refresh_knowledge(p);
        }
        if let Some(count) = p.result["files"].as_u64() {
            ui.weak(message(
                "已查 {} 份导图 · 按相关度排序，分数仅供参考",
                &[&count],
            ));
            let failed = list(&p.result["unreadable"]);
            if !failed.is_empty() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    message("未能检查 {} 份文件", &[&failed.len()]),
                )
                .on_hover_text(failed.iter().map(string).collect::<Vec<_>>().join("\n"));
            }
            if p.vectors.is_some() {
                ui.weak(message("词向量扩展 {} 个词", &[&p.result["vectorTerms"]]));
            }
        }
    }
    fn index_controls(&mut self, ui: &mut egui::Ui, p: &mut Panel) {
        let label = ui.label(tr("检索标题、备注、标签，空格分隔"));
        let input = ui.text_edit_singleline(&mut p.query).labelled_by(label.id);
        if std::mem::take(&mut p.focus) {
            input.request_focus();
        }
        let mut update = input.changed();
        ui.horizontal_wrapped(|ui| {
            for (i, label) in ["全部", "未完成", "已完成"].iter().enumerate() {
                update |= ui.selectable_value(&mut p.state, i, tr(label)).changed();
            }
            update |= ui
                .add_enabled(
                    p.source.is_some(),
                    egui::Checkbox::new(&mut p.incoming, tr("仅显示指向选中主题的链接")),
                )
                .changed();
        });
        egui::ScrollArea::vertical()
            .id_salt("index-tags")
            .max_height(85.)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    update |= ui
                        .selectable_value(&mut p.label, String::new(), tr("所有标签"))
                        .changed();
                    if let Some(tags) = p.result["labels"].as_object() {
                        for (label, count) in tags {
                            if ui
                                .selectable_label(&p.label == label, format!("{label} · {count}"))
                                .clicked()
                            {
                                p.label = label.clone();
                                update = true;
                            }
                        }
                    }
                });
            });
        if update {
            self.refresh_knowledge(p);
        }
        ui.weak(message("匹配 {} 个主题", &[&p.result["total"]]));
    }
    fn collection_controls(&mut self, ui: &mut egui::Ui, p: &mut Panel) {
        let Ok(v) = self
            .session
            .run("knowledge.collection", &Default::default())
        else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for rule in list(&v["rules"]) {
                let name = string(&rule["name"]);
                if ui.selectable_label(p.name == name, name).clicked() {
                    p.name = name.into();
                    self.refresh_knowledge(p);
                }
            }
        });
        ui.collapsing(tr("新建智能收藏"),|ui|{
            ui.horizontal(|ui|{let label=ui.label(tr("名称"));ui.text_edit_singleline(&mut p.name).labelled_by(label.id);});
            ui.horizontal(|ui|{let label=ui.label(tr("标题包含"));ui.text_edit_singleline(&mut p.query).labelled_by(label.id);});
            ui.horizontal(|ui|{let label=ui.label(tr("标签"));ui.text_edit_singleline(&mut p.label).labelled_by(label.id);});
            ui.horizontal(|ui|{
                for (i,l) in ["全部","未完成","已完成"].iter().enumerate(){ui.selectable_value(&mut p.state,i,tr(l));}
                if ui.button(tr("保存智能收藏")).clicked() && self.run("knowledge.save",json!({"name":p.name,"query":p.query,"label":p.label,"state":(["","todo","done"][p.state])})).is_some(){
                    p.name=p.name.trim().into();self.refresh_knowledge(p);
                }
            });
        });
    }
}
fn draw_graph(ui: &mut egui::Ui, v: &Value) {
    let edges = list(&v["edges"]);
    let mut names = Vec::new();
    for e in edges {
        for key in ["source", "path"] {
            let s = string(&e[key]);
            if !names.contains(&s) {
                names.push(s);
            }
        }
        if names.len() >= 18 {
            break;
        }
    }
    if names.is_empty() {
        ui.weak(tr("请选择包含跨图链接的文件夹"));
        return;
    }
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 268.), egui::Sense::hover());
    let pos = |i: usize| {
        let t = i as f32 * std::f32::consts::TAU / names.len() as f32;
        rect.center() + egui::vec2(t.cos() * rect.width() * 0.36, t.sin() * 109.)
    };
    let painter = ui.painter_at(rect);
    for edge in edges {
        let point = |k: &str| names.iter().position(|s| *s == string(&edge[k])).map(pos);
        if let (Some(a), Some(b)) = (point("source"), point("path"))
            && a.distance(b) > 18.
        {
            painter.arrow(
                a,
                b - a - (b - a).normalized() * 9.,
                egui::Stroke::new(1.4, ui.visuals().weak_text_color()),
            );
        }
    }
    for (i, name) in names.iter().enumerate() {
        let txt = Path::new(name)
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or(tr("本导图"));
        painter.circle_filled(pos(i), 5., ui.visuals().selection.bg_fill);
        painter.text(
            pos(i) + egui::vec2(0., 8.),
            egui::Align2::CENTER_TOP,
            txt.chars().take(10).collect::<String>(),
            egui::FontId::proportional(12.),
            ui.visuals().text_color(),
        );
        ui.interact(
            egui::Rect::from_center_size(pos(i), egui::vec2(55., 24.)),
            ui.scope_id().with(i),
            egui::Sense::hover(),
        )
        .on_hover_text(*name);
    }
    ui.weak(message(
        "图中显示 {} 份导图，共 {} 条链接",
        &[&names.len(), &edges.len()],
    ));
}
