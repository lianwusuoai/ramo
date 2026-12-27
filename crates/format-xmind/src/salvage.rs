//! 文件包的目录坏了（下载中断、磁盘写满）时，按每个条目自己的头逐个找回内容。

use crate::error::FormatError;
use crate::package::{MAX_ENTRIES, SalvagedZip};
use std::io::{Cursor, Read};
use zip::ZipArchive;

const LOCAL: &[u8] = b"PK\x03\x04";
const HEADER: usize = 30;

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    match bytes.get(at..at + 2) {
        Some(b) => u16::from_le_bytes([b[0], b[1]]),
        None => 0,
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    match bytes.get(at..at + 4) {
        Some(b) => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        None => 0,
    }
}

fn next_header(bytes: &[u8], from: usize) -> Option<usize> {
    let tail = bytes.get(from..)?;
    let at = tail.windows(LOCAL.len()).position(|w| w == LOCAL)?;
    Some(at + from)
}

/// 不看目录，从头扫描。解出来的内容加起来不超过 `limit`。
pub(crate) fn scan(bytes: &[u8], limit: u64) -> Result<SalvagedZip, FormatError> {
    let mut out = SalvagedZip::default();
    let (mut total, mut at, mut seen) = (0u64, 0, 0);
    while let Some(head) = next_header(bytes, at) {
        at = head + LOCAL.len();
        let Some(fields) = bytes.get(head..head + HEADER) else {
            break;
        };
        let name_end = head + HEADER + usize::from(u16_at(fields, 26));
        let name = bytes.get(head + HEADER..name_end);
        let Some(name) = name.and_then(|n| std::str::from_utf8(n).ok()) else {
            continue;
        };
        seen += 1;
        if seen > MAX_ENTRIES {
            return Err(FormatError::TooManyEntries(seen));
        }
        let start = (name_end + usize::from(u16_at(fields, 28))).min(bytes.len());
        // 大小写在数据后面的条目（标志第 3 位），头里是 0，只能读到下一个条目为止。
        let sized = u16_at(fields, 6) & 8 == 0;
        let end = if sized {
            start.saturating_add(u32_at(fields, 18) as usize)
        } else {
            next_header(bytes, start).unwrap_or(bytes.len())
        };
        let whole = end <= bytes.len();
        let end = end.min(bytes.len());
        at = end.max(at);
        if name.is_empty() || name.ends_with('/') {
            continue;
        }
        let crc = sized.then(|| u32_at(fields, 14));
        let (data, complete) = inflate(&bytes[start..end], u16_at(fields, 8), crc, limit);
        total += data.len() as u64;
        if total > limit {
            let name = name.into();
            return Err(FormatError::TooLarge { name, limit });
        }
        if complete && whole {
            out.entries.insert(name.into(), data);
        } else {
            out.failed.push(format!("{name}（只读出一部分）"));
            out.partial.insert(name.into(), data);
        }
    }
    Ok(out)
}

/// 解一段压缩数据，返回内容和是否完整。解压库只认完整的包，所以补上头和目录，
/// 当成只有一个条目的包来读。没有校验值（`crc` 为空）时读到自然结束就算完整。
fn inflate(data: &[u8], method: u16, crc: Option<u32>, limit: u64) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let Ok(size) = u32::try_from(data.len()) else {
        return (out, false);
    };
    let common = |pack: &mut Vec<u8>| {
        for v in [20u16, 0, method, 0, 33] {
            pack.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc.unwrap_or(0), size, size] {
            pack.extend_from_slice(&v.to_le_bytes());
        }
        // 文件名长 1 字节，没有附加字段。
        pack.extend_from_slice(&[1, 0, 0, 0]);
    };
    let mut pack = LOCAL.to_vec();
    common(&mut pack);
    pack.push(b'x');
    pack.extend_from_slice(data);
    let Ok(directory) = u32::try_from(pack.len()) else {
        return (out, false);
    };
    pack.extend_from_slice(b"PK\x01\x02\x14\x00");
    common(&mut pack);
    pack.extend_from_slice(&[0; 14]);
    pack.push(b'x');
    pack.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00\x01\x00\x01\x00");
    // 目录项固定 46 字节，加 1 字节文件名。
    pack.extend_from_slice(&47u32.to_le_bytes());
    pack.extend_from_slice(&directory.to_le_bytes());
    pack.extend_from_slice(&[0; 2]);

    let Ok(mut archive) = ZipArchive::new(Cursor::new(pack.as_slice())) else {
        return (out, false);
    };
    let Ok(file) = archive.by_index(0) else {
        return (out, false);
    };
    let mut file = file.take(limit.saturating_add(1));
    let mut chunk = [0; 8192];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => return (out, true),
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            // 没有校验值的条目，读到最后总会报一次「校验不符」，那不算损坏。
            Err(e) => return (out, crc.is_none() && e.to_string().contains("checksum")),
        }
    }
}
