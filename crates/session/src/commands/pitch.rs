use super::{
    Args, CommandError, Session, Slot, Value, flag, json, pdf, required_topic, sheet, text,
};
use std::collections::{BTreeMap, BTreeSet};

/// 演说模式的视图选项，独立于文档和撤销栈。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PitchOptions {
    pub theme: &'static str,
    pub aspect_ratio: &'static str,
    pub delivery: &'static str,
    pub default_image_position: &'static str,
    pub image_positions: BTreeMap<String, &'static str>,
    pub default_list_slide: &'static str,
    pub list_slides: BTreeMap<String, &'static str>,
    pub default_layout: &'static str,
    pub layouts: BTreeMap<String, &'static str>,
    pub hidden_topics: BTreeSet<String>,
    pub summary_slide: bool,
    pub branding: bool,
    pub branding_text: Option<String>,
    /// 已经从偏好里取回过上次的设置。
    restored: bool,
}

impl Default for PitchOptions {
    fn default() -> Self {
        Self {
            theme: "auto",
            aspect_ratio: "16:9",
            delivery: "allAtOnce",
            default_image_position: "auto",
            image_positions: BTreeMap::new(),
            default_list_slide: "bullet",
            list_slides: BTreeMap::new(),
            default_layout: "auto",
            layouts: BTreeMap::new(),
            hidden_topics: BTreeSet::new(),
            summary_slide: false,
            branding: true,
            branding_text: None,
            restored: false,
        }
    }
}

/// 单张幻灯片
pub struct Slide {
    pub id: String,
    pub title: String,
    pub depth: usize,
    pub parent: Option<usize>,
    /// 下级的标题，画成列表。
    pub items: Vec<String>,
    /// 图片在文件包里的条目名。
    pub image: Option<String>,
    pub layout: &'static str,
    pub list: &'static str,
    pub image_position: &'static str,
}

/// 演说模式状态
pub struct Pitch {
    pub slides: Vec<Slide>,
    pub index: usize,
    /// 当前页已经露出几条下级；一次全出时等于条数。
    pub revealed: usize,
    /// 依次放映的（页，露出几条）。
    steps: Vec<(usize, usize)>,
    step: usize,
    pub animation: bool,
    pub shortcuts: bool,
    pub full_screen: bool,
    pub sheet: usize,
}

impl Pitch {
    /// 返回当前演说状态
    pub(super) fn status(&self) -> Value {
        let slide = &self.slides[self.index];
        json!({
            "index": self.index,
            "total": self.slides.len(),
            "revealed": self.revealed,
            "items": slide.items.len(),
            "topic": slide.id,
            "title": slide.title,
            "fullScreen": self.full_screen,
            "sheetIndex": self.sheet,
        })
    }

    /// 前进或后退一步，到头就停。
    pub(super) fn go(&mut self, forward: bool) {
        let to = if forward {
            (self.step + 1).min(self.steps.len().saturating_sub(1))
        } else {
            self.step.saturating_sub(1)
        };
        self.stand(to);
    }

    /// 直接去某一页。
    pub(super) fn show(&mut self, slide: usize) {
        if let Some(to) = self.steps.iter().position(|(s, _)| *s == slide) {
            self.stand(to);
        }
    }

    fn stand(&mut self, step: usize) {
        if let Some((index, revealed)) = self.steps.get(step) {
            (self.step, self.index, self.revealed) = (step, *index, *revealed);
        }
    }

    /// 启动演说模式
    pub(super) fn start(
        s: &mut Session,
        args: &Args,
        full_screen: bool,
    ) -> Result<Value, CommandError> {
        let page: usize = sheet(s, args)?;

        // 专注模式或已在演说中时拒绝
        if s.view.zen.is_some() || s.view.pitch.is_some() {
            return Err(CommandError::BadArgs(
                "专注模式或演说模式已激活".to_string(),
            ));
        }

        s.restore_pitch();
        // 取根键（Copy 类型）
        let root_key = s.doc().sheets()[page].root;

        // 显式栈先序遍历，收集只读标题快照
        let mut slides: Vec<Slide> = Vec::new();
        // 每页的下级各自在第几页，没有单独成页的为 `None`。
        let mut pages: Vec<Vec<Option<usize>>> = Vec::new();
        let mut stack = vec![(root_key, 0, None, 0)];

        while let Some((key, depth, parent_idx, place)) = stack.pop() {
            let topic = match s.doc().topic(key) {
                Some(t) => t,
                None => return Err(CommandError::BadArgs("演说主题不可用".into())),
            };

            if depth > 0 && !matches!(topic.slot(), Slot::Attached) {
                continue;
            }
            if depth > 0 && s.view.pitch_options.hidden_topics.contains(&topic.id) {
                continue;
            }
            let options = &s.view.pitch_options;
            let pick = |own: &BTreeMap<String, &'static str>, all| {
                own.get(&topic.id).copied().unwrap_or(all)
            };
            let slide = Slide {
                id: topic.id.clone(),
                title: topic.title_str().to_string(),
                depth,
                parent: parent_idx,
                items: items(s, topic),
                image: topic
                    .extra
                    .get("image")
                    .and_then(|i| i.get("src")?.as_str()?.strip_prefix("xap:"))
                    .map(str::to_owned),
                layout: pick(&options.layouts, options.default_layout),
                list: pick(&options.list_slides, options.default_list_slide),
                image_position: pick(&options.image_positions, options.default_image_position),
            };
            let my_idx = slides.len();
            pages.push(vec![None; slide.items.len()]);
            slides.push(slide);
            if let Some(cell) = parent_idx
                .and_then(|p: usize| pages.get_mut(p))
                .and_then(|p| p.get_mut(place))
            {
                *cell = Some(my_idx);
            }

            // 子节点逆序入栈以保持先序顺序
            let children = topic.children();
            for (place, child_key) in children.iter().enumerate().rev() {
                stack.push((*child_key, depth + 1, Some(my_idx), place));
            }
        }

        if s.view.pitch_options.summary_slide && !slides.is_empty() {
            slides.push(Slide {
                id: "__summary__".to_string(),
                title: "总结".to_string(),
                depth: 0,
                parent: Some(0),
                items: slides[0].items.clone(),
                image: None,
                layout: "auto",
                list: s.view.pitch_options.default_list_slide,
                image_position: "auto",
            });
            pages.push(Vec::new());
        }

        let steps = steps(&slides, &pages, s.view.pitch_options.delivery);
        let pitch = Pitch {
            revealed: steps.first().map_or(0, |s| s.1),
            steps,
            step: 0,
            slides,
            index: 0,
            full_screen,
            animation: false,
            shortcuts: false,
            sheet: page,
        };

        let val = pitch.status();
        s.view.pitch = Some(pitch);
        Ok(val)
    }
}

/// 排出放映的步骤。`allAtOnce` 一页一步；`byBranch` 每页的下级逐条出现；
/// `byTopic` 每出现一条就先讲完它那一支，再回来出下一条。
fn steps(slides: &[Slide], pages: &[Vec<Option<usize>>], delivery: &str) -> Vec<(usize, usize)> {
    if delivery == "byTopic" {
        let mut out = Vec::new();
        // 封面和不属于任何一页下级的总结页，各自从头走一遍。
        let mut stack: Vec<(usize, usize)> = Vec::new();
        for start in (0..slides.len()).filter(|i| *i == 0 || pages[*i].is_empty()) {
            if start > 0 && slides[start].id != "__summary__" {
                continue;
            }
            stack.push((start, 0));
            while let Some((slide, shown)) = stack.pop() {
                let total = if start == 0 {
                    slides[slide].items.len()
                } else {
                    0
                };
                out.push((
                    slide,
                    if start == 0 {
                        shown
                    } else {
                        slides[slide].items.len()
                    },
                ));
                if shown < total {
                    // 先放下一条，再钻进这一条；栈是后进先出，所以先压回来的位置。
                    out.push((slide, shown + 1));
                    if shown + 1 < total {
                        stack.push((slide, shown + 1));
                    }
                    if let Some(page) = pages[slide][shown] {
                        stack.push((page, 0));
                    }
                }
            }
        }
        out.dedup();
        return out;
    }
    slides
        .iter()
        .enumerate()
        .flat_map(|(i, slide)| {
            let all = slide.items.len();
            let from = if delivery == "byBranch" { 0 } else { all };
            (from..=all).map(move |shown| (i, shown))
        })
        .collect()
}

impl Session {
    /// 取回上次用的演说设置（只取整体的，不含逐个主题的）。
    pub fn restore_pitch(&mut self) {
        if std::mem::replace(&mut self.view.pitch_options.restored, true) {
            return;
        }
        let Some(saved) = self.preference("pitch").cloned() else {
            return;
        };
        let options = &mut self.view.pitch_options;
        let read = |key: &str, choices: &[&'static str], to: &mut &'static str| {
            let value = saved.get(key).and_then(Value::as_str);
            if let Some(known) = choices.iter().find(|c| Some(**c) == value) {
                *to = known;
            }
        };
        read("theme", THEMES, &mut options.theme);
        read("ratio", ASPECT_RATIOS, &mut options.aspect_ratio);
        read("delivery", DELIVERIES, &mut options.delivery);
        read(
            "image",
            IMAGE_POSITIONS,
            &mut options.default_image_position,
        );
        read("list", LIST_STYLES, &mut options.default_list_slide);
        read("layout", LAYOUTS, &mut options.default_layout);
        options.summary_slide = saved["summary"] == true;
        options.branding = saved["branding"] != false;
        options.branding_text = saved["text"].as_str().map(str::to_owned);
    }

    fn remember_pitch(&mut self) -> Result<(), CommandError> {
        let o = &self.view.pitch_options;
        let saved = json!({
            "theme": o.theme, "ratio": o.aspect_ratio, "delivery": o.delivery,
            "image": o.default_image_position, "list": o.default_list_slide,
            "layout": o.default_layout, "summary": o.summary_slide,
            "branding": o.branding, "text": o.branding_text,
        });
        self.set_preference("pitch", saved)
    }
}

const THEMES: &[&str] = &[
    "auto", "classic", "minimal", "dark", "light", "vibrant", "academic",
];
const ASPECT_RATIOS: &[&str] = &["auto", "16:9", "4:3", "9:16", "3:4", "1:1"];
const IMAGE_POSITIONS: &[&str] = &["auto", "left", "right", "top", "bottom", "background"];
const LIST_STYLES: &[&str] = &["auto", "bullet", "numbered", "card", "grid", "timeline"];
const DELIVERIES: &[&str] = &["allAtOnce", "byBranch", "byTopic"];
const LAYOUTS: &[&str] = &["auto", "title", "split", "list", "gallery", "focus"];

fn pick_static(
    value: &str,
    choices: &[&'static str],
    what: &str,
) -> Result<&'static str, CommandError> {
    choices
        .iter()
        .copied()
        .find(|&c| c == value)
        .ok_or_else(|| {
            CommandError::BadArgs(format!(
                "{value} 不是有效的{what}，可用：{}",
                choices.join("、")
            ))
        })
}

pub(super) fn theme(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let raw = text(args, "theme").ok_or_else(|| CommandError::BadArgs("缺少 theme 参数".into()))?;
    let matched = pick_static(raw, THEMES, "演说主题")?;
    s.view.pitch_options.theme = matched;
    s.remember_pitch()?;
    Ok(json!({ "theme": matched }))
}

pub(super) fn aspect_ratio(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let raw = text(args, "ratio").ok_or_else(|| CommandError::BadArgs("缺少 ratio 参数".into()))?;
    let matched = pick_static(raw, ASPECT_RATIOS, "演说画幅比例")?;
    s.view.pitch_options.aspect_ratio = matched;
    s.remember_pitch()?;
    Ok(json!({ "ratio": matched }))
}

pub(super) fn topic_slide(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let node = s
        .doc()
        .topic(key)
        .ok_or(mm_model::ModelError::NoSuchTopic)?;
    if node.parent().is_none() {
        return Err(CommandError::BadArgs(
            "中心主题始终作为演说封面，不能隐藏".into(),
        ));
    }
    let id = node.id.clone();
    let currently_enabled = !s.view.pitch_options.hidden_topics.contains(&id);
    let enabled = flag(args, "enabled").unwrap_or(!currently_enabled);
    if enabled {
        s.view.pitch_options.hidden_topics.remove(&id);
    } else {
        s.view.pitch_options.hidden_topics.insert(id.clone());
    }
    Ok(json!({
        "topic": id,
        "enabled": enabled,
    }))
}

pub(super) fn image_position(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let raw =
        text(args, "position").ok_or_else(|| CommandError::BadArgs("缺少 position 参数".into()))?;
    let matched = pick_static(raw, IMAGE_POSITIONS, "演说图片位置")?;
    if let Some(key) = super::topic(s, args, "topic")? {
        let id = super::id_of(s, key);
        s.view
            .pitch_options
            .image_positions
            .insert(id.clone(), matched);
        Ok(json!({ "topic": id, "position": matched }))
    } else {
        s.view.pitch_options.default_image_position = matched;
        s.remember_pitch()?;
        Ok(json!({ "topic": null, "position": matched }))
    }
}

pub(super) fn list_slide(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let raw = text(args, "style").ok_or_else(|| CommandError::BadArgs("缺少 style 参数".into()))?;
    let matched = pick_static(raw, LIST_STYLES, "演说列表样式")?;
    if let Some(key) = super::topic(s, args, "topic")? {
        let id = super::id_of(s, key);
        s.view.pitch_options.list_slides.insert(id.clone(), matched);
        Ok(json!({ "topic": id, "style": matched }))
    } else {
        s.view.pitch_options.default_list_slide = matched;
        s.remember_pitch()?;
        Ok(json!({ "topic": null, "style": matched }))
    }
}

pub(super) fn delivery(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let raw = text(args, "mode").ok_or_else(|| CommandError::BadArgs("缺少 mode 参数".into()))?;
    let matched = pick_static(raw, DELIVERIES, "演说展示节奏")?;
    s.view.pitch_options.delivery = matched;
    s.remember_pitch()?;
    Ok(json!({ "mode": matched }))
}

pub(super) fn layout(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let raw =
        text(args, "layout").ok_or_else(|| CommandError::BadArgs("缺少 layout 参数".into()))?;
    let matched = pick_static(raw, LAYOUTS, "演说页面布局")?;
    if let Some(key) = super::topic(s, args, "topic")? {
        let id = super::id_of(s, key);
        s.view.pitch_options.layouts.insert(id.clone(), matched);
        Ok(json!({ "topic": id, "layout": matched }))
    } else {
        s.view.pitch_options.default_layout = matched;
        s.remember_pitch()?;
        Ok(json!({ "topic": null, "layout": matched }))
    }
}

/// 一页里列出的每一条。放两层以上时，下面的内容写在同一条的第二行。
fn items(s: &Session, topic: &mm_model::Topic) -> Vec<String> {
    let levels = mm_export::slide_levels(&topic.extra).unwrap_or(1);
    if levels == 0 {
        return Vec::new();
    }
    let doc = s.doc();
    let one = |k: &mm_model::TopicKey| {
        let item = doc.topic(*k)?;
        let mut line = item.title_str().to_owned();
        let mut below: Vec<&str> = Vec::new();
        let mut next: Vec<_> = item.children().iter().rev().map(|k| (*k, 2)).collect();
        while let Some((key, level)) = next.pop() {
            let Some(t) = doc.topic(key).filter(|_| level <= levels) else {
                continue;
            };
            below.push(t.title_str());
            next.extend(t.children().iter().rev().map(|k| (*k, level + 1)));
        }
        if !below.is_empty() {
            line = format!("{line}\n{}", below.join(" · "));
        }
        Some(line)
    };
    topic.children().iter().filter_map(one).collect()
}

impl Session {
    /// 主题自己那一页单独定过放几层下级时的层数。
    pub fn slide_levels(&self, topic: mm_model::TopicKey) -> Option<usize> {
        mm_export::slide_levels(&self.doc().topic(topic)?.extra)
    }
}

/// `pitch.slideLevels`：这一页放几层下级。
pub(super) fn slide_levels(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(s, args, "topic")?;
    let levels = super::index(args, "levels");
    if levels.is_some_and(|n| n > 9) {
        return Err(CommandError::BadArgs("levels 只能是 0 到 9".into()));
    }
    let content = levels.map(|n| json!({ "levels": n }));
    let owner = super::fields::Owner::Topic(key);
    super::fields::set_extension(s, owner, mm_export::SLIDE, content)?;
    Ok(json!({"topic": super::id_of(s, key), "levels": levels}))
}

pub(super) fn summary_slide(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let enabled = flag(args, "enabled").unwrap_or(!s.view.pitch_options.summary_slide);
    s.view.pitch_options.summary_slide = enabled;
    s.remember_pitch()?;
    Ok(json!({ "enabled": enabled }))
}

pub(super) fn branding(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    s.restore_pitch();
    let enabled = flag(args, "enabled").unwrap_or_else(|| {
        if args.contains_key("text") {
            s.view.pitch_options.branding
        } else {
            !s.view.pitch_options.branding
        }
    });
    s.view.pitch_options.branding = enabled;
    if let Some(raw) = text(args, "text") {
        let trimmed = raw.trim();
        s.view.pitch_options.branding_text = (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    s.remember_pitch()?;
    Ok(json!({
        "enabled": s.view.pitch_options.branding,
        "text": s.view.pitch_options.branding_text,
    }))
}

pub(super) fn outline_export_print(s: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut pdf_args = Args::new();
    if let Some(path) = args.get("path") {
        pdf_args.insert("path".into(), path.clone());
    }
    if let Some(sheet_arg) = args.get("sheet") {
        pdf_args.insert("sheet".into(), sheet_arg.clone());
    }
    if let Some(overwrite) = args.get("overwrite") {
        pdf_args.insert("overwrite".into(), overwrite.clone());
    }
    pdf_args.insert("content".into(), json!("outline"));
    pdf::print_outline(s, &pdf_args)
}
