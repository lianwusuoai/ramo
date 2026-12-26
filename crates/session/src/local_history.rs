//! 覆盖前存一份上次成功读回的完整包。只在已绑定本机偏好的普通文档上启用。
use crate::{Args, CommandError, Session, canonical_target_key, store};
use mm_format_xmind::sha256_hex;
use mm_model::Document;
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

const SLOTS: usize = 10;
const LIMIT: usize = 32 * 1024 * 1024;
const MAGIC: &[u8] = b"Ramo-v1\n";
const HEADER: usize = MAGIC.len() + 64;

struct Version {
    slot: usize,
    id: String,
    size: u64,
    at: u128,
}
fn directory(prefs: &Path, path: &Path, create: bool) -> Result<PathBuf, CommandError> {
    let mut dir = prefs.join("Versions");
    let key = sha256_hex(canonical_target_key(path).as_os_str().as_encoded_bytes());
    for name in ["", &key] {
        if !name.is_empty() {
            dir.push(name);
        }
        if create {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.recursive(true).create(&dir)?;
        }
        match dir.symlink_metadata() {
            Ok(m) if m.is_dir() => {}
            Err(e) if !create && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
            _ => return Err(CommandError::VerifyFailed),
        }
    }
    Ok(dir)
}
fn slots(dir: &Path) -> Result<Vec<Version>, CommandError> {
    let mut versions = Vec::new();
    for slot in 0..SLOTS {
        let path = dir.join(format!("{slot}.version"));
        let m = match path.symlink_metadata() {
            Ok(m)
                if m.is_file() && (HEADER as u64..=(HEADER + LIMIT) as u64).contains(&m.len()) =>
            {
                m
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
            _ => return Err(CommandError::VerifyFailed),
        };
        let mut header = [0u8; HEADER];
        fs::File::open(path)?.read_exact(&mut header)?;
        let Some(hash) = header
            .strip_prefix(MAGIC)
            .filter(|s| s.iter().all(u8::is_ascii_hexdigit))
        else {
            return Err(CommandError::VerifyFailed);
        };
        versions.push(Version {
            slot,
            id: format!("{slot}-{}", String::from_utf8_lossy(hash)),
            size: m.len() - HEADER as u64,
            at: m
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
        });
    }
    versions.sort_by_key(|v| std::cmp::Reverse(v.at));
    Ok(versions)
}

/// 自动存回很频繁，隔这么久才另留一个版本。手动保存每次都留。
const QUIET_GAP: std::time::Duration = std::time::Duration::from_secs(10 * 60);

fn recent(at: u128) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    now >= at && now - at < QUIET_GAP.as_nanos()
}

impl Session {
    /// 这个文件在本机留了几个历史版本。它们都是没加密的，设密码时要告诉用户。
    pub fn plain_versions(&self) -> usize {
        let count = || {
            let dir = directory(&self.prefs_dir()?, self.path()?, false).ok()?;
            Some(slots(&dir).ok()?.len())
        };
        count().unwrap_or_default()
    }

    pub(crate) fn archive_before_save(
        &self,
        path: &Path,
        bytes: &[u8],
    ) -> Result<(), CommandError> {
        let Some(prefs) = self.prefs_dir() else {
            return Ok(());
        };
        if self.protected() || !self.is_readable() || bytes.len() > LIMIT {
            return Ok(());
        }
        let dir = directory(&prefs, path, true)?;
        let versions = slots(&dir)?;
        if self.quiet_save && versions.first().is_some_and(|v| recent(v.at)) {
            return Ok(());
        }
        let free = (0..SLOTS).find(|&s| versions.iter().all(|v| v.slot != s));
        let slot = free
            .or_else(|| versions.last().map(|v| v.slot))
            .ok_or(CommandError::VerifyFailed)?;
        let hash = sha256_hex(bytes);
        let payload = [MAGIC, hash.as_bytes(), bytes].concat();
        store::write_file(
            &dir.join(format!("{slot}.version")),
            &payload,
            free.is_none(),
        )?;
        Ok(())
    }
}

fn topics(doc: &Document) -> impl Iterator<Item = &mm_model::Topic> {
    doc.sheets()
        .iter()
        .flat_map(|sheet| doc.walk(sheet.root))
        .filter_map(|k| doc.topic(k))
}
fn compare(old: &Document, new: &Document) -> Value {
    let mut added = 0;
    let mut removed = 0;
    let mut changed = 0;
    let mut reordered = 0;
    let mut details = Vec::new();
    let sheets: std::collections::HashMap<_, _> = old
        .sheets()
        .iter()
        .enumerate()
        .map(|(i, s)| (&s.id, (i, s)))
        .collect();
    let mut changed_sheets = 0;
    for (i, s) in new.sheets().iter().enumerate() {
        if sheets.get(&s.id).is_none_or(|(j, p)| {
            *j != i
                || p.title != s.title
                || p.extra != s.extra
                || old.topic(p.root).map(|t| &t.id) != new.topic(s.root).map(|t| &t.id)
        }) {
            changed_sheets += 1;
        }
    }
    let current: std::collections::HashSet<_> = new.sheets().iter().map(|s| &s.id).collect();
    changed_sheets += sheets.keys().filter(|id| !current.contains(*id)).count();
    let mut detail = |kind: &str, before: &str, after: &str| {
        if details.len() < 100 {
            details.push(json!({"kind":kind,"before":before.chars().take(160).collect::<String>(),"after":after.chars().take(160).collect::<String>()}));
        }
    };
    for t in topics(new) {
        let Some(p) = old.find(&t.id).and_then(|k| old.topic(k)) else {
            added += 1;
            detail("新增", "", t.title_str());
            continue;
        };
        // 只比较两版中仍留在同一父主题下的普通子项，忽略插入和删除引起的位移。
        if t.children().len() > 1 && p.children().len() > 1 {
            let ranks: std::collections::HashMap<_, _> = p
                .children()
                .iter()
                .enumerate()
                .filter_map(|(i, &k)| Some((&old.topic(k)?.id, i)))
                .collect();
            let mut previous = None;
            for rank in t
                .children()
                .iter()
                .filter_map(|&k| ranks.get(&new.topic(k)?.id))
            {
                if previous.is_some_and(|last| last > rank) {
                    reordered += 1;
                    detail("子主题排序", p.title_str(), t.title_str());
                    break;
                }
                previous = Some(rank);
            }
        }
        let from = p.parent().and_then(|k| old.topic(k)).map(|p| &p.id);
        let to = t.parent().and_then(|k| new.topic(k)).map(|p| &p.id);
        let kind = if t.title != p.title {
            "改名"
        } else if from != to || t.slot() != p.slot() {
            "移动"
        } else if t.extra != p.extra || t.structure != p.structure || t.folded != p.folded {
            "属性"
        } else {
            continue;
        };
        changed += 1;
        detail(kind, p.title_str(), t.title_str());
    }
    for t in topics(old) {
        if new.find(&t.id).is_none() {
            removed += 1;
            detail("移除", t.title_str(), "");
        }
    }
    json!({"added":added,"removed":removed,"changed":changed,"details":details,"changedSheets":changed_sheets,"reorderedGroups":reordered})
}

pub(crate) fn run(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let (Some(prefs), Some(path)) = (session.prefs_dir(), session.path()) else {
        return Err(CommandError::BadArgs("请先在桌面端保存文档".into()));
    };
    let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
    if action == "clear" {
        let dir = directory(&prefs, path, false)?;
        let versions = slots(&dir)?;
        for v in &versions {
            fs::remove_file(dir.join(format!("{}.version", v.slot)))?;
        }
        return Ok(json!({"cleared": versions.len()}));
    }
    if session.protected() || !session.is_readable() {
        return Err(CommandError::BadArgs(
            "受保护或不可读文档无法启用本地历史".into(),
        ));
    }
    let dir = directory(&prefs, path, false)?;
    let versions = slots(&dir)?;
    if action == "list" {
        let list: Vec<_> = versions
            .iter()
            .map(|v| json!({"id":v.id,"bytes":v.size,"time":v.at/1_000_000_000}))
            .collect();
        return Ok(json!({"count":list.len(),"versions":list}));
    }
    let mut older = read_version(&dir, &versions, args)?;
    match action {
        "compare" => {
            let mut result = compare(older.doc(), session.doc());
            let limit = 64 * 1024 * 1024;
            result["resourceChanges"] = match (
                older.package().resource_digests(limit)?,
                session.package().resource_digests(limit)?,
            ) {
                (Some(old), Some(new)) => json!(
                    old.iter()
                        .filter(|(name, v)| new.get(*name) != Some(*v))
                        .count()
                        + new.keys().filter(|name| !old.contains_key(*name)).count()
                ),
                _ => Value::Null,
            };
            Ok(result)
        }
        "copy" => {
            older.saved_state = u64::MAX;
            session.add_tab();
            session.replace_with(older);
            Ok(json!({"restored":true,"tab":session.tab_index()}))
        }
        _ => Err(CommandError::BadArgs(
            "action 只能是 list、compare、copy 或 clear".into(),
        )),
    }
}

pub(crate) fn load_version(s: &Session, args: &Args) -> Result<Session, CommandError> {
    let (Some(prefs), Some(path)) = (s.prefs_dir(), s.path()) else {
        return Err(CommandError::BadArgs("请先在桌面端保存文档".into()));
    };
    if s.protected() || !s.is_readable() {
        return Err(CommandError::BadArgs(
            "受保护或不可读文档无法启用本地历史".into(),
        ));
    }
    let dir = directory(&prefs, path, false)?;
    read_version(&dir, &slots(&dir)?, args)
}
fn read_version(dir: &Path, versions: &[Version], args: &Args) -> Result<Session, CommandError> {
    let v = versions
        .iter()
        .find(|v| args.get("version").and_then(Value::as_str) == Some(&v.id))
        .ok_or_else(|| CommandError::BadArgs("版本不存在或已轮换，请重新查看历史".into()))?;
    let mut bytes = Vec::new();
    fs::File::open(dir.join(format!("{}.version", v.slot)))?
        .take((HEADER + LIMIT + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() != HEADER + v.size as usize
        || !bytes.starts_with(MAGIC)
        || format!("{}-{}", v.slot, sha256_hex(&bytes[HEADER..])) != v.id
    {
        return Err(CommandError::VerifyFailed);
    }
    let older = Session::from_bytes(bytes.split_off(HEADER))?;
    if !older.is_readable() || older.protected() {
        return Err(CommandError::VerifyFailed);
    }
    Ok(older)
}
