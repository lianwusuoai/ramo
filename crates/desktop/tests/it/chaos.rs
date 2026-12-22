//! 窗口乱用测试：随机点菜单、按键、点击、拖动、打字、换语言、改窗口大小，任何顺序都不许崩。
//!
//! 有些菜单会找系统帮忙（查更新、设默认程序、连接 Agent），所以真正的测试在子进程里跑：
//! 用户目录换成临时目录，`PATH` 清空，碰不到这台电脑的设置，也连不上网。

use super::*;
use mm_desktop::MenuItem;
use std::process::Command;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[test]
fn random_use_of_the_window_never_crashes() {
    let home = std::env::temp_dir().join(format!("ramo-chaos-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["chaos::inside", "--exact", "--ignored", "--nocapture"])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", &home)
        .env("PATH", "")
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_STATE_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    std::fs::remove_dir_all(&home).ok();
    let log = String::from_utf8_lossy(&output.stderr);
    let tail: Vec<&str> = log.lines().rev().take(60).collect();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        tail.into_iter().rev().collect::<Vec<_>>().join("\n")
    );
    if std::env::var_os("RAMO_CHAOS_STEPS").is_some() {
        println!("{}", String::from_utf8_lossy(&output.stdout));
    }
}

const LANGUAGES: [&str; 15] = [
    "zh-CN", "zh-TW", "en", "ja", "ko", "de", "fr", "es", "pt", "ru", "it", "nl", "th", "vi", "id",
];
const TEXTS: [&str; 10] = [
    "a",
    "测试",
    "👨‍👩‍👧",
    "é\u{301}",
    "\u{202e}反",
    "=1/0",
    "-5",
    "99999999999999999999",
    "2027-02-30",
    " ",
];
const KEYS: [Key; 24] = [
    Key::Enter,
    Key::Tab,
    Key::Escape,
    Key::Delete,
    Key::Backspace,
    Key::Space,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Home,
    Key::End,
    Key::PageUp,
    Key::PageDown,
    Key::F1,
    Key::F2,
    Key::F3,
    Key::F5,
    Key::F6,
    Key::Slash,
    Key::Num0,
    Key::A,
    Key::Z,
    Key::Period,
];

fn actions(items: &[MenuItem], out: &mut Vec<Action>) {
    for item in items {
        match item {
            MenuItem::Entry(entry) => out.push(entry.action.clone()),
            MenuItem::Submenu(_, nested) => actions(nested, out),
            MenuItem::Separator => {}
        }
    }
}

#[test]
#[ignore = "由 random_use_of_the_window_never_crashes 在隔离的子进程里跑"]
fn inside() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let steps = number("RAMO_CHAOS_STEPS", 400);
    let seed = number("RAMO_CHAOS_SEED", 1);
    let mut rng = Rng(seed);
    let samples: Vec<PathBuf> = {
        let real = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/real");
        let mut all: Vec<_> = std::fs::read_dir(real)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "xmind"))
            .collect();
        all.sort();
        all
    };
    let new_app = |rng: &mut Rng, round: usize| {
        let session = match rng.below(3) {
            0 => Session::blank_seeded(seed),
            _ => {
                // 打开副本，乱点时会存盘。
                let from = rng.pick(&samples);
                let copy = home.join(format!("{round}.xmind"));
                std::fs::copy(from, &copy).unwrap();
                Session::open(&copy).unwrap()
            }
        };
        App::new(
            session,
            Box::new(FakeDialogs {
                open: (rng.below(2) == 0).then(|| rng.pick(&samples).clone()),
                save: (rng.below(2) == 0).then(|| home.join(format!("save-{round}"))),
            }),
        )
    };
    let mut done = std::collections::BTreeSet::new();
    let mut known = std::collections::BTreeSet::new();
    let mut slow: Vec<(u128, String)> = Vec::new();
    let mut busy = std::collections::BTreeMap::new();
    let mut round = 0;
    // 这台电脑缺字体不算毛病，真正运行时画成方框。
    let start = |app: App| {
        let h = harness_with(app);
        h.ctx
            .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        h
    };
    let mut h = start(new_app(&mut rng, round));
    for step in 0..steps {
        if step % 120 == 119 {
            round += 1;
            h = start(new_app(&mut rng, round));
        }
        let size = h.ctx.content_rect().size();
        let at = |rng: &mut Rng| {
            Pos2::new(
                rng.below(size.x as usize) as f32,
                rng.below(size.y as usize) as f32,
            )
        };
        let what;
        match rng.below(20) {
            0..=8 => {
                let mut all = Vec::new();
                for menu in h.state().menus() {
                    actions(&menu.items, &mut all);
                }
                known.extend(all.iter().map(|a| format!("{a:?}")));
                let action = rng.pick(&all).clone();
                what = format!("菜单 {action:?}");
                eprintln!("{step} {what}");
                done.insert(format!("{action:?}"));
                h.state_mut().perform(action);
            }
            9..=10 => {
                let ids: Vec<String> = doc(&h)
                    .sheets()
                    .iter()
                    .flat_map(|s| doc(&h).walk(s.root))
                    .map(|k| doc(&h).topic(k).unwrap().id.clone())
                    .collect();
                // 还没输密码的加密文件里没有主题。
                let Some(id) = ids.get(rng.below(ids.len())).cloned() else {
                    continue;
                };
                what = format!("选中 {id}");
                eprintln!("{step} {what}");
                h.state_mut().select(Some(&id));
            }
            11..=13 => {
                let p = at(&mut rng);
                let button = *rng.pick(&[
                    PointerButton::Primary,
                    PointerButton::Primary,
                    PointerButton::Primary,
                    PointerButton::Secondary,
                ]);
                let to = if rng.below(4) == 0 { at(&mut rng) } else { p };
                let times = 1 + rng.below(2);
                what = format!("{button:?} {p:?} → {to:?} ×{times}");
                eprintln!("{step} {what}");
                for _ in 0..times {
                    for (pos, pressed) in [(p, true), (to, false)] {
                        h.hover_at(pos);
                        h.event(egui::Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        });
                        h.step();
                    }
                }
            }
            14..=15 => {
                let key = *rng.pick(&KEYS);
                let modifiers = *rng.pick(&[
                    Modifiers::NONE,
                    Modifiers::NONE,
                    Modifiers::SHIFT,
                    Modifiers::COMMAND,
                    Modifiers::ALT,
                ]);
                what = format!("按键 {modifiers:?} {key:?}");
                eprintln!("{step} {what}");
                h.key_press_modifiers(modifiers, key);
            }
            16..=17 => {
                let text = *rng.pick(&TEXTS);
                what = format!("打字 {text:?}");
                eprintln!("{step} {what}");
                h.event(egui::Event::Text(text.into()));
            }
            18 => {
                let code = *rng.pick(&LANGUAGES);
                what = format!("语言 {code}");
                eprintln!("{step} {what}");
                let args = serde_json::json!({ "language": code });
                h.state_mut()
                    .run_for_agent("pref.language", &serde_json::from_value(args).unwrap())
                    .ok();
            }
            _ => {
                let size = egui::vec2(
                    320.0 + rng.below(1400) as f32,
                    240.0 + rng.below(900) as f32,
                );
                what = format!("窗口 {size:?}");
                eprintln!("{step} {what}");
                h.set_size(size);
            }
        }
        for _ in 0..3 {
            let start = std::time::Instant::now();
            h.step();
            slow.push((start.elapsed().as_millis(), what.clone()));
        }
        // 停手之后画面要能静下来，不能一直空转耗电。
        if step % 10 == 9 && h.try_run().is_err() {
            *busy.entry(what.clone()).or_insert(0) += 1;
        }
    }
    slow.sort_by(|a, b| b.cmp(a));
    slow.dedup_by(|a, b| a.1 == b.1);
    println!("菜单动作用过 {}/{}", done.len(), known.len());
    println!("没用过 {:?}", known.difference(&done).collect::<Vec<_>>());
    println!("最慢 {:?}", &slow[..slow.len().min(8)]);
    println!("静不下来 {busy:?}");
}
