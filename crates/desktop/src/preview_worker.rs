//! 编辑停下来以后，在后台线程重画文件里的预览图，让保存不必等它。
//! 画什么、什么时候算过期由 `mm_session::Session` 决定，这里只管计时和线程。

use eframe::egui;
use mm_session::{Preview, Session};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

/// 连续编辑时不反复重画，停手这么久才动手。
const QUIET: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(crate) struct PreviewWorker {
    waiting: Option<(u64, Instant)>,
    running: Option<Receiver<Preview>>,
}

impl PreviewWorker {
    /// 每帧调用一次。同一时间最多一个后台任务。
    pub(crate) fn tick(&mut self, session: &mut Session, ctx: &egui::Context) {
        if let Some(rx) = &self.running {
            match rx.try_recv() {
                Ok(preview) => {
                    session.accept_preview(preview);
                    self.running = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.running = None,
            }
        }
        let Some(revision) = session.preview_wanted() else {
            self.waiting = None;
            return;
        };
        let since = match self.waiting {
            Some((seen, since)) if seen == revision => since,
            _ => {
                let now = Instant::now();
                self.waiting = Some((revision, now));
                now
            }
        };
        if self.running.is_some() {
            return; // 画完会唤醒界面，那时再看要不要重画。
        }
        let quiet = since.elapsed();
        if quiet < QUIET {
            ctx.request_repaint_after(QUIET - quiet);
            return;
        }
        let job = session.preview_job();
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("预览图".into())
            .spawn(move || {
                if tx.send(job.render()).is_ok() {
                    ctx.request_repaint();
                }
            });
        if spawned.is_ok() {
            self.running = Some(rx);
        } else {
            // 线程建不出来就过一会儿再试，保存时沿用旧预览。
            self.waiting = Some((revision, Instant::now()));
        }
    }
}
