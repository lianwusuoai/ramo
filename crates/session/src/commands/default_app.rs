//! 把千枝登记为 .xmind 的打开程序。只在用户点了菜单时执行，只改当前用户自己的设置。

use super::Args;
use crate::{CommandError, Session};
use serde_json::{Value, json};
use std::path::Path;
#[cfg(not(target_os = "macos"))]
use std::process::Command;

/// 登记本程序，返回还需要用户自己做的事。macOS 和 Windows 不允许程序替用户改默认程序，
/// Windows 上先登记自己，用户才能在系统设置里选到。
#[cfg(target_os = "windows")]
fn register(exe: &Path) -> std::io::Result<Option<&'static str>> {
    let open = format!("\"{}\" \"%1\"", exe.display());
    let classes = r"HKCU\Software\Classes";
    for (key, name, data) in [
        (format!(r"{classes}\Ramo.xmind"), "", "Xmind Document"),
        (
            format!(r"{classes}\Ramo.xmind\shell\open\command"),
            "",
            &*open,
        ),
        (
            format!(r"{classes}\.xmind\OpenWithProgids"),
            "Ramo.xmind",
            "",
        ),
    ] {
        let mut add = Command::new("reg");
        add.args(["add", &key]);
        if name.is_empty() {
            add.arg("/ve");
        } else {
            add.args(["/v", name]);
        }
        // 不要闪出黑色的命令行窗口（CREATE_NO_WINDOW）。
        std::os::windows::process::CommandExt::creation_flags(&mut add, 0x0800_0000);
        run(add.args(["/t", "REG_SZ", "/d", data, "/f"]))?;
    }
    Ok(Some(
        "已登记。右键任意 .xmind 文件，选「打开方式 → 选择其他应用」，选中 Ramo 并点「始终」。",
    ))
}

#[cfg(target_os = "macos")]
fn register(_: &Path) -> std::io::Result<Option<&'static str>> {
    Ok(Some(
        "在访达里选中任意 .xmind 文件，按 ⌘I 打开简介，在「打开方式」里选 Ramo，再点「全部更改…」。",
    ))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn register(exe: &Path) -> std::io::Result<Option<&'static str>> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")))
        .ok_or_else(|| std::io::Error::other("找不到用户目录"))?;
    write_linux_entries(&home, exe)?;
    // 刷新缓存失败不影响登记，没装这两个工具的系统会自己扫描。
    let _ = run(Command::new("update-mime-database").arg(home.join("mime")));
    run(Command::new("xdg-mime").args([
        "default",
        "ramo.desktop",
        "application/vnd.xmind.workbook",
    ]))?;
    Ok(None)
}

/// Linux 上的程序入口和文件类型说明。
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn write_linux_entries(home: &Path, exe: &Path) -> std::io::Result<()> {
    let (apps, types) = (home.join("applications"), home.join("mime/packages"));
    std::fs::create_dir_all(&apps)?;
    std::fs::create_dir_all(&types)?;
    // 引号里的这几个字符在 desktop 文件里要转义，% 要写两个。
    let mut program = String::new();
    for c in exe.display().to_string().chars() {
        match c {
            '"' | '`' | '$' => program.extend(['\\', '\\', c]),
            '\\' => program.push_str(r"\\\\"),
            '%' => program.push_str("%%"),
            _ => program.push(c),
        }
    }
    std::fs::write(
        apps.join("ramo.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Ramo\nExec=\"{program}\" %f\n\
             MimeType=application/vnd.xmind.workbook;\nCategories=Office;\n"
        ),
    )?;
    std::fs::write(
        types.join("ramo.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/vnd.xmind.workbook">
    <comment>Xmind Document</comment>
    <glob pattern="*.xmind"/>
  </mime-type>
</mime-info>
"#,
    )
}

#[cfg(not(target_os = "macos"))]
fn run(command: &mut Command) -> std::io::Result<()> {
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(status.to_string()))
    }
}

pub(super) fn set_default_app(_: &mut Session, _: &Args) -> Result<Value, CommandError> {
    let exe = std::env::current_exe()?;
    // 命令行工具 `mm` 没有窗口，不能登记成打开程序。
    let name = exe.file_stem().unwrap_or_default().to_string_lossy();
    if name == "mm" || name.starts_with("mm-") {
        return Err(CommandError::BadArgs(
            "请在千枝窗口的「文件」菜单里设置默认打开程序".into(),
        ));
    }
    let guide = register(&exe).map_err(|e| CommandError::Io(format!("没有设置成功：{e}")))?;
    Ok(json!({ "done": guide.is_none(), "guide": guide }))
}

#[cfg(all(test, not(any(target_os = "macos", target_os = "windows"))))]
mod tests {
    #[test]
    fn linux_entries_point_to_this_program() {
        let home = std::env::temp_dir().join(format!("ramo-default-{}", std::process::id()));
        super::write_linux_entries(&home, std::path::Path::new("/opt/我的 程序/100%/ramo"))
            .unwrap();
        let entry = std::fs::read_to_string(home.join("applications/ramo.desktop")).unwrap();
        assert!(entry.contains("Exec=\"/opt/我的 程序/100%%/ramo\" %f"));
        assert!(home.join("mime/packages/ramo.xml").exists());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
