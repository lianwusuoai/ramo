//! 在笔记编辑器内显示代码块。只改排字，围栏、缩进、光标和拼写标记原样留在笔记里。
use eframe::egui::{FontFamily, epaint::text::ByteIndex, text::LayoutJob};

/// 笔记里能点的样式：显示名和写在行首（或两边）的记号，和 Markdown 一样。
pub(crate) const STYLES: &[(&str, &str)] = &[
    ("大标题", "# "),
    ("小标题", "## "),
    ("引用", "> "),
    ("重点", "**"),
    ("正文", ""),
];

/// 给光标所在的那一行换样式。
pub(crate) fn put(text: &mut String, caret: Option<usize>, style: &str) {
    let at = caret.unwrap_or(usize::MAX);
    let byte = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    let start = text[..byte].rfind('\n').map_or(0, |i| i + 1);
    let end = text[byte..].find('\n').map_or(text.len(), |i| byte + i);
    let line = &text[start..end];
    let bare = line.trim_start_matches(['#', '>']).trim_start();
    let bare = bare
        .strip_prefix("**")
        .and_then(|b| b.strip_suffix("**"))
        .unwrap_or(bare);
    let next = match style {
        "**" => format!("**{bare}**"),
        _ => format!("{style}{bare}"),
    };
    text.replace_range(start..end, &next);
}

/// 标题、引用和重点按样子显示，记号照样看得见。
fn styles(job: &mut LayoutJob) {
    let mut ranges: Vec<(usize, usize, f32, bool)> = Vec::new();
    let mut offset = 0;
    for line in job.text.split_inclusive('\n') {
        let (size, faint) = match line {
            l if l.starts_with("# ") => (1.45, false),
            l if l.starts_with("## ") => (1.2, false),
            l if l.starts_with("> ") => (1.0, true),
            l if l.trim_end().len() > 4 && l.starts_with("**") && l.trim_end().ends_with("**") => {
                (1.08, false)
            }
            _ => (0.0, false),
        };
        if size > 0.0 {
            ranges.push((offset, offset + line.len(), size, faint));
        }
        offset += line.len();
    }
    if ranges.is_empty() {
        return;
    }
    for section in std::mem::take(&mut job.sections) {
        let mut at = section.byte_range.start.0;
        let end = section.byte_range.end.0;
        while at < end {
            let hit = ranges.iter().find(|r| r.1 > at);
            let (stop, look) = match hit {
                Some(r) if r.0 <= at => (r.1.min(end), Some(r)),
                Some(r) => (r.0.min(end), None),
                None => (end, None),
            };
            let mut part = section.clone();
            part.byte_range = ByteIndex(at)..ByteIndex(stop);
            if let Some((.., size, faint)) = look {
                part.format.font_id.size *= size;
                if *faint {
                    part.format.italics = true;
                    part.format.color = part.format.color.gamma_multiply(0.75);
                }
            }
            job.sections.push(part);
            at = stop;
        }
    }
}

pub(crate) fn format(job: &mut LayoutJob) {
    styles(job);
    if !job.text.contains("```") && !job.text.contains("~~~") {
        return;
    }
    // 与 Markdown 导入相同，关闭围栏须同字符且不短于打开围栏。
    let mut starts = Vec::new();
    let mut fence = None;
    let mut offset = 0;
    for line in job.text.split_inclusive('\n') {
        let rest = line.trim_start_matches([' ', '\t']);
        if let Some((marker, len)) = fence {
            let run = rest.bytes().take_while(|&ch| ch == marker).count();
            if run >= len && rest[run..].trim().is_empty() {
                starts.push(offset + line.len());
                fence = None;
            }
        } else if let Some(&marker @ (b'`' | b'~')) = rest.as_bytes().first() {
            let run = rest.bytes().take_while(|&ch| ch == marker).count();
            if run >= 3 {
                starts.push(offset);
                fence = Some((marker, run));
            }
        }
        offset += line.len();
    }
    if starts.is_empty() {
        return;
    }
    // 拼写检查已把文字按字节分段，沿着围栏的边界再切一次，保留每段的下划线。
    let mut boundaries = starts.into_iter().map(ByteIndex).peekable();
    let mut code = false;
    for section in std::mem::take(&mut job.sections) {
        let mut at = section.byte_range.start;
        while at < section.byte_range.end {
            while boundaries.peek().is_some_and(|&edge| edge <= at) {
                code = !code;
                boundaries.next();
            }
            let end = boundaries
                .peek()
                .copied()
                .unwrap_or(section.byte_range.end)
                .min(section.byte_range.end);
            let mut part = section.clone();
            part.byte_range = at..end;
            if code {
                part.format.font_id.family = FontFamily::Monospace;
            }
            job.sections.push(part);
            at = end;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn fences_keep_positions_spacing_and_spelling_marks() {
        let text = "前言\n````rs\n    let abcd = 2;\n```\n````\n~~~\nx\n~~~\n结尾\n```\ny";
        let start = text.find("abcd").unwrap();
        let range = start..start + 4;
        let mut job = crate::spelling::job(
            text,
            std::slice::from_ref(&range),
            &egui::FontId::proportional(14.),
            egui::Color32::BLACK,
            300.,
        );
        format(&mut job);
        let mut joined = String::new();
        for section in &job.sections {
            joined.push_str(&job.text[section.byte_range.start.0..section.byte_range.end.0]);
            assert_eq!(
                section.format.underline.width > 0.,
                (section.byte_range.start.0..section.byte_range.end.0) == range
            );
        }
        assert_eq!(joined, text);
        for (word, mono) in [
            ("前言", false),
            ("    let", true),
            ("abcd", true),
            ("x", true),
            ("结尾", false),
            ("y", true),
        ] {
            let at = text.find(word).unwrap();
            let section = job
                .sections
                .iter()
                .find(|s| s.byte_range.contains(&ByteIndex(at)))
                .unwrap();
            assert_eq!(
                section.format.font_id.family == FontFamily::Monospace,
                mono,
                "{word}"
            );
        }
    }
}
