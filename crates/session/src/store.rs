use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 同一进程里并发写临时文件时，光靠时间戳可能撞名（用 create_new 的线程会互相
/// 删掉对方的临时文件），所以再加一个递增序号。
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 预写到目标同目录的临时文件（已落盘并读回校验），调用 [`StagedFile::commit`]
/// 才会替换目标；若未提交而丢弃，自动清理临时文件。
pub(crate) struct StagedFile {
    temp: PathBuf,
    target: PathBuf,
    committed: bool,
}

impl StagedFile {
    /// 原子替换目标路径并尝试同步父目录。
    pub(crate) fn commit(mut self) -> io::Result<()> {
        fs::rename(&self.temp, &self.target)?;
        self.committed = true;
        // 让目录项的变更也落盘。Windows 不支持打开目录，失败不算错。
        if let Some(dir) = self.target.parent().filter(|d| !d.as_os_str().is_empty())
            && let Ok(handle) = fs::File::open(dir)
        {
            let _ = handle.sync_all();
        }
        Ok(())
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.temp);
        }
    }
}

/// 阶段 1：把字节写到目标同目录的唯一临时文件、`sync_all` 并读回核对一致。
/// 返回的 [`StagedFile`] 尚未改动目标文件；丢弃时会自动删除临时文件。
///
/// 替换用的是 rename，只换内容、不该换掉别的东西，所以：路径是软链接时写到它
/// 指向的真实文件，链接本身保留；原文件的权限和扩展属性先抄到临时文件上。
pub(crate) fn stage(path: &Path, bytes: &[u8]) -> io::Result<StagedFile> {
    // 只在末级确实是链接时解析，普通路径保持调用者给的写法。断开的链接照旧处理。
    let resolved = fs::symlink_metadata(path)
        .is_ok_and(|m| m.file_type().is_symlink())
        .then(|| fs::canonicalize(path).ok())
        .flatten();
    let path = resolved.as_deref().unwrap_or(path);
    let temp = temp_path(path)?;
    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        // 先收紧权限再写内容，私密文件的内容不会有片刻对别人可读。
        keep_attributes(path, &temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if fs::read(&temp)? != bytes {
            return Err(io::Error::other("临时文件读回后与写入内容不一致"));
        }
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp);
        return Err(err);
    }
    Ok(StagedFile {
        temp,
        target: path.to_path_buf(),
        committed: false,
    })
}

/// 把原文件的权限和扩展属性（访达标签、来源标记等）抄到 `temp`。原文件不存在时不做事。
#[cfg(unix)]
fn keep_attributes(original: &Path, temp: &Path) -> io::Result<()> {
    let Ok(meta) = fs::metadata(original) else {
        return Ok(());
    };
    // 扩展属性尽力而为：系统保留的属性不许普通程序写，不能因此存不了盘。
    // 要在设权限之前抄，只读文件设完权限就不能再加属性了。
    if let Ok(names) = xattr::list(original) {
        for name in names {
            if let Ok(Some(value)) = xattr::get(original, &name) {
                let _ = xattr::set(temp, &name, &value);
            }
        }
    }
    fs::set_permissions(temp, meta.permissions())
}

/// Windows 的权限由所在目录继承，没有要抄的东西。
#[cfg(not(unix))]
fn keep_attributes(_original: &Path, _temp: &Path) -> io::Result<()> {
    Ok(())
}

/// 安全写文件：先写到同目录的临时文件并落盘，读回核对无误后再替换目标。
/// 任何一步失败，目标位置上原有的文件都保持不变。
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    stage(path, bytes)?.commit()
}

/// 不覆盖地安全写文件：内容先写进同目录的临时文件并读回核对，再用硬链接原子地
/// 挂到目标名上。目标已经存在（包括检查之后、写入之前被别的进程创建）时
/// `hard_link` 失败并原样返回 `AlreadyExists`，绝不替换原有文件。
///
/// 「先 exists 再 rename」有 check-then-write 竞态：rename 会替换掉那个刚到
/// 的同名文件。所以「不覆盖」必须由这一步在本文件系统上原子地保证。
pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_new_with(path, bytes, |temp, path| fs::hard_link(temp, path))
}

/// `link` 只在测试里换掉，用来模拟没有硬链接的文件系统。
fn write_new_with(
    path: &Path,
    bytes: &[u8],
    link: fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let temp = temp_path(path)?;
    let result = write_and_link(&temp, path, bytes, link);
    // 成功时临时名与目标是同一个 inode 的两个链接，删掉临时名不影响目标。
    let _ = fs::remove_file(&temp);
    result
}

/// 按 `overwrite` 决定覆盖写或原子新建写。
/// `overwrite == false` 时由 `write_new` 原子拒绝已存在目标（返回 `AlreadyExists`）。
pub(crate) fn write_file(path: &Path, bytes: &[u8], overwrite: bool) -> io::Result<()> {
    if overwrite {
        write_atomic(path, bytes)
    } else {
        write_new(path, bytes)
    }
}

fn write_and_link(
    temp: &Path,
    path: &Path,
    bytes: &[u8],
    link: fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    if fs::read(temp)? != bytes {
        return Err(io::Error::other("临时文件读回后与写入内容不一致"));
    }
    match link(temp, path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
        // 多数 U 盘（exFAT、FAT32）和部分网络盘没有硬链接，退回直接新建。
        Err(_) => create_directly(path, bytes)?,
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
        && let Ok(handle) = fs::File::open(dir)
    {
        let _ = handle.sync_all();
    }
    Ok(())
}

/// 没有硬链接时的新建写。`create_new` 同样由系统保证不覆盖已有文件；
/// 写到一半失败时删掉自己刚建的这个文件，不留半截内容。
fn create_directly(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        if fs::read(path)? != bytes {
            return Err(io::Error::other("文件读回后与写入内容不一致"));
        }
        Ok(())
    })();
    drop(file);
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

fn temp_path(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "保存路径没有文件名"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.{stamp}.{seq}.tmp", std::process::id()));
    Ok(path.with_file_name(temp_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mm-store-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

    #[test]
    fn write_new_writes_a_fresh_path() {
        let dir = temp_dir("fresh");
        let path = dir.join("a.bin");
        write_new(&path, b"hello").expect("新路径应写入成功");
        assert_eq!(fs::read(&path).expect("读"), b"hello");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_new_refuses_existing_path_and_keeps_content() {
        let dir = temp_dir("exists");
        let path = dir.join("a.bin");
        fs::write(&path, b"old").expect("写旧文件");
        let err = write_new(&path, b"new").expect_err("已存在必须失败");
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).expect("读"), b"old");
        let _ = fs::remove_dir_all(&dir);
    }

    fn no_links(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    /// exFAT、FAT32 等文件系统没有硬链接：新文件仍要能写成，也仍然不覆盖已有文件。
    #[test]
    fn write_new_works_without_hard_links_and_still_never_overwrites() {
        let dir = temp_dir("nolink");
        let path = dir.join("a.bin");
        write_new_with(&path, b"hello", no_links).expect("没有硬链接也应写入成功");
        assert_eq!(fs::read(&path).expect("读"), b"hello");
        let err = write_new_with(&path, b"new", no_links).expect_err("已存在必须失败");
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).expect("读"), b"hello");
        assert_eq!(
            fs::read_dir(&dir).expect("列目录").count(),
            1,
            "不留临时文件"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// 多个线程同时往同一个新路径 write_new：只能有一个成功，其余 AlreadyExists，
    /// 且落盘内容正是成功者的字节。证明「不覆盖」是写入本身原子保证的。
    #[test]
    fn write_new_lets_exactly_one_concurrent_writer_win() {
        let dir = temp_dir("race");
        let path = Arc::new(dir.join("a.bin"));
        let n = 8;
        let barrier = Arc::new(Barrier::new(n));
        let mut handles = Vec::new();
        for i in 0..n {
            let path = Arc::clone(&path);
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                let bytes = vec![b'a' + i as u8; 64];
                barrier.wait();
                (write_new(&path, &bytes), bytes)
            }));
        }
        let mut winners = 0;
        let mut winning = Vec::new();
        for h in handles {
            let (res, bytes) = h.join().expect("线程");
            match res {
                Ok(()) => {
                    winners += 1;
                    winning = bytes;
                }
                Err(e) => assert_eq!(e.kind(), io::ErrorKind::AlreadyExists),
            }
        }
        assert_eq!(winners, 1, "只能有一个线程成功");
        assert_eq!(fs::read(&*path).expect("读"), winning);
        let _ = fs::remove_dir_all(&dir);
    }
}
