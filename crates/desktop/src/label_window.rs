//! 画布标签管理。点击标签，填写分类路径，选择底色、文字颜色。
use crate::i18n::{message, tr};
use crate::{App, panel};
use eframe::egui;
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct Tags {
    selected: String,
    group: String,
    ink: Option<String>,
    fill: Option<String>,
    cache: Option<((u64, usize, u64), Value)>,
}

impl Tags {
    fn select(&mut self, row: &Value) {
        self.selected = row["label"].as_str().unwrap_or_default().to_owned();
        self.group = row["group"].as_str().unwrap_or_default().to_owned();
        self.ink = row["text"].as_str().map(str::to_owned);
        self.fill = row["fill"].as_str().map(str::to_owned);
    }
}

/// 正从标签窗口往画布上拖的标签。
struct LabelDrag(String);

impl App {
    /// 拖着标签时：指针旁边写明会加到哪个主题，松手就加上。`node` 是指针下的主题。
    pub(crate) fn drop_label(&mut self, ui: &egui::Ui, node: Option<&mm_layout::Placed>) {
        let Some(label) = egui::DragAndDrop::payload::<LabelDrag>(ui.ctx()) else {
            return;
        };
        let target = node.and_then(|n| self.session.doc().topic(n.topic));
        let text = match target {
            Some(topic) => message(
                "给「{}」加上「{}」",
                &[&topic.title_str(), &label.0.as_str()],
            ),
            None => label.0.clone(),
        };
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            egui::Id::unique("label-drag"),
            egui::PopupAnchor::Pointer,
        )
        .show(|ui| ui.add(egui::Label::new(text).extend()));
        if ui.input(|i| i.pointer.any_released())
            && let Some(id) = target.map(|t| t.id.clone())
        {
            egui::DragAndDrop::clear_payload(ui.ctx());
            self.run("insert.label", json!({"topic": id, "label": label.0}));
        }
    }

    pub(crate) fn labels_window(
        &mut self,
        ctx: &egui::Context,
        mut tags: Box<Tags>,
    ) -> Option<Box<Tags>> {
        let stamp = (self.epoch, self.sheet, self.session.doc().revision());
        if tags.cache.as_ref().is_none_or(|(key, _)| *key != stamp) {
            let data = self.run("label.report", json!({"sheet":self.sheet}))?;
            if let Some(first) = data["labels"].as_array().and_then(|ls| {
                ls.iter()
                    .find(|v| v["label"] == tags.selected)
                    .or_else(|| ls.first())
            }) {
                tags.select(first);
            } else {
                tags = Box::default();
            }
            tags.cache = Some((stamp, data));
        }
        let (_, data) = tags.cache.take()?;
        let mut action = None;
        let mut open = true;
        let window = egui::Window::new(tr("标签分类和颜色"))
            .id(egui::Id::unique("label-catalog"))
            .default_width(408.)
            .default_height(517.)
            .default_pos(crate::theme::BELOW_BARS)
            .vscroll(true)
            .open(&mut open);
        window.show(ctx,|ui|{
        ui.horizontal_wrapped(|ui|{
            for (id,name) in [("name",tr("按名称")),("count",tr("按使用次数"))]{
                if ui.selectable_label(data["order"]==id,name).clicked(){action=Some(("label.configure",json!({"sheet":self.sheet,"order":id})));}
            }
        });
        if tags.selected.is_empty(){ui.label(tr("先给主题添加标签")); return;}
        ui.separator();
        ui.horizontal_wrapped(|ui|{
            for group in data["groups"].as_array().into_iter().flatten(){
                let name=group[0].as_str().unwrap_or_default();
                let count=group[1].as_u64().unwrap_or_default();
                if ui.small_button(format!("{name} · {count}")).on_hover_text(tr("过滤")).clicked(){
                    action=Some(("view.filter",json!({"sheet":self.sheet,"when":"labelIn","value":name})));
                }
            }
        });
        let rows=data["labels"].as_array().map_or(&[][..],Vec::as_slice);
        egui::ScrollArea::vertical().id_salt("labels").max_height(178.).show_rows(ui,ui.spacing().interact_size.y,rows.len(),|ui,range|{
          for row in &rows[range]{
            let name=row["label"].as_str().unwrap_or_default();
            let group=row["group"].as_str().unwrap_or_default();
            let count=row["count"].as_u64().unwrap_or_default();
            let line=egui::Button::selectable(name==tags.selected,format!("{name} · {count}   {group}")).truncate().sense(egui::Sense::click_and_drag());
            let line=ui.add(line).on_hover_text(tr("拖到画布上的主题，就给它加上这个标签"));
            line.dnd_set_drag_payload(LabelDrag(name.to_owned()));
            if line.clicked(){tags.select(row);}
          }
        });
        ui.separator();
        ui.horizontal(|ui|{
           if ui.button(tr("保存")).clicked(){
             let fill=tags.fill.as_deref().unwrap_or_default();
             let ink=tags.ink.as_deref().unwrap_or_default();
             let args=json!({"sheet":self.sheet,"label":tags.selected,"group":tags.group,"fill":fill,"text":ink});
             action=Some(("label.configure",args));
           }
           ui.add(egui::Label::new(egui::RichText::new(&tags.selected).strong()).truncate());
        });
        let group=ui.label(tr("分类路径，用 / 分层，留空移出分类"));
        ui.text_edit_singleline(&mut tags.group).labelled_by(group.id);
        let parse=|s:&Option<String>|s.as_deref().and_then(|s|egui::Color32::from_hex(s).ok());
        if let Some(c)=panel::color_row(ui,tr("填充颜色"),parse(&tags.fill),false){tags.fill=c;}
        if let Some(c)=panel::color_row(ui,tr("文字颜色"),parse(&tags.ink),false){tags.ink=c;}

    });
        tags.cache = Some((stamp, data));
        if let Some((id, args)) = action
            && self.run(id, args).is_some()
            && id == "view.filter"
        {
            return None;
        }
        open.then_some(tags)
    }
}
