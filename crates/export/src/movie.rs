//! 生长回放导出成视频或动图。
//!
//! 每一帧由 [`mm_layout::Growth`] 给出，和窗口里播的是同一套画面。电脑上有 ffmpeg 时编成
//! 手机和各平台都认的 H.264；没有时用本软件自带的封装（逐帧 JPEG），电脑上能放。

use crate::raster::RasterFormat;
use crate::video::mux_mjpeg_mp4;
use crate::{Adornments, FontMeasurer, Overlays, adorn_sheet, parse_svg, svg_zone};
use mm_layout::{Growth, Rect};
use mm_model::{Document, TopicKey};
use resvg::tiny_skia;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 图片先缩到这么大再用：一段视频几百帧，每帧都解一遍原图太慢。
const IMAGE_SIDE: u32 = 1280;
/// `svg_zone` 自己加的留白。
const PAD: f32 = 8.0;

/// 要录的内容。
pub struct MovieInput<'a> {
    pub doc: &'a Document,
    pub sheet: usize,
    pub growth: &'a Growth,
    /// 包内图片，按条目名。
    pub images: HashMap<String, Vec<u8>>,
    pub overlays: &'a Overlays,
    pub size: (u32, u32),
    pub fps: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieFormat {
    Mp4,
    Gif,
}

pub struct Movie {
    pub bytes: Vec<u8>,
    /// `h264`、`mjpeg` 或 `gif`。
    pub codec: &'static str,
    pub frames: usize,
}

/// 没录成的原因。
#[derive(Debug, PartialEq)]
pub enum MovieError {
    Cancelled,
    Failed(String),
}

impl From<String> for MovieError {
    fn from(text: String) -> Self {
        MovieError::Failed(text)
    }
}

/// 大图缩小，读不懂的原样留着。
pub fn shrink_image(bytes: Vec<u8>) -> Vec<u8> {
    let Ok(picture) = image::load_from_memory(&bytes) else {
        return bytes;
    };
    if picture.width().max(picture.height()) <= IMAGE_SIDE {
        return bytes;
    }
    let mut out = std::io::Cursor::new(Vec::new());
    match picture
        .thumbnail(IMAGE_SIDE, IMAGE_SIDE)
        .write_to(&mut out, image::ImageFormat::Png)
    {
        Ok(()) => out.into_inner(),
        Err(_) => bytes,
    }
}

/// 录成视频或动图。`ffmpeg` 是它的位置，没有就用自带的封装。
/// `progress(已画, 共几帧)` 返回假时停下。
pub fn growth_movie(
    input: &MovieInput,
    format: MovieFormat,
    ffmpeg: Option<&Path>,
    progress: &dyn Fn(usize, usize) -> bool,
) -> Result<Movie, MovieError> {
    let recorder = Recorder::new(input);
    let (width, height) = input.size;
    if format == MovieFormat::Gif {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(&mut bytes, 12);
            encoder
                .set_repeat(image::codecs::gif::Repeat::Infinite)
                .map_err(|e| e.to_string())?;
            let delay = image::Delay::from_numer_denom_ms(1000, input.fps.max(1));
            recorder.each(progress, &|p| Ok(p.data().to_vec()), &mut |data| {
                let picture = image::RgbaImage::from_raw(width, height, data)
                    .ok_or_else(|| "画面大小不对".to_string())?;
                encoder
                    .encode_frame(image::Frame::from_parts(picture, 0, 0, delay))
                    .map_err(|e| e.to_string())
            })?;
        }
        return Ok(Movie {
            bytes,
            codec: "gif",
            frames: recorder.frames,
        });
    }
    if let Some(ffmpeg) = ffmpeg {
        match recorder.with_ffmpeg(ffmpeg, progress) {
            Ok(bytes) => {
                return Ok(Movie {
                    bytes,
                    codec: "h264",
                    frames: recorder.frames,
                });
            }
            Err(MovieError::Cancelled) => return Err(MovieError::Cancelled),
            // 这份 ffmpeg 用不了，改用自带的。
            Err(MovieError::Failed(_)) => {}
        }
    }
    let mut frames = Vec::with_capacity(recorder.frames);
    recorder.each(progress, &|p| RasterFormat::Jpeg.encode(p), &mut |jpeg| {
        frames.push(jpeg);
        Ok(())
    })?;
    Ok(Movie {
        bytes: mux_mjpeg_mp4(&frames, width, height, input.fps.max(1), 1)?,
        codec: "mjpeg",
        frames: recorder.frames,
    })
}

/// 演说的每一页停几秒，录成视频。`pages` 是 16:9 的页面 SVG，画面比例不同时居中留边。
pub fn slides_movie(
    pages: &[String],
    background: (u8, u8, u8),
    (width, height): (u32, u32),
    (seconds, fps): (u32, u32),
    ffmpeg: Option<&Path>,
) -> Result<Movie, String> {
    let draw = |page: &String| -> Result<tiny_skia::Pixmap, String> {
        let tree = parse_svg(page)?;
        let mut pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| format!("画布创建失败: {width}x{height}"))?;
        let (r, g, b) = background;
        pixmap.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
        let size = tree.size();
        let scale = (width as f32 / size.width()).min(height as f32 / size.height());
        let at = |all: u32, own: f32| (all as f32 - own * scale) / 2.0;
        let place = tiny_skia::Transform::from_scale(scale, scale)
            .post_translate(at(width, size.width()), at(height, size.height()));
        resvg::render(&tree, place, &mut pixmap.as_mut());
        Ok(pixmap)
    };
    let (seconds, fps) = (seconds.max(1), fps.clamp(1, 60));
    if let Some(ffmpeg) = ffmpeg {
        let done = encode_h264(
            ffmpeg,
            (width, height),
            (&format!("1/{seconds}"), Some(fps)),
            &mut |write| {
                for page in pages {
                    write(draw(page)?.take())?;
                }
                Ok(())
            },
        );
        if let Ok(bytes) = done {
            return Ok(Movie {
                bytes,
                codec: "h264",
                frames: pages.len(),
            });
        }
    }
    let frames = pages
        .iter()
        .map(|page| RasterFormat::Jpeg.encode(&draw(page)?))
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Movie {
        bytes: mux_mjpeg_mp4(&frames, width, height, fps, seconds.saturating_mul(fps))?,
        codec: "mjpeg",
        frames: pages.len(),
    })
}

struct Recorder<'a> {
    input: &'a MovieInput<'a>,
    /// 按完整的图算好的附加物，每一帧从里面挑。
    adornments: Adornments,
    frames: usize,
}

impl<'a> Recorder<'a> {
    fn new(input: &'a MovieInput<'a>) -> Self {
        let styles = mm_layout::resolve(input.doc, input.sheet);
        let adornments = adorn_sheet(
            input.doc,
            input.sheet,
            input.growth.full(),
            &FontMeasurer,
            &|key: TopicKey| styles.as_ref().and_then(|s| s.topic(key).cloned()),
        );
        Self {
            input,
            adornments,
            frames: (input.growth.seconds() * input.fps.max(1) as f32).ceil() as usize + 1,
        }
    }

    fn picture(&self, index: usize) -> Result<tiny_skia::Pixmap, String> {
        let input = self.input;
        let (width, height) = input.size;
        let t = index as f32 / input.fps.max(1) as f32;
        let view = input.growth.camera(t, width as f32 / height as f32);
        let layout = input.growth.frame(t).cropped(&view);
        let mut now = Adornments {
            boundaries: layout.boundaries.clone(),
            relationships: self
                .adornments
                .relationships
                .iter()
                .filter(|r| layout.relationships.iter().any(|l| l.id == r.id))
                .cloned()
                .collect(),
            ..Default::default()
        };
        if input.growth.finished(t) {
            now = Adornments {
                boundaries: now.boundaries,
                relationships: now.relationships,
                ..self.adornments.clone()
            };
        }
        // 画面取整数坐标，镜头的细微移动交给下面的变换，文字和线才不会抖。
        let (x, y) = (view.x.floor(), view.y.floor());
        let zone = Rect {
            x,
            y,
            w: (view.right() - x).ceil(),
            h: (view.bottom() - y).ceil(),
        };
        let svg = svg_zone(
            input.doc,
            &layout,
            &|name| input.images.get(name).cloned(),
            Some(&now),
            input.overlays,
            zone,
        );
        let tree = parse_svg(&svg)?;
        let mut pixmap = tiny_skia::Pixmap::new(width, height)
            .ok_or_else(|| format!("画布创建失败: {width}x{height}"))?;
        let c = layout.background;
        pixmap.fill(tiny_skia::Color::from_rgba8(c.r, c.g, c.b, 255));
        let scale = width as f32 / view.w;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_translate(x - view.x - PAD, y - view.y - PAD)
                .post_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        Ok(pixmap)
    }

    /// 几帧一批并行画，按顺序交出去。
    fn each<T: Send>(
        &self,
        progress: &dyn Fn(usize, usize) -> bool,
        encode: &(dyn Fn(&tiny_skia::Pixmap) -> Result<T, String> + Sync),
        accept: &mut dyn FnMut(T) -> Result<(), String>,
    ) -> Result<(), MovieError> {
        let batch = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 8));
        let mut next = 0;
        while next < self.frames {
            if !progress(next, self.frames) {
                return Err(MovieError::Cancelled);
            }
            let end = (next + batch).min(self.frames);
            let done: Vec<Result<T, String>> = std::thread::scope(|scope| {
                let jobs: Vec<_> = (next..end)
                    .map(|i| scope.spawn(move || encode(&self.picture(i)?)))
                    .collect();
                jobs.into_iter()
                    .map(|j| {
                        j.join()
                            .unwrap_or_else(|_| Err("画这一帧时出错".to_string()))
                    })
                    .collect()
            });
            for item in done {
                accept(item?)?;
            }
            next = end;
        }
        progress(self.frames, self.frames);
        Ok(())
    }

    fn with_ffmpeg(
        &self,
        ffmpeg: &Path,
        progress: &dyn Fn(usize, usize) -> bool,
    ) -> Result<Vec<u8>, MovieError> {
        encode_h264(
            ffmpeg,
            self.input.size,
            (&self.input.fps.to_string(), None),
            &mut |write| self.each(progress, &|p| Ok(p.data().to_vec()), write),
        )
    }
}

/// 逐帧交出 RGBA 画面。
type Feed<'a> =
    dyn FnMut(&mut dyn FnMut(Vec<u8>) -> Result<(), String>) -> Result<(), MovieError> + 'a;

/// `rates` 是交来的画面每秒几帧，和成片每秒几帧（不给就一样）。
fn encode_h264(
    ffmpeg: &Path,
    (width, height): (u32, u32),
    rates: (&str, Option<u32>),
    feed: &mut Feed,
) -> Result<Vec<u8>, MovieError> {
    let encoder = h264_encoder(ffmpeg).ok_or("这份 ffmpeg 不会编 H.264".to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let out = Leftover(
        std::env::temp_dir().join(format!("ramo-growth-{}-{stamp}.mp4", std::process::id())),
    );
    let mut command = quiet(ffmpeg);
    command
        .args(["-loglevel", "error", "-y", "-f", "rawvideo"])
        .args(["-pix_fmt", "rgba", "-s", &format!("{width}x{height}")])
        .args(["-r", rates.0, "-i", "pipe:0"])
        .args([
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
        ])
        .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
        .args(["-color_trc", "bt709", "-c:v", encoder]);
    match encoder {
        "libx264" => command.args(["-crf", "18", "-preset", "medium"]),
        _ => command.args(["-b:v", "8M"]),
    };
    if let Some(out) = rates.1 {
        command.args(["-r", &out.to_string()]);
    }
    let mut child = command
        .args(["-movflags", "+faststart"])
        .arg(&out.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let fed = match child.stdin.take() {
        Some(mut pipe) => feed(&mut |data| pipe.write_all(&data).map_err(|e| e.to_string())),
        None => Err(MovieError::Failed("ffmpeg 没有接上".into())),
    };
    if fed.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    fed?;
    if !status.success() {
        return Err(MovieError::Failed(format!("ffmpeg 没有编成：{status}")));
    }
    Ok(std::fs::read(&out.0).map_err(|e| e.to_string())?)
}

/// 用完就删的临时文件。
struct Leftover(PathBuf);

impl Drop for Leftover {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(windows)]
fn quiet(program: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(program);
    // 不弹出黑色的命令行窗口。
    command.creation_flags(0x0800_0000);
    command
}

#[cfg(not(windows))]
fn quiet(program: &Path) -> Command {
    Command::new(program)
}

fn h264_encoder(ffmpeg: &Path) -> Option<&'static str> {
    let out = quiet(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let list = String::from_utf8_lossy(&out.stdout).into_owned();
    ["libx264", "h264_videotoolbox", "h264_mf", "libopenh264"]
        .into_iter()
        .find(|name| list.split_whitespace().any(|word| word == *name))
}

/// 找电脑上的 ffmpeg。从访达或开始菜单启动的程序拿不到终端里的 PATH，常见的位置也看一眼。
pub fn find_ffmpeg() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let mut folders: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    folders.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    if let Some(home) = std::env::var_os("HOME") {
        folders.push(Path::new(&home).join(".local/bin"));
    }
    folders
        .into_iter()
        .filter(|f| f.is_absolute())
        .map(|f| f.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_model::{Sheet, Topic};

    /// 电脑上没有 ffmpeg，或者它坏了，都还能录出视频，并且如实说用的是哪种编码。
    #[test]
    fn a_missing_or_broken_ffmpeg_still_gives_a_playable_mp4() {
        let mut doc = Document::default();
        let root = doc.create(Topic::new("r", Some("根".into()))).unwrap();
        doc.push_sheet(Sheet {
            id: "s".into(),
            title: None,
            root,
            extra: Default::default(),
        })
        .unwrap();
        let layout = mm_layout::layout_sheet(
            &doc,
            0,
            &mm_layout::EstimateMeasurer,
            &mm_layout::Metrics::default(),
        )
        .unwrap();
        let growth = Growth::new(layout, 2.0);
        let overlays = Overlays::default();
        let input = MovieInput {
            doc: &doc,
            sheet: 0,
            growth: &growth,
            images: HashMap::new(),
            overlays: &overlays,
            size: (160, 90),
            fps: 2,
        };
        for ffmpeg in [None, Some(Path::new("/没有/这个/ffmpeg"))] {
            let movie = growth_movie(&input, MovieFormat::Mp4, ffmpeg, &|_, _| true).unwrap();
            assert_eq!(movie.codec, "mjpeg");
            assert_eq!(&movie.bytes[4..8], b"ftyp");
            assert!(movie.frames >= 4);
        }
    }
}
