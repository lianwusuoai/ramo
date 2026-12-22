//! 用麦克风录一段音，存成文件。macOS 用 AVAudioRecorder，Windows 用系统的 MCI，
//! Linux 调用装好的 arecord、parecord 或 pw-record。
//!
//! macOS 和 Windows 部分未经真机确认。

use std::io;
use std::path::Path;

/// 录出来的文件扩展名。
pub const EXTENSION: &str = if cfg!(target_os = "macos") {
    "m4a"
} else {
    "wav"
};

/// 正在录的音。丢掉它就停止，文件留在原处。
pub struct Recorder(system::Recorder);

impl Recorder {
    /// 开始往 `path` 录。要在主线程上调用。
    pub fn start(path: &Path) -> io::Result<Self> {
        system::Recorder::start(path).map(Self)
    }

    /// 停下并把文件写完整。
    pub fn stop(mut self) -> io::Result<()> {
        self.0.stop()
    }
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, NSObject};
    use objc2::{MainThreadMarker, msg_send};
    use objc2_foundation::{NSBundle, NSDictionary, NSNumber, NSString, NSURL};
    use std::io;
    use std::path::Path;

    // 只为把框架链接进来，类按名字查找。
    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}

    /// kAudioFormatMPEG4AAC，四字代码 `aac `。
    const AAC: u32 = u32::from_be_bytes(*b"aac ");
    /// AVAuthorizationStatus：受限、已拒绝。
    const RESTRICTED: isize = 1;
    const DENIED: isize = 2;

    pub struct Recorder {
        inner: Retained<NSObject>,
        done: bool,
    }

    fn fail(why: &str) -> io::Error {
        io::Error::other(why.to_owned())
    }

    impl Recorder {
        pub fn start(path: &Path) -> io::Result<Self> {
            MainThreadMarker::new().ok_or_else(|| fail("录音要从窗口里开始"))?;
            // 没有写明用途的程序一碰麦克风就会被系统结束，所以先看有没有写。
            let key = NSString::from_str("NSMicrophoneUsageDescription");
            if NSBundle::mainBundle()
                .objectForInfoDictionaryKey(&key)
                .is_none()
            {
                return Err(fail("只有安装好的应用才能用麦克风"));
            }
            let device = AnyClass::get(c"AVCaptureDevice").ok_or_else(|| fail("系统不支持录音"))?;
            let sound = NSString::from_str("soun");
            // SAFETY: 签名与 `+ authorizationStatusForMediaType:(NSString *)` 一致，返回 NSInteger；
            // "soun" 就是 AVMediaTypeAudio 的值。
            let status: isize =
                unsafe { msg_send![device, authorizationStatusForMediaType: &*sound] };
            if status == RESTRICTED || status == DENIED {
                return Err(fail("没有麦克风权限，请在系统设置的「隐私与安全性」里打开"));
            }
            let class = AnyClass::get(c"AVAudioRecorder").ok_or_else(|| fail("系统不支持录音"))?;
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            // 这三个键的字符串值与常量同名。
            let keys = [
                NSString::from_str("AVFormatIDKey"),
                NSString::from_str("AVSampleRateKey"),
                NSString::from_str("AVNumberOfChannelsKey"),
            ];
            let values = [
                NSNumber::new_u32(AAC),
                NSNumber::new_f64(44_100.0),
                NSNumber::new_u32(1),
            ];
            let settings =
                NSDictionary::from_retained_objects(&[&*keys[0], &*keys[1], &*keys[2]], &values);
            // SAFETY: AVAudioRecorder 是 NSObject 的子类，alloc 后马上初始化。
            let raw: Allocated<NSObject> = unsafe { msg_send![class, alloc] };
            // SAFETY: 签名与 `initWithURL:settings:error:` 一致，error 允许为空指针，失败返回 nil。
            let inner: Option<Retained<NSObject>> = unsafe {
                msg_send![raw, initWithURL: &*url, settings: &*settings,
                          error: std::ptr::null_mut::<*mut AnyObject>()]
            };
            let inner = inner.ok_or_else(|| fail("麦克风打不开"))?;
            // SAFETY: inner 有效，`- (BOOL)record` 无参数。
            let started: bool = unsafe { msg_send![&*inner, record] };
            if !started {
                return Err(fail("麦克风打不开"));
            }
            Ok(Self { inner, done: false })
        }

        pub fn stop(&mut self) -> io::Result<()> {
            if !std::mem::replace(&mut self.done, true) {
                // SAFETY: inner 有效，`- (void)stop` 无参数，会把文件写完整。
                let () = unsafe { msg_send![&*self.inner, stop] };
            }
            Ok(())
        }
    }

    impl Drop for Recorder {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use std::io;
    use std::path::{Path, PathBuf};
    use windows::Win32::Media::Multimedia::{mciGetErrorStringW, mciSendStringW};
    use windows::core::HSTRING;

    pub struct Recorder {
        path: PathBuf,
        done: bool,
    }

    fn mci(command: &str) -> io::Result<()> {
        let command = HSTRING::from(command);
        // SAFETY: command 以零结尾；不要返回文字，也不要通知窗口。
        let code = unsafe { mciSendStringW(&command, None, None) };
        if code == 0 {
            return Ok(());
        }
        let mut text = [0u16; 128];
        // SAFETY: text 是可写缓冲区，长度由切片带过去。
        let known = unsafe { mciGetErrorStringW(code, &mut text) }.as_bool();
        let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
        Err(io::Error::other(if known {
            String::from_utf16_lossy(&text[..end])
        } else {
            "麦克风打不开".to_owned()
        }))
    }

    impl Recorder {
        pub fn start(path: &Path) -> io::Result<Self> {
            let _ = mci("close ramorec");
            mci("open new type waveaudio alias ramorec")?;
            let begin = || {
                mci("set ramorec time format ms bitspersample 16 channels 1 \
                     samplespersec 22050 bytespersec 44100 alignment 2")?;
                mci("record ramorec")
            };
            if let Err(e) = begin() {
                let _ = mci("close ramorec");
                return Err(e);
            }
            Ok(Self {
                path: path.to_path_buf(),
                done: false,
            })
        }

        pub fn stop(&mut self) -> io::Result<()> {
            if std::mem::replace(&mut self.done, true) {
                return Ok(());
            }
            let saved = mci("stop ramorec")
                .and_then(|()| mci(&format!("save ramorec \"{}\"", self.path.display())));
            let _ = mci("close ramorec");
            saved
        }
    }

    impl Drop for Recorder {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    use std::io;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    pub struct Recorder {
        child: Child,
        done: bool,
    }

    impl Recorder {
        pub fn start(path: &Path) -> io::Result<Self> {
            let programs: [(&str, &[&str]); 3] = [
                (
                    "arecord",
                    &["-q", "-t", "wav", "-f", "S16_LE", "-r", "22050", "-c", "1"],
                ),
                (
                    "parecord",
                    &["--file-format=wav", "--rate=22050", "--channels=1"],
                ),
                ("pw-record", &["--rate=22050", "--channels=1"]),
            ];
            for (program, args) in programs {
                let child = Command::new(program)
                    .args(args)
                    .arg(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                let Ok(mut child) = child else { continue };
                // 没有麦克风时这些程序会马上退出。
                std::thread::sleep(std::time::Duration::from_millis(150));
                if child.try_wait()?.is_none() {
                    return Ok(Self { child, done: false });
                }
            }
            Err(io::Error::other(
                "麦克风打不开：需要装好 arecord、parecord 或 pw-record，并接上麦克风",
            ))
        }

        pub fn stop(&mut self) -> io::Result<()> {
            if std::mem::replace(&mut self.done, true) {
                return Ok(());
            }
            // 让它自己收尾，直接杀掉文件头会不完整。
            let asked = Command::new("kill")
                .arg("-INT")
                .arg(self.child.id().to_string())
                .status();
            if !asked.is_ok_and(|s| s.success()) {
                self.child.kill()?;
            }
            self.child.wait().map(|_| ())
        }
    }

    impl Drop for Recorder {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }
}
