//! 交给别的程序打开的临时副本：附件、录音和打印用的 PDF。
//!
//! 每份放进单独的文件夹，同名文件互不覆盖。窗口关闭时清掉；程序崩溃留下的，
//! 一天以后再启动时清掉。用户在别的程序里改过的副本一律留着，不替用户扔东西。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const PREFIX: &str = "ramo-open-";
/// 写完副本之后落的标记，比它新的文件就是用户改过的。
const MARK: &str = ".ramo";
/// 刚交出去的文件，别的程序可能还没来得及读。
const FRESH: Duration = Duration::from_secs(30);
const STALE: Duration = Duration::from_secs(24 * 60 * 60);

pub(crate) struct TempFiles {
    base: PathBuf,
    dirs: Vec<PathBuf>,
    count: usize,
}

impl Default for TempFiles {
    fn default() -> Self {
        Self::new(std::env::temp_dir())
    }
}

impl TempFiles {
    fn new(base: PathBuf) -> Self {
        Self {
            base,
            dirs: Vec::new(),
            count: 0,
        }
    }

    /// 把内容写成一份只有当前用户能看的临时副本。
    pub(crate) fn put(&mut self, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut private = std::fs::DirBuilder::new();
            private.mode(0o700);
            private
        };
        #[cfg(not(unix))]
        let builder = std::fs::DirBuilder::new();
        // 不用已经存在的文件夹：里面可能是别人的东西。
        let dir = loop {
            self.count += 1;
            let dir = self
                .base
                .join(format!("{PREFIX}{}-{}", std::process::id(), self.count));
            match builder.create(&dir) {
                Ok(()) => break dir,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && self.count < 10_000 => {}
                Err(e) => return Err(e),
            }
        };
        self.dirs.push(dir.clone());
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        std::fs::write(dir.join(MARK), [])?;
        Ok(path)
    }

    /// 清掉本窗口交出去的副本。
    pub(crate) fn clean(&mut self) {
        self.dirs.retain(|dir| !remove(dir, FRESH));
    }

    /// 清掉以前崩溃时没来得及清的副本。别的窗口还开着，所以只看放了一天以上的。
    pub(crate) fn sweep(&self) {
        for entry in std::fs::read_dir(&self.base)
            .into_iter()
            .flatten()
            .flatten()
        {
            let ours = entry.file_name().to_string_lossy().starts_with(PREFIX);
            if ours && entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove(&entry.path(), STALE);
            }
        }
    }
}

impl Drop for TempFiles {
    fn drop(&mut self) {
        self.clean();
    }
}

/// 副本没被改过、也放够了时间，就删掉。返回是否已经不在了。
fn remove(dir: &Path, age: Duration) -> bool {
    let modified = |path: &Path| std::fs::symlink_metadata(path)?.modified();
    // 没有标记的不是这里写的，或者没写完整，都不碰。
    let Ok(mark) = modified(&dir.join(MARK)) else {
        return !dir.exists();
    };
    if SystemTime::now()
        .duration_since(mark)
        .is_ok_and(|passed| passed < age)
    {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    if entries
        .iter()
        .any(|p| modified(p).map_or(true, |m| m > mark))
    {
        return false;
    }
    // 先删内容再删标记：中途失败（Windows 上文件正开着）下次还认得出来。
    let (marks, files): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|p| p.file_name().is_some_and(|n| n == MARK));
    files
        .iter()
        .chain(&marks)
        .all(|p| std::fs::remove_file(p).is_ok())
        && std::fs::remove_dir(dir).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_removed_unless_the_user_changed_them() {
        let base = std::env::temp_dir().join(format!("ramo-temp-test-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let mut files = TempFiles::new(base.clone());
        let kept = files.put("报告.docx", b"old").unwrap();
        let gone = files.put("报告.docx", b"old").unwrap();
        assert_ne!(kept, gone);
        // 刚交出去的先不删。
        files.clean();
        assert!(gone.exists());

        let set = |path: &Path, ago: u64| {
            let time = SystemTime::now() - Duration::from_secs(ago);
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_modified(time).unwrap();
        };
        for path in [&kept, &gone] {
            set(path, 100);
            set(&path.with_file_name(MARK), 100);
        }
        set(&kept, 50);
        files.clean();
        assert!(!gone.parent().unwrap().exists());
        assert!(kept.exists(), "用户改过的副本要留着");

        // 崩溃留下的：放够一天才清。
        let left = files.put("录音.m4a", b"x").unwrap();
        let days = |path: &Path| {
            set(path, 200_000);
            set(&path.with_file_name(MARK), 200_000);
        };
        TempFiles::new(base.clone()).sweep();
        assert!(left.exists());
        days(&left);
        TempFiles::new(base.clone()).sweep();
        assert!(!left.exists() && kept.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
