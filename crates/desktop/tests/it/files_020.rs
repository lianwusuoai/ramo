//! 0.20 文件类的窗口行为：修复、恢复标签页、保存全部等。
use super::*;

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ramo-files020-{}-{name}", std::process::id()))
}

/// 存一份导图再截掉末尾，相当于没下载完。
fn cut_file(name: &str) -> PathBuf {
    let path = temp_path(name);
    let mut h = harness_with(App::new(
        Session::blank_seeded(7),
        Box::new(FakeDialogs {
            open: None,
            save: Some(path.clone()),
        }),
    ));
    build_small_tree(&mut h);
    h.state_mut().perform(Action::Save);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() - 40]).unwrap();
    path
}

#[test]
fn a_damaged_file_offers_to_recover_its_content() {
    let path = cut_file("damaged.xmind");
    let before = std::fs::read(&path).unwrap();
    let mut h = harness();
    h.state_mut().perform(Action::OpenPath(path.clone()));
    h.run();
    h.get_by_label("修复打开（试用）").click();
    h.run();
    assert!(h.query_by_label("修复打开（试用）").is_none());
    let session = h.state().session();
    assert_eq!(session.access(), &mm_session::Access::Editable);
    assert!(titles(&h).len() > 1, "{:?}", titles(&h));
    assert!(session.is_dirty() && session.path().is_none());
    assert_eq!(std::fs::read(&path).unwrap(), before, "原文件不动");

    // 文件根本不在时，修复没有意义，不要问。
    let mut h = harness();
    h.state_mut()
        .perform(Action::OpenPath(temp_path("not-there.xmind")));
    h.run();
    assert!(h.query_by_label("修复打开（试用）").is_none());
}
