//! 本机的持久化目录：文档版本历史、最近打开列表和 AI 会话记录都放在这里。
//!
//! 内容按 SHA-256 寻址原子落盘到 `<storeDir>/blobs/`，写入后立即读回核对摘要和长度，
//! 一致才更新 `<storeDir>/index.json`。目录名和文件名沿用旧版的 `cloud`，
//! 改名会让已有的版本历史找不到。

use crate::{CommandError, Session, store};
use mm_format_xmind::sha256_hex;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const INDEX_FILE: &str = "index.json";
const CLOUD_STORE_ROOT_PREF: &str = "cloud.storeRoot";
const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;

static EPHEMERAL_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 分配一个仅属于当前 Session 的临时持久化目录（用于未配置外部目录时的单会话真实落盘）。
pub(crate) fn alloc_ephemeral_dir() -> PathBuf {
    let seq = EPHEMERAL_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "mm-cloud-ephemeral-{}-{seq}-{}",
        std::process::id(),
        now_ms()
    ))
}

/// 解析当前会话使用的真实持久化仓库目录，必要时自动创建。
///
/// 优先级：
/// 1. 显式传入的 `explicit_dir`（同时记入 `cloud.storeRoot` 偏好）；
/// 2. 偏好 `cloud.storeRoot`；
/// 3. 环境变量 `MINDMAP_CLOUD_ROOT`；
/// 4. 偏好文件路径同级的 `cloud-store` 目录；
/// 5. 当前会话隔离的真实磁盘临时仓库目录（保证任何调用都真实写盘与校验，且测试间零污染）。
pub(crate) fn resolve_store_dir(
    session: &mut Session,
    explicit_dir: Option<&str>,
) -> Result<PathBuf, CommandError> {
    if let Some(raw) = explicit_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let dir = PathBuf::from(raw);
        ensure_store_layout(&dir)?;
        session.set_preference(CLOUD_STORE_ROOT_PREF, json!(dir.display().to_string()))?;
        return Ok(dir);
    }
    if let Some(pref) = session
        .preference(CLOUD_STORE_ROOT_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let dir = PathBuf::from(pref);
        ensure_store_layout(&dir)?;
        return Ok(dir);
    }
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            let dir = PathBuf::from(trimmed);
            ensure_store_layout(&dir)?;
            return Ok(dir);
        }
    }
    if let Some(prefs_dir) = session.prefs_dir() {
        let dir = prefs_dir.join("cloud-store");
        ensure_store_layout(&dir)?;
        return Ok(dir);
    }
    let dir = session.ensure_ephemeral_cloud_dir();
    ensure_store_layout(&dir)?;
    Ok(dir)
}

/// 只读查找当前已绑定的仓库目录（不会副作用创建目录）。
pub(crate) fn peek_store_dir(session: &Session) -> Option<PathBuf> {
    if let Some(pref) = session
        .preference(CLOUD_STORE_ROOT_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(pref));
    }
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Some(prefs_dir) = session.prefs_dir() {
        return Some(prefs_dir.join("cloud-store"));
    }
    session.ephemeral_cloud_dir().map(Path::to_path_buf)
}

/// 需要跨重启保留的用户数据（最近打开列表等）使用的持久化目录。
/// 与 [`peek_store_dir`] 的关键差别：**绝不回落到会话级临时目录**
/// （`ephemeral_cloud_dir` 进程退出即被删除，写进去等于没写）。
/// 依次为：显式云存储偏好 → `MINDMAP_CLOUD_ROOT` 环境变量 → 偏好目录下 cloud-store。
pub(crate) fn persistent_store_dir(session: &Session) -> Option<PathBuf> {
    if let Some(pref) = session
        .preference(CLOUD_STORE_ROOT_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(pref));
    }
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    session.prefs_dir().map(|d| d.join("cloud-store"))
}

fn ensure_store_layout(root: &Path) -> Result<(), CommandError> {
    std::fs::create_dir_all(root.join("blobs"))?;
    std::fs::create_dir_all(root.join("queue"))?;
    Ok(())
}

/// 从 `<root>/index.json` 读取仓库索引，不存在时返回默认结构。
pub(crate) fn load_index(root: &Path) -> Result<Map<String, Value>, CommandError> {
    let path = root.join(INDEX_FILE);
    let raw = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(default_index()),
        Err(e) => return Err(e.into()),
    };
    let parsed: Value = serde_json::from_slice(&raw)
        .map_err(|e| CommandError::Io(format!("云端索引文件已损坏（{}）：{e}", path.display())))?;
    let mut map = parsed
        .as_object()
        .cloned()
        .ok_or_else(|| CommandError::Io("云端索引根节点必须是 JSON 对象".into()))?;
    for (k, v) in default_index() {
        map.entry(k).or_insert(v);
    }
    Ok(map)
}

/// 原子写回 `<root>/index.json`（内部写临时文件 + `sync_all` + 读回比对 + rename）。
pub(crate) fn save_index(root: &Path, index: &Map<String, Value>) -> Result<(), CommandError> {
    ensure_store_layout(root)?;
    let bytes = serde_json::to_vec_pretty(&Value::Object(index.clone()))
        .map_err(|e| CommandError::Internal(format!("序列化云端索引失败：{e}")))?;
    store::write_atomic(&root.join(INDEX_FILE), &bytes)?;
    Ok(())
}

fn default_index() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("schemaVersion".into(), json!(1));
    m.insert("fileSeq".into(), json!(0));
    m.insert("revision".into(), json!(0));
    m.insert("syncStatus".into(), json!("connected"));
    m.insert("folders".into(), json!(["/"]));
    m.insert("files".into(), json!([]));
    m.insert("pendingQueue".into(), json!([]));
    m.insert("versions".into(), json!({}));
    m.insert("shares".into(), json!({}));
    m
}

/// 原子写入内容寻址 blob，并读回全量字节校验 SHA-256 与长度完全一致。
pub(crate) fn put_blob_verified(
    root: &Path,
    bytes: &[u8],
) -> Result<(String, PathBuf), CommandError> {
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(CommandError::BadArgs(format!(
            "上传内容超过上限（最大 {} MiB，当前 {} 字节）",
            MAX_UPLOAD_BYTES / (1024 * 1024),
            bytes.len()
        )));
    }
    ensure_store_layout(root)?;
    let sha = sha256_hex(bytes);
    let blob_path = root.join("blobs").join(format!("{sha}.bin"));
    let needs_write = match std::fs::read(&blob_path) {
        Ok(existing) => existing.len() != bytes.len() || sha256_hex(&existing) != sha,
        Err(_) => true,
    };
    if needs_write {
        store::write_atomic(&blob_path, bytes)?;
    }
    let verify = std::fs::read(&blob_path)?;
    if verify.len() != bytes.len() || sha256_hex(&verify) != sha {
        return Err(CommandError::Io(
            "云端写入后读回校验失败：SHA-256 或字节数不匹配".into(),
        ));
    }
    Ok((sha, blob_path))
}

/// 读回 blob 并强制校验 SHA-256，缺失或损坏直接报错。
pub(crate) fn get_blob_verified(root: &Path, expected_sha: &str) -> Result<Vec<u8>, CommandError> {
    let blob_path = root.join("blobs").join(format!("{expected_sha}.bin"));
    let bytes = std::fs::read(&blob_path).map_err(|e| {
        CommandError::BadArgs(format!("云端实体文件缺失或不可读（{expected_sha}）：{e}"))
    })?;
    let actual = sha256_hex(&bytes);
    if actual != expected_sha {
        return Err(CommandError::Io(format!(
            "云端实体文件校验失败：期望 SHA-256 {expected_sha}，实际 {actual}"
        )));
    }
    Ok(bytes)
}

/// 将当前会话序列化为完整的 `.xmind` ZIP 字节流（含已暂存附件与加密保护）。
pub(crate) fn serialize_session_package(session: &Session) -> Result<Vec<u8>, CommandError> {
    if !session.is_readable() {
        return session
            .package()
            .source()
            .map(<[u8]>::to_vec)
            .ok_or_else(|| CommandError::BadArgs("当前只读文件没有原始字节可序列化".into()));
    }
    if let Some((pw, hint)) = session.active_encryption() {
        Ok(session
            .package()
            .write_encrypted(session.doc(), &pw, hint.as_deref())?)
    } else {
        Ok(session.package().write(session.doc())?)
    }
}
