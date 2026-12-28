//! 包内预览图（`Thumbnails/thumbnail.png`）的后台重画。
//!
//! 重画一张要几十毫秒，放在保存里会卡住界面。有界面时由它在编辑停下后取走
//! [`PreviewJob`] 到后台线程画，画好交还；保存只用现成的，从不等待。
//! 没有界面的场合（`mm` 命令行、MCP）没人取任务，保存时照旧当场重画。
//!
//! 代价：改完立刻保存时，文件里的预览可能是上一次停顿时的样子，下次保存补上。

use crate::{Session, commands};
use mm_format_xmind::Package;
use mm_model::Document;
use std::sync::Arc;

/// 界面层对预览图的参与情况。
#[derive(Default)]
pub(crate) struct PreviewCache {
    /// 有界面会来取任务，保存时不必当场重画。
    pub hosted: bool,
    ready: Option<Ready>,
}

struct Ready {
    revision: u64,
    png: Option<Vec<u8>>,
}

/// 画一张预览所需的全部数据，可以送到别的线程。
pub struct PreviewJob {
    token: Arc<()>,
    revision: u64,
    doc: Document,
    package: Package,
}

pub struct Preview {
    token: Arc<()>,
    ready: Ready,
}

impl PreviewJob {
    pub fn render(self) -> Preview {
        Preview {
            ready: Ready {
                revision: self.revision,
                png: commands::render_thumbnail(&self.doc, &self.package),
            },
            token: self.token,
        }
    }
}

impl Session {
    /// 当前文档需要重画的预览版本；不需要时为 `None`。每帧都可以调用，很便宜。
    pub fn preview_wanted(&mut self) -> Option<u64> {
        self.preview.hosted = true;
        (!self.preview_is_current()
            && self.is_dirty()
            && commands::thumbnail_supported(&self.doc, &self.package))
        .then(|| self.doc.revision())
    }

    /// 后台画好的预览是否对应文档现在的内容。
    pub fn preview_is_current(&self) -> bool {
        self.preview
            .ready
            .as_ref()
            .is_some_and(|r| r.revision == self.doc.revision())
    }

    pub fn preview_job(&self) -> PreviewJob {
        PreviewJob {
            token: self.document_token.clone(),
            revision: self.doc.revision(),
            doc: self.doc.clone(),
            package: self.package.clone(),
        }
    }

    /// 收下后台画好的预览。文档已经关掉时丢弃。
    pub fn accept_preview(&mut self, preview: Preview) {
        let target = if Arc::ptr_eq(&self.document_token, &preview.token) {
            Some(self)
        } else {
            self.inactive
                .iter_mut()
                .find(|s| Arc::ptr_eq(&s.document_token, &preview.token))
        };
        if let Some(session) = target {
            session.preview.ready = Some(preview.ready);
        }
    }

    /// 保存时写进包里的预览；`None` 表示保留文件里原有的那张。
    pub(crate) fn preview_for_save(&self) -> Option<Vec<u8>> {
        if !self.is_dirty() || !commands::thumbnail_supported(&self.doc, &self.package) {
            return None;
        }
        // 有单独加密的分支时不能用旧图：上面可能还画着加密之前的内容。
        let fresh = self.preview_is_current() || !commands::outside::any_locked(&self.doc);
        if self.preview.hosted && fresh {
            return self.preview.ready.as_ref()?.png.clone();
        }
        commands::render_thumbnail(&self.doc, &self.package)
    }
}
