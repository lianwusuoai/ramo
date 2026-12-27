//! 只在排版时处理书写方向。编辑、复制和读写文件均使用原始逻辑顺序。
use unicode_bidi::{BidiClass, Direction, ParagraphBidiInfo, bidi_class, get_base_direction};

pub fn rtl_base(line: &str) -> bool {
    !line.is_ascii() && get_base_direction(line) == Direction::Rtl
}

pub fn has_rtl(text: &str) -> bool {
    !text.is_ascii()
        && text
            .chars()
            .any(|c| c >= '\u{590}' && matches!(bidi_class(c), BidiClass::AL | BidiClass::R))
}

/// egui 的字形引擎按每段第一个强方向字符决定整段的方向。先按 Unicode
/// 双向规则划分，再按视觉顺序提交各段。阿拉伯字母仍由原排字器连写。
pub fn for_display(text: &str, mut emit: impl FnMut(&str)) {
    if !has_rtl(text) {
        emit(text);
        return;
    }
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        if !body.is_empty() {
            let info = ParagraphBidiInfo::new(body, None);
            let (levels, ranges) = info.visual_runs(0..body.len());
            for range in ranges {
                let rtl = levels[range.start].is_rtl();
                let run = &body[range];
                if rtl && !has_rtl(run) {
                    // 被数字或英文隔开的纯标点段没有强方向字，字形引擎会将其
                    // 当作西文。只对这种显示片段补足顺序与成对括号的镜像。
                    let shown: String = run
                        .chars()
                        .rev()
                        .map(|ch| match ch {
                            '(' => ')',
                            ')' => '(',
                            '[' => ']',
                            ']' => '[',
                            '{' => '}',
                            '}' => '{',
                            '<' => '>',
                            '>' => '<',
                            '«' => '»',
                            '»' => '«',
                            other => other,
                        })
                        .collect();
                    emit(&shown);
                } else {
                    emit(run);
                }
            }
        }
        if line.ends_with('\n') {
            emit("\n");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_lines_preserve_numbers_and_line_boundaries() {
        let mut pieces = Vec::new();
        for_display("العدد: 12.50\nQ3\n\nتقرير (Q3).", |p| {
            pieces.push(p.to_string())
        });
        assert_eq!(
            pieces,
            [
                "12.50",
                "العدد: ",
                "\n",
                "Q3",
                "\n",
                "\n",
                ".(",
                "Q3",
                "تقرير ("
            ]
        );
        assert!(rtl_base("12 – كتاب"));
        assert!(!rtl_base("Q3: كتاب"));
    }
}
