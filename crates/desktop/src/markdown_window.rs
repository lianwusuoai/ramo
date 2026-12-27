//! 外部编辑器每次保存后刷新独立的只读预览。文件检查、读盘和绘图均在后台。
use crate::{
    App, command_ui,
    i18n::{explain, tr},
};
use eframe::egui;
use mm_session::{Session, commands::Args};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

type Frame = Result<(u64, egui::ColorImage), String>;

pub(crate) struct Preview {
    path: PathBuf,
    worker: Option<Worker>,
    frame: Option<Result<(u64, egui::TextureHandle), String>>,
}

struct Worker {
    updates: Receiver<Frame>,
    // 关闭预览时丢弃发送端，立即唤醒后台线程并结束。
    _stop: Sender<()>,
}

fn render(path: &Path) -> Frame {
    let mut args = Args::new();
    args.insert(
        "path".into(),
        json!(path.to_str().ok_or("请选择本地 .md 或 .markdown 文件")?),
    );
    let result = Session::blank()
        .run("file.previewMarkdown", &args)
        .map_err(|e| e.to_string())?;
    let image = command_ui::data_url_image(&result).ok_or("无法生成预览")?;
    Ok((result["topics"].as_u64().unwrap_or_default(), image))
}

fn watch(path: PathBuf, ctx: egui::Context) -> std::io::Result<Worker> {
    let (send, updates) = mpsc::sync_channel(1);
    let (stop, closed) = mpsc::channel();
    std::thread::Builder::new()
        .name("markdown-preview".into())
        .spawn(move || {
            let mut previous = None;
            loop {
                let stamp = path.metadata().ok().map(|m| (m.modified().ok(), m.len()));
                if previous != Some(stamp) {
                    if send.send(render(&path)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                    previous = Some(stamp);
                }
                if !matches!(
                    closed.recv_timeout(Duration::from_millis(750)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        })?;
    Ok(Worker {
        updates,
        _stop: stop,
    })
}

impl App {
    pub(crate) fn open_markdown_preview(&mut self, path: PathBuf) {
        self.markdown = Some(Preview {
            path,
            worker: None,
            frame: None,
        });
    }

    pub(crate) fn markdown_window(&mut self, ctx: &egui::Context) {
        let Some(state) = &mut self.markdown else {
            return;
        };
        if state.worker.is_none() && state.frame.is_none() {
            match watch(state.path.clone(), ctx.clone()) {
                Ok(worker) => state.worker = Some(worker),
                Err(e) => state.frame = Some(Err(e.to_string())),
            }
        }
        if let Some(worker) = &state.worker {
            match worker.updates.try_recv() {
                Ok(frame) => {
                    state.frame = Some(frame.map(|(count, image)| {
                        (
                            count,
                            ctx.load_texture("markdown-preview", image, Default::default()),
                        )
                    }))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.frame = Some(Err("无法生成预览".into()));
                    state.worker = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut close = false;
        egui::Modal::new(egui::Id::unique("markdown-preview")).show(ctx, |ui| {
            let available = ctx.content_rect().size();
            ui.set_width((available.x - 48.).clamp(190., 1050.));
            ui.horizontal_wrapped(|ui| {
                close = ui.button(tr("关闭预览")).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape));
                ui.heading(tr("Markdown 实时预览"));
                if let Some(Ok((count, _))) = &state.frame {
                    ui.label(format!("{} {count}", tr("主题数")));
                }
            });
            ui.add(
                egui::Label::new(state.path.file_name().unwrap_or_default().to_string_lossy())
                    .truncate(),
            )
            .on_hover_text(state.path.display().to_string());
            ui.separator();
            ui.vertical_centered(|ui| match &state.frame {
                Some(Ok((_, texture))) => {
                    ui.add(
                        egui::Image::new(texture)
                            .fit_to_exact_size(egui::vec2(
                                ui.available_width().min(texture.resolution_vec2().x),
                                (available.y - 156.)
                                    .max(60.)
                                    .min(texture.resolution_vec2().y),
                            ))
                            .maintain_aspect_ratio(true),
                    );
                }
                Some(Err(e)) => {
                    ui.label(explain(e));
                }
                None => {
                    ui.spinner();
                }
            });
        });
        if close {
            self.markdown = None;
        }
    }
}
