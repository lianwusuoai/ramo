//! 分层检查。
//!
//! 每个 crate 属于一层，只能依赖更低层的 crate，所以文档、文件读写、布局和
//! 编辑逻辑永远不会依赖窗口和显卡，可以无界面运行和测试。
//! 第三方依赖逐个 crate 列白名单，新增依赖必须改这张表，等于强制过一次审查。

use crate::Result;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

pub struct Layer {
    pub package: &'static str,
    pub level: u8,
    /// 允许直接依赖的第三方 crate（含开发依赖）。
    pub external: &'static [&'static str],
}

/// 新建 crate 时在这里登记。数字越小越底层。
pub const LAYERS: &[Layer] = &[
    // L0：纯数据
    Layer {
        package: "mm-model",
        level: 0,
        external: &["serde_json"],
    },
    Layer {
        package: "mm-catalog",
        level: 0,
        external: &[],
    },
    // 平台适配：不依赖任何内部 crate，只做和操作系统打交道的事，是全工作区唯一允许
    // unsafe 的 crate（2026-12-18 老板决定，`cargo xtask unsafe` 守住边界）。
    // objc2、objc2-foundation：MIT，只在 macOS 上编译，调用系统的 Foundation，
    // 版本与 eframe/rfd 已带进来的相同，不带别的原生库。
    // windows：MIT OR Apache-2.0，只在 Windows 上编译，wgpu 已在用同一版本。
    Layer {
        package: "mm-platform",
        level: 0,
        external: &["objc2", "objc2-foundation", "windows"],
    },
    // L1：文件格式、样式计算；L2：布局
    Layer {
        package: "mm-format-xmind",
        level: 1,
        external: &[
            "serde",
            "serde_json",
            "sha2",
            "getrandom",
            "zip",
            "roxmltree",
        ],
    },
    // roxmltree：OPML、FreeMind 导入和旧版 .xmind 转换用的只读 XML 解析，MIT OR Apache-2.0，纯 Rust。
    Layer {
        package: "mm-import",
        level: 1,
        external: &["roxmltree"],
    },
    Layer {
        package: "mm-style",
        level: 1,
        // time：条件变色按用户本地的日期判断逾期，mm-session 已在用。
        external: &["serde_json", "time"],
    },
    Layer {
        package: "mm-layout",
        level: 2,
        external: &["unicode-bidi"],
    },
    // L3：导出。resvg 和 image（MIT 或 Apache-2.0）用已有纯 Rust 功能集渲染和编解码图片。
    // zip 与 mm-format-xmind 用的是同一个（见 workspace.dependencies），写 docx/xlsx/pptx 包。
    // krilla：写矢量 PDF 并嵌入字体子集，MIT OR Apache-2.0，纯 Rust。
    Layer {
        package: "mm-export",
        level: 3,
        // skrifa：按真实字体量字，MIT OR Apache-2.0，resvg 已在用。
        external: &["serde_json", "resvg", "skrifa", "image", "zip", "krilla"],
    },
    // L4：引擎（命令注册表、事务、保存）
    Layer {
        package: "mm-session",
        level: 4,
        // time：按系统本地日期划分专注时长，MIT OR Apache-2.0，仅调用系统时间接口。
        // sha2：校验在线升级安装包 SHA-256，MIT OR Apache-2.0，纯 Rust，工作区已在用。
        // xattr：保存时保留原文件的扩展属性，MIT OR Apache-2.0，只在 Unix 上编译。
        external: &["serde_json", "sha2", "time", "image", "xattr"],
    },
    // L5：给 AI Agent 的接口（MCP 服务、连到窗口的通道）
    // getrandom：生成连接口令，MIT OR Apache-2.0。
    Layer {
        package: "mm-agent",
        level: 5,
        external: &["serde_json", "getrandom"],
    },
    // L6：命令行入口
    Layer {
        package: "mm-cli",
        level: 6,
        external: &["serde_json"],
    },
    // L7：桌面端。安装包里的 mm 就是它换个名字启动，所以带着命令行入口。
    Layer {
        package: "mm-desktop",
        level: 7,
        // eframe：窗口、显卡和界面（winit + wgpu + egui）；rfd：系统文件对话框。
        // eframe/links 经 webbrowser（MIT OR Apache-2.0）调用系统浏览器，不嵌入浏览器。
        // muda：macOS 顶部菜单栏，Apache-2.0 OR MIT，只在 macOS 上编译；它新带进来的
        // crossbeam-channel、crossbeam-utils、keyboard-types 都是 MIT OR Apache-2.0，
        // 原生部分只用系统的 AppKit（经 objc2，eframe 已在用），不带别的原生库。
        // fontique：按名字和字重找系统字体，Apache-2.0 OR MIT，egui_system_font_provider 已在用。
        external: &[
            "eframe",
            "rfd",
            "muda",
            "serde_json",
            "egui_kittest",
            "sys-locale",
            "egui_system_font_provider",
            "fontique",
            // arboard：系统剪贴板的图片和文件，MIT OR Apache-2.0，eframe 已在用。
            "arboard",
            "image",
            // winit：窗口，Apache-2.0，eframe 已在用；只为在 Linux 上打开它的 X11 支持。
            "winit",
        ],
    },
    // 工具
    // resvg：`cargo xtask compare` 把 SVG 转成位图和原版缩略图并排，Apache-2.0 OR MIT，纯 Rust。
    Layer {
        package: "xtask",
        level: 9,
        external: &["serde_json", "sha2", "resvg"],
    },
];

pub fn run(root: &Path) -> Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata 失败：{}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let metadata: Value = serde_json::from_slice(&output.stdout)?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata 没有 packages")?;
    let level_of = |name: &str| LAYERS.iter().find(|l| l.package == name);

    let mut problems = Vec::new();
    for package in packages {
        let name = package["name"].as_str().unwrap_or_default();
        let Some(layer) = level_of(name) else {
            problems.push(format!("{name} 没有在 xtask/src/layers.rs 里登记层级"));
            continue;
        };
        for dep in package["dependencies"].as_array().into_iter().flatten() {
            let dep_name = dep["name"].as_str().unwrap_or_default();
            // 点击测试只看得到 OpenUrl。桌面包还需要由 eframe 启用 egui-winit
            // 的系统浏览器支持，不能靠测试依赖碰巧打开这个特性。
            if name == "mm-desktop"
                && dep_name == "eframe"
                && dep["kind"].is_null()
                && dep["uses_default_features"] == false
                && !dep["features"]
                    .as_array()
                    .is_some_and(|features| features.iter().any(|f| f == "links"))
            {
                problems.push(
                    "mm-desktop 禁用 eframe 默认特性时须启用 links，否则网页链接无法打开".into(),
                );
            }
            match level_of(dep_name) {
                Some(lower) if lower.level < layer.level => {}
                Some(lower) => problems.push(format!(
                    "{name}（L{}）不能依赖 {dep_name}（L{}）：只能依赖更低的层",
                    layer.level, lower.level
                )),
                None if layer.external.contains(&dep_name) => {}
                None => problems.push(format!(
                    "{name} 新增了第三方依赖 {dep_name}：审查许可证和原生依赖后，加到 layers.rs 的白名单"
                )),
            }
        }
    }
    for layer in LAYERS {
        if !packages.iter().any(|p| p["name"] == layer.package) {
            problems.push(format!("layers.rs 里登记的 {} 不存在", layer.package));
        }
    }

    if problems.is_empty() {
        println!(
            "✓ 分层：{} 个 crate 的依赖方向和第三方依赖都符合登记",
            packages.len()
        );
        Ok(())
    } else {
        Err(problems.join("\n  ").into())
    }
}
