//! 工程检查工具。用法：`cargo xtask <子命令>`。

mod bundle;
mod compare;
mod conform;
mod corpus;
mod editable;
mod gate;
mod icon;
mod layers;
mod parity;
mod unsafe_boundary;
mod visual;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "\
cargo xtask <子命令>

  gate              提交前的总检查：格式、Clippy、测试、分层、unsafe 边界、清单、样本库、原版行为对照、画面打分
  layers            检查 crate 之间的依赖方向和第三方依赖白名单
  unsafe            检查 unsafe 只出现在 crates/platform（其余 crate 继承 forbid、源码里没有 unsafe）
  parity [--check]  生成 docs/parity-checklist.md；--check 只检查它是否过期
  editable [目录]   真实文件能不能改：对每份 .xmind 抽主题，真的删、加、撤销一遍；不给目录时用样本库
  corpus            核对样本库清单里每个文件的摘要
  conform [--check] [--lock] [筛选词...]
                    原版行为对照：按 conformance/cases/ 的用例重做操作并比对，生成 docs/conformance.md；
                    --check 只检查报告是否过期、已锁定的用例有没有退步；--lock 把新一致的用例锁定；
                    给筛选词时只打印 ID 含该词的用例结果，不写文件
  bundle [--universal]
                    打安装包：macOS 是 Ramo.app（--universal 同时支持 Intel），Windows 是安装程序
                    （需要 Inno Setup 6），Linux 是 .deb 和 .tar.gz
  icon              从 crates/desktop/assets/icon.svg 重新生成各尺寸图标位图
  compare [文件或目录...] [--only] [--sheet N] [--out 目录]
                    把样本库里每份原版文件的缩略图和我们的渲染并排输出到 tmp/compare/；
                    另外给出的文件一并对比，--only 表示只对比另外给出的
  visual [--check] [--lock] [目录...]
                    给画面打分：把样本库里原版的缩略图和我们的渲染逐格比对，列出相似度；
                    --check 有样本比锁定的分数明显变差就失败；--lock 把当前分数记为新的底线；
                    给目录时只统计目录里的文件，不和锁定的分数比
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let outcome = match args.first().map(String::as_str) {
        Some("gate") => gate::run(&root),
        Some("layers") => layers::run(&root),
        Some("unsafe") => unsafe_boundary::run(&root),
        Some("parity") => parity::run(&root, args.iter().any(|a| a == "--check")),
        Some("editable") => editable::run(&root, &args[1..]),
        Some("corpus") => corpus::run(&root),
        Some("conform") => conform::run(&root, &args[1..]),
        Some("bundle") => bundle::run(&root, &args[1..]),
        Some("icon") => icon::run(&root),
        Some("compare") => compare::run(&root, &args[1..]),
        Some("visual") => visual::run(&root, &args[1..]),
        _ => {
            print!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("✗ {error}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}
