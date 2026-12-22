//! 导出文件里由软件写上去的词（表头、图例标题等），跟着界面语言走。

use crate::Session;

/// 第一行是语言代码，第一列是简体中文，也是查找用的键。
const TABLE: &str = include_str!("../../locales/export.tsv");

impl Session {
    /// `zh` 在当前界面语言里的写法；表里没有就原样返回。
    pub(crate) fn export_word(&self, zh: &'static str) -> &'static str {
        let mut lines = TABLE.lines();
        let code = self.language_code();
        let column = lines
            .next()
            .and_then(|head| head.split('\t').position(|c| c == code))
            .unwrap_or(0);
        lines
            .find(|line| line.split('\t').next() == Some(zh))
            .and_then(|line| line.split('\t').nth(column))
            .unwrap_or(zh)
    }

    pub(crate) fn gantt_words(&self) -> mm_export::GanttWords {
        mm_export::GanttWords {
            heading: self.export_word("甘特图"),
            task: self.export_word("任务"),
            date: self.export_word("日期"),
            progress: self.export_word("进度"),
            empty: self.export_word("这张画布还没有任务"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个用到的词都要有 15 种写法，代码里用到的键都要在表里。
    #[test]
    fn every_exported_word_is_translated() {
        let rows: Vec<Vec<&str>> = TABLE.lines().map(|l| l.split('\t').collect()).collect();
        assert!(
            rows.iter()
                .all(|r| r.len() == 15 && r.iter().all(|c| !c.is_empty()))
        );
        let used = [
            include_str!("office.rs"),
            include_str!("export_words.rs"),
            include_str!("export_helpers.rs"),
            include_str!("task_ext.rs"),
        ];
        for source in used {
            for part in source.split("export_word(\"").skip(1) {
                let key = part.split('"').next().unwrap_or_default();
                assert!(
                    key.contains("\\") || rows.iter().any(|r| r[0] == key),
                    "表里没有 {key}"
                );
            }
        }
    }
}
