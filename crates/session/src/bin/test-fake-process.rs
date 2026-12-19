//! 跨平台的替身进程，只给 mm-session 的集成测试用（经 `CARGO_BIN_EXE_test-fake-process`）。
//!
//! 测试原先用 `/bin/sh -c …`、`/usr/bin/true` 和 shell 脚本冒充本地 AI 程序、系统打开器和
//! `mm` 可执行文件，在 Windows 上一律跑不起来。改用这个程序后，Mac、Windows、Linux 走同一条
//! 真实的进程管线（启动、写标准输入、读标准输出、超时终止）。
//!
//! 用法：
//! - `emit <文本>`：读完标准输入，原样输出文本；
//! - `emit-file <路径>`：读完标准输入，输出文件内容（测试可以中途改文件，换一种回答）；
//! - `sleep <毫秒>`：睡这么久再退出（测超时）；
//! - 文件名以 `mm` 开头时（测试把本程序复制成假的 `mm`）：输出一段带 mm 标识的帮助文字；
//! - 其他参数（例如被当作打开器时收到的文件路径）：什么也不做，成功退出。

use std::io::{Read, Write};
use std::process::ExitCode;

fn drain_stdin() {
    let mut sink = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut sink);
}

fn emit(bytes: &[u8]) -> ExitCode {
    let mut out = std::io::stdout();
    if out.write_all(bytes).and_then(|()| out.flush()).is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let stem = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    if stem.starts_with("mm") {
        return emit("mm：无界面的导图工具\n用法：mm commands\n".as_bytes());
    }
    match (args.get(1).map(String::as_str), args.get(2)) {
        (Some("emit"), Some(text)) => {
            drain_stdin();
            emit(text.as_bytes())
        }
        (Some("emit-file"), Some(path)) => {
            drain_stdin();
            match std::fs::read(path) {
                Ok(bytes) => emit(&bytes),
                Err(_) => ExitCode::FAILURE,
            }
        }
        (Some("sleep"), Some(ms)) => {
            let ms = ms.parse::<u64>().unwrap_or(0);
            std::thread::sleep(std::time::Duration::from_millis(ms));
            ExitCode::SUCCESS
        }
        _ => ExitCode::SUCCESS,
    }
}
