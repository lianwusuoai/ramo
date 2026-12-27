//! 在笔记编辑器内显示代码块。只改排字，围栏、缩进、光标和拼写标记原样留在笔记里。
use eframe::egui::{FontFamily, epaint::text::ByteIndex, text::LayoutJob};

pub(crate) fn format(job: &mut LayoutJob) {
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
