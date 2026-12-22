//! 拼写检查，用系统自带的词典：macOS 的 NSSpellChecker、Windows 的 ISpellChecker，
//! Linux 上调用装好的 hunspell 或 aspell。都没有时返回 `None`，由界面如实说明。
//!
//! macOS 和 Windows 部分未经真机确认。

/// 每个词拼得对不对。这台电脑没有可用的词典时返回 `None`。
pub fn check(words: &[&str]) -> Option<Vec<bool>> {
    if words.is_empty() {
        return Some(Vec::new());
    }
    system::check(words)
}

/// 给一个拼错的词提几条建议。
pub fn suggest(word: &str) -> Vec<String> {
    let mut out = system::suggest(word);
    out.truncate(6);
    out
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, NSObject};
    use objc2::{MainThreadMarker, msg_send};
    use objc2_foundation::{NSArray, NSRange, NSString};

    fn checker() -> Option<Retained<NSObject>> {
        MainThreadMarker::new()?;
        let class = AnyClass::get(c"NSSpellChecker")?;
        // SAFETY: 已确认在主线程，sharedSpellChecker 无参数，返回系统持有的单例或 nil。
        unsafe { msg_send![class, sharedSpellChecker] }
    }

    pub fn check(words: &[&str]) -> Option<Vec<bool>> {
        let checker = checker()?;
        Some(
            words
                .iter()
                .map(|word| {
                    let text = NSString::from_str(word);
                    // SAFETY: 参数和返回类型与 `- (NSRange)checkSpellingOfString:(NSString *)
                    // startingAt:(NSInteger)` 一致，checker 和 text 在调用期间都存活。
                    let bad: NSRange = unsafe {
                        msg_send![&*checker, checkSpellingOfString: &*text, startingAt: 0isize]
                    };
                    bad.length == 0
                })
                .collect(),
        )
    }

    pub fn suggest(word: &str) -> Vec<String> {
        let Some(checker) = checker() else {
            return Vec::new();
        };
        let text = NSString::from_str(word);
        let range = NSRange::new(0, text.length());
        // SAFETY: 签名与 `guessesForWordRange:inString:language:inSpellDocumentWithTag:` 一致，
        // range 覆盖整个 text；language 允许为 nil；返回字符串数组或 nil。
        let found: Option<Retained<NSArray<NSString>>> = unsafe {
            msg_send![
                &*checker,
                guessesForWordRange: range,
                inString: &*text,
                language: None::<&NSString>,
                inSpellDocumentWithTag: 0isize
            ]
        };
        found
            .map(|list| list.iter().map(|s| s.to_string()).collect())
            .unwrap_or_default()
    }
}

#[cfg(target_os = "windows")]
mod system {
    use windows::Win32::Globalization::{
        GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree,
    };
    use windows::core::{HSTRING, PWSTR};

    /// 系统语言和英语的检查器，有哪个用哪个：中文系统上写的外文多半是英文。
    fn checkers() -> Vec<ISpellChecker> {
        // SAFETY: 参数合法；窗口库多半已经初始化过，重复初始化只返回状态码，忽略即可。
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // SAFETY: CLSID 和接口都来自系统头文件，失败时返回错误。
        let made = unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) };
        let Ok(factory): windows::core::Result<ISpellCheckerFactory> = made else {
            return Vec::new();
        };
        let mut name = [0u16; 85];
        // SAFETY: name 是 LOCALE_NAME_MAX_LENGTH 大小的可写缓冲区。
        let len = unsafe { GetUserDefaultLocaleName(&mut name) };
        let own = usize::try_from(len - 1)
            .ok()
            .and_then(|n| name.get(..n))
            .map(String::from_utf16_lossy);
        let mut tags: Vec<String> = own.into_iter().chain(["en-US".to_owned()]).collect();
        tags.dedup();
        tags.iter()
            .map(|tag| HSTRING::from(tag.as_str()))
            .filter_map(|tag| {
                // SAFETY: factory 有效，tag 是以零结尾的宽字符串。
                let supported = unsafe { factory.IsSupported(&tag) };
                if !supported.is_ok_and(|b| b.as_bool()) {
                    return None;
                }
                // SAFETY: 同上。
                unsafe { factory.CreateSpellChecker(&tag) }.ok()
            })
            .collect()
    }

    fn right(checker: &ISpellChecker, word: &HSTRING) -> bool {
        // SAFETY: checker 有效，word 以零结尾。
        let Ok(errors) = (unsafe { checker.Check(word) }) else {
            return true;
        };
        let mut first = None;
        // SAFETY: first 是可写的输出位置，没有错误时保持为空。
        let _ = unsafe { errors.Next(&mut first) };
        first.is_none()
    }

    pub fn check(words: &[&str]) -> Option<Vec<bool>> {
        let checkers = checkers();
        if checkers.is_empty() {
            return None;
        }
        Some(
            words
                .iter()
                .map(|word| {
                    let word = HSTRING::from(*word);
                    checkers.iter().any(|c| right(c, &word))
                })
                .collect(),
        )
    }

    pub fn suggest(word: &str) -> Vec<String> {
        let word = HSTRING::from(word);
        let mut out = Vec::new();
        for checker in checkers() {
            // SAFETY: checker 有效，word 以零结尾。
            let Ok(list) = (unsafe { checker.Suggest(&word) }) else {
                continue;
            };
            for _ in 0..6 {
                let mut item = [PWSTR::null()];
                // SAFETY: item 是长度为 1 的可写数组，不需要取回个数。
                let _ = unsafe { list.Next(&mut item, None) };
                if item[0].is_null() {
                    break;
                }
                // SAFETY: 系统返回的非空指针指向以零结尾的字符串。
                if let Ok(text) = unsafe { item[0].to_string() }
                    && !out.contains(&text)
                {
                    out.push(text);
                }
                // SAFETY: 字符串由系统用 CoTaskMemAlloc 分配，按约定由调用方释放一次。
                unsafe { CoTaskMemFree(Some(item[0].as_ptr().cast())) };
            }
        }
        out
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    pub fn check(words: &[&str]) -> Option<Vec<bool>> {
        ask(words).map(|found| found.into_iter().map(|a| a.is_none()).collect())
    }

    pub fn suggest(word: &str) -> Vec<String> {
        ask(&[word])
            .and_then(|mut found| found.pop()?)
            .unwrap_or_default()
    }

    /// 每个词一行，`^` 开头免得被当成控制命令。拼错的给出建议，拼对的为 `None`。
    fn ask(words: &[&str]) -> Option<Vec<Option<Vec<String>>>> {
        // 词里只有字母和撇号，不含换行；多几行也只会让行数对不上而作废。
        let input: String = words.iter().map(|w| format!("^{w}\n")).collect();
        for program in ["hunspell", "aspell"] {
            let child = Command::new(program)
                .arg("-a")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            let Ok(mut child) = child else { continue };
            let Some(mut stdin) = child.stdin.take() else {
                continue;
            };
            let input = input.clone();
            // 另开线程写，免得两边的管道都满了互相等。
            let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
            let output = child.wait_with_output();
            let _ = writer.join();
            if let Ok(output) = output
                && output.status.success()
                && let Some(found) = parse(&String::from_utf8_lossy(&output.stdout), words.len())
            {
                return Some(found);
            }
        }
        None
    }

    /// 读 ispell 管道格式：每行输入得到若干结果行，以空行结束。
    fn parse(text: &str, count: usize) -> Option<Vec<Option<Vec<String>>>> {
        let mut lines = text.lines();
        if !lines.next()?.starts_with("@(#)") {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        let mut wrong: Option<Vec<String>> = None;
        for line in lines {
            if line.is_empty() {
                out.push(wrong.take());
            } else if line.starts_with(['&', '?']) {
                let list = line.split_once(": ").map_or("", |(_, list)| list);
                wrong = Some(list.split(", ").map(str::to_owned).collect());
            } else if line.starts_with('#') {
                wrong = Some(Vec::new());
            }
        }
        (out.len() == count).then_some(out)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn ispell_answers_line_up_with_the_words() {
            let text = "@(#) International Ispell Version 3.2.06\n*\n\n\
                        & teh 3 1: the, tea, ten\n\n+ RUN\n\n# qzxv 1\n\n";
            let found = super::parse(text, 4).unwrap();
            assert_eq!(found[0], None);
            assert_eq!(found[1].as_deref().unwrap(), ["the", "tea", "ten"]);
            assert_eq!(found[2], None);
            assert_eq!(found[3].as_deref().unwrap(), [""; 0]);
            assert!(super::parse(text, 3).is_none(), "对不上就不用");
        }
    }
}
