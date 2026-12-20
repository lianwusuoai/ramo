//! 把桌面端打成 macOS 应用包（`.app`）。
//!
//! 只做本机试用的包：临时签名，没有公证，不能直接分发给别人。
//! 包名与程序名一致，避免 macOS 在进程名等位置显示早期内部名称。
//!
//! 图标从 `crates/desktop/assets/icon.svg` 现场生成（见 `icon.rs`）。
//! `Info.plist` 声明能打开 `.xmind`，但处理级别是 Alternate（备选）：
//! 只出现在「打开方式」里，不会抢走系统给 `.xmind` 设的默认应用。

use crate::Result;
use std::path::Path;
use std::process::Command;

const APP_NAME: &str = "Ramo";
const BUNDLE_ID: &str = "io.github.wang5333.ramo";

pub fn run(root: &Path) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err("应用包目前只支持在 macOS 上生成".into());
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "--release", "--locked", "--package", "mm-desktop"])
        .current_dir(root)
        .status()?;
    if !status.success() {
        return Err("桌面端没有编译通过".into());
    }

    let app = root.join(format!("target/release/macos/{APP_NAME}.app"));
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    std::fs::create_dir_all(&macos)?;
    std::fs::copy(
        root.join("target/release").join(APP_NAME),
        macos.join(APP_NAME),
    )?;
    std::fs::write(contents.join("Info.plist"), info_plist())?;
    let resources = contents.join("Resources");
    std::fs::create_dir_all(&resources)?;
    crate::icon::icns(root, &resources.join(format!("{APP_NAME}.icns")))?;

    // 临时签名：让本机的系统愿意运行它。分发给别人需要开发者证书和公证。
    let signed = Command::new("codesign")
        .args(["--force", "--sign", "-"])
        .arg(&app)
        .status()
        .is_ok_and(|status| status.success());
    println!("✓ 已生成 {}", app.display());
    if !signed {
        println!("  ⚠ 临时签名没有成功，首次打开可能被系统拦下");
    }
    Ok(())
}

fn info_plist() -> String {
    let release = mm_session::display_version();
    let build = release
        .rsplit_once("-beta.")
        .and_then(|(_, n)| n.parse::<u32>().ok())
        .unwrap_or_else(|| {
            env!("CARGO_PKG_VERSION_MINOR")
                .parse::<u32>()
                .unwrap_or(1)
                .max(1)
        });
    let version = release.split_once('-').map_or(release, |(v, _)| v);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>{APP_NAME}</string>
  <key>CFBundleDisplayName</key><string>{APP_NAME}</string>
  <key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string>
  <key>CFBundleExecutable</key><string>{APP_NAME}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{build}</string>
  <key>CFBundleGetInfoString</key><string>{APP_NAME} {release}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleIconFile</key><string>{APP_NAME}</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Xmind Document (.xmind)</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>CFBundleTypeExtensions</key><array><string>xmind</string></array>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSTypeIsPackage</key><false/>
    </dict>
  </array>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_bundle_uses_the_product_name_for_the_process_too() {
        let plist = info_plist();
        for key in ["CFBundleName", "CFBundleDisplayName", "CFBundleExecutable"] {
            assert!(
                plist.contains(&format!("<key>{key}</key><string>Ramo</string>")),
                "{key}"
            );
        }
        assert!(
            plist.contains("<key>CFBundleIdentifier</key><string>io.github.wang5333.ramo</string>")
        );
    }
}
