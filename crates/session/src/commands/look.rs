//! 记住用过的风格，新建导图时按设置套上：指定的默认风格、上次的风格、默认中文字体。

use super::fields::{Owner, set_field, set_style};
use super::{palette, skeletons, theme_ext};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Map, Value, json};

/// `theme.defaultForNew` 的设置：`{enabled, skeleton, colorTheme}`。
pub(super) const DEFAULT_FOR_NEW: &str = "defaultThemeForNew";
/// 最近一次用的骨架、配色或自定义风格。
const LAST_LOOK: &str = "lastLook";
pub(super) const LAST_THEME: &str = "lastTheme";
const CJK_FONT: &str = "cjkFont";

/// 记住用过的风格。记不下来不影响换风格本身。
pub(super) fn remember(session: &mut Session, key: &str, id: &str) {
    let mut last = session
        .preference(LAST_LOOK)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if last.get(key).and_then(Value::as_str) == Some(id) {
        return;
    }
    // 自定义风格是一整套，盖过之前的骨架和配色。
    if key == "customTheme" {
        last.clear();
    }
    last.insert(key.into(), json!(id));
    let _ = session.set_preference(LAST_LOOK, Value::Object(last));
}

impl Session {
    /// 按设置给刚新建的空白导图穿上风格和字体。不进撤销历史，也不算修改过。
    pub(crate) fn dress_new(&mut self) {
        let on = |v: Option<&Value>| v.and_then(Value::as_bool) == Some(true);
        let look = if on(self.preference(LAST_THEME)) {
            self.preference(LAST_LOOK).and_then(Value::as_object)
        } else {
            self.preference(DEFAULT_FOR_NEW)
                .and_then(Value::as_object)
                .filter(|cfg| on(cfg.get("enabled")))
        }
        .cloned();
        let font = self.preference(CJK_FONT).and_then(Value::as_str);
        let font = font.map(str::to_string);
        let mark = self.preference(super::map_format::NEW_WATERMARK);
        let mark = mark.filter(|m| m.is_object()).cloned();
        if look.is_none() && font.is_none() && mark.is_none() {
            return;
        }
        let before = self.txn.replace(Default::default());
        // 设置里记的配色可能已经删掉：能套多少算多少，不耽误新建。
        let _ = wear(self, &look.unwrap_or_default(), font);
        if let Some(mark) = mark {
            let _ = super::map_format::stamp_new(self, mark);
        }
        self.txn = before;
    }

    /// 还没动过的空白导图。
    pub(crate) fn is_untouched_blank(&self) -> bool {
        let doc = self.doc();
        let [sheet] = doc.sheets() else {
            return false;
        };
        let root = doc.topic(sheet.root);
        self.path().is_none()
            && !self.is_dirty()
            && !self.can_undo()
            && sheet.extra == crate::sheet_extra()
            && root.is_some_and(|t| t.children().is_empty() && t.extra == crate::root_topic_extra())
    }
}

fn wear(
    session: &mut Session,
    look: &Map<String, Value>,
    font: Option<String>,
) -> Result<(), CommandError> {
    let name = |key: &str| look.get(key).and_then(Value::as_str).unwrap_or_default();
    let owner = Owner::Sheet(0);
    if let Some(font) = font {
        set_style(session, owner, "cjk-font-family", Some(font))?;
    }
    if let Some(theme) = theme_ext::saved_theme(session, name("customTheme")) {
        set_field(session, owner, "theme", Some(theme))?;
    }
    if let Some(skeleton) = skeletons::find(name("skeleton")) {
        put_on(session, 0, skeleton)?;
    }
    if let Some(colors) = theme_ext::colors_of(session, name("colorTheme")) {
        palette::recolor(session, 0, Some(name("colorTheme")), &colors)?;
    }
    Ok(())
}

/// 换骨架：中心主题的结构加画布风格里的形状和线形。
pub(super) fn put_on(
    session: &mut Session,
    index: usize,
    skeleton: &skeletons::Skeleton,
) -> Result<(), CommandError> {
    let sheet = session.doc().sheets().get(index);
    let root = sheet
        .map(|s| s.root)
        .ok_or(mm_model::ModelError::NoSuchSheet)?;
    session.apply(Op::SetStructure {
        topic: root,
        structure: Some(skeleton.structure_id()),
    })?;
    let owner = Owner::Sheet(index);
    let mut theme = palette::load_theme(session, owner)?;
    skeleton.dress(&mut theme)?;
    set_field(session, owner, "theme", Some(theme))?;
    Ok(())
}
