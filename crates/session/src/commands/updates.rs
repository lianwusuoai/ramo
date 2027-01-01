//! 检查更新与在线升级：
//!
//! - 检查更新：访问本项目 GitHub Releases 最新版本接口，比较版本号并匹配当前平台的官方安装包；
//! - 在线升级：仅在用户明确触发时从官方发布页下载安装包和 `SHA256SUMS.txt`，用纯 Rust
//!   `sha2::Sha256` 严格校验后再按平台安全替换并重启，校验不通过立即清理且绝不执行。

use super::Args;
use crate::{CommandError, Session};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const LATEST: &str = "https://api.github.com/repos/wang5333/ramo/releases/latest";
const LATEST_PAGE: &str = "https://github.com/wang5333/ramo/releases/latest";
const PAGE: &str = "https://github.com/wang5333/ramo/releases";
const TAG_PREFIX: &str = "https://github.com/wang5333/ramo/releases/tag/";
const DOWNLOAD_PREFIX: &str = "https://github.com/wang5333/ramo/releases/download/";
const CHECKSUMS_NAME: &str = "SHA256SUMS.txt";
const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: usize = 64 * 1024;
const MAX_NOTES_CHARS: usize = 1200;
const MAX_PAGE_REDIRECTS: usize = 5;

struct ReleaseEndpoints<'a> {
    api_latest: &'a str,
    page_latest: &'a str,
    page_base: &'a str,
    tag_prefix: &'a str,
    download_prefix: &'a str,
}

const OFFICIAL_ENDPOINTS: ReleaseEndpoints<'static> = ReleaseEndpoints {
    api_latest: LATEST,
    page_latest: LATEST_PAGE,
    page_base: PAGE,
    tag_prefix: TAG_PREFIX,
    download_prefix: DOWNLOAD_PREFIX,
};

/// 当前运行形态，用于决定在线升级首选哪类官方包。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InstallMode {
    MacApp,
    WindowsSetup,
    WindowsPortable,
    LinuxDeb,
    LinuxPortable,
    Other,
}

/// 匹配到的官方安装包元数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateAsset {
    pub version: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    pub kind: String,
    pub checksums_url: String,
    pub can_auto_install: bool,
}

/// 问一次最新版本。会等网络，窗口里要放到后台线程调用。
///
/// 优先查询 GitHub Releases API；当匿名出口触发 403/429 限流或 API 暂时不可用时，
/// 自动回退到官方发布页 `/releases/latest` 的 302 跳转并读取对应版本的 `SHA256SUMS.txt`。
pub fn latest_release() -> Result<Value, CommandError> {
    let exe = std::env::current_exe().ok();
    let mode = detect_install_mode(std::env::consts::OS, exe.as_deref());
    latest_release_with(
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        mode,
        &OFFICIAL_ENDPOINTS,
    )
}

fn latest_release_with(
    current: &str,
    os: &str,
    arch: &str,
    mode: InstallMode,
    endpoints: &ReleaseEndpoints<'_>,
) -> Result<Value, CommandError> {
    let (primary_err, prefer_fallback_err) =
        match super::link_fetch::http_get(endpoints.api_latest, 8000) {
            Ok(reply) if reply.status == 200 => {
                match serde_json::from_slice::<Value>(&reply.body) {
                    Ok(release) => {
                        return compare_for_with(
                            current,
                            &release,
                            os,
                            arch,
                            mode,
                            endpoints.page_base,
                            endpoints.download_prefix,
                        );
                    }
                    Err(_) => (
                        CommandError::Io("发布页的回复看不懂，请稍后再试".into()),
                        true,
                    ),
                }
            }
            Ok(reply) => (
                CommandError::Io(format!("发布页返回 {}，请稍后再试", reply.status)),
                matches!(reply.status, 403 | 429 | 500..=599),
            ),
            Err(err) => (err, false),
        };

    match latest_release_via_page(current, os, arch, mode, endpoints) {
        Ok(info) => Ok(info),
        Err(fallback_err) => Err(if prefer_fallback_err {
            fallback_err
        } else {
            primary_err
        }),
    }
}

fn extract_tag_from_url(url: &str, tag_prefix: &str) -> Option<String> {
    let rest = url.strip_prefix(tag_prefix)?;
    let tag = rest
        .split(['?', '#'])
        .next()
        .unwrap_or(rest)
        .trim_end_matches('/');
    if !is_safe_asset_name(tag) || parts(tag).is_none() {
        return None;
    }
    Some(tag.to_owned())
}

fn resolve_latest_tag(endpoints: &ReleaseEndpoints<'_>) -> Result<String, CommandError> {
    let mut current = endpoints.page_latest.to_owned();
    for _ in 0..=MAX_PAGE_REDIRECTS {
        let reply = super::link_fetch::http_get_once(&current, 8000, MAX_CHECKSUMS_BYTES)?;
        if matches!(reply.status, 301 | 302 | 303 | 307 | 308)
            && let Some(loc) = reply.header("location")
        {
            let next = super::link_fetch::resolve_url(&current, loc);
            if let Some(tag) = extract_tag_from_url(&next, endpoints.tag_prefix) {
                return Ok(tag);
            }
            if !next
                .strip_prefix(endpoints.page_base)
                .is_some_and(|rest| rest.starts_with('/'))
            {
                return Err(CommandError::Io(
                    "发布页跳转到了非官方地址，已中止检查".into(),
                ));
            }
            current = next;
            continue;
        }
        if reply.status == 200
            && let Some(tag) = extract_tag_from_url(&current, endpoints.tag_prefix)
        {
            return Ok(tag);
        }
        return Err(CommandError::Io(format!(
            "发布页返回 {}，请稍后再试",
            reply.status
        )));
    }
    Err(CommandError::Io("发布页重定向次数过多，请稍后再试".into()))
}

fn latest_release_via_page(
    current: &str,
    os: &str,
    arch: &str,
    mode: InstallMode,
    endpoints: &ReleaseEndpoints<'_>,
) -> Result<Value, CommandError> {
    let tag = resolve_latest_tag(endpoints)?;
    let (Some(latest), Some(mine)) = (parts(&tag), parts(current)) else {
        return Err(CommandError::Io(format!("认不出最新版本号「{tag}」")));
    };
    let html_url = format!("{}{tag}", endpoints.tag_prefix);
    let mut assets = Vec::new();
    if latest > mine {
        let sums_url = format!("{}{tag}/{CHECKSUMS_NAME}", endpoints.download_prefix);
        if let Ok(sums_reply) =
            super::link_fetch::http_get_up_to(&sums_url, 8000, MAX_CHECKSUMS_BYTES)
            && sums_reply.status == 200
            && let Ok(entries) = parse_sha256sums_entries(&sums_reply.text())
            && !entries.is_empty()
        {
            assets.push(json!({
                "name": CHECKSUMS_NAME,
                "size": 0,
                "browser_download_url": sums_url,
            }));
            for (name, _) in entries {
                assets.push(json!({
                    "name": name,
                    "size": 0,
                    "browser_download_url": format!("{}{tag}/{name}", endpoints.download_prefix),
                }));
            }
        }
    }
    let release = json!({
        "tag_name": tag,
        "html_url": html_url,
        "body": "",
        "assets": assets,
    });
    compare_for_with(
        current,
        &release,
        os,
        arch,
        mode,
        endpoints.page_base,
        endpoints.download_prefix,
    )
}

/// 下载并在线升级到最新版本（供命令和后台线程调用）。
pub fn install_update(dry_run: bool) -> Result<Value, CommandError> {
    let info = latest_release()?;
    install_update_from_plan(&info, dry_run)
}

/// 基于已检查到的更新信息执行下载、SHA-256 校验与安装。
pub fn install_update_from_plan(info: &Value, dry_run: bool) -> Result<Value, CommandError> {
    if info["newer"] != true {
        return Ok(json!({
            "updated": false,
            "restartRequired": false,
            "upToDate": true,
            "version": info["current"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")),
        }));
    }
    let latest = info["latest"]
        .as_str()
        .filter(|s| parts(s).is_some())
        .ok_or_else(|| CommandError::Io("缺少有效的最新版本号".into()))?;
    let download = info
        .get("download")
        .filter(|v| v.is_object())
        .ok_or_else(|| {
            CommandError::Io("这个版本没有适合当前系统的官方安装包，请前往发布页查看".into())
        })?;
    let asset = UpdateAsset {
        version: latest.to_owned(),
        name: download["name"]
            .as_str()
            .filter(|s| is_safe_asset_name(s))
            .ok_or_else(|| CommandError::Io("安装包文件名无效".into()))?
            .to_owned(),
        url: download["url"]
            .as_str()
            .filter(|u| is_official_download_url(u))
            .ok_or_else(|| CommandError::Io("安装包下载地址不是官方发布页".into()))?
            .to_owned(),
        size: download["size"].as_u64().unwrap_or(0),
        kind: download["kind"].as_str().unwrap_or_default().to_owned(),
        checksums_url: download["checksumsUrl"]
            .as_str()
            .filter(|u| is_official_download_url(u))
            .ok_or_else(|| CommandError::Io("缺少官方 SHA256SUMS.txt 校验表地址".into()))?
            .to_owned(),
        can_auto_install: download["canAutoInstall"].as_bool().unwrap_or(false),
    };
    let stage = make_stage_dir(latest)?;
    let verified = match download_and_verify(&asset, &stage, true) {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(e);
        }
    };
    if dry_run {
        return Ok(json!({
            "updated": false,
            "verified": true,
            "restartRequired": false,
            "version": verified.version,
            "sha256": verified.sha256,
            "downloadedPath": verified.file.display().to_string(),
        }));
    }
    let exe = std::env::current_exe()
        .map_err(|e| CommandError::Io(format!("无法确定当前程序路径：{e}")))?;
    apply_verified_update(&verified, &stage, &exe)
}

/// 版本号按数字逐段比较，缺的段当 0：`0.16` 和 `0.16.0` 是同一版。
fn parts(version: &str) -> Option<[u64; 3]> {
    let mut out = [0; 3];
    let version = version.trim().trim_start_matches(['v', 'V']);
    if version.is_empty() {
        return None;
    }
    for (i, part) in version.split('.').enumerate() {
        *out.get_mut(i)? = part.parse().ok()?;
    }
    Some(out)
}

fn is_download_url_for(url: &str, prefix: &str) -> bool {
    url.starts_with(prefix) && !url.contains("..") && !url.chars().any(char::is_whitespace)
}

fn is_official_download_url(url: &str) -> bool {
    is_download_url_for(url, DOWNLOAD_PREFIX)
}

fn is_safe_asset_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\'])
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn detect_install_mode(os: &str, exe: Option<&Path>) -> InstallMode {
    match os {
        "macos" => {
            if exe.and_then(macos_app_bundle).is_some() {
                InstallMode::MacApp
            } else {
                InstallMode::Other
            }
        }
        "windows" => {
            let has_uninstaller = exe
                .and_then(Path::parent)
                .is_some_and(|dir| dir.join("unins000.exe").is_file());
            if has_uninstaller {
                InstallMode::WindowsSetup
            } else {
                InstallMode::WindowsPortable
            }
        }
        "linux" => {
            let is_system_deb = exe.is_some_and(|p| {
                p.starts_with("/usr/bin")
                    || p.starts_with("/usr/lib/ramo")
                    || p.starts_with("/usr/local/bin")
            });
            if is_system_deb {
                InstallMode::LinuxDeb
            } else {
                InstallMode::LinuxPortable
            }
        }
        _ => InstallMode::Other,
    }
}

fn macos_app_bundle(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    if macos.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
        return None;
    }
    let contents = macos.parent()?;
    if contents.file_name().and_then(|n| n.to_str()) != Some("Contents") {
        return None;
    }
    let app = contents.parent()?;
    if app.extension().and_then(|e| e.to_str()) == Some("app") {
        Some(app.to_path_buf())
    } else {
        None
    }
}

fn sanitize_notes(body: Option<&str>) -> String {
    let Some(raw) = body else {
        return String::new();
    };
    let cleaned: String = raw
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= MAX_NOTES_CHARS {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(MAX_NOTES_CHARS).collect();
    out.push('…');
    out
}

fn select_asset(
    release: &Value,
    version: &str,
    os: &str,
    arch: &str,
    mode: InstallMode,
    download_prefix: &str,
) -> Option<UpdateAsset> {
    let assets = release["assets"].as_array()?;
    let find = |predicate: &dyn Fn(&str) -> bool| -> Option<(String, String, u64)> {
        assets.iter().find_map(|item| {
            let name = item["name"].as_str()?;
            if !is_safe_asset_name(name) || !predicate(name) {
                return None;
            }
            let url = item["browser_download_url"].as_str()?;
            if !is_download_url_for(url, download_prefix) {
                return None;
            }
            let size = item["size"].as_u64().unwrap_or(0);
            Some((name.to_owned(), url.to_owned(), size))
        })
    };

    let (_, checksums_url, _) = find(&|name| name == CHECKSUMS_NAME)?;

    type AssetMatcher = fn(&str) -> bool;
    let is_mac_zip: AssetMatcher = |n| {
        let low = n.to_ascii_lowercase();
        low.starts_with("ramo-") && low.contains("macos") && low.ends_with(".zip")
    };
    let is_win_setup: AssetMatcher = |n| {
        let low = n.to_ascii_lowercase();
        low.starts_with("ramo-") && low.contains("windows") && low.ends_with("setup.exe")
    };
    let is_win_portable: AssetMatcher = |n| {
        let low = n.to_ascii_lowercase();
        low.starts_with("ramo-")
            && low.contains("windows")
            && low.ends_with(".exe")
            && !low.ends_with("setup.exe")
    };
    let is_linux_deb: AssetMatcher = |n| {
        let low = n.to_ascii_lowercase();
        low.starts_with("ramo-") && low.contains("linux") && low.ends_with(".deb")
    };
    let is_linux_tar: AssetMatcher = |n| {
        let low = n.to_ascii_lowercase();
        low.starts_with("ramo-") && low.contains("linux") && low.ends_with(".tar.gz")
    };

    let preferred: &[(&str, AssetMatcher)] = match (os, arch) {
        ("macos", "aarch64" | "x86_64") => &[("macos-zip", is_mac_zip)],
        ("windows", "x86_64") if mode == InstallMode::WindowsPortable => &[
            ("windows-portable", is_win_portable),
            ("windows-setup", is_win_setup),
        ],
        ("windows", "x86_64") => &[
            ("windows-setup", is_win_setup),
            ("windows-portable", is_win_portable),
        ],
        ("linux", "x86_64") if mode == InstallMode::LinuxPortable => {
            &[("linux-tar", is_linux_tar), ("linux-deb", is_linux_deb)]
        }
        ("linux", "x86_64") => &[("linux-deb", is_linux_deb), ("linux-tar", is_linux_tar)],
        _ => return None,
    };

    for &(kind, matcher) in preferred {
        if let Some((name, url, size)) = find(&matcher) {
            let can_auto_install = match kind {
                "macos-zip" => mode == InstallMode::MacApp,
                "windows-setup" | "windows-portable" => true,
                "linux-tar" => mode == InstallMode::LinuxPortable,
                _ => false,
            };
            return Some(UpdateAsset {
                version: version.to_owned(),
                name,
                url,
                size,
                kind: kind.to_owned(),
                checksums_url,
                can_auto_install,
            });
        }
    }
    None
}

#[cfg(test)]
fn compare_for(
    current: &str,
    release: &Value,
    os: &str,
    arch: &str,
    mode: InstallMode,
) -> Result<Value, CommandError> {
    compare_for_with(current, release, os, arch, mode, PAGE, DOWNLOAD_PREFIX)
}

fn compare_for_with(
    current: &str,
    release: &Value,
    os: &str,
    arch: &str,
    mode: InstallMode,
    page_base: &str,
    download_prefix: &str,
) -> Result<Value, CommandError> {
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let (Some(latest), Some(mine)) = (parts(tag), parts(current)) else {
        return Err(CommandError::Io(format!("认不出最新版本号「{tag}」")));
    };
    let version = tag.trim_start_matches(['v', 'V']);
    // 只认本项目自己的发布页，别的地址一律换成固定地址。
    let url = release["html_url"]
        .as_str()
        .filter(|u| {
            u.strip_prefix(page_base)
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .unwrap_or(page_base);
    let newer = latest > mine;
    let download = if newer {
        select_asset(release, version, os, arch, mode, download_prefix).map(|a| {
            json!({
                "name": a.name,
                "url": a.url,
                "size": a.size,
                "kind": a.kind,
                "checksumsUrl": a.checksums_url,
                "canAutoInstall": a.can_auto_install,
            })
        })
    } else {
        None
    };
    Ok(json!({
        "current": current,
        "latest": version,
        "newer": newer,
        "url": url,
        "notes": sanitize_notes(release["body"].as_str()),
        "download": download,
    }))
}

#[derive(Debug)]
struct VerifiedUpdate {
    version: String,
    kind: String,
    file: PathBuf,
    sha256: String,
}

fn make_stage_dir(version: &str) -> Result<PathBuf, CommandError> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let safe_ver: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
        .collect();
    let dir = std::env::temp_dir().join(format!(
        "ramo-update-{safe_ver}-{}-{ts}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).map_err(|e| CommandError::Io(format!("无法创建临时更新目录：{e}")))?;
    Ok(dir)
}

fn parse_sha256sums_entries(text: &str) -> Result<Vec<(String, String)>, CommandError> {
    let clean = text.trim_start_matches('\u{feff}');
    let mut entries: Vec<(String, String)> = Vec::new();
    for line in clean.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut split = line.splitn(2, char::is_whitespace);
        let Some(hash) = split.next() else {
            continue;
        };
        let Some(rest) = split.next() else {
            continue;
        };
        let name = rest.trim_start().trim_start_matches('*');
        if hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || !is_safe_asset_name(name)
        {
            continue;
        }
        let lower = hash.to_ascii_lowercase();
        if let Some((_, prev)) = entries.iter().find(|(n, _)| n == name) {
            if prev != &lower {
                return Err(CommandError::Io(format!(
                    "校验表里有互相冲突的 {name} 记录，已中止更新"
                )));
            }
            continue;
        }
        entries.push((name.to_owned(), lower));
    }
    Ok(entries)
}

fn parse_sha256sums(text: &str, filename: &str) -> Result<String, CommandError> {
    let entries = parse_sha256sums_entries(text)?;
    entries
        .into_iter()
        .find_map(|(name, hash)| (name == filename).then_some(hash))
        .ok_or_else(|| {
            CommandError::Io(format!(
                "SHA256SUMS.txt 里找不到 {filename} 的校验值，已拒绝安装"
            ))
        })
}

fn sha256_file(path: &Path) -> Result<String, CommandError> {
    let mut file =
        File::open(path).map_err(|e| CommandError::Io(format!("无法读取下载文件：{e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| CommandError::Io(format!("校验下载文件失败：{e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

fn download_and_verify(
    asset: &UpdateAsset,
    stage: &Path,
    require_official: bool,
) -> Result<VerifiedUpdate, CommandError> {
    if require_official
        && (!is_official_download_url(&asset.url)
            || !is_official_download_url(&asset.checksums_url))
    {
        return Err(CommandError::Io("只允许从千枝官方发布页下载更新包".into()));
    }
    let sums_reply =
        super::link_fetch::http_get_up_to(&asset.checksums_url, 30_000, MAX_CHECKSUMS_BYTES)?;
    if sums_reply.status != 200 {
        return Err(CommandError::Io(format!(
            "下载校验表 SHA256SUMS.txt 失败（HTTP {}）",
            sums_reply.status
        )));
    }
    let expected = parse_sha256sums(&sums_reply.text(), &asset.name)?;
    let target = stage.join(&asset.name);
    let bytes =
        super::link_fetch::download_to_file(&asset.url, &target, 300_000, MAX_DOWNLOAD_BYTES)?;
    if asset.size > 0 && bytes != asset.size {
        let _ = fs::remove_file(&target);
        return Err(CommandError::Io(format!(
            "下载文件大小不符（收到 {bytes} 字节，预期 {} 字节），已中止安装",
            asset.size
        )));
    }
    let actual = sha256_file(&target)?;
    if actual != expected {
        let _ = fs::remove_file(&target);
        return Err(CommandError::Io(
            "安装包 SHA-256 校验不通过，文件可能损坏或被改动，已删除并中止安装".into(),
        ));
    }
    Ok(VerifiedUpdate {
        version: asset.version.clone(),
        kind: asset.kind.clone(),
        file: target,
        sha256: actual,
    })
}

fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".ramo-update-probe-{}", std::process::id()));
    if fs::write(&probe, b"").is_ok() {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

fn apply_verified_update(
    verified: &VerifiedUpdate,
    stage: &Path,
    current_exe: &Path,
) -> Result<Value, CommandError> {
    match verified.kind.as_str() {
        "macos-zip" => apply_macos_zip(verified, stage, current_exe),
        "windows-setup" => apply_windows_setup(verified),
        "windows-portable" => apply_windows_portable(verified, stage, current_exe),
        "linux-tar" => apply_linux_tar(verified, stage, current_exe),
        _ => Ok(json!({
            "updated": false,
            "verified": true,
            "restartRequired": false,
            "version": verified.version,
            "sha256": verified.sha256,
            "downloadedPath": verified.file.display().to_string(),
            "hint": format!("安装包已下载并校验通过：{}", verified.file.display()),
        })),
    }
}

fn apply_macos_zip(
    verified: &VerifiedUpdate,
    stage: &Path,
    current_exe: &Path,
) -> Result<Value, CommandError> {
    let Some(target_app) = macos_app_bundle(current_exe) else {
        return Ok(json!({
            "updated": false,
            "verified": true,
            "restartRequired": false,
            "version": verified.version,
            "sha256": verified.sha256,
            "downloadedPath": verified.file.display().to_string(),
            "hint": "当前未从 Ramo.app 启动，已为你下载并校验新版本安装包。",
        }));
    };
    let Some(parent) = target_app.parent() else {
        return Err(CommandError::Io("无法确定当前应用目录".into()));
    };
    if !dir_is_writable(parent) {
        return Ok(json!({
            "updated": false,
            "verified": true,
            "restartRequired": false,
            "version": verified.version,
            "sha256": verified.sha256,
            "downloadedPath": verified.file.display().to_string(),
            "hint": "当前应用目录不可写（请先将 Ramo.app 放入「应用程序」），已下载并校验安装包。",
        }));
    }

    let unpacked = stage.join("unpacked");
    fs::create_dir_all(&unpacked)
        .map_err(|e| CommandError::Io(format!("无法创建解压目录：{e}")))?;
    let ditto = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&verified.file)
        .arg(&unpacked)
        .output()
        .map_err(|e| CommandError::Io(format!("解压安装包失败：{e}")))?;
    if !ditto.status.success() {
        return Err(CommandError::Io(format!(
            "解压安装包失败：{}",
            String::from_utf8_lossy(&ditto.stderr).trim()
        )));
    }
    let staged_app = unpacked.join("Ramo.app");
    if !staged_app.join("Contents/MacOS/Ramo").is_file() {
        return Err(CommandError::Io(
            "安装包里缺少 Ramo.app 主程序，已中止升级".into(),
        ));
    }
    let verify = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&staged_app)
        .output()
        .map_err(|e| CommandError::Io(format!("校验新应用签名失败：{e}")))?;
    if !verify.status.success() {
        return Err(CommandError::Io(format!(
            "新应用包完整性校验失败：{}",
            String::from_utf8_lossy(&verify.stderr).trim()
        )));
    }

    let swap_script = r#"
pid="$1"
target="$2"
staged="$3"
stage_dir="$4"
backup="${target}.old-$$"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 150 ]; do
  sleep 0.1
  i=$((i + 1))
done
if ! mv "$target" "$backup"; then
  exit 1
fi
if ! mv "$staged" "$target"; then
  mv "$backup" "$target" 2>/dev/null || true
  exit 1
fi
rm -rf "$backup" "$stage_dir" 2>/dev/null || true
/usr/bin/open -n "$target" >/dev/null 2>&1 || true
"#;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(swap_script)
        .arg("ramo-updater")
        .arg(std::process::id().to_string())
        .arg(&target_app)
        .arg(&staged_app)
        .arg(stage)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CommandError::Io(format!("启动替换脚本失败：{e}")))?;

    Ok(json!({
        "updated": true,
        "verified": true,
        "restartRequired": true,
        "version": verified.version,
        "sha256": verified.sha256,
        "downloadedPath": verified.file.display().to_string(),
    }))
}

fn apply_windows_setup(verified: &VerifiedUpdate) -> Result<Value, CommandError> {
    Command::new(&verified.file)
        .args(["/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CommandError::Io(format!("无法启动安装程序：{e}")))?;
    Ok(json!({
        "updated": true,
        "verified": true,
        "restartRequired": true,
        "version": verified.version,
        "sha256": verified.sha256,
        "downloadedPath": verified.file.display().to_string(),
    }))
}

fn apply_windows_portable(
    verified: &VerifiedUpdate,
    stage: &Path,
    current_exe: &Path,
) -> Result<Value, CommandError> {
    let Some(parent) = current_exe.parent() else {
        return Err(CommandError::Io("无法确定当前程序目录".into()));
    };
    if !dir_is_writable(parent) {
        return Ok(json!({
            "updated": false,
            "verified": true,
            "restartRequired": false,
            "version": verified.version,
            "sha256": verified.sha256,
            "downloadedPath": verified.file.display().to_string(),
            "hint": "当前程序目录不可写，已下载并校验新版本，请手动替换。",
        }));
    }
    let script_path = stage.join("apply-update.cmd");
    let backup = current_exe.with_extension("exe.old");
    let script = format!(
        "@echo off\r\n\
set \"TARGET={}\"\r\n\
set \"BACKUP={}\"\r\n\
set \"STAGED={}\"\r\n\
for /L %%i in (1,1,60) do (\r\n\
  timeout /t 1 /nobreak >nul\r\n\
  move /Y \"%TARGET%\" \"%BACKUP%\" >nul 2>&1 && goto :swap\r\n\
)\r\n\
exit /b 1\r\n\
:swap\r\n\
move /Y \"%STAGED%\" \"%TARGET%\" >nul 2>&1 || (\r\n\
  move /Y \"%BACKUP%\" \"%TARGET%\" >nul 2>&1\r\n\
  exit /b 1\r\n\
)\r\n\
del /F /Q \"%BACKUP%\" >nul 2>&1\r\n\
start \"\" \"%TARGET%\"\r\n",
        current_exe.display(),
        backup.display(),
        verified.file.display()
    );
    fs::write(&script_path, script)
        .map_err(|e| CommandError::Io(format!("写入更新脚本失败：{e}")))?;
    let mut cmd = Command::new("cmd.exe");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.args(["/C"]).arg(&script_path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CommandError::Io(format!("启动更新脚本失败：{e}")))?;
    Ok(json!({
        "updated": true,
        "verified": true,
        "restartRequired": true,
        "version": verified.version,
        "sha256": verified.sha256,
        "downloadedPath": verified.file.display().to_string(),
    }))
}

fn apply_linux_tar(
    verified: &VerifiedUpdate,
    stage: &Path,
    current_exe: &Path,
) -> Result<Value, CommandError> {
    let Some(parent) = current_exe.parent() else {
        return Err(CommandError::Io("无法确定当前程序目录".into()));
    };
    if !dir_is_writable(parent) {
        return Ok(json!({
            "updated": false,
            "verified": true,
            "restartRequired": false,
            "version": verified.version,
            "sha256": verified.sha256,
            "downloadedPath": verified.file.display().to_string(),
            "hint": format!("安装包已校验通过，请手动安装：{}", verified.file.display()),
        }));
    }
    let unpacked = stage.join("unpacked");
    fs::create_dir_all(&unpacked)
        .map_err(|e| CommandError::Io(format!("无法创建解压目录：{e}")))?;
    let tar = Command::new("tar")
        .args(["-xzf"])
        .arg(&verified.file)
        .arg("-C")
        .arg(&unpacked)
        .output()
        .map_err(|e| CommandError::Io(format!("解压安装包失败：{e}")))?;
    if !tar.status.success() {
        return Err(CommandError::Io(format!(
            "解压安装包失败：{}",
            String::from_utf8_lossy(&tar.stderr).trim()
        )));
    }
    let staged_bin = find_linux_binary(&unpacked)
        .ok_or_else(|| CommandError::Io("压缩包里找不到 ramo 可执行文件".into()))?;
    let swap_script = r#"
pid="$1"
target="$2"
staged="$3"
stage_dir="$4"
backup="${target}.old-$$"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 150 ]; do
  sleep 0.1
  i=$((i + 1))
done
if ! mv "$target" "$backup"; then
  exit 1
fi
if ! mv "$staged" "$target"; then
  mv "$backup" "$target" 2>/dev/null || true
  exit 1
fi
chmod +x "$target" 2>/dev/null || true
rm -rf "$backup" "$stage_dir" 2>/dev/null || true
"$target" >/dev/null 2>&1 &
"#;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(swap_script)
        .arg("ramo-updater")
        .arg(std::process::id().to_string())
        .arg(current_exe)
        .arg(&staged_bin)
        .arg(stage)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| CommandError::Io(format!("启动替换脚本失败：{e}")))?;
    Ok(json!({
        "updated": true,
        "verified": true,
        "restartRequired": true,
        "version": verified.version,
        "sha256": verified.sha256,
        "downloadedPath": verified.file.display().to_string(),
    }))
}

fn find_linux_binary(root: &Path) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file()
                && matches!(
                    path.file_name().and_then(|n| n.to_str()),
                    Some("ramo" | "Ramo")
                )
            {
                return Some(path);
            }
        }
    }
    None
}

/// 自动检查的开关，和「跳过这一版」。
pub(super) fn reminder(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let enabled = super::flag(args, "enabled");
    match super::text(args, "skip") {
        Some(version) if parts(version).is_none() => {
            return Err(CommandError::BadArgs(format!(
                "{version} 不是有效的版本号（如 0.17）"
            )));
        }
        Some(version) => s.set_preference("skippedUpdate", json!(version))?,
        None => {}
    }
    if enabled.is_some() || !args.contains_key("skip") {
        let enabled = enabled.unwrap_or_else(|| !s.update_reminder());
        s.set_preference("updateReminder", json!(enabled))?;
    }
    Ok(json!({"enabled": s.update_reminder(), "skipped": s.skipped_update()}))
}

pub(super) fn check(_: &mut Session, _: &Args) -> Result<Value, CommandError> {
    latest_release()
}

pub(super) fn install_cmd(_: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let dry_run = super::flag(args, "dryRun") == Some(true);
    install_update(dry_run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    fn sample_release(tag: &str, body: &str) -> Value {
        let base = format!("https://github.com/wang5333/ramo/releases/download/{tag}");
        json!({
            "tag_name": tag,
            "html_url": format!("https://github.com/wang5333/ramo/releases/tag/{tag}"),
            "body": body,
            "assets": [
                {"name": "SHA256SUMS.txt", "size": 256, "browser_download_url": format!("{base}/SHA256SUMS.txt")},
                {"name": format!("Ramo-{tag}-macos-universal.zip"), "size": 1000, "browser_download_url": format!("{base}/Ramo-{tag}-macos-universal.zip")},
                {"name": format!("Ramo-{tag}-windows-x64-setup.exe"), "size": 2000, "browser_download_url": format!("{base}/Ramo-{tag}-windows-x64-setup.exe")},
                {"name": format!("Ramo-{tag}-windows-x64.exe"), "size": 3000, "browser_download_url": format!("{base}/Ramo-{tag}-windows-x64.exe")},
                {"name": format!("Ramo-{tag}-linux-amd64.deb"), "size": 4000, "browser_download_url": format!("{base}/Ramo-{tag}-linux-amd64.deb")},
                {"name": format!("Ramo-{tag}-linux-amd64.tar.gz"), "size": 5000, "browser_download_url": format!("{base}/Ramo-{tag}-linux-amd64.tar.gz")},
            ]
        })
    }

    #[test]
    fn versions_compare_by_number_and_links_stay_on_the_release_page() {
        let ask = |mine: &str, tag: &str, url: &str| {
            compare_for(
                mine,
                &json!({"tag_name": tag, "html_url": url}),
                "macos",
                "aarch64",
                InstallMode::MacApp,
            )
        };
        let new = ask(
            "0.16.0",
            "v0.17",
            "https://github.com/wang5333/ramo/releases/tag/0.17",
        )
        .unwrap();
        assert_eq!(new["newer"], true);
        assert_eq!(new["latest"], "0.17");
        assert!(new["url"].as_str().unwrap().ends_with("/tag/0.17"));
        assert_eq!(ask("0.16.0", "0.16", "").unwrap()["newer"], false);
        assert_eq!(ask("0.9.0", "0.10", "").unwrap()["newer"], true);
        assert_eq!(ask("0.17.0", "0.16.9", "").unwrap()["newer"], false);
        for fake in [
            "https://example.com/x",
            "https://github.com/wang5333/ramo/releases.evil",
        ] {
            assert_eq!(ask("0.16.0", "0.17", fake).unwrap()["url"], PAGE);
        }
        assert!(ask("0.16.0", "最新", "").is_err());
    }

    #[test]
    fn selects_matching_official_asset_per_platform_and_rejects_untrusted_urls() {
        let release = sample_release("0.20", "## Ramo 0.20\r\n- 在线升级");
        let mac = compare_for("0.19.0", &release, "macos", "aarch64", InstallMode::MacApp).unwrap();
        assert_eq!(mac["download"]["kind"], "macos-zip");
        assert_eq!(mac["download"]["canAutoInstall"], true);
        assert_eq!(mac["notes"], "## Ramo 0.20\n- 在线升级");

        let win_setup = compare_for(
            "0.19.0",
            &release,
            "windows",
            "x86_64",
            InstallMode::WindowsSetup,
        )
        .unwrap();
        assert_eq!(win_setup["download"]["kind"], "windows-setup");

        let win_portable = compare_for(
            "0.19.0",
            &release,
            "windows",
            "x86_64",
            InstallMode::WindowsPortable,
        )
        .unwrap();
        assert_eq!(win_portable["download"]["kind"], "windows-portable");

        let linux_deb =
            compare_for("0.19.0", &release, "linux", "x86_64", InstallMode::LinuxDeb).unwrap();
        assert_eq!(linux_deb["download"]["kind"], "linux-deb");
        assert_eq!(linux_deb["download"]["canAutoInstall"], false);

        let linux_tar = compare_for(
            "0.19.0",
            &release,
            "linux",
            "x86_64",
            InstallMode::LinuxPortable,
        )
        .unwrap();
        assert_eq!(linux_tar["download"]["kind"], "linux-tar");
        assert_eq!(linux_tar["download"]["canAutoInstall"], true);

        let evil = json!({
            "tag_name": "0.20",
            "html_url": "https://github.com/wang5333/ramo/releases/tag/0.20",
            "assets": [
                {"name": "SHA256SUMS.txt", "size": 100, "browser_download_url": "https://evil.example/SHA256SUMS.txt"},
                {"name": "Ramo-0.20-macos-universal.zip", "size": 100, "browser_download_url": "https://evil.example/Ramo-0.20-macos-universal.zip"},
            ]
        });
        let rejected =
            compare_for("0.19.0", &evil, "macos", "aarch64", InstallMode::MacApp).unwrap();
        assert!(rejected["download"].is_null());
    }

    #[test]
    fn sha256sums_parser_and_local_http_download_verify_and_reject_tampering() {
        let payload = b"verified ramo package bytes";
        let mut hasher = Sha256::new();
        hasher.update(payload);
        let expected_hex: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let sums = format!(
            "\u{feff}{expected_hex}  Ramo-0.20-macos-universal.zip\n\
             0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *other.bin\n"
        );
        assert_eq!(
            parse_sha256sums(&sums, "Ramo-0.20-macos-universal.zip").unwrap(),
            expected_hex
        );
        assert!(parse_sha256sums(&sums, "missing.zip").is_err());

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sums_copy = sums.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut req = [0u8; 1024];
                let n = stream.read(&mut req).unwrap_or(0);
                let line = String::from_utf8_lossy(&req[..n]);
                let body: &[u8] = if line.contains("/SHA256SUMS.txt") {
                    sums_copy.as_bytes()
                } else if line.contains("/tampered.zip") {
                    b"tampered ramo package bytes"
                } else {
                    payload
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
            }
        });

        let stage = make_stage_dir("0.20-test").unwrap();
        let good = UpdateAsset {
            version: "0.20".into(),
            name: "Ramo-0.20-macos-universal.zip".into(),
            url: format!("http://{addr}/Ramo-0.20-macos-universal.zip"),
            size: payload.len() as u64,
            kind: "macos-zip".into(),
            checksums_url: format!("http://{addr}/SHA256SUMS.txt"),
            can_auto_install: true,
        };
        let verified = download_and_verify(&good, &stage, false).unwrap();
        assert_eq!(verified.sha256, expected_hex);
        assert!(verified.file.is_file());

        let bad = UpdateAsset {
            url: format!("http://{addr}/tampered.zip"),
            ..good
        };
        let err = download_and_verify(&bad, &stage, false).unwrap_err();
        assert!(err.to_string().contains("SHA-256"), "{err}");
        let _ = fs::remove_dir_all(&stage);
        let _ = server.join();
    }

    #[test]
    fn falls_back_to_release_page_redirect_and_sha256sums_when_api_is_rate_limited() {
        let payload = b"ramo 0.20.1 universal zip payload";
        let mut hasher = Sha256::new();
        hasher.update(payload);
        let expected_hex: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let sums = format!(
            "{expected_hex}  Ramo-0.20.1-macos-universal.zip\n\
             aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Ramo-0.20.1-windows-x64-setup.exe\n\
             bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  Ramo-0.20.1-linux-amd64.deb\n"
        );

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sums_copy = sums.clone();
        let server = std::thread::spawn(move || {
            for _ in 0..9 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut req = [0u8; 1024];
                let n = stream.read(&mut req).unwrap_or(0);
                let first_line = String::from_utf8_lossy(&req[..n])
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_owned();
                if first_line.contains("/api/releases/latest") {
                    let body = br#"{"message":"API rate limit exceeded"}"#;
                    let resp = format!(
                        "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.write_all(body);
                } else if first_line.contains("/wang5333/ramo/releases/latest-evil") {
                    let resp = "HTTP/1.1 302 Found\r\nLocation: https://evil.example/releases/tag/9.9.9\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes());
                } else if first_line.contains("/wang5333/ramo/releases/latest") {
                    let resp = "HTTP/1.1 302 Found\r\nLocation: /wang5333/ramo/releases/tag/0.20.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes());
                } else if first_line.contains("/SHA256SUMS.txt") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        sums_copy.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.write_all(sums_copy.as_bytes());
                } else {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.write_all(payload);
                }
            }
        });

        let api_latest = format!("http://{addr}/api/releases/latest");
        let page_latest = format!("http://{addr}/wang5333/ramo/releases/latest");
        let page_latest_evil = format!("http://{addr}/wang5333/ramo/releases/latest-evil");
        let page_base = format!("http://{addr}/wang5333/ramo/releases");
        let tag_prefix = format!("http://{addr}/wang5333/ramo/releases/tag/");
        let download_prefix = format!("http://{addr}/wang5333/ramo/releases/download/");

        let endpoints = ReleaseEndpoints {
            api_latest: &api_latest,
            page_latest: &page_latest,
            page_base: &page_base,
            tag_prefix: &tag_prefix,
            download_prefix: &download_prefix,
        };

        // 1. API 403 限流 -> 自动回退到发布页 302 + SHA256SUMS.txt，且能直接下载校验。
        let found = latest_release_with(
            "0.20.0",
            "macos",
            "aarch64",
            InstallMode::MacApp,
            &endpoints,
        )
        .unwrap();
        assert_eq!(found["newer"], true);
        assert_eq!(found["latest"], "0.20.1");
        assert_eq!(
            found["url"],
            format!("http://{addr}/wang5333/ramo/releases/tag/0.20.1")
        );
        assert_eq!(found["download"]["kind"], "macos-zip");
        assert_eq!(found["download"]["name"], "Ramo-0.20.1-macos-universal.zip");
        assert_eq!(found["download"]["canAutoInstall"], true);
        assert_eq!(found["download"]["size"], 0);

        let stage = make_stage_dir("0.20.1-fallback-test").unwrap();
        let asset = UpdateAsset {
            version: found["latest"].as_str().unwrap().to_owned(),
            name: found["download"]["name"].as_str().unwrap().to_owned(),
            url: found["download"]["url"].as_str().unwrap().to_owned(),
            size: found["download"]["size"].as_u64().unwrap(),
            kind: found["download"]["kind"].as_str().unwrap().to_owned(),
            checksums_url: found["download"]["checksumsUrl"]
                .as_str()
                .unwrap()
                .to_owned(),
            can_auto_install: found["download"]["canAutoInstall"].as_bool().unwrap(),
        };
        let verified = download_and_verify(&asset, &stage, false).unwrap();
        assert_eq!(verified.sha256, expected_hex);
        let _ = fs::remove_dir_all(&stage);

        // 2. 已是最新版本时，回退命中 302 后直接返回 up-to-date，无需再拉 SHA256SUMS.txt。
        let same = latest_release_with(
            "0.20.1",
            "macos",
            "aarch64",
            InstallMode::MacApp,
            &endpoints,
        )
        .unwrap();
        assert_eq!(same["newer"], false);
        assert_eq!(same["latest"], "0.20.1");
        assert!(same["download"].is_null());

        // 3. 恶意重定向到非官方域名必须拒绝。
        let evil_endpoints = ReleaseEndpoints {
            page_latest: &page_latest_evil,
            ..endpoints
        };
        let err = latest_release_with(
            "0.20.0",
            "macos",
            "aarch64",
            InstallMode::MacApp,
            &evil_endpoints,
        )
        .unwrap_err();
        assert!(err.to_string().contains("非官方"), "{err}");

        let _ = server.join();
    }
}
