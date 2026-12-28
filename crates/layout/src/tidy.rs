//! 量出每个主题的盒子，并把可见的主题按先序排好。用显式栈，深树不会耗尽调用栈。

use crate::wrap::{Run, TITLE_MAX_W, width, wrap, wrap_plain};
use crate::{
    Face, Metrics, Placed, PlacedImage, PlacedMarker, PlacedNote, PlacedSpan, PlacedTask, Rect,
    Side, TextMeasurer,
};
use mm_model::{Document, TopicKey};
use mm_style::SheetStyles;

pub(crate) struct Tree {
    /// 先序排列。子主题的下标一定大于父主题。
    pub nodes: Vec<Placed>,
    /// 每个节点可见的子主题在 `nodes` 里的下标。
    pub children: Vec<Vec<usize>>,
    pub skipped_aux: usize,
    /// 因专区折叠（zones[].folded）而隐藏的成员主题及其后代数量。
    pub zone_hidden: usize,
    /// 过滤时没有留下的主题数量。
    pub filtered_out: usize,
    /// 有主题填了花费或工时。
    pub summed: bool,
}

/// 画布 `sheet.extra["zones"]` 里折叠专区引用的主题 id 集合。
/// 依据 docs/format/02 §7：专区 items 是主题 id 数组，folded 为真时原版画布
/// 隐藏成员；隐藏范围按成员整棵子树处理（成员一藏其后代无法排版，未经原版确认，
/// 审计条目 zone.fold 要求「成员不排版不绘制，验证坐标不存在」）。
pub(crate) fn folded_zone_items(
    doc: &Document,
    root: TopicKey,
) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    let Some(page) = doc.sheet_of(root) else {
        return out;
    };
    let Some(zones) = doc
        .sheets()
        .get(page)
        .and_then(|sheet| sheet.extra.get("zones"))
        .and_then(|v| v.as_array())
    else {
        return out;
    };
    for zone in zones {
        if zone.get("folded").and_then(|v| v.as_bool()) != Some(true) {
            continue;
        }
        if let Some(items) = zone.get("items").and_then(|v| v.as_array()) {
            for item in items {
                if let Some(id) = item.as_str()
                    && !id.is_empty()
                {
                    out.insert(id.to_string());
                }
            }
        }
    }
    out
}

pub(crate) fn floating_position(topic: &mm_model::Topic) -> Option<(f32, f32)> {
    let pos = topic.extra.get("position")?;
    let x = pos.get("x")?.as_f64()?;
    let y = pos.get("y")?.as_f64()?;
    if x.abs() <= 1e7 && y.abs() <= 1e7 {
        Some((x as f32, y as f32))
    } else {
        None
    }
}

/// 画布是否要求同级主题一样宽（`uniformTopicWidth`）。
pub(crate) fn uniform_width(doc: &Document, sheet: usize) -> bool {
    doc.sheets()
        .get(sheet)
        .and_then(|s| s.extra.get("uniformTopicWidth"))
        .and_then(|v| v.as_bool())
        == Some(true)
}

/// 同一个父主题下的普通子主题都放宽到最宽的那个，高度和折行不变。
pub(crate) fn equalize_siblings(tree: &mut Tree) {
    let Tree {
        nodes, children, ..
    } = tree;
    for kids in children.iter() {
        let same = |n: &Placed| n.aux.is_none();
        let widest = kids
            .iter()
            .map(|&k| &nodes[k])
            .filter(|n| same(n))
            .map(|n| n.rect.w)
            .fold(0.0, f32::max);
        for &k in kids {
            if same(&nodes[k]) {
                widen(&mut nodes[k], widest);
            }
        }
    }
}

/// 把盒子放宽到 `width`，里面的东西按文字对齐方式跟着挪。
fn widen(node: &mut Placed, width: f32) {
    let spare = width - node.rect.w;
    if spare <= 0.0 {
        return;
    }
    let dx = match node.style.align {
        crate::Align::Left => 0.0,
        crate::Align::Center => spare / 2.0,
        crate::Align::Right => spare,
    };
    node.rect.w = width;
    node.pad_x += dx;
    node.text.x += dx;
    if let Some(d) = &mut node.details {
        d.x += dx;
    }
    if let Some(grid) = &mut node.grid {
        grid.x += dx;
    }
    for marker in &mut node.markers {
        marker.x += dx;
    }
    for span in node.spans.iter_mut().flatten() {
        span.rect.x += dx;
    }
    if let Some(image) = &mut node.image {
        image.rect.x += dx;
    }
    if let Some(numbering) = &mut node.numbering {
        numbering.rect.x += dx;
    }
    if let Some(task) = &mut node.task {
        task.rect.x += spare / 2.0;
    }
    for (_, rect) in &mut node.labels {
        rect.x += spare / 2.0;
    }
}

pub(crate) fn measure(
    doc: &Document,
    root: TopicKey,
    measurer: &dyn TextMeasurer,
    metrics: &Metrics,
    styles: &SheetStyles,
    mut nodes: Vec<Placed>,
    only: Option<crate::Only>,
) -> Tree {
    nodes.clear();
    let mut tree = Tree {
        nodes,
        children: Vec::new(),
        skipped_aux: 0,
        zone_hidden: 0,
        filtered_out: 0,
        summed: false,
    };
    // 专区折叠：folded 专区的成员 id 集合（02 §7）。命中者整棵子树不排版。
    let folded_zone_items = folded_zone_items(doc, root);
    // 只预热没有特殊排版的普通标题，折叠或隐藏的分支不参与。
    if only.is_none() && styles.len() >= 16_384 {
        let mut pending = vec![root];
        measurer.prepare_titles(&mut std::iter::from_fn(|| {
            while let Some(key) = pending.pop() {
                let Some(topic) = doc.topic(key) else {
                    continue;
                };
                if key != root && folded_zone_items.contains(topic.id.as_str()) {
                    continue;
                }
                if !topic.folded {
                    pending.extend(topic.children().iter().rev().copied());
                }
                if topic.extra.is_empty()
                    && let Some(style) = styles.topic(key)
                {
                    return Some((topic.title_str(), Face::of(style, style.font_size)));
                }
            }
            None
        }));
    }
    // 自定义属性：画布设置决定显示哪些。
    let fields_shown = doc
        .sheet_of(root)
        .map(|i| mm_style::fields::Display::of(&doc.sheets()[i].extra))
        .unwrap_or_default();
    let math = doc.sheet_of(root).is_some_and(|i| {
        let on = mm_style::numbers::extension(
            &doc.sheets()[i].extra,
            mm_style::inline_math::INLINE_MATH,
        );
        on.and_then(|c| c.get("on")?.as_bool()) == Some(true)
    });
    // 花费和工时：没人填过就不合计。
    let currency = doc
        .sheet_of(root)
        .and_then(|i| mm_style::numbers::currency(&doc.sheets()[i].extra));
    let totals = if currency.is_some() && mm_style::numbers::any(doc, root) {
        tree.summed = true;
        mm_style::numbers::totals(doc, root)
    } else {
        Default::default()
    };
    // 帮我选：候选下面写总分。
    let picks = mm_style::decide::marks(doc, root);
    tree.summed |= !picks.is_empty();
    // 公式：得数写在主题下面，改了别处的数这里跟着变。
    let rollup = doc
        .sheet_of(root)
        .and_then(|i| mm_style::numbers::extension(&doc.sheets()[i].extra, "ramo.markerRollup"))
        .is_some_and(|v| v["enabled"] == true);
    tree.summed |= rollup;
    let inherited = if rollup {
        inherited_markers(doc, root)
    } else {
        Default::default()
    };
    let answers = mm_style::formula::results(doc, root);
    tree.summed |= !answers.is_empty();
    // 画布级笔记/任务显示设置与 task.highlight 集合（见 docs/format/02 §1、§13.1）。
    let mut sheet_notes_display = "icon";
    let mut sheet_tasks_display = "block";
    let mut hide_creator = false;
    let mut highlight_filter_owned = String::new();
    let mut highlight_ids_owned: Vec<String> = Vec::new();
    if let Some(idx) = doc.sheet_of(root) {
        let extra = &doc.sheets()[idx].extra;
        if let Some(v) = extra.get("topicNotesDisplay").and_then(|v| v.as_str()) {
            sheet_notes_display = if v == "block" { "block" } else { "icon" };
        }
        if let Some(v) = extra.get("topicTasksDisplay").and_then(|v| v.as_str()) {
            sheet_tasks_display = v;
        }
        if extra
            .get("topicTasksCreatorVisibility")
            .and_then(|v| v.as_str())
            == Some("hidden")
        {
            hide_creator = true;
        }
        // 旧版自定义扩展也参与判定（P1 迁移期兼容）。
        if let Some(exts) = extra.get("extensions").and_then(|v| v.as_array()) {
            for ext in exts {
                if ext.get("provider").and_then(|v| v.as_str())
                    == Some("org.xmind.ui.task.settings")
                    && let Some(content) = ext.get("content")
                {
                    if content.get("displayInTopic").and_then(|v| v.as_bool()) == Some(false) {
                        sheet_tasks_display = "none";
                    }
                    if content.get("hideCreator").and_then(|v| v.as_bool()) == Some(true) {
                        hide_creator = true;
                    }
                }
                if ext.get("provider").and_then(|v| v.as_str())
                    == Some("org.xmind.ui.task.highlight")
                    && let Some(content) = ext.get("content")
                {
                    highlight_filter_owned = content
                        .get("filter")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    highlight_ids_owned = content
                        .get("topics")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str())
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                }
            }
        }
    }
    let tasks_in_topic = sheet_tasks_display != "none" && sheet_tasks_display != "icon";
    let highlight_filter = highlight_filter_owned.as_str();
    let highlight_ids: Vec<&str> = highlight_ids_owned.iter().map(String::as_str).collect();
    // 编号计数：父节点下标 → pattern → 计数器（docs/format/05 §12）。
    let mut counters: Vec<std::collections::HashMap<String, u64>> = Vec::new();
    // 父节点的编号全文本（含 tiered 前缀），供子主题 tiered 拼接。
    let mut full_texts: Vec<Option<String>> = Vec::new();

    let sheet_above = doc
        .sheet_of(root)
        .and_then(|i| mm_style::compact::markers_above(&doc.sheets()[i].extra))
        .unwrap_or(false);
    let mut stack: Vec<(TopicKey, Option<usize>, usize)> = vec![(root, None, 0)];
    // 新版 Xmind 转换 XML 后，自由主题也可能挂在非根主题下。
    // 延后排这些分支，保持每棵主树在 nodes 中连续。
    let mut floating = Vec::new();
    while let Some((key, parent, depth)) = stack.pop().or_else(|| floating.pop()) {
        let Some(topic) = doc.topic(key) else {
            continue;
        };
        // 专区折叠消费点：成员（及其整棵子树）不排版、不绘制，数量如实计入
        // zone_hidden。根主题即使被 items 引用也绝不隐藏——否则整张画布消失，
        // 画布上不再有任何可交互对象，与专区「圈起一批主题」的语义不符。
        if key != root && folded_zone_items.contains(topic.id.as_str()) {
            tree.zone_hidden += doc.walk(key).count();
            continue;
        }
        let Some(style) = styles.topic(key).cloned() else {
            continue;
        };
        let font_size = style.font_size;
        let (pad_x, pad_y) = crate::padding(&style, styles.builtin_theme, metrics);
        // customWidth 是整个节点盒的宽（06 §1.6），上限 3000。
        // 换算内容宽的精确形状修正（circle 的 √2、ellipse 数值搜索）未实现，
        // 按 rect/roundedRect 的近似：内容宽 = customWidth − 2·pad_x。
        let custom_width = topic
            .extra
            .get("customWidth")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| (v as f32).min(3000.0));
        // 没有定死宽度时，自动宽度在这个范围里。
        let (least, most) = match custom_width {
            Some(_) => (None, None),
            None => mm_style::numbers::width_range(&topic.extra),
        };
        // 富文本：attributedTitle 段数组，逐段量字，段自己写的字体样式优先。
        let mut spans_in = title_spans(topic, &style);
        if math {
            for span in &mut spans_in {
                if let Some(shown) = mm_style::inline_math::render(&span.text) {
                    span.text = shown;
                }
            }
        }
        // 编号：父主题的 attached 子主题按 pattern 分开计数（05 §12）。
        // 节点只有 parent 存在时才可能是 attached 子主题（自由分支 parent 为 None）。
        let numbering_text = parent.and_then(|p| {
            let spec = crate::numbering::spec_of(doc, key)?;
            let counter = counters[p].entry(spec.pattern.clone()).or_insert(0);
            if let Some(fixed) = spec.fixed_index {
                *counter = fixed;
            }
            let own = crate::numbering::format(&spec.pattern, *counter);
            *counter += 1;
            if spec.tiered {
                let prefix = full_texts.get(p).cloned().flatten().unwrap_or_default();
                Some(format!("{prefix}{own}"))
            } else {
                Some(own)
            }
        });
        // 编号先数过再藏，留下的主题编号不变。
        let kept = |k: TopicKey| only.is_none_or(|o| o.kept.contains(&k));
        if key != root && !kept(key) {
            tree.filtered_out += doc.walk(key).count();
            continue;
        }
        let folded = topic.folded && !only.is_some_and(|o| o.open.contains(&key));
        let numbering_size = numbering_text
            .as_ref()
            .map(|t| measurer.measure_face(t, &Face::of(&style, font_size)));
        let numbering_input = numbering_text.as_deref().zip(numbering_size);
        let note_text = topic
            .extra
            .get("notes")
            .and_then(|n| n.pointer("/plain/content"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let topic_notes_display = topic.extra.get("notesDisplay").and_then(|v| v.as_str());
        let note_mode = topic_notes_display.unwrap_or(sheet_notes_display);
        let want_note_icon = note_text.is_some() && note_mode != "block";
        let task_info = if tasks_in_topic {
            task_row(topic, hide_creator)
        } else {
            None
        };
        let numbers_info = totals.get(&key).and_then(|total| {
            let own = mm_style::numbers::own(&topic.extra);
            mm_style::numbers::line(*total, own, currency.unwrap_or_default())
        });
        let task_info = match (task_info, numbers_info) {
            (Some(task), Some(numbers)) => Some(format!("{task} · {numbers}")),
            (task, numbers) => task.or(numbers),
        };
        let task_info = match (task_info, fields_shown.line(&topic.extra)) {
            (Some(rest), Some(fields)) => Some(format!("{rest} · {fields}")),
            (rest, fields) => rest.or(fields),
        };
        let task_info = match (picks.get(&key).map(|mark| mark.line()), task_info) {
            (Some(score), Some(rest)) => Some(format!("{score} · {rest}")),
            (score, rest) => score.or(rest),
        };
        let task_info = match (answers.get(&key).map(mm_style::formula::line), task_info) {
            (Some(answer), Some(rest)) => Some(format!("{answer} · {rest}")),
            (answer, rest) => answer.or(rest),
        };
        // 单独加密的一支只看得见标题，这里说明里面还有几个主题。
        let locked = mm_style::numbers::extension(&topic.extra, crate::LOCKED);
        let task_info = locked
            .map(|c| {
                format!(
                    "•••• {}",
                    c.get("topics").and_then(|n| n.as_u64()).unwrap_or(1)
                )
            })
            .or(task_info);
        let task_info = match (mm_style::variants::line(&topic.extra), task_info) {
            (Some(variant), Some(rest)) => Some(format!("{variant} · {rest}")),
            (variant, rest) => variant.or(rest),
        };
        let mut ids: Vec<String> = topic
            .extra
            .get("markers")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|m| m.get("markerId")?.as_str())
            .map(str::to_owned)
            .collect();
        for id in style
            .extra_markers
            .iter()
            .chain(inherited.get(&key).into_iter().flatten())
        {
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        if tasks_in_topic && topic_task_status(topic).as_deref() == Some("cancelled") {
            ids.push("mm-task-cancelled".into());
        }
        // 缩成小点：只留一个点和它的下级，别的都不画。
        let dot = mm_style::compact::is_dot(&topic.extra);
        let mut infos = info_icons(topic, want_note_icon);
        if mm_style::numbers::extension(&topic.extra, "ramo.bookmark").is_some() {
            infos.push("mm-bookmark");
        }
        // 同步主题的图标只画在每一份的最上面，下级不重复画。
        let synced = |t: &mm_model::Topic| mm_style::numbers::sync_group(&t.extra).is_some();
        if synced(topic)
            && !topic
                .parent()
                .and_then(|p| doc.topic(p))
                .is_some_and(synced)
        {
            infos.push("mm-sync");
        }
        let mut picture = picture_of(doc, topic);
        let mut style = style;
        let (mut note_mode, mut task_info, mut numbering_input) =
            (note_mode, task_info, numbering_input);
        if dot {
            ids.clear();
            infos.clear();
            picture = None;
            note_mode = "icon";
            task_info = None;
            numbering_input = None;
            style.shape = mm_style::Shape::Ellipse;
            style.fill = Some(style.line_color);
            style.fill_pattern = mm_style::FillPattern::Solid;
            style.border_width = 0.;
        }
        let above = !ids.is_empty()
            && mm_style::compact::markers_above(&topic.extra).unwrap_or(sheet_above);
        // 标题能用多宽：去掉前缀、后缀和左右排放的图片（06 §1.6）。
        let beside = if above { 0 } else { ids.len() };
        let taken = prefix_width(beside, font_size, numbering_size).0
            + suffix_width(infos.len(), font_size)
            + picture.as_ref().map_or(0.0, |p| p.beside());
        let limit = custom_width
            .or(most)
            .map(|width| {
                (crate::draw::shrink(style.shape, width, pad_x) - pad_x * 2.0 - taken).max(10.)
            })
            .or_else(|| {
                if key == root || parent.is_some() {
                    return None;
                }
                // 中心上下的说明尽量留在两侧主干之间。仅约束自动宽度，
                // 嵌套自由主题的坐标相对所属分支，不能拿来和中心比较。
                let center = tree.nodes.first()?;
                let (x, y) = floating_position(topic)?;
                let room = center.rect.w - 2. * (x.abs() + pad_x);
                (topic.parent() == Some(root)
                    && !tree.children[0].is_empty()
                    && y.abs() > center.rect.h / 2.
                    && room >= font_size * 8.)
                    .then(|| room.min(TITLE_MAX_W))
            })
            .unwrap_or(TITLE_MAX_W);
        let mut wrapped_title = None;
        let mut spans = None;
        let clamp = mm_style::compact::clamp(&topic.extra);
        let text = if dot {
            wrapped_title = Some(String::new());
            crate::Size { w: 0., h: 0. }
        } else if spans_in.is_empty() {
            // 大小写变换只改显示：变换后的文字作为显示文字参与量宽和绘制。
            let shown = math
                .then(|| mm_style::inline_math::render(topic.title_str()))
                .flatten();
            let cased = match shown {
                Some(shown) => style.text_case.apply(&shown).into_owned().into(),
                None => style.text_case.apply(topic.title_str()),
            };
            if let std::borrow::Cow::Owned(display) = &cased {
                wrapped_title = Some(display.clone());
            }
            let face = Face::of(&style, font_size);
            let size = measurer.measure_face(&cased, &face);
            let size = if size.w > limit {
                let wrapped = wrap_plain(&cased, face, limit, measurer);
                let size = measurer.measure_face(&wrapped, &face);
                wrapped_title = Some(wrapped);
                size
            } else {
                size
            };
            let shown = wrapped_title.as_deref().unwrap_or(&cased);
            match clamp.and_then(|n| first_lines(shown, n, &face, limit, measurer)) {
                Some(short) => {
                    let size = measurer.measure_face(&short, &face);
                    wrapped_title = Some(short);
                    size
                }
                None => size,
            }
        } else {
            let (size, placed) = place_spans(spans_in, &style, limit, clamp, measurer);
            spans = Some(placed);
            size
        };
        let content = if above {
            let bare = content(picture, text, font_size, numbering_input, Vec::new(), infos);
            markers_on_top(bare, ids, font_size)
        } else {
            content(picture, text, font_size, numbering_input, ids, infos)
        };
        let task_width = task_info
            .as_deref()
            .map_or(0., |t| measurer.measure(t, font_size * 0.72).w + 6.);
        let details = mm_style::numbers::extension(&topic.extra, crate::DETAILS)
            .filter(|c| !dot && c.get("collapsed").and_then(|v| v.as_bool()) != Some(true))
            .and_then(|c| c.get("text")?.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| {
                let size = font_size * 0.78;
                let text = wrap_plain(s, Face::plain(size), limit, measurer);
                let mut width = 0_f32;
                let mut line_height = size * 1.3;
                let mut lines = 0;
                for line in text.split('\n') {
                    let m = measurer.measure(line, size);
                    width = width.max(m.w);
                    line_height = line_height.max(m.h);
                    lines += 1;
                }
                (
                    width,
                    line_height * lines as f32 + 4.,
                    Box::new(crate::PlacedDetails {
                        text,
                        width,
                        size,
                        line_height,
                        x: 0.,
                        y: 0.,
                    }),
                )
            });
        let grid = mm_style::grid::Grid::of(&topic.extra)
            .filter(|_| !dot)
            .map(|g| Box::new(crate::PlacedGrid::place(&g, font_size, measurer)));
        let grid_size = grid.as_ref().map(|g| g.rect());
        let text_height = details.as_ref().map_or(0., |d| d.1);
        let detail_height = text_height + grid_size.map_or(0., |g| g.h + 8.);
        let body_width = content
            .size
            .w
            .max(task_width)
            .max(details.as_ref().map_or(0., |d| d.0))
            .max(grid_size.map_or(0., |g| g.w));
        // customWidth 是硬限制：内容折行后不足时也把盒子撑到 customWidth
        //（06 §1.6「设了 customWidth 的盒子恰好等于 customWidth，除非内容更宽」）。
        let width_floor = custom_width.unwrap_or_else(|| {
            let floor = crate::min_width(styles.builtin_theme, metrics);
            least.map_or(floor, |v| v.max(floor))
        });
        let natural = body_width + pad_x * 2.0;
        let (w, h) = crate::draw::grow(
            style.shape,
            natural.max(width_floor),
            content.size.h + detail_height + pad_y * 2.0,
        );
        // 统一宽度只拉宽外框，保留文字、图片原来的换行和尺寸，圆形同步增加高度。
        let target = mm_style::numbers::extension(&topic.extra, "ramo.equalWidth")
            .and_then(|v| v.as_f64())
            .filter(|v| (0.0..=3000.0).contains(v))
            .unwrap_or(0.) as f32;
        let w = w.max(target);
        let h = if target > h
            && matches!(
                style.shape,
                mm_style::Shape::Glyph(mm_style::Glyph::Circle | mm_style::Glyph::DoubleCircle)
            ) {
            target
        } else {
            h
        };
        let (w, h) = if dot { (DOT_SIZE, DOT_SIZE) } else { (w, h) };
        // 盒子被设得比内容宽时，内容按文字对齐方式靠边，不总是居中。
        let spare = custom_width
            .or(least)
            .filter(|_| !dot)
            .map_or(0.0, |c| (c - natural).max(0.0))
            / 2.0;
        let lean = match style.align {
            crate::Align::Left => -spare,
            crate::Align::Center => 0.0,
            crate::Align::Right => spare,
        };
        let (pad_x, pad_y) = (
            (w - content.size.w) / 2.0 + lean,
            (h - content.size.h - detail_height) / 2.0,
        );
        let shift = |r: Rect| Rect {
            x: r.x + pad_x,
            y: r.y + pad_y,
            ..r
        };
        let task_h = task_info.as_ref().map_or(0.0, |_| font_size * 0.72 + 8.0);
        let h = h + task_h;
        let labels = if dot {
            Vec::new()
        } else {
            place_labels(topic, w, h, measurer)
        };
        let index = tree.nodes.len();
        let aux_kind =
            matches!(topic.slot(), mm_model::Slot::Aux(k) if k == "summary" || k == "callout")
                .then(|| match topic.slot() {
                    mm_model::Slot::Aux(k) => k.clone(),
                    _ => String::new(),
                });
        counters.push(std::collections::HashMap::new());
        full_texts.push(numbering_text.clone());
        // 自由分支不受中心主题折叠影响。先入栈，让它们在主树之后绘制和命中。
        let mut hidden = if folded {
            topic
                .children()
                .iter()
                .map(|&k| doc.walk(k).filter(|&k| kept(k)).count())
                .sum::<usize>()
        } else {
            0
        };
        // 自由主题按画布 arrangeableLayerOrder 排序入栈（02 §1：数组末尾最上层，
        // 后入后出所以倒序排，出栈时最上层最后排版、最后绘制）。
        let mut layered = false;
        if key == root {
            let layer_order: Vec<String> = doc
                .sheet_of(key)
                .and_then(|page| doc.sheets().get(page))
                .and_then(|sheet| sheet.extra.get("arrangeableLayerOrder"))
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            if !layer_order.is_empty() {
                layered = true;
                // 本轮循环统一处理 detached：排序后逐个入栈，跳过下面的通用分支。
                for group in topic.aux().iter().rev() {
                    if group.kind != "detached" {
                        continue;
                    }
                    let mut items: Vec<(mm_model::TopicKey, usize)> = group
                        .items
                        .iter()
                        .enumerate()
                        .map(|(i, &k)| (k, i))
                        .collect();
                    let rank = |k: mm_model::TopicKey, fallback: usize| {
                        doc.topic(k)
                            .and_then(|t| layer_order.iter().position(|id| *id == t.id))
                            .map(|p| p + group.items.len())
                            .unwrap_or(fallback)
                    };
                    items.sort_by_key(|&(k, i)| rank(k, i));
                    for &(child_key, _) in items.iter().rev() {
                        if doc.topic(child_key).and_then(floating_position).is_some() {
                            stack.push((child_key, None, 0));
                        } else {
                            tree.skipped_aux += doc.walk(child_key).count();
                        }
                    }
                }
            }
        }
        for group in topic.aux().iter().rev() {
            for child_key in group.items.iter().rev() {
                if layered && key == root && group.kind == "detached" {
                    // 已在上面按层序处理。
                    continue;
                }
                if (key == root || !folded)
                    && group.kind == "detached"
                    && doc.topic(*child_key).and_then(floating_position).is_some()
                {
                    if key == root {
                        stack.push((*child_key, None, 0));
                    } else {
                        floating.push((*child_key, None, 0));
                    }
                } else if matches!(group.kind.as_str(), "summary" | "callout") && !folded {
                    // 概要与标注参与排版：位置由 engine 的后处理按规则计算
                    //（docs/format/06 §3.3、§3.4），不占父主题的普通子主题位次。
                    stack.push((*child_key, Some(index), depth + 1));
                } else {
                    let subtree_count = doc.walk(*child_key).filter(|&k| kept(k)).count();
                    if folded {
                        hidden += subtree_count;
                    } else {
                        tree.skipped_aux += subtree_count;
                    }
                }
            }
        }
        let marker_list: Vec<PlacedMarker> = content
            .markers
            .into_iter()
            .map(|(id, x, y, size)| PlacedMarker {
                id,
                x: x + pad_x,
                y: y + pad_y,
                size,
            })
            .collect();
        let placed_note = if note_mode == "block" {
            note_text
                .as_deref()
                .map(|raw| place_note(raw, measurer, font_size, h))
        } else {
            None
        };
        let placed_task = task_info.map(|info| PlacedTask {
            text: info,
            rect: Rect {
                x: (w - task_width) / 2.,
                y: h - task_h + 4.0,
                w: task_width,
                h: font_size * 0.72,
            },
            status: topic_task_status(topic),
            progress: topic_task_progress(topic),
            priority: topic_task_priority(topic),
        });
        let is_highlighted = !highlight_ids.is_empty()
            && highlight_ids.contains(&topic.id.as_str())
            && highlight_matches(topic, highlight_filter);
        tree.nodes.push(Placed {
            topic: key,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
            note: placed_note,
            details: details.map(|(width, _, mut d)| {
                d.x = (w - width) / 2. + lean;
                d.y = pad_y + content.size.h + 4.;
                d
            }),
            grid: grid.map(|mut g| {
                g.x = (w - g.rect().w) / 2. + lean;
                g.y = pad_y + content.size.h + text_height + 6.;
                g
            }),
            task: placed_task,
            highlighted: is_highlighted,
            depth,
            side: Side::Center,
            grow: Side::Right,
            horizontal_order: None,
            font_size,
            pad_x,
            pad_y,
            style,
            parent,
            hidden,
            text: shift(content.text),
            markers: marker_list,
            wrapped_title,
            labels,
            image: content.image.map(|image| PlacedImage {
                rect: shift(image.rect),
                ..image
            }),
            numbering: content
                .numbering
                .map(|(text, rect)| crate::PlacedNumbering {
                    font_size: font_size * numbering_size.map_or(1., |s| 300. / s.w.max(300.)),
                    text,
                    rect: shift(rect),
                }),
            aux: aux_kind,
            spans: spans.map(|list: Vec<PlacedSpan>| {
                // 段的位置换算成相对盒子左上角（与 text 同一基准）。
                let base = shift(content.text);
                list.into_iter()
                    .map(|mut span| {
                        span.rect.x += base.x;
                        span.rect.y += base.y;
                        span
                    })
                    .collect()
            }),
        });
        tree.children.push(Vec::new());
        if let Some(parent) = parent {
            tree.children[parent].push(index);
        }
        if !folded {
            // 倒序入栈，出栈时就是文档里的顺序。
            for &child in topic.children().iter().rev() {
                stack.push((child, Some(index), depth + 1));
            }
        }
    }
    tree
}

/// 富文本标题的一段，还没折行。
struct TitleSpan {
    text: String,
    mark: Option<mm_style::Color>,
    link: Option<String>,
    size: f32,
    weight: Option<String>,
    color: Option<String>,
    family: Option<String>,
    italic: bool,
    underline: bool,
    strike: bool,
}

fn title_spans(topic: &mm_model::Topic, style: &mm_style::TopicStyle) -> Vec<TitleSpan> {
    let list = topic
        .extra
        .get("attributedTitle")
        .and_then(|v| v.as_array())
        .map_or(&[][..], Vec::as_slice);
    let links = crate::title_links(topic);
    if links.is_empty() {
        let spans = list.iter().filter_map(|s| title_span(s, style));
        return spans.collect();
    }
    // 局部链接按标题里第几个字记，和样式的分段各切各的，这里合成一套。
    let mut spans: Vec<TitleSpan> = list.iter().filter_map(|s| title_span(s, style)).collect();
    if spans.is_empty() {
        spans.push(TitleSpan {
            text: topic.title_str().to_string(),
            mark: None,
            link: None,
            size: style.font_size,
            weight: None,
            color: None,
            family: None,
            italic: style.italic,
            underline: style.underline,
            strike: style.strike,
        });
    }
    let mut out: Vec<TitleSpan> = Vec::new();
    let mut remaining = links.as_slice();
    let mut at = 0;
    for span in spans {
        let mut fresh = true;
        for c in span.text.chars() {
            while remaining.first().is_some_and(|(r, _)| r.end <= at) {
                remaining = &remaining[1..];
            }
            let link = remaining
                .first()
                .filter(|(r, _)| r.contains(&at))
                .map(|(_, u)| *u);
            match out.last_mut() {
                Some(last) if !fresh && last.link.as_deref() == link => last.text.push(c),
                _ => out.push(TitleSpan {
                    text: c.to_string(),
                    link: link.map(str::to_string),
                    underline: span.underline || link.is_some(),
                    weight: span.weight.clone(),
                    color: span.color.clone(),
                    family: span.family.clone(),
                    ..span
                }),
            }
            fresh = false;
            at += 1;
        }
    }
    out
}

/// 富文本的一段换成要排的样子。
fn title_span(span: &mm_style::Json, style: &mm_style::TopicStyle) -> Option<TitleSpan> {
    let text = style
        .text_case
        .apply(span.get("text")?.as_str()?)
        .into_owned();
    if text.is_empty() {
        return None;
    }
    let word = |keys: [&str; 2]| {
        keys.iter()
            .find_map(|k| span.get(*k))
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty() && *v != "inherited")
    };
    // 字号写成数字、"30" 和 "30pt" 的都有。
    let size = ["fo:font-size", "fo:fontSize"]
        .iter()
        .find_map(|k| span.get(*k))
        .and_then(|v| {
            v.as_f64().or_else(|| {
                v.as_str()?
                    .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                    .trim()
                    .parse()
                    .ok()
            })
        })
        .filter(|v| v.is_finite() && *v > 0.0)
        .map_or(style.font_size, |v| v as f32);
    let decoration = word(["fo:text-decoration", "fo:textDecoration"]);
    Some(TitleSpan {
        text,
        mark: word(["fo:background-color", "fo:backgroundColor"]).and_then(mm_style::Color::parse),
        link: None,
        size,
        weight: word(["fo:font-weight", "fo:fontWeight"]).map(str::to_string),
        color: span
            .get("fo:color")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        family: word(["fo:font-family", "fo:fontFamily"]).map(str::to_string),
        italic: word(["fo:font-style", "fo:fontStyle"]).map_or(style.italic, |v| v == "italic"),
        underline: decoration.map_or(style.underline, |v| v.contains("underline")),
        strike: decoration.map_or(style.strike, |v| v.contains("line-through")),
    })
}

/// 富文本标题折行并排好每一段，坐标相对文字区左上角。
fn place_spans(
    spans: Vec<TitleSpan>,
    style: &mm_style::TopicStyle,
    limit: f32,
    clamp: Option<usize>,
    measurer: &dyn TextMeasurer,
) -> (crate::Size, Vec<PlacedSpan>) {
    let runs: Vec<Run> = spans
        .iter()
        .map(|s| Run {
            text: &s.text,
            face: Face {
                weight: s
                    .weight
                    .as_deref()
                    .and_then(mm_style::font_weight)
                    .unwrap_or(style.weight),
                italic: s.italic,
                family: s.family.as_deref().or(style.font_family.as_deref()),
                ..Face::of(style, s.size)
            },
        })
        .collect();
    let mut lines = wrap(&runs, limit, measurer);
    let cut = clamp.is_some_and(|n| lines.len() > n);
    if cut {
        lines.truncate(clamp.unwrap_or(1));
    }
    let widths: Vec<f32> = lines.iter().map(|l| width(&runs, l, measurer)).collect();
    let total = widths.iter().copied().fold(0.0f32, f32::max);
    let mut placed = Vec::new();
    let mut y = 0.0;
    for (line, w) in lines.iter().zip(widths) {
        let measured: Vec<crate::Size> = line
            .iter()
            .map(|(run, range)| {
                measurer.measure_face(&runs[*run].text[range.clone()], &runs[*run].face)
            })
            .collect();
        let h = measured
            .iter()
            .map(|m| m.h)
            .reduce(f32::max)
            .unwrap_or_else(|| {
                measurer
                    .measure_face("", &Face::of(style, style.font_size))
                    .h
            });
        let mut x = match style.align {
            mm_style::Align::Left => 0.0,
            mm_style::Align::Center => (total - w) / 2.0,
            mm_style::Align::Right => total - w,
        };
        for ((run, range), m) in line.iter().zip(measured) {
            let span = &spans[*run];
            placed.push(PlacedSpan {
                text: span.text[range.clone()].to_string(),
                rect: Rect { x, y, w: m.w, h },
                weight: span.weight.clone(),
                color: span.color.clone(),
                font_size: span.size,
                family: span.family.clone(),
                italic: span.italic,
                underline: span.underline,
                strike: span.strike,
                mark: span.mark,
                link: span.link.clone(),
            });
            x += m.w;
        }
        y += h;
    }
    let mut total = total;
    // 只显示前几行时，最后一段末尾补省略号，让出它的位置。
    if cut && let Some(last) = placed.last_mut() {
        let face = Face {
            weight: last
                .weight
                .as_deref()
                .and_then(mm_style::font_weight)
                .unwrap_or(style.weight),
            italic: last.italic,
            family: last.family.as_deref().or(style.font_family.as_deref()),
            ..Face::of(style, last.font_size)
        };
        last.text = with_ellipsis(&last.text, &face, limit - last.rect.x, measurer);
        last.rect.w = measurer.measure_face(&last.text, &face).w;
        total = total.max(last.rect.right());
    }
    (crate::Size { w: total, h: y }, placed)
}

/// 缩成小点的主题有多大。
const DOT_SIZE: f32 = 12.0;

/// 在一行末尾加省略号，放不下就去掉几个字。
fn with_ellipsis(line: &str, face: &Face, room: f32, measurer: &dyn TextMeasurer) -> String {
    let mut text = line.trim_end().to_string();
    loop {
        let short = format!("{text}…");
        if measurer.measure_face(&short, face).w <= room || text.pop().is_none() {
            return short;
        }
        text.truncate(text.trim_end().len());
    }
}

/// 只留前 `keep` 行，末行带省略号。本来就没超过时返回 `None`。
fn first_lines(
    text: &str,
    keep: usize,
    face: &Face,
    room: f32,
    measurer: &dyn TextMeasurer,
) -> Option<String> {
    let (at, _) = text.match_indices('\n').nth(keep.checked_sub(1)?)?;
    let kept = &text[..at];
    let start = kept.rfind('\n').map_or(0, |i| i + 1);
    let last = with_ellipsis(&kept[start..], face, room, measurer);
    Some(format!("{}{last}", &kept[..start]))
}

/// 标记单独排一行，放在标题和图片上方居中。
fn markers_on_top(mut content: Content, ids: Vec<String>, font_size: f32) -> Content {
    const GAP: f32 = 4.0;
    let cell = font_size * 4. / 3.;
    let step = cell + GAP;
    let row = step * ids.len() as f32 - GAP;
    let w = content.size.w.max(row);
    let (dx, dy) = ((w - content.size.w) / 2., cell + GAP);
    let lower = |r: &mut Rect| {
        r.x += dx;
        r.y += dy;
    };
    lower(&mut content.text);
    if let Some(image) = &mut content.image {
        lower(&mut image.rect);
    }
    if let Some((_, rect)) = &mut content.numbering {
        lower(rect);
    }
    for (_, x, y, _) in &mut content.markers {
        *x += dx;
        *y += dy;
    }
    let left = (w - row) / 2.;
    let mut markers: Vec<_> = ids
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, left + step * i as f32, 0., cell))
        .collect();
    markers.append(&mut content.markers);
    content.markers = markers;
    content.size = crate::Size {
        w,
        h: content.size.h + dy,
    };
    content
}

/// 标签文字的字号（06 §1.5）。
pub const LABEL_FONT: f32 = 13.0;
const LABEL_H: f32 = 25.0;
const LABEL_ROWS: usize = 3;

/// 标签挂在主题盒子下方，不算进盒子（06 §1.5）：离盒底 4，彼此间隔 2，超出盒右边就换行，
/// 最多 3 行，放不下的收成一个「N+」。
fn place_labels(
    topic: &mm_model::Topic,
    box_w: f32,
    box_h: f32,
    measurer: &dyn TextMeasurer,
) -> Vec<(String, Rect)> {
    let names: Vec<&str> = topic
        .extra
        .get("labels")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .collect();
    let room = (box_w - 14.0).max(20.0);
    let fit = |name: &str| -> (String, f32) {
        let full = measurer.measure(name, LABEL_FONT).w;
        if full <= room {
            return (name.to_string(), full.max(20.0) + 14.0);
        }
        let mut text = name.to_string();
        while text.pop().is_some() {
            let short = format!("{}…", text.trim_end());
            if text.is_empty() || measurer.measure(&short, LABEL_FONT).w <= room {
                return (short, room + 14.0);
            }
        }
        (name.to_string(), room + 14.0)
    };
    // 下一个标签的左上角；这一行放不下就换行，行数用完返回 None。
    let slot = |last: Option<&(String, Rect)>, w: f32| -> Option<(f32, f32)> {
        let Some((_, r)) = last else {
            return Some((0.0, box_h + 4.0));
        };
        if r.right() + 2.0 + w <= box_w {
            return Some((r.right() + 2.0, r.y));
        }
        let y = r.bottom() + 2.0;
        (y < box_h + 4.0 + LABEL_ROWS as f32 * (LABEL_H + 2.0) - 0.5).then_some((0.0, y))
    };
    let mut out: Vec<(String, Rect)> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let (text, w) = fit(name);
        if let Some((x, y)) = slot(out.last(), w) {
            out.push((
                text,
                Rect {
                    x,
                    y,
                    w,
                    h: LABEL_H,
                },
            ));
            continue;
        }
        // 放不下：换成「N+」，它也放不下时撤掉最后一个标签再试。
        let mut left = names.len() - i;
        loop {
            let badge = format!("{}+", left.min(99));
            let w = measurer.measure(&badge, LABEL_FONT).w.max(20.0) + 14.0;
            if let Some((x, y)) = slot(out.last(), w) {
                out.push((
                    badge,
                    Rect {
                        x,
                        y,
                        w,
                        h: LABEL_H,
                    },
                ));
                break;
            }
            if out.pop().is_none() {
                break;
            }
            left += 1;
        }
        break;
    }
    out
}

/// 主题右侧的信息图标：笔记、链接、附件、评论、语音。
/// 原版新版把它们合并成一个按钮（06 §1.1），这里分开画，点哪个开哪个。
fn info_icons(topic: &mm_model::Topic, note: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    if note {
        out.push("mm-note");
    }
    match topic
        .extra
        .get("href")
        .and_then(|v| v.as_str())
        .map(str::trim)
    {
        Some(href) if href.starts_with("xap:") => out.push("mm-attachment"),
        Some(href) if href.starts_with("xmind:") => out.push("mm-topic-link"),
        Some(href) if !href.is_empty() => out.push("mm-link"),
        _ => {}
    }
    if topic
        .extra
        .get("comments")
        .and_then(|v| v.as_array())
        .is_some_and(|c| !c.is_empty())
    {
        out.push("mm-comment");
    }
    if topic
        .extra
        .get("extensions")
        .and_then(|v| v.as_array())
        .is_some_and(|e| {
            e.iter().any(|x| {
                x.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.audionotes")
            })
        })
    {
        out.push("mm-audio");
    }
    out
}

/// 信息图标之间的间隔。
const INFO_GAP: f32 = 4.0;

fn suffix_width(count: usize, font_size: f32) -> f32 {
    if count == 0 {
        0.0
    } else {
        GAP_X + font_size * count as f32 + INFO_GAP * (count - 1) as f32
    }
}

/// 主题上的图片：来源、宽高和摆放位置。
struct Picture {
    src: String,
    w: f32,
    h: f32,
    align: String,
    video: bool,
}

impl Picture {
    /// 图片排在标题左右时占掉的宽度。
    fn beside(&self) -> f32 {
        if matches!(self.align.as_str(), "left" | "right") {
            self.w + GAP_X
        } else {
            0.0
        }
    }
}

fn picture_of(doc: &Document, topic: &mm_model::Topic) -> Option<Picture> {
    let Some(image) = topic.extra.get("image") else {
        return preview_of(doc, topic);
    };
    let src = image.get("src")?.as_str()?.to_string();
    let side = |key: &str| {
        image
            .get(key)
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.min(IMAGE_MAX))
    };
    let (mut w, mut h) = match (side("width"), side("height")) {
        (Some(w), Some(h)) => (w, h),
        (w, h) => match (doc.image_size(&src), w, h) {
            // 只写了一边的按原图比例补另一边；都没写时等比缩进 200×200。
            (Some((nw, nh)), Some(w), _) => (w, (w * nh / nw).min(IMAGE_MAX)),
            (Some((nw, nh)), _, Some(h)) => ((h * nw / nh).min(IMAGE_MAX), h),
            (Some((nw, nh)), None, None) => {
                let k = (IMAGE_BOX / nw).min(IMAGE_BOX / nh).min(1.0);
                (nw * k, nh * k)
            }
            (None, w, h) => {
                let s = w.or(h).unwrap_or(IMAGE_FALLBACK);
                (s, s)
            }
        },
    };
    // 旋转 90°/270° 时图片的占位宽高互换，旋转 0°/180° 不变。
    let rotation = image.get("rotation").and_then(|v| v.as_i64()).unwrap_or(0);
    if rotation.rem_euclid(180) != 0 {
        std::mem::swap(&mut w, &mut h);
    }
    let align = image.get("align").and_then(|a| a.as_str()).unwrap_or("top");
    Some(Picture {
        src,
        w,
        h,
        align: align.to_string(),
        video: false,
    })
}

/// 网页卡片（docs/format/02 §13.2）缓存在文件里的预览图。网页本身不内嵌，
/// 点链接图标用浏览器打开。只有远端地址、文件里没有图时不占位置。
fn preview_of(doc: &Document, topic: &mm_model::Topic) -> Option<Picture> {
    let card = topic
        .extra
        .get("extensions")?
        .as_array()?
        .iter()
        .find(|e| e.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.linkPreview"))?
        .get("content")?;
    let text = |key: &str| card.get(key).and_then(|v| v.as_str());
    let src = text("imageUrl").filter(|s| s.starts_with("xap:"))?;
    let (nw, nh) = doc.image_size(src)?;
    // 内嵌显示的卡片用文件里写的大小，缺省 480×271。
    let (w, h) = if text("mode") == Some("embed") {
        let side = |key: &str, fallback: f32| {
            card.get(key)
                .and_then(|v| v.as_f64())
                .map_or(fallback, |v| v as f32)
                .clamp(100.0, 1920.0)
        };
        (side("embedWidth", 480.0), side("embedHeight", 271.0))
    } else {
        (IMAGE_BOX, IMAGE_BOX)
    };
    let k = (w / nw).min(h / nh);
    Some(Picture {
        src: src.to_string(),
        w: nw * k,
        h: nh * k,
        align: "bottom".to_string(),
        video: text("embedMediaKind") == Some("video"),
    })
}

/// 主题盒子里的内容怎么摆。坐标相对内容区的左上角。
struct Content {
    size: crate::Size,
    text: Rect,
    markers: Vec<(String, f32, f32, f32)>,
    image: Option<PlacedImage>,
    numbering: Option<(String, Rect)>,
}

/// 横向相邻两项之间的间隔。
const GAP_X: f32 = 10.0;
/// 纵向相邻两项之间的间隔。
const GAP_Y: f32 = 12.0;
/// 文件没写图片尺寸时，按原图等比缩进这么大的方框（docs/format/06 §1.1）。
const IMAGE_BOX: f32 = 200.0;
/// 连原图尺寸也读不到（图片缺失、来源是网址）时用的边长。
const IMAGE_FALLBACK: f32 = 120.0;
const IMAGE_MAX: f32 = 4000.0;

/// 所有前缀在量字时就预留宽度。标记互相叠住半个字号，前面的画在上层
/// （docs/format/06 §1.1）。
fn prefix_width(count: usize, font_size: f32, number: Option<crate::Size>) -> (f32, f32, f32, f32) {
    let cell = font_size * 4. / 3.;
    let step = cell - font_size / 2.;
    let markers_w = if count == 0 {
        0.
    } else {
        cell + step * (count - 1) as f32 + GAP_X
    };
    let number_w = number.map_or(0., |size| size.w.min(300.) + GAP_X);
    (number_w + markers_w, number_w, step, cell)
}

fn content(
    picture: Option<Picture>,
    text: crate::Size,
    font_size: f32,
    numbering: Option<(&str, crate::Size)>,
    ids: Vec<String>,
    infos: Vec<&'static str>,
) -> Content {
    let (prefix, numbering_w, step, cell) =
        prefix_width(ids.len(), font_size, numbering.map(|(_, size)| size));
    let suffix = suffix_width(infos.len(), font_size);

    // 中心组：图片和标题。
    let (group, mut text_at, image_at) = match &picture {
        None => ((text.w, text.h), (0.0, 0.0), None),
        Some(Picture { w, h, align, .. }) => match align.as_str() {
            "left" | "right" => {
                let height = text.h.max(*h);
                let (image_x, text_x) = if align == "left" {
                    (0.0, w + GAP_X)
                } else {
                    (text.w + GAP_X, 0.0)
                };
                (
                    (w + GAP_X + text.w, height),
                    (text_x, (height - text.h) / 2.0),
                    Some((image_x, (height - h) / 2.0)),
                )
            }
            other => {
                let width = text.w.max(*w);
                let (image_y, text_y) = if other == "bottom" {
                    (text.h + GAP_Y, 0.0)
                } else {
                    (0.0, h + GAP_Y)
                };
                (
                    (width, h + GAP_Y + text.h),
                    ((width - text.w) / 2.0, text_y),
                    Some(((width - w) / 2.0, image_y)),
                )
            }
        },
    };

    // 标记对齐标题那一行，而不是整个中心组。
    let title_center = text_at.1 + text.h / 2.0;
    // 标记比标题高时，整个中心组往下让出位置。没有标记就不用让。
    let reach = if prefix > 0.0 {
        cell / 2.0
    } else if suffix > 0.0 {
        font_size / 2.0
    } else {
        0.0
    };
    let lift = if reach > 0.0 {
        (reach - title_center).max(0.0)
    } else {
        0.0
    };
    text_at = (text_at.0 + prefix, text_at.1 + lift);
    let markers = ids
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            (
                id,
                numbering_w + step * i as f32,
                title_center + lift - cell / 2.0,
                cell,
            )
        })
        // 信息图标在标题右侧，和标题那一行居中对齐。
        .chain(infos.into_iter().enumerate().map(|(i, id)| {
            (
                id.to_string(),
                prefix + group.0 + GAP_X + (font_size + INFO_GAP) * i as f32,
                title_center + lift - font_size / 2.0,
                font_size,
            )
        }))
        .collect();
    let image = picture.zip(image_at).map(|(picture, (x, y))| PlacedImage {
        src: picture.src,
        rect: Rect {
            x: x + prefix,
            y: y + lift,
            w: picture.w,
            h: picture.h,
        },
        video: picture.video,
    });
    let bottom = (group.1 + lift).max(title_center + lift + reach);
    let numbering_at = numbering.map(|(text, size)| {
        let w = size.w.min(300.);
        (
            text.to_string(),
            Rect {
                x: 0.0,
                y: title_center + lift - size.h / 2.0,
                w,
                h: size.h,
            },
        )
    });
    Content {
        size: crate::Size {
            w: prefix + group.0 + suffix,
            h: bottom,
        },
        text: Rect {
            x: text_at.0,
            y: text_at.1,
            w: text.w,
            h: text.h,
        },
        markers,
        image,
        numbering: numbering_at,
    }
}

// ---- 笔记与任务几何（P1 #219/#221/#238：布局输出渲染所需的真实几何）----

/// 内联提取 task 扩展 content 的宏：serde_json 不在本 crate 白名单里，
/// 不能在类型位置具名，固有方法链靠推断即可编译（与上方 position/markers 读取同理）。
macro_rules! task_ext {
    ($topic:expr) => {
        $topic
            .extra
            .get("extensions")?
            .as_array()?
            .iter()
            .find(|e| e.get("provider").and_then(|v| v.as_str()) == Some("org.xmind.ui.task"))?
            .get("content")?
    };
}

/// 笔记卡片文本最大宽度（pt）。超过则折行，最多 6 行，末行加省略号。
const NOTE_MAX_W: f32 = 260.0;
const NOTE_MAX_LINES: usize = 6;
const NOTE_PAD: f32 = 6.0;
const NOTE_GAP: f32 = 4.0;

/// 折行算法：按字宽估算（中日韩 1.0，其余 0.56），不依赖字体。
fn wrap_note_lines(raw: &str, font_size: f32) -> (Vec<String>, f32, f32) {
    let note_font = font_size * 0.78;
    let budget_units = NOTE_MAX_W / note_font;
    let mut lines: Vec<String> = Vec::new();
    let mut widest = 0.0f32;
    for logical in raw.split('\n') {
        let mut cur = String::new();
        let mut cur_w = 0.0f32;
        for ch in logical.chars() {
            let w = if (ch as u32) >= 0x2E80 { 1.0 } else { 0.56 };
            if cur_w + w > budget_units && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                widest = widest.max(cur_w);
                cur_w = 0.0;
            }
            cur.push(ch);
            cur_w += w;
        }
        lines.push(cur);
        widest = widest.max(cur_w);
    }
    let mut truncated = false;
    if lines.len() > NOTE_MAX_LINES {
        lines.truncate(NOTE_MAX_LINES);
        truncated = true;
    }
    if truncated && let Some(last) = lines.last_mut() {
        last.push('…');
    }
    let line_h = note_font * 1.35;
    (lines, widest * note_font, line_h)
}

/// 布局笔记卡片：矩形在主题盒子下方 NOTE_GAP 处。
fn place_note(raw: &str, measurer: &dyn TextMeasurer, font_size: f32, box_h: f32) -> PlacedNote {
    let (lines, text_w, line_h) = wrap_note_lines(raw, font_size);
    let text_w = lines
        .iter()
        .map(|line| measurer.measure(line, font_size * 0.78).w)
        .fold(text_w, f32::max);
    let w = (text_w + NOTE_PAD * 2.0).max(48.0);
    let h = lines.len() as f32 * line_h + NOTE_PAD * 2.0;
    PlacedNote {
        rect: Rect {
            x: 0.0,
            y: box_h + NOTE_GAP,
            w,
            h,
        },
        lines,
        line_height: line_h,
        text_x: NOTE_PAD,
        text_y: box_h + NOTE_GAP + NOTE_PAD,
    }
}

/// 任务信息行文本：`MM-DD → MM-DD · 40% · 负责人 · 创建者`。
/// 仅展示文件里真实存在的字段；创建者按画布设置隐藏。
fn task_row(topic: &mm_model::Topic, hide_creator: bool) -> Option<String> {
    let content = task_ext!(topic);
    let valid = content
        .get("status")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.is_empty())
        || content.get("progress").and_then(|v| v.as_f64()).is_some();
    if !valid {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let fmt_ms = |ms: u64| -> String {
        let days = mm_style::dates::civil_ms(i64::try_from(ms).unwrap_or(0)).div_euclid(86_400_000);
        let (_, m, d) = civil_from_days(days);
        format!("{m:02}-{d:02}")
    };
    let start = content.get("start").and_then(|v| v.as_u64());
    let due = content.get("due").and_then(|v| v.as_u64());
    match (start, due) {
        (Some(s), Some(d)) => parts.push(format!("{} → {}", fmt_ms(s), fmt_ms(d))),
        (Some(s), None) => parts.push(format!("{} →", fmt_ms(s))),
        (None, Some(d)) => parts.push(format!("→ {}", fmt_ms(d))),
        (None, None) => {}
    }
    if let Some(p) = content.get("progress").and_then(|v| v.as_f64()) {
        parts.push(format!("{}%", (p * 100.0).round() as i64));
    }
    if let Some(arr) = content.get("assignees").and_then(|v| v.as_array()) {
        let names: Vec<String> = arr
            .iter()
            .filter_map(|a| {
                a.as_str()
                    .map(str::to_string)
                    .or_else(|| a.get("name").and_then(|v| v.as_str()).map(str::to_string))
            })
            .collect();
        if !names.is_empty() {
            parts.push(names.join(","));
        }
    }
    if !hide_creator && let Some(creator) = content.get("creator").and_then(|v| v.as_str()) {
        parts.push(format!("创建者:{creator}"));
    }
    if parts.is_empty() {
        // 无日期无进度无人的纯待办仍给出一行状态，让 displayInTopic 有真实输出。
        let status = content
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("todo");
        parts.push(match status {
            "done" => "已完成".into(),
            "cancelled" => "已取消".into(),
            other => format!("待办（{other}）"),
        });
    }
    Some(parts.join(" · "))
}

fn topic_task_status(topic: &mm_model::Topic) -> Option<String> {
    let content = task_ext!(topic);
    content.get("status")?.as_str().map(str::to_string)
}

fn topic_task_progress(topic: &mm_model::Topic) -> Option<f32> {
    let content = task_ext!(topic);
    content.get("progress")?.as_f64().map(|v| v as f32)
}

fn topic_task_priority(topic: &mm_model::Topic) -> Option<u8> {
    let content = task_ext!(topic);
    content
        .get("priority")?
        .as_u64()
        .and_then(|v| u8::try_from(v).ok())
}

/// 高亮集合命中判断：done 只算真正完成，cancelled 两个过滤器都不算（独立第三态）。
fn highlight_matches(topic: &mm_model::Topic, filter: &str) -> bool {
    let Some(content) = topic
        .extra
        .get("extensions")
        .and_then(|e| e.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|e| e.get("provider").and_then(|v| v.as_str()) == Some("org.xmind.ui.task"))
                .and_then(|e| e.get("content"))
        })
    else {
        return false;
    };
    let status = content.get("status").and_then(|v| v.as_str());
    if status == Some("cancelled") {
        return false;
    }
    let done = status == Some("done")
        || content
            .get("progress")
            .and_then(|v| v.as_f64())
            .is_some_and(|p| p >= 1.0);
    match filter {
        "done" => done,
        "todo" => !done,
        _ => true,
    }
}

/// Howard Hinnant 算法：从 1970-01-01 起的整日数换算为公历 `(年, 月, 日)`。
/// 与 export/gantt.rs 中的实现一致（纯函数、无依赖）。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

/// 仅排版时汇总真实标记，不往上级数据里写。折叠分支照算，每个上级至多取八种。
fn inherited_markers(
    doc: &Document,
    root: TopicKey,
) -> std::collections::HashMap<TopicKey, Vec<String>> {
    let mut out = std::collections::HashMap::<TopicKey, Vec<String>>::new();
    let keys = doc.walk(root).collect::<Vec<_>>();
    for k in keys.into_iter().rev() {
        let Some(node) = doc.topic(k) else {
            continue;
        };
        let mut found = Vec::<String>::new();
        for &child in node.children() {
            let Some(t) = doc.topic(child) else {
                continue;
            };
            let own = t
                .extra
                .get("markers")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v["markerId"].as_str());
            let down = out.get(&child).into_iter().flatten().map(String::as_str);
            for id in own.chain(down) {
                if !found.iter().any(|v| v == id) {
                    found.push(id.to_owned());
                }
                if found.len() >= 8 {
                    break;
                }
            }
            if found.len() >= 8 {
                break;
            }
        }
        if !found.is_empty() {
            out.insert(k, found);
        }
    }
    out
}
