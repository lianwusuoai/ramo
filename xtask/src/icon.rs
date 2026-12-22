//! 应用图标：从矢量源 `crates/desktop/assets/icon.svg` 生成各尺寸位图和 macOS 的 `.icns`。
//!
//! - `cargo xtask icon`：重新生成 `crates/desktop/assets/icon-<尺寸>.png`（窗口图标用其中的 256）。
//!   同时生成 Windows 用的 `icon.ico`，由 `crates/desktop/build.rs` 嵌进 `Ramo.exe`。
//! - `cargo xtask bundle` 会调用 [`icns`]，用系统自带的 `iconutil` 打成 `.icns`。

use crate::Result;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 仓库里保存的位图尺寸。
const SIZES: [u32; 7] = [16, 32, 64, 128, 256, 512, 1024];

fn source(root: &Path) -> PathBuf {
    root.join("crates/desktop/assets/icon.svg")
}

/// 把矢量源画成边长为 `size` 的位图。
fn render(svg: &[u8], size: u32) -> Result<Pixmap> {
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default(), &usvg::Resolvers::default())?;
    let mut pixmap = Pixmap::new(size, size).ok_or("图标尺寸无效")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

pub fn run(root: &Path) -> Result<()> {
    let svg = std::fs::read(source(root))?;
    let dir = root.join("crates/desktop/assets");
    for size in SIZES {
        let path = dir.join(format!("icon-{size}.png"));
        render(&svg, size)?.save_png(&path)?;
        println!("✓ {}", path.display());
    }
    let path = dir.join("icon.ico");
    std::fs::write(&path, ico(&svg)?)?;
    println!("✓ {}", path.display());
    Ok(())
}

/// Windows 图标文件。小尺寸用位图、256 用 PNG，这是资源管理器各版本都认的组合。
fn ico(svg: &[u8]) -> Result<Vec<u8>> {
    const ICO: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
    let mut images = Vec::new();
    for size in ICO {
        let pixmap = render(svg, size)?;
        if size == 256 {
            images.push(pixmap.encode_png()?);
            continue;
        }
        // BITMAPINFOHEADER，高度写两倍（颜色加掩码），像素从下往上存。
        let mut data = Vec::new();
        for v in [40, size, size * 2] {
            data.extend(v.to_le_bytes());
        }
        data.extend([1, 0, 32, 0]);
        data.extend([0; 24]);
        for y in (0..size).rev() {
            for x in 0..size {
                let c = pixmap.pixel(x, y).ok_or("图标像素越界")?.demultiply();
                data.extend([c.blue(), c.green(), c.red(), c.alpha()]);
            }
        }
        // 透明度已经在颜色里，掩码全零，每行按 4 字节对齐。
        data.resize(data.len() + (size.div_ceil(32) * 4 * size) as usize, 0);
        images.push(data);
    }
    let mut out = vec![0, 0, 1, 0, ICO.len() as u8, 0];
    let mut offset = 6 + 16 * ICO.len() as u32;
    for (size, data) in ICO.iter().zip(&images) {
        // 256 在一个字节里写成 0。
        out.extend([*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += data.len() as u32;
    }
    out.extend(images.concat());
    Ok(out)
}

/// 生成 `.icns` 到 `out`。iconset 的文件名和尺寸是 `iconutil` 规定的。
pub fn icns(root: &Path, out: &Path) -> Result<()> {
    let svg = std::fs::read(source(root))?;
    let iconset = root.join("target/release/bundle/Ramo.iconset");
    std::fs::create_dir_all(&iconset)?;
    for base in [16u32, 32, 128, 256, 512] {
        render(&svg, base)?.save_png(iconset.join(format!("icon_{base}x{base}.png")))?;
        render(&svg, base * 2)?.save_png(iconset.join(format!("icon_{base}x{base}@2x.png")))?;
    }
    let status = Command::new("iconutil")
        .args(["--convert", "icns", "--output"])
        .arg(out)
        .arg(&iconset)
        .status()?;
    if !status.success() {
        return Err("iconutil 没能生成 .icns".into());
    }
    Ok(())
}
