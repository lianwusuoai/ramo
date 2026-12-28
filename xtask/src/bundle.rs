//! 把桌面端打成各系统的安装包。只能在对应的系统上生成，产物放进 `target/release/` 下。
//!
//! - macOS：应用包 `Ramo.app`，命令行工具 `Contents/MacOS/mm` 是指向主程序的链接，
//!   不占体积。只有临时签名，没有公证。加 `--universal` 时同时支持苹果芯片和 Intel。`Info.plist` 声明能打开 `.xmind`，但处理级别是 Alternate（备选）：
//!   只出现在「打开方式」里，不会抢走系统给 `.xmind` 设的默认应用。
//! - Windows：用 Inno Setup 按 `packaging/ramo.iss` 生成安装程序，没有签名。
//! - Linux：`.deb` 安装包，和解压就能用的 `.tar.gz`。
//!
//! 图标从 `crates/desktop/assets/icon.svg` 生成（见 `icon.rs`）。

use crate::Result;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_NAME: &str = "Ramo";
const BUNDLE_ID: &str = "io.github.wang5333.ramo";

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    if cfg!(target_os = "macos") {
        macos(root, args.iter().any(|a| a == "--universal"))
    } else if cfg!(windows) {
        windows(root)
    } else {
        linux(root)
    }
}

/// 编译桌面程序。它自己也能当 `mm` 用，只有 Windows 要另外编译 `mm.exe`。
fn build(root: &Path, extra: &[&str]) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "--release", "--locked"])
        .args(["--package", "mm-desktop"])
        .args(extra)
        .current_dir(root)
        .status()?;
    if !status.success() {
        return Err("没有编译通过".into());
    }
    Ok(())
}

/// 运行一个打包工具，失败就停。
fn tool(command: &mut Command, what: &str) -> Result<()> {
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{what} 失败：{status}").into()),
        Err(e) => Err(format!("{what} 跑不起来：{e}").into()),
    }
}

/// 编译产物的目录。设过 `CARGO_TARGET_DIR` 就用它。
fn target(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

fn macos(root: &Path, universal: bool) -> Result<()> {
    const ARCHES: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
    let out = target(root).join("release");
    let app = out.join(format!("macos/{APP_NAME}.app"));
    if universal {
        for arch in ARCHES {
            build(root, &["--target", arch])?;
        }
        std::fs::create_dir_all(&out)?;
        // 两种芯片的程序合成一个文件，系统自己挑能跑的那半。
        let mut lipo = Command::new("lipo");
        lipo.args(["-create", "-output"]).arg(out.join(APP_NAME));
        for arch in ARCHES {
            lipo.arg(target(root).join(arch).join("release").join(APP_NAME));
        }
        tool(&mut lipo, "合并两种芯片的程序（lipo）")?;
    } else {
        build(root, &[])?;
    }
    assemble(&app, &out.join(APP_NAME))?;
    let icon = app.join(format!("Contents/Resources/{APP_NAME}.icns"));
    crate::icon::icns(root, &icon)?;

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

/// 摆好应用包里的文件（图标和签名另做）。每次从空目录开始，免得旧文件混进包里。
fn assemble(app: &Path, desktop: &Path) -> Result<()> {
    if app.exists() {
        std::fs::remove_dir_all(app)?;
    }
    let contents = app.join("Contents");
    let binaries = contents.join("MacOS");
    std::fs::create_dir_all(&binaries)?;
    std::fs::create_dir_all(contents.join("Resources"))?;
    std::fs::copy(desktop, binaries.join(APP_NAME))
        .map_err(|e| format!("{}：{e}", desktop.display()))?;
    link(APP_NAME, &binaries.join("mm"))?;
    std::fs::write(contents.join("Info.plist"), info_plist())?;
    Ok(())
}

/// 命令行工具 `mm`：指向桌面程序的相对链接，应用搬到哪里都有效。
#[cfg(unix)]
fn link(to: &str, at: &Path) -> Result<()> {
    if let Some(dir) = at.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::os::unix::fs::symlink(to, at)?;
    Ok(())
}

/// Windows 的安装包用单独的 `mm.exe`，不走这里。
#[cfg(not(unix))]
fn link(_to: &str, at: &Path) -> Result<()> {
    Err(format!("{}：这个系统不用链接", at.display()).into())
}

fn windows(root: &Path) -> Result<()> {
    build(root, &["--package", "mm-cli"])?;
    let installed = std::env::var_os("ProgramFiles(x86)")
        .map(|dir| PathBuf::from(dir).join("Inno Setup 6/ISCC.exe"))
        .filter(|path| path.exists());
    let release = target(root).join("release");
    tool(
        Command::new(installed.unwrap_or_else(|| "ISCC.exe".into()))
            .arg("/Qp")
            .arg(format!("/DVersion={}", mm_session::display_version()))
            .arg(format!("/DRelease={}", release.display()))
            .arg(root.join("packaging/ramo.iss")),
        "生成安装程序（Inno Setup 6）",
    )?;
    println!("✓ 已生成 {}", release.join("Ramo-setup.exe").display());
    Ok(())
}

fn linux(root: &Path) -> Result<()> {
    build(root, &[])?;
    let release = target(root).join("release");
    // 每次从空目录开始，免得旧文件混进包里。这个目录只有这里会写。
    let stage = release.join("linux/ramo");
    if stage.exists() {
        std::fs::remove_dir_all(&stage)?;
    }
    let put = |from: PathBuf, to: &str| -> Result<()> {
        let to = stage.join(to);
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::copy(&from, &to).map_err(|e| format!("{}：{e}", from.display()))?;
        Ok(())
    };
    put(release.join(APP_NAME), "usr/bin/ramo")?;
    link("../../bin/ramo", &stage.join("usr/lib/ramo/mm"))?;
    put(
        root.join("packaging/ramo.desktop"),
        "usr/share/applications/ramo.desktop",
    )?;
    put(
        root.join("packaging/ramo.xml"),
        "usr/share/mime/packages/ramo.xml",
    )?;
    put(
        root.join("packaging/ramo.thumbnailer"),
        "usr/share/thumbnailers/ramo.thumbnailer",
    )?;
    put(root.join("LICENSE-MIT"), "usr/share/doc/ramo/copyright")?;
    for size in [32, 64, 128, 256, 512] {
        put(
            root.join(format!("crates/desktop/assets/icon-{size}.png")),
            &format!("usr/share/icons/hicolor/{size}x{size}/apps/ramo.png"),
        )?;
    }
    let version = mm_session::display_version();
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    // 用户的权限掩码可能很严，包里的目录和文件要让所有人读得到。
    tool(
        Command::new("chmod")
            .args(["-R", "u=rwX,go=rX"])
            .arg(&stage),
        "设置权限",
    )?;
    let tarball = release.join(format!("Ramo-{version}-linux-{arch}.tar.gz"));
    tool(
        Command::new("tar")
            .args(["--owner=0", "--group=0", "-czf"])
            .arg(&tarball)
            .arg("-C")
            .arg(release.join("linux"))
            .arg("ramo"),
        "打 tar.gz",
    )?;
    println!("✓ 已生成 {}", tarball.display());

    // 控制信息不进 tar.gz，所以打完 tar 再写。
    std::fs::create_dir_all(stage.join("DEBIAN"))?;
    std::fs::write(stage.join("DEBIAN/control"), deb_control(version, arch))?;
    tool(
        Command::new("chmod")
            .args(["-R", "u=rwX,go=rX"])
            .arg(stage.join("DEBIAN")),
        "设置权限",
    )?;
    let deb = release.join(format!("Ramo-{version}-linux-{arch}.deb"));
    tool(
        Command::new("dpkg-deb")
            .args(["--root-owner-group", "--build"])
            .arg(&stage)
            .arg(&deb),
        "打 deb",
    )?;
    println!("✓ 已生成 {}", deb.display());
    Ok(())
}

fn deb_control(version: &str, arch: &str) -> String {
    // 图形驱动和窗口库是运行时才去找的，编译器看不出来，要自己写明。
    format!(
        "Package: ramo\nVersion: {version}\nArchitecture: {arch}\n\
         Maintainer: Ramo <noreply@github.com>\nSection: editors\nPriority: optional\n\
         Depends: libc6 (>= 2.35), libgcc-s1, libx11-6, libx11-xcb1, libxcursor1, libxi6, \
         libxkbcommon-x11-0, libvulkan1 | libegl1\n\
         Recommends: xdg-desktop-portal, mesa-vulkan-drivers, fonts-noto-cjk\n\
         Homepage: https://github.com/wang5333/ramo\n\
         Description: Mind maps that open and save .xmind files\n \
         Free and open source. Works offline.\n"
    )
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
  <key>NSMicrophoneUsageDescription</key><string>Record audio notes on topics. 给主题录语音备注。</string>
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

    /// 装好的入口、自己登记的入口和文件类型要对得上，不然双击 .xmind 找不到程序。
    #[test]
    fn linux_package_entries_match_what_the_app_registers() {
        let desktop = include_str!("../../packaging/ramo.desktop");
        let types = include_str!("../../packaging/ramo.xml");
        let app = include_str!("../../crates/session/src/commands/default_app.rs");
        let kind = "application/vnd.xmind.workbook";
        assert!(desktop.contains(&format!("MimeType={kind};")));
        assert!(types.contains(kind) && app.contains(kind));
        let small = include_str!("../../packaging/ramo.thumbnailer");
        assert!(small.contains(&format!("MimeType={kind};")));
        assert!(small.contains("/usr/lib/ramo/mm thumbnail"));
        assert!(deb_control("0.17", "amd64").ends_with('\n'));
    }

    /// 安装程序和「设为默认」用同一个文件类型名，装过再设不会留下两份登记。
    #[test]
    fn windows_installer_uses_the_same_file_type_as_the_app() {
        let setup = include_str!("../../packaging/ramo.iss");
        let app = include_str!("../../crates/session/src/commands/default_app.rs");
        assert!(setup.contains("Ramo.xmind") && app.contains("Ramo.xmind"));
        assert!(setup.starts_with('\u{feff}'), "没有 BOM 时中文会乱码");
        assert!(include_str!("../../packaging/chinese.isl").starts_with('\u{feff}'));
    }

    /// Mac 应用包里要带命令行工具；缓存下来的旧应用包不能把过时文件带进新包。
    #[cfg(unix)]
    #[test]
    fn mac_app_carries_the_command_line_tool_and_drops_stale_files() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("xtask-bundle-{}", std::process::id()));
        let app = dir.join("Ramo.app");
        std::fs::create_dir_all(app.join("Contents/MacOS"))?;
        std::fs::write(app.join("Contents/MacOS/old-helper"), "旧")?;
        std::fs::write(dir.join("desktop"), "桌面程序")?;

        assemble(&app, &dir.join("desktop"))?;

        let binaries = app.join("Contents/MacOS");
        assert_eq!(std::fs::read_to_string(binaries.join("Ramo"))?, "桌面程序");
        // mm 是指向主程序的相对链接：不多占体积，应用搬走也有效。
        assert_eq!(
            std::fs::read_link(binaries.join("mm"))?,
            Path::new(APP_NAME)
        );
        assert!(!binaries.join("old-helper").exists());
        assert!(app.join("Contents/Info.plist").is_file());
        // Mac 默认的文件系统不分大小写，两个程序名只差大小写就会互相覆盖。
        assert!(!"mm".eq_ignore_ascii_case(APP_NAME));
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
