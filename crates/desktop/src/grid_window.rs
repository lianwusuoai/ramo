//! 编辑主题里的小表格。确定时整张写回去，一步撤销。

use crate::file_tools::Tool;
use crate::i18n::{message, tr};
use crate::{App, Clip};
use eframe::egui;
use mm_layout::{Grid, MAX_COLUMNS, MAX_ROWS};
use serde_json::json;

pub(crate) struct GridEdit {
    topic: String,
    epoch: u64,
    grid: Grid,
    /// 打开时文件里的表格。没有就不给「去掉表格」。
    before: Option<Grid>,
    /// 下一帧把光标放进这一格。
    focus: Option<(usize, usize)>,
}

fn field(row: usize, column: usize) -> egui::Id {
    egui::Id::unique(("topic-table", row, column))
}

impl App {
    /// 打开编辑窗口，光标停在 `cell`（行、列）。主题里还没有表格就从一张三行两列的空表开始。
    pub(crate) fn open_grid(&mut self, id: &str, cell: Option<(usize, usize)>) {
        self.commit_edit();
        let Some(key) = self.session.doc().find(id).filter(|_| self.editable()) else {
            return;
        };
        let now = mm_session::commands::topic_grid(&self.session, key);
        self.tool = Some(Tool::Grid(Box::new(GridEdit {
            topic: id.to_owned(),
            epoch: self.epoch,
            before: now.clone(),
            grid: now.unwrap_or_else(|| Grid {
                rows: vec![vec![String::new(); 2]; 3],
                header: true,
            }),
            focus: Some(cell.unwrap_or_default()),
        })));
    }

    pub(crate) fn grid_window(
        &mut self,
        ctx: &egui::Context,
        mut form: Box<GridEdit>,
    ) -> Option<Box<GridEdit>> {
        self.session.doc().find(&form.topic)?;
        if self.epoch != form.epoch {
            return None;
        }
        let (mut open, mut done, mut clear) = (true, false, false);
        egui::Window::new(tr("主题里的表格"))
            .id(egui::Id::unique("topic-table"))
            .default_pos(crate::theme::BELOW_BARS)
            .open(&mut open)
            .collapsible(false)
            .show(ctx, |ui| {
                form.tools(ui);
                if ui
                    .button(tr("粘贴表格"))
                    .on_hover_text(tr("把从 Excel 或网页拷来的表格放进来，换掉现在的内容"))
                    .clicked()
                {
                    let rows = match self.dialogs.clipboard() {
                        Clip::Text(text) | Clip::Rich { text, .. } => {
                            mm_session::commands::table_cells(&text)
                        }
                        _ => Vec::new(),
                    };
                    let header = form.grid.header;
                    match (Grid { rows, header }).squared() {
                        Some(grid) => form.grid = grid,
                        None => {
                            self.status = Some(message(
                                "剪贴板里没有能用的表格，最多 {} 行 {} 列",
                                &[&MAX_ROWS, &MAX_COLUMNS],
                            ));
                        }
                    }
                }
                ui.separator();
                form.cells(ui);
                ui.separator();
                ui.horizontal(|ui| {
                    done = ui.button(tr("确定")).clicked();
                    clear = form.before.is_some() && ui.button(tr("去掉表格")).clicked();
                });
            });
        let (id, args) = if clear {
            ("topic.table", json!({"topic": form.topic, "clear": true}))
        } else if done && form.before.as_ref() == Some(&form.grid) {
            return None;
        } else if let Some((row, column, text)) = form.only_change().filter(|_| done) {
            let args = json!({"topic": form.topic, "row": row, "column": column, "text": text});
            ("topic.table.cell", args)
        } else if done {
            let grid = &form.grid;
            let args = json!({"topic": form.topic, "rows": grid.rows, "header": grid.header});
            ("topic.table", args)
        } else {
            return open.then_some(form);
        };
        // 写不进去时原因在状态栏，窗口留着，打好的字不丢。
        self.run(id, args).is_none().then_some(form)
    }
}

impl GridEdit {
    /// 只改了一格时，是哪一格、改成了什么。
    fn only_change(&self) -> Option<(usize, usize, &str)> {
        let before = self.before.as_ref()?;
        if (before.header, before.rows.len(), before.columns())
            != (self.grid.header, self.grid.rows.len(), self.grid.columns())
        {
            return None;
        }
        let columns = before.columns();
        let mut changed = before
            .cells()
            .zip(self.grid.cells())
            .enumerate()
            .filter(|(_, (old, new))| old != new)
            .map(|(i, (_, new))| (i / columns, i % columns, new));
        changed.next().filter(|_| changed.next().is_none())
    }

    fn tools(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let (rows, columns) = (self.grid.rows.len(), self.grid.columns());
            let button = |ui: &mut egui::Ui, on: bool, label| {
                ui.add_enabled(on, egui::Button::new(tr(label))).clicked()
            };
            if button(ui, rows < MAX_ROWS, "加一行") {
                self.grid.rows.push(vec![String::new(); columns]);
                self.focus = Some((rows, 0));
            }
            if button(ui, columns < MAX_COLUMNS, "加一列") {
                for row in &mut self.grid.rows {
                    row.push(String::new());
                }
                self.focus = Some((0, columns));
            }
            // 只收空的行列，写了字的要先自己清掉，免得点快了丢内容。
            let blank_row = |r: &Vec<String>| r.iter().all(String::is_empty);
            if button(
                ui,
                rows > 1 && self.grid.rows.last().is_some_and(blank_row),
                "去掉末尾空行",
            ) {
                self.grid.rows.pop();
            }
            let blank = self
                .grid
                .rows
                .iter()
                .all(|r| r.last().is_some_and(String::is_empty));
            if button(ui, columns > 1 && blank, "去掉末尾空列") {
                for row in &mut self.grid.rows {
                    row.pop();
                }
            }
            ui.checkbox(&mut self.grid.header, tr("第一行是表头"));
        });
    }

    fn cells(&mut self, ui: &mut egui::Ui) {
        let columns = self.grid.columns();
        let last = self.grid.rows.len() - 1;
        let mut next = None;
        egui::ScrollArea::both()
            .max_height(360.0)
            .max_width(720.0)
            .show(ui, |ui| {
                let table = egui::Grid::new("topic-table-cells").spacing([4.0, 4.0]);
                table.num_columns(columns).show(ui, |ui| {
                    for (r, row) in self.grid.rows.iter_mut().enumerate() {
                        for (c, cell) in row.iter_mut().enumerate() {
                            let lines = cell.split('\n').count();
                            let edit = egui::TextEdit::multiline(cell)
                                .id(field(r, c))
                                .desired_rows(lines)
                                .desired_width(120.0)
                                .return_key(egui::KeyboardShortcut::new(
                                    egui::Modifiers::ALT,
                                    egui::Key::Enter,
                                ));
                            let size = egui::vec2(120.0, 10.0 + 17.0 * lines as f32);
                            let response = ui.add_sized(size, edit);
                            let name = message("第 {} 行第 {} 列", &[&(r + 1), &(c + 1)]);
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name)
                            });
                            // 回车到下一行同一列，和 Excel 一样；换行用 Alt + 回车。
                            let enter = |i: &egui::InputState| {
                                i.key_pressed(egui::Key::Enter) && i.modifiers.is_none()
                            };
                            if response.has_focus() && r < last && ui.input(enter) {
                                next = Some((r + 1, c));
                            }
                        }
                        ui.end_row();
                    }
                });
            });
        if let Some((r, c)) = next.or(self.focus.take()) {
            ui.memory_mut(|m| m.request_focus(field(r, c)));
        }
    }
}
