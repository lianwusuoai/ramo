//! 单独编译的 `mm`。安装包里（Windows 除外）的 `mm` 是指向桌面程序的链接，走同一个入口。

fn main() -> std::process::ExitCode {
    mm_cli::main()
}
