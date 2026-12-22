//! 给 Windows 的 `Ramo.exe` 嵌入图标和版本信息。
//!
//! 直接按 Win32 的 .res 格式写出资源文件，交给微软的链接器，不需要资源编译器，
//! 也不用新增依赖。别的平台什么都不做。

use std::env;
use std::error::Error;
use std::path::PathBuf;

const ICON: u16 = 3;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" || env::var("CARGO_CFG_TARGET_ENV")? != "msvc"
    {
        return Ok(());
    }
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let ico = std::fs::read(root.join("assets/icon.ico"))?;
    let out = PathBuf::from(env::var("OUT_DIR")?).join("ramo.res");
    std::fs::write(&out, resources(&ico, &env::var("CARGO_PKG_VERSION")?)?)?;
    println!("cargo:rustc-link-arg-bins={}", out.display());
    Ok(())
}

fn resources(ico: &[u8], version: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    // .res 文件以一条空资源开头。
    let mut out = Vec::new();
    entry(&mut out, 0, 0, 0, 0, &[]);

    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    let count = u16_at(4).ok_or("icon.ico 不完整")?;
    // 图标组的目录和 .ico 的目录相同，只是末尾的文件偏移换成资源编号。
    let mut group = ico.get(..6).ok_or("icon.ico 不完整")?.to_vec();
    for id in 1..=count {
        let at = 6 + 16 * (usize::from(id) - 1);
        let (Some(size), Some(offset)) = (u32_at(at + 8), u32_at(at + 12)) else {
            return Err("icon.ico 不完整".into());
        };
        let data = ico.get(offset as usize..(offset + size) as usize);
        entry(
            &mut out,
            ICON,
            id,
            0,
            0x1010,
            data.ok_or("icon.ico 不完整")?,
        );
        group.extend(ico.get(at..at + 12).ok_or("icon.ico 不完整")?);
        group.extend(id.to_le_bytes());
    }
    entry(&mut out, GROUP_ICON, 1, 0, 0x1030, &group);
    entry(&mut out, VERSION, 1, 0x0409, 0x0030, &version_info(version));
    Ok(out)
}

/// 一条资源：长度、类型编号、名称编号、属性，然后是数据，整体按 4 字节对齐。
fn entry(out: &mut Vec<u8>, kind: u16, name: u16, language: u16, flags: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for word in [0xFFFF, kind, 0xFFFF, name, 0, 0, flags, language] {
        out.extend(word.to_le_bytes());
    }
    out.extend([0; 8]);
    out.extend(data);
    pad(out);
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// 版本信息里的一个节点：总长、值长、类型（1 是文字）、名称、值、子节点。
fn node(name: &str, value: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let length = if text { value.len() / 2 } else { value.len() };
    let mut out = vec![0, 0];
    out.extend((length as u16).to_le_bytes());
    out.extend(u16::from(text).to_le_bytes());
    out.extend(wide(name));
    pad(&mut out);
    out.extend(value);
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let total = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&total);
    out
}

fn version_info(version: &str) -> Vec<u8> {
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let high = next() << 16 | next();
    let low = next() << 16;
    let mut fixed = Vec::new();
    // VS_FIXEDFILEINFO：签名、结构版本、文件版本、产品版本、标志、Windows NT、应用程序。
    for v in [
        0xFEEF_04BD,
        0x0001_0000,
        high,
        low,
        high,
        low,
        0x3F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ] {
        fixed.extend(u32::to_le_bytes(v));
    }
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", "千枝 Ramo"),
        ("FileVersion", version),
        ("InternalName", "Ramo"),
        ("OriginalFilename", "Ramo.exe"),
        ("ProductName", "千枝 Ramo"),
        ("ProductVersion", version),
    ]
    .iter()
    .map(|(name, value)| node(name, &wide(value), true, &[]))
    .collect();
    // 0409 04B0：英语、Unicode。
    let table = node("040904B0", &[], true, &strings);
    let translation = node("Translation", &[0x09, 0x04, 0xB0, 0x04], false, &[]);
    node(
        "VS_VERSION_INFO",
        &fixed,
        false,
        &[
            node("StringFileInfo", &[], true, &[table]),
            node("VarFileInfo", &[], true, &[translation]),
        ],
    )
}
