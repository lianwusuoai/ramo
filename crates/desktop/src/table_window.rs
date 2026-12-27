//! 导入 CSV、Excel 前的对应表：每一列会变成什么，不对的可以改。

use crate::App;
use crate::file_tools::Tool;
use crate::i18n::{explain, message, tr};
use crate::theme;
use eframe::egui;
use mm_session::commands::Args;
use serde_json::{Map, Value, json};

/// 用途和界面上的说法，顺序就是下拉列表的顺序。
const USES: &[(&str, &str)] = &[
    ("title", "标题"),
    ("level", "一列一层"),
    ("depth", "层级"),
    ("parent", "上级主题"),
    ("note", "备注"),
    ("label", "标签"),
    ("assignee", "负责人"),
    ("start", "开始"),
    ("due", "截止"),
    ("progress", "进度"),
    ("priority", "优先级"),
    ("status", "状态"),
    ("link", "链接"),
    ("field", "自定义属性"),
    ("skip", "不导入"),
];

pub(crate) struct TableForm {
    command: &'static str,
    path: String,
    /// 第几张工作表，从 1 开始。
    worksheet: usize,
    worksheets: Vec<String>,
    header: bool,
    rows: u64,
    /// 列名、用途、前几个值。
    columns: Vec<(String, String, String)>,
}

impl TableForm {
    fn args(&self) -> Args {
        let mut args = Args::new();
        args.insert("path".into(), json!(self.path));
        if self.command == "import.excel" {
            args.insert("worksheet".into(), json!(self.worksheet));
        }
        args
    }
}

impl App {
    /// 选好文件之后：先看一遍各列会变成什么。
    pub(crate) fn open_table(&mut self, command: &'static str, path: String) {
        let form = TableForm {
            command,
            path,
            worksheet: 1,
            worksheets: Vec::new(),
            header: true,
            rows: 0,
            columns: Vec::new(),
        };
        self.tool = self.look_at_table(form, None).map(Tool::Table);
    }

    /// 读出各列；读不了时把原因写在状态栏。
    fn look_at_table(&mut self, mut form: TableForm, header: Option<bool>) -> Option<TableForm> {
        let mut args = form.args();
        args.insert("preview".into(), json!(true));
        if let Some(header) = header {
            args.insert("header".into(), json!(header));
        }
        let seen = match self.session.run(form.command, &args) {
            Ok(seen) => seen,
            Err(error) => {
                self.status = Some(explain(&error.to_string()));
                return None;
            }
        };
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let list =
            |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().map(text).collect() };
        form.worksheets = list(&seen["worksheets"]);
        form.header = seen["header"] == json!(true);
        form.rows = seen["rows"].as_u64().unwrap_or(0);
        let columns = seen["columns"].as_array().into_iter().flatten();
        form.columns = columns
            .map(|c| {
                (
                    text(&c["name"]),
                    text(&c["as"]),
                    list(&c["sample"]).join(" · "),
                )
            })
            .collect();
        Some(form)
    }

    pub(crate) fn table_window(
        &mut self,
        ctx: &egui::Context,
        mut form: TableForm,
    ) -> Option<TableForm> {
        let (mut again, mut header, mut done) = (false, form.header, None);
        egui::Modal::new(egui::Id::unique("table-import")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(tr("导入表格"));
            ui.label(message(
                "共 {} 行，每行一个主题。各列会变成：",
                &[&form.rows],
            ));
            ui.add_space(theme::GRID);
            if form.worksheets.len() > 1 {
                let now = form.worksheets.get(form.worksheet - 1).cloned();
                egui::ComboBox::from_label(tr("工作表"))
                    .selected_text(now.unwrap_or_default())
                    .show_ui(ui, |ui| {
                        for (i, name) in form.worksheets.iter().enumerate() {
                            let picked = ui.selectable_value(&mut form.worksheet, i + 1, name);
                            again |= picked.changed();
                        }
                    });
            }
            again |= ui.checkbox(&mut header, tr("第一行是列名")).changed();
            ui.add_space(theme::GRID);
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    egui::Grid::new("table-columns")
                        .num_columns(3)
                        .show(ui, |ui| {
                            for (i, (name, used, sample)) in form.columns.iter_mut().enumerate() {
                                ui.add_sized([110.0, 20.0], egui::Label::new(&*name).truncate());
                                let now = USES.iter().find(|u| u.0 == *used).map_or("", |u| u.1);
                                let list = egui::ComboBox::from_id_salt(("table-use", i));
                                let list = list.selected_text(tr(now)).show_ui(ui, |ui| {
                                    for (id, label) in USES {
                                        ui.selectable_value(used, (*id).to_owned(), tr(label));
                                    }
                                });
                                let spoken = format!("{name}：{}", tr(now));
                                list.response.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &spoken)
                                });
                                ui.add_sized([170.0, 20.0], egui::Label::new(&*sample).truncate());
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(theme::GRID);
            ui.horizontal(|ui| {
                if ui.button(tr("导入")).clicked() {
                    done = Some(true);
                }
                if ui.button(tr("取消")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    done = Some(false);
                }
            });
        });
        match done {
            None if again => {
                let known = (header != form.header).then_some(header);
                self.look_at_table(form, known)
            }
            None => Some(form),
            Some(false) => None,
            Some(true) => {
                let mut args = form.args();
                args.insert("header".into(), json!(form.header));
                let used = form.columns.iter().enumerate();
                let used = used.map(|(i, c)| ((i + 1).to_string(), json!(c.1)));
                args.insert("columns".into(), Value::Object(Map::from_iter(used)));
                // 失败的原因已经写在状态栏，窗口留着让人改。
                (!self.execute(form.command, args)).then_some(form)
            }
        }
    }
}
