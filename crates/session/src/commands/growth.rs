//! `export.growth`：把导图从中心主题一枝一枝长出来的过程录成视频或动图。
//!
//! 要画几百帧，窗口在后台线程里做（[`Session::growth_job`] 拿到任务再 [`GrowthJob::run`]），
//! 命令就地做完。两边是同一段代码。

use super::{Args, export_helpers, flag, index, sheet, text, topic, write_export};
use crate::{CommandError, Session};
use mm_export::{FontMeasurer, MovieError, MovieFormat, MovieInput, Overlays};
use mm_format_xmind::Package;
use mm_layout::{Growth, Metrics, layout_branch};
use mm_model::{Document, TopicKey};
use serde_json::{Value, json};
use std::path::PathBuf;

const SECONDS: std::ops::RangeInclusive<usize> = 2..=180;

/// 录像任务：带着文档的一份快照，之后怎么改导图都不影响它。
pub struct GrowthJob {
    doc: Document,
    package: Package,
    overlays: Overlays,
    sheet: usize,
    topic: Option<TopicKey>,
    path: PathBuf,
    overwrite: bool,
    seconds: Option<usize>,
    size: (u32, u32),
    fps: u32,
    format: MovieFormat,
}

pub(super) fn export(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    session
        .growth_job(args)?
        .run(&|_, _| true)?
        .ok_or_else(|| CommandError::Internal("录制中途停了".into()))
}

fn within(
    args: &Args,
    name: &str,
    allowed: std::ops::RangeInclusive<usize>,
) -> Result<Option<usize>, CommandError> {
    match index(args, name) {
        Some(n) if !allowed.contains(&n) => Err(CommandError::BadArgs(format!(
            "{name} 要在 {} 到 {} 之间",
            allowed.start(),
            allowed.end()
        ))),
        other => Ok(other),
    }
}

impl Session {
    /// 按 `export.growth` 的参数备好一次录制，参数不对在这里就报错。
    pub fn growth_job(&self, args: &Args) -> Result<GrowthJob, CommandError> {
        let path = PathBuf::from(text(args, "path").unwrap_or_default());
        let kind = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let format = match kind.as_str() {
            "mp4" => MovieFormat::Mp4,
            "gif" => MovieFormat::Gif,
            _ => {
                return Err(CommandError::BadArgs(
                    "生长回放的路径要以 .mp4 或 .gif 结尾".into(),
                ));
            }
        };
        let overwrite = flag(args, "overwrite") == Some(true);
        // 录完才发现不能写就白等了。
        if !overwrite && path.exists() {
            return Err(CommandError::BadArgs(format!(
                "{} 已存在；确认覆盖请加 overwrite: true",
                path.display()
            )));
        }
        let gif = format == MovieFormat::Gif;
        let size = match text(args, "aspect").unwrap_or("16:9") {
            "16:9" if gif => (960, 540),
            "9:16" if gif => (540, 960),
            "1:1" if gif => (640, 640),
            "16:9" => (1920, 1080),
            "9:16" => (1080, 1920),
            "1:1" => (1080, 1080),
            other => {
                return Err(CommandError::BadArgs(format!(
                    "aspect 只能是 16:9、9:16 或 1:1，不能是 {other}"
                )));
            }
        };
        let fps = within(args, "fps", 5..=if gif { 25 } else { 60 })?.unwrap_or(if gif {
            10
        } else {
            30
        }) as u32;
        let seconds = within(args, "seconds", SECONDS)?;
        let branch = topic(self, args, "topic")?;
        let sheet = match branch.and_then(|k| self.doc().sheet_of(k)) {
            Some(at) => at,
            None => sheet(self, args)?,
        };
        Ok(GrowthJob {
            overlays: Overlays {
                sheet_watermark: export_helpers::sheet_watermark_overlay(self, sheet),
                ..Default::default()
            },
            doc: self.doc().clone(),
            package: self.package().clone(),
            sheet,
            topic: branch,
            path,
            overwrite,
            seconds,
            size,
            fps,
            format,
        })
    }
}

impl GrowthJob {
    /// 录完写到文件。`progress(已画, 共几帧)` 返回假时停下，得到 `None`，什么也不写。
    pub fn run(
        &self,
        progress: &dyn Fn(usize, usize) -> bool,
    ) -> Result<Option<Value>, CommandError> {
        let layout = layout_branch(
            &self.doc,
            self.sheet,
            self.topic,
            &FontMeasurer,
            &Metrics::default(),
        )
        .ok_or_else(|| CommandError::BadArgs("无法计算布局".into()))?;
        let topics = layout.nodes.len();
        let hidden: usize = layout.nodes.iter().map(|n| n.hidden).sum();
        let images = layout
            .nodes
            .iter()
            .filter_map(|n| n.image.as_ref()?.entry())
            .filter_map(|name| {
                let bytes = self.package.entry_bytes(name).ok().flatten()?;
                Some((name.to_owned(), mm_export::shrink_image(bytes)))
            })
            .collect();
        let seconds = self
            .seconds
            .map_or_else(|| mm_layout::growth_seconds(topics), |s| s as f32);
        let growth = Growth::new(layout, seconds);
        let movie = mm_export::growth_movie(
            &MovieInput {
                doc: &self.doc,
                sheet: self.sheet,
                growth: &growth,
                images,
                overlays: &self.overlays,
                size: self.size,
                fps: self.fps,
            },
            self.format,
            mm_export::find_ffmpeg().as_deref(),
            progress,
        );
        let movie = match movie {
            Ok(movie) => movie,
            Err(MovieError::Cancelled) => return Ok(None),
            Err(MovieError::Failed(why)) => return Err(CommandError::Internal(why)),
        };
        write_export(&self.path, &movie.bytes, self.overwrite)?;
        Ok(Some(json!({
            "path": self.path.display().to_string(),
            "codec": movie.codec,
            "width": self.size.0,
            "height": self.size.1,
            "fps": self.fps,
            "seconds": growth.seconds(),
            "frames": movie.frames,
            "topics": topics,
            "bytes": movie.bytes.len(),
            // 折叠起来的下级不会出现在画面里。
            "foldedTopics": hidden,
            "note": match movie.codec {
                "mjpeg" => "没有找到能用的 ffmpeg，视频用了自带的编码：电脑上能放，手机和部分平台可能放不了。装上 ffmpeg 再导出一次就好",
                _ => "按排好的顺序播放，不是当初编辑的过程",
            },
        })))
    }
}
