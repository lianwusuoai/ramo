//! 主题图片的后台解码和按显示尺寸缓存。
//!
//! 以前每帧在界面线程里把画布上全部图片按原尺寸解码、上传：500 张 1600 像素的照片
//! 打开时卡 6 秒多，显存要 3.8 GB。现在：
//! - 只请求画面里（含一圈余量）看得见的图片；
//! - 解码放在后台线程池（核数减一，最多 8 个），界面线程只读出文件包里的字节；
//! - 按「图片在屏幕上的像素」取 2 的幂档位缩小后再上传，放大画布时再请求更清楚的一档，
//!   没到之前先用手上最接近的一档顶着；
//! - 每帧最多上传、派发固定张数，避免一帧里集中卡顿；
//! - 纹理总量超过预算时，丢掉最久没用到的。

use eframe::egui;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// 一张图片原始字节最多多少、边长最多多少像素。超过的不载入，画占位框。
const IMAGE_MAX_BYTES: usize = 64 * 1024 * 1024;
const IMAGE_MAX_SIDE: u32 = 8192;
/// 缩小档位：屏幕像素向上取 2 的幂，限制在这个范围。
const MIN_SIDE: u32 = 128;
const MAX_SIDE: u32 = 2048;
/// 每帧最多上传几张、派发几张解码任务。
const UPLOADS_PER_FRAME: usize = 24;
const DISPATCH_PER_FRAME: usize = 32;
/// 纹理（RGBA）总字节预算。
const BUDGET_BYTES: usize = 384 * 1024 * 1024;

/// 屏幕上要画 `pixels` 像素宽（取长边）时该用哪一档。
pub(crate) fn side_for(pixels: f32) -> u32 {
    let wanted = pixels.max(1.0).ceil() as u32;
    wanted.next_power_of_two().clamp(MIN_SIDE, MAX_SIDE)
}

struct Job {
    generation: u64,
    entry: String,
    side: u32,
    bytes: Vec<u8>,
}

struct Done {
    generation: u64,
    entry: String,
    side: u32,
    image: Option<egui::ColorImage>,
}

struct Loaded {
    texture: egui::TextureHandle,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Slot {
    sides: BTreeMap<u32, Loaded>,
    pending: Option<u32>,
    /// 解码失败或不支持的格式：不再重试，画占位框。
    failed: bool,
}

pub(crate) struct ImageLoader {
    jobs: Option<Sender<Job>>,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    slots: HashMap<String, Slot>,
    /// 这一帧想要、还没派发的 (图片, 档位)，按画面顺序。
    requests: VecDeque<(String, u32)>,
    generation: u64,
    frame: u64,
    total_bytes: usize,
}

impl Default for ImageLoader {
    fn default() -> Self {
        let (done_tx, done_rx) = channel();
        Self {
            jobs: None,
            done_tx,
            done_rx,
            slots: HashMap::new(),
            requests: VecDeque::new(),
            generation: 0,
            frame: 0,
            total_bytes: 0,
        }
    }
}

/// 解码并缩小到长边不超过 `side`。
pub(crate) fn decode(bytes: &[u8], side: u32) -> Option<egui::ColorImage> {
    if bytes.len() > IMAGE_MAX_BYTES {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(IMAGE_MAX_SIDE);
    limits.max_image_height = Some(IMAGE_MAX_SIDE);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) > side {
        picture = picture.resize(side, side, image::imageops::FilterType::Triangle);
    }
    let pixels = picture.to_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        pixels.as_raw(),
    ))
}

impl ImageLoader {
    /// 打开别的文件、换画布等让旧图片失效时调用：清空缓存，丢弃还在路上的结果。
    pub(crate) fn reset(&mut self) {
        self.generation += 1;
        self.slots.clear();
        self.requests.clear();
        self.total_bytes = 0;
    }

    fn workers(&mut self, ctx: &egui::Context) -> Option<&Sender<Job>> {
        if self.jobs.is_none() {
            let (tx, rx) = channel::<Job>();
            let rx = Arc::new(Mutex::new(rx));
            let count = std::thread::available_parallelism()
                .map_or(2, |n| n.get())
                .saturating_sub(1)
                .clamp(1, 8);
            for i in 0..count {
                let rx = Arc::clone(&rx);
                let done = self.done_tx.clone();
                let ctx = ctx.clone();
                let spawned = std::thread::Builder::new()
                    .name(format!("图片解码 {i}"))
                    .spawn(move || {
                        loop {
                            let job = match rx.lock() {
                                Ok(guard) => guard.recv(),
                                Err(_) => return,
                            };
                            let Ok(job) = job else { return };
                            let image = mm_session::commands::display_image_at(
                                &job.entry, job.bytes, job.side,
                            )
                            .ok()
                            .and_then(|bytes| decode(&bytes, job.side));
                            let sent = done.send(Done {
                                generation: job.generation,
                                entry: job.entry,
                                side: job.side,
                                image,
                            });
                            if sent.is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                    });
                if spawned.is_err() {
                    break;
                }
            }
            self.jobs = Some(tx);
        }
        self.jobs.as_ref()
    }

    /// 每帧开始时调用：收下后台解码好的图片并上传（每帧有上限）。
    pub(crate) fn receive(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        for _ in 0..UPLOADS_PER_FRAME {
            let Ok(done) = self.done_rx.try_recv() else {
                // 队列已空。解码线程发送结果后会唤醒界面，不在等待期间空转。
                return;
            };
            if done.generation != self.generation {
                continue;
            }
            let slot = self.slots.entry(done.entry.clone()).or_default();
            if slot.pending == Some(done.side) {
                slot.pending = None;
            }
            match done.image {
                Some(image) => {
                    let bytes = image.pixels().len() * 4;
                    let texture = ctx.load_texture(
                        format!("{}#{}", done.entry, done.side),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.total_bytes += bytes;
                    if let Some(old) = slot.sides.insert(
                        done.side,
                        Loaded {
                            texture,
                            bytes,
                            used: self.frame,
                        },
                    ) {
                        self.total_bytes -= old.bytes;
                    }
                }
                None => slot.failed = true,
            }
        }
        // 达到单帧上限，合并的唤醒可能对应多帧结果。旧文档的结果也占用额度。
        ctx.request_repaint();
    }

    /// 画面要用这张图的这一档：记下用到，没有的话排进请求。
    pub(crate) fn want(&mut self, entry: &str, side: u32) {
        let frame = self.frame;
        let slot = self.slots.entry(entry.to_string()).or_default();
        for loaded in slot.sides.values_mut() {
            loaded.used = frame;
        }
        if slot.failed || slot.sides.contains_key(&side) || slot.pending.is_some() {
            return;
        }
        self.requests.push_back((entry.to_string(), side));
    }

    /// 派发这一帧的请求。`read` 从文件包里读出条目字节（界面线程上做，很快）。
    pub(crate) fn dispatch(&mut self, ctx: &egui::Context, read: impl Fn(&str) -> Option<Vec<u8>>) {
        let generation = self.generation;
        let mut sent = 0;
        while sent < DISPATCH_PER_FRAME {
            let Some((entry, side)) = self.requests.pop_front() else {
                break;
            };
            let slot = self.slots.entry(entry.clone()).or_default();
            if slot.pending.is_some() || slot.failed || slot.sides.contains_key(&side) {
                continue;
            }
            let Some(bytes) = read(&entry) else {
                slot.failed = true;
                continue;
            };
            slot.pending = Some(side);
            let Some(jobs) = self.workers(ctx) else {
                break;
            };
            if jobs
                .send(Job {
                    generation,
                    entry: entry.clone(),
                    side,
                    bytes,
                })
                .is_err()
            {
                if let Some(slot) = self.slots.get_mut(&entry) {
                    slot.pending = None;
                    slot.failed = true;
                }
                break;
            }
            sent += 1;
        }
        // 没派完的留到下一帧；这一帧没再要的丢掉，下一帧按新画面重排。
        if !self.requests.is_empty() {
            self.requests.clear();
            ctx.request_repaint();
        }
        self.evict();
    }

    /// 超过预算时丢掉最久没用到的纹理（这一帧用到的不丢）。
    fn evict(&mut self) {
        if self.total_bytes <= BUDGET_BYTES {
            return;
        }
        let mut all: Vec<(u64, String, u32, usize)> = self
            .slots
            .iter()
            .flat_map(|(entry, slot)| {
                slot.sides
                    .iter()
                    .map(move |(side, l)| (l.used, entry.clone(), *side, l.bytes))
            })
            .filter(|(used, ..)| *used < self.frame)
            .collect();
        all.sort_by_key(|(used, ..)| *used);
        for (_, entry, side, bytes) in all {
            if self.total_bytes <= BUDGET_BYTES {
                break;
            }
            if let Some(slot) = self.slots.get_mut(&entry)
                && slot.sides.remove(&side).is_some()
            {
                self.total_bytes -= bytes;
            }
        }
    }

    /// 画这张图用哪张纹理：正好的一档；没有时用最接近的（先找更清楚的）。
    pub(crate) fn best(&self, entry: &str, side: u32) -> Option<&egui::TextureHandle> {
        let slot = self.slots.get(entry)?;
        slot.sides
            .range(side..)
            .next()
            .or_else(|| slot.sides.range(..side).next_back())
            .map(|(_, l)| &l.texture)
    }

    /// 已上传纹理的总字节数（测试与性能检查用）。
    pub(crate) fn texture_bytes(&self) -> usize {
        self.total_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_buckets_round_up_to_powers_of_two_within_limits() {
        assert_eq!(side_for(10.0), MIN_SIDE);
        assert_eq!(side_for(129.0), 256);
        assert_eq!(side_for(256.0), 256);
        assert_eq!(side_for(100_000.0), MAX_SIDE);
    }

    #[test]
    fn pictures_decode_in_the_background_and_reuse_the_nearest_side() {
        let mut png = Vec::new();
        let source = image::RgbaImage::from_pixel(1200, 900, image::Rgba([200, 20, 30, 255]));
        image::DynamicImage::ImageRgba8(source)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let ctx = egui::Context::default();
        let mut loader = ImageLoader::default();
        let read = |entry: &str| (entry == "resources/a.png").then(|| png.clone());
        let wait_for = |loader: &mut ImageLoader, side: u32| {
            let start = std::time::Instant::now();
            loop {
                loader.receive(&ctx);
                loader.want("resources/a.png", side);
                loader.want("resources/missing.png", side);
                loader.dispatch(&ctx, read);
                if loader.slots["resources/a.png"].sides.contains_key(&side) {
                    return;
                }
                assert!(start.elapsed().as_secs() < 10, "后台解码没有完成");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        wait_for(&mut loader, 256);
        assert_eq!(
            loader.best("resources/a.png", 256).unwrap().resolution(),
            [256, 192]
        );
        // 放大后要更清楚的一档，没到之前先用手上的 256 档。
        assert_eq!(
            loader.best("resources/a.png", 1024).unwrap().resolution(),
            [256, 192]
        );
        wait_for(&mut loader, 1024);
        assert_eq!(
            loader.best("resources/a.png", 1024).unwrap().resolution(),
            [1024, 768]
        );
        assert!(loader.slots["resources/missing.png"].failed);
        assert!(loader.best("resources/missing.png", 256).is_none());
        // 换文件后旧缓存作废。
        loader.reset();
        assert!(loader.best("resources/a.png", 256).is_none());
        assert_eq!(loader.texture_bytes(), 0);
    }

    #[test]
    fn decoding_shrinks_large_pictures_to_the_requested_side() {
        let mut png = Vec::new();
        let source = image::RgbaImage::from_pixel(1600, 1200, image::Rgba([10, 20, 30, 255]));
        image::DynamicImage::ImageRgba8(source)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let small = decode(&png, 256).unwrap();
        assert_eq!(small.resolution(), [256, 192]);
        let full = decode(&png, 2048).unwrap();
        assert_eq!(full.resolution(), [1600, 1200]);
        assert!(decode(b"not an image", 256).is_none());
    }
}
