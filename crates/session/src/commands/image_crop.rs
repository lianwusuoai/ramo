//! `image.crop`：裁剪主题图片，随时能改、能恢复原图。
//!
//! 裁好的部分存成新的包内图片，Xmind 打开看到的也是裁过的样子。原图留在文件包里，
//! 由主题扩展 `ramo.imageCrop` 记着：
//! `{src: 原图, result: 裁好的图, left, top, right, bottom}`，四个数是从各边裁掉的比例。
//! 图片后来被换掉时 `result` 对不上，这条记录就不再起作用。

use super::fields::{
    Owner, extension, object_field, set_extension, set_extension_with_refs, set_field,
};
use super::{Args, display_image_bytes, flag, id_of, required_topic};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Value, json};

const CROP: &str = "ramo.imageCrop";
const SIDES: [&str; 4] = ["left", "top", "right", "bottom"];

/// 主题图片的原图和现在的裁剪比例（左、上、右、下）。
#[derive(Clone, Debug, PartialEq)]
pub struct ImageCrop {
    pub entry: String,
    pub cut: [f64; 4],
}

impl ImageCrop {
    fn kept(&self) -> (f64, f64) {
        let [l, t, r, b] = self.cut;
        (1.0 - l - r, 1.0 - t - b)
    }
}

/// 主题图片的裁剪状态。没裁过时原图就是现在的图，比例全为 0；没有包内图片时为 `None`。
pub fn image_crop(session: &Session, key: TopicKey) -> Option<ImageCrop> {
    let entry = super::topic_image_entry(session.doc().topic(key)?)?.to_owned();
    let saved = || {
        let (_, content) = extension(session, Owner::Topic(key), CROP).ok()??;
        let result = content.get("result")?.as_str()?.strip_prefix("xap:")?;
        let source = content.get("src")?.as_str()?.strip_prefix("xap:")?;
        let mut cut = [0.0; 4];
        for (slot, side) in cut.iter_mut().zip(SIDES) {
            *slot = content.get(side)?.as_f64()?;
        }
        (result == entry && valid(cut)).then(|| ImageCrop {
            entry: source.to_owned(),
            cut,
        })
    };
    Some(saved().unwrap_or(ImageCrop {
        entry: entry.clone(),
        cut: [0.0; 4],
    }))
}

/// 横竖各自至少留下百分之一。
fn valid(cut: [f64; 4]) -> bool {
    let [l, t, r, b] = cut;
    cut.iter().all(|v| (0.0..1.0).contains(v)) && l + r <= 0.99 && t + b <= 0.99
}

pub(super) fn crop(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let now = image_crop(session, key)
        .ok_or_else(|| CommandError::BadArgs("主题没有存在文件里的图片，不能裁剪".into()))?;
    let mut image = object_field(session, owner, "image")?
        .ok_or_else(|| CommandError::BadArgs("主题无图片资源".into()))?;
    let mut cut = now.cut;
    if flag(args, "reset") == Some(true) {
        cut = [0.0; 4];
    } else {
        for (slot, side) in cut.iter_mut().zip(SIDES) {
            if let Some(value) = args.get(side).and_then(Value::as_f64) {
                *slot = value;
            }
        }
        if !valid(cut) {
            return Err(CommandError::BadArgs(
                "left、top、right、bottom 是从各边裁掉的比例，都在 0 到 1 之间，横竖各至少留下 1%"
                    .into(),
            ));
        }
    }
    if cut == now.cut {
        return Ok(json!({"topic": id_of(session, key), "changed": false, "crop": cut}));
    }
    let next = ImageCrop {
        entry: now.entry.clone(),
        cut,
    };
    let original = format!("xap:{}", now.entry);
    let source = session
        .package()
        .entry_bytes(&now.entry)?
        .ok_or_else(|| CommandError::BadArgs("包内找不到图片资源".into()))?;
    let natural = mm_export::image_natural_size(&source);
    let whole = cut == [0.0; 4];
    let uri = if whole {
        original.clone()
    } else {
        let pixels = display_image_bytes(&now.entry, source)?;
        let made = mm_export::crop_image(&pixels, cut).map_err(CommandError::BadArgs)?;
        let stem = now.entry.rsplit('/').next().unwrap_or("image");
        let stem = stem.rsplit_once('.').map_or(stem, |(name, _)| name);
        let name = format!("{stem}.{}", made.ext);
        session.stage_resource(made.bytes, Some(&name)).1
    };
    // 画面上的缩放比例不变，只少掉裁去的部分。
    let (was, will) = (now.kept(), next.kept());
    for (side, old, new, full) in [
        ("width", was.0, will.0, natural.map(|s| f64::from(s.0))),
        ("height", was.1, will.1, natural.map(|s| f64::from(s.1))),
    ] {
        let shown = image.get(side).and_then(Value::as_f64);
        if let Some(size) = shown.map(|v| v / old).or(full) {
            image.insert(side.into(), json!((size * new).round().max(1.0)));
        }
    }
    image.insert("src".into(), json!(uri));
    set_field(session, owner, "image", Some(Value::Object(image)))?;
    if whole {
        set_extension(session, owner, CROP, None)?;
    } else {
        let [left, top, right, bottom] = cut;
        let content = json!({
            "src": original, "result": uri,
            "left": left, "top": top, "right": right, "bottom": bottom,
        });
        set_extension_with_refs(session, owner, CROP, content, vec![original])?;
    }
    Ok(json!({"topic": id_of(session, key), "changed": true, "src": uri, "crop": cut}))
}
