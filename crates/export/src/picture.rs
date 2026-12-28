//! 用户图片的像素处理：裁剪、求平均颜色。

use image::{DynamicImage, ImageFormat};
use mm_layout::Color;
use std::io::Cursor;

/// 边长上限和画布解码一致，超大图片先拒绝，免得占满内存。
const MAX_SIDE: u32 = 16_384;

fn decode(bytes: &[u8]) -> Result<(DynamicImage, Option<ImageFormat>), String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("无法识别图像格式：{e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let format = reader.format();
    let picture = reader
        .decode()
        .map_err(|e| format!("图像像素解码失败：{e}"))?;
    Ok((picture, format))
}

/// 裁剪结果：图片内容、扩展名和像素宽高。
pub struct Cropped {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
    pub size: (u32, u32),
}

/// 从左、上、右、下各裁掉一定比例（0–1），至少留一个像素。
/// JPEG 仍存成 JPEG，其余格式存成 PNG，透明部分保留。
pub fn crop_image(bytes: &[u8], cut: [f64; 4]) -> Result<Cropped, String> {
    let (picture, format) = decode(bytes)?;
    let (w, h) = (picture.width(), picture.height());
    let edge = |side: u32, near: f64, far: f64| {
        let start = (f64::from(side) * near).round() as u32;
        let end = side.saturating_sub((f64::from(side) * far).round() as u32);
        let start = start.min(side.saturating_sub(1));
        (start, end.max(start + 1) - start)
    };
    let (x, cw) = edge(w, cut[0], cut[2]);
    let (y, ch) = edge(h, cut[1], cut[3]);
    let part = picture.crop_imm(x, y, cw, ch);
    let mut out = Cursor::new(Vec::new());
    let ext = if format == Some(ImageFormat::Jpeg) {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
            .encode_image(&part.to_rgb8())
            .map_err(|e| format!("图片编码失败：{e}"))?;
        "jpg"
    } else {
        part.write_to(&mut out, ImageFormat::Png)
            .map_err(|e| format!("图片编码失败：{e}"))?;
        "png"
    };
    Ok(Cropped {
        bytes: out.into_inner(),
        ext,
        size: (cw, ch),
    })
}

/// 整张图的平均颜色，透明部分按白底算。
pub fn image_tone(bytes: &[u8]) -> Result<Color, String> {
    let (picture, _) = decode(bytes)?;
    let small = picture.thumbnail(32, 32).to_rgba8();
    let mut sum = [0u32; 3];
    let mut count = 0u32;
    for pixel in small.pixels() {
        let [r, g, b, a] = pixel.0;
        let c = Color { r, g, b, a }.over(Color::WHITE);
        for (total, value) in sum.iter_mut().zip([c.r, c.g, c.b]) {
            *total += u32::from(value);
        }
        count += 1;
    }
    let mean = |total: u32| (total / count.max(1)) as u8;
    Ok(Color::rgb(mean(sum[0]), mean(sum[1]), mean(sum[2])))
}
