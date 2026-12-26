//! 生长回放录成视频和动图。

use crate::*;

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mm-growth-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn small_map() -> (Session, String, String) {
    let mut s = Session::blank_seeded(9);
    let r = root(&mut s, 0);
    let a = add(&mut s, &r, "甲");
    add(&mut s, &a, "一");
    add(&mut s, &r, "乙");
    (s, r, a)
}

#[test]
fn growth_exports_a_playable_file_without_touching_the_map() {
    let dir = folder("files");
    let (mut s, _, a) = small_map();
    let before = s.doc().revision();
    let gif = dir.join("长.gif");
    let done = ok(
        &mut s,
        "export.growth",
        json!({"path": gif, "seconds": 2, "fps": 5, "aspect": "9:16"}),
    );
    assert_eq!(done["topics"], 4);
    assert_eq!(done["frames"], 11);
    let bytes = std::fs::read(&gif).unwrap();
    assert!(bytes.starts_with(b"GIF89a"));
    assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), 540);
    assert_eq!(u16::from_le_bytes([bytes[8], bytes[9]]), 960);

    let mp4 = dir.join("长.mp4");
    let done = ok(
        &mut s,
        "export.growth",
        json!({"path": mp4, "topic": a, "seconds": 2, "fps": 5}),
    );
    assert_eq!(done["topics"], 2, "只录这一支");
    let bytes = std::fs::read(&mp4).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
    assert!(bytes.windows(4).any(|w| w == b"moov"));
    assert_eq!(s.doc().revision(), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn growth_refuses_bad_requests_before_drawing_and_stops_when_told() {
    let dir = folder("refuse");
    let (mut s, _, _) = small_map();
    let path = dir.join("已有.mp4");
    std::fs::write(&path, b"old").unwrap();
    for bad in [
        json!({"path": path}),
        json!({"path": dir.join("a.avi")}),
        json!({"path": dir.join("a.mp4"), "aspect": "2:1"}),
        json!({"path": dir.join("a.mp4"), "seconds": 0}),
    ] {
        assert!(run(&mut s, "export.growth", bad).is_err());
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"old");

    let stopped = dir.join("停.gif");
    let job = s
        .growth_job(json!({"path": stopped}).as_object().unwrap())
        .unwrap();
    assert!(job.run(&|_, _| false).unwrap().is_none());
    assert!(!stopped.exists());
    std::fs::remove_dir_all(dir).unwrap();
}
