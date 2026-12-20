//! 窗口级草稿。只写本机应用目录，和原件、手动文件缓存分开。
//! 未保存的普通文档各占一个槽。崩溃后通过 file.fileCache 恢复成无路径副本。
use crate::{CommandError, Session, store};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

impl Session {
    pub(crate) fn protected(&self) -> bool {
        self.package.is_encrypted()
            || self.encryption_password.is_some()
            || self.doc.sheets().iter().any(|s| {
                s.extra
                    .get("extensions")
                    .and_then(|a| a.as_array())
                    .is_some_and(|a| a.iter().any(|e| e["provider"] == "org.xmind.ui.password"))
            })
    }
    pub(crate) fn recovery_bytes(&self) -> Result<Vec<u8>, CommandError> {
        if self.protected() || !self.is_readable() {
            return Err(CommandError::BadArgs(
                "受保护或不可读取的文档不能写入明文缓存".into(),
            ));
        }
        let bytes = self.package.write(&self.doc)?;
        let opened = mm_format_xmind::open(bytes.clone())?;
        if !opened
            .document
            .as_ref()
            .is_some_and(|d| d.content_eq(&self.doc))
        {
            return Err(CommandError::VerifyFailed);
        }
        Ok(bytes)
    }
}

struct Slot {
    token: Arc<()>,
    id: String,
    state: Option<u64>,
    pending: Option<Instant>,
}

/// 同一应用目录只允许一个恢复管理器操作自己的临时草稿。
pub struct Recovery {
    dir: PathBuf,
    _lock: File,
    available: Vec<String>,
    slots: Vec<Slot>,
    next: u64,
}

impl Recovery {
    pub fn open(dir: PathBuf) -> std::io::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("drafts.lock"))?;
        lock.try_lock()?;
        let mut available = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_file()
                && path.extension().is_some_and(|e| e == "xmind")
                && let Some(id) = path.file_stem().and_then(|s| s.to_str())
                && id.strip_prefix("cache-").is_some_and(|s| {
                    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'-')
                })
            {
                available.push(id.to_owned());
            }
        }
        available.sort_unstable_by(|a, b| b.cmp(a));
        Ok(Self {
            dir,
            _lock: lock,
            available,
            slots: vec![],
            next: 0,
        })
    }

    pub fn available(&self) -> &[String] {
        &self.available
    }

    pub fn restore(&mut self, session: &mut Session, id: &str) -> Result<(), CommandError> {
        if session.path().is_some() || session.is_dirty() || !self.available.iter().any(|v| v == id)
        {
            return Err(CommandError::BadArgs("请在空白文档中恢复草稿".into()));
        }
        let args = serde_json::Map::from_iter([
            ("action".to_owned(), "restore".into()),
            ("id".to_owned(), id.into()),
            (
                "cacheDir".to_owned(),
                self.dir.to_string_lossy().into_owned().into(),
            ),
        ]);
        session.run("file.fileCache", &args)?;
        self.available.retain(|s| s != id);
        self.slots.push(Slot {
            token: session.document_token.clone(),
            id: id.into(),
            state: Some(session.doc_state()),
            pending: None,
        });
        Ok(())
    }

    /// 返回到下一次写入的等待时间。连续编辑不会无限延后，也不在每一帧序列化文档。
    pub fn tick(
        &mut self,
        session: &Session,
        now: Instant,
    ) -> Result<Option<Duration>, CommandError> {
        let mut next = None;
        let dir = &self.dir;
        for slot in &self.slots {
            if !session.tabs().any(|t| {
                Arc::ptr_eq(&t.document_token, &slot.token) && t.is_dirty() && !t.protected()
            }) {
                clear_draft(dir, slot)?;
            }
        }
        self.slots.retain(|slot| {
            session.tabs().any(|t| {
                Arc::ptr_eq(&t.document_token, &slot.token) && t.is_dirty() && !t.protected()
            })
        });
        for tab in session
            .tabs()
            .filter(|t| t.is_dirty() && t.is_readable() && !t.protected())
        {
            let slot = if let Some(i) = self
                .slots
                .iter()
                .position(|s| Arc::ptr_eq(&s.token, &tab.document_token))
            {
                &mut self.slots[i]
            } else {
                self.next += 1;
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let id = format!("cache-{stamp}-{}", self.next);
                self.slots.push(Slot {
                    token: tab.document_token.clone(),
                    id,
                    state: None,
                    pending: None,
                });
                self.slots.last_mut().ok_or(CommandError::VerifyFailed)?
            };
            if slot.state == Some(tab.doc_state()) {
                slot.pending = None;
                continue;
            }
            let due = *slot.pending.get_or_insert(now + Duration::from_secs(2));
            if now < due {
                next = Some(next.map_or(due - now, |d: Duration| d.min(due - now)));
                continue;
            }
            let file = dir.join(format!("{}.xmind", slot.id));
            let bytes = tab.recovery_bytes()?;
            store::write_file(&file, &bytes, slot.state.is_some())?;
            slot.state = Some(tab.doc_state());
            slot.pending = None;
        }
        Ok(next)
    }

    /// 窗口明确同意退出后才清理本次会话自己的草稿，崩溃、强制退出和未认领的副本不走这里。
    pub fn finish(&mut self) -> std::io::Result<()> {
        for slot in &self.slots {
            clear_draft(&self.dir, slot)?;
        }
        self.slots.clear();
        Ok(())
    }
}

fn clear_draft(dir: &Path, slot: &Slot) -> std::io::Result<()> {
    if slot.state.is_some() {
        match fs::remove_file(dir.join(format!("{}.xmind", slot.id))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}
