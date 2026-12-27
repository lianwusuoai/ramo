//! 保存全部标签页：有位置的直接存，没有位置的逐份问存到哪里，最后说清楚哪几份没存成。

use crate::App;
use crate::i18n::{explain, message, tr};
use serde_json::{Value, json};

impl App {
    pub(crate) fn save_all(&mut self) {
        let Some(result) = self.run("file.saveAll", json!({})) else {
            return;
        };
        let current = self.session.tab_index();
        let mut saved = result["saved"].as_array().map_or(0, Vec::len);
        let mut left: Vec<String> = Vec::new();
        for item in result["failed"].as_array().into_iter().flatten() {
            let path = std::path::Path::new(item["path"].as_str().unwrap_or_default());
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let reason = explain(item["reason"].as_str().unwrap_or_default());
            left.push(format!("{name}：{reason}"));
        }
        // 先切过去再问，让人看见正在给哪一份起名字。取消一次就不再接着问。
        let mut asking = true;
        let unnamed = result["unnamed"].as_array().into_iter().flatten();
        for index in unnamed.filter_map(Value::as_u64) {
            let shown = asking
                && self
                    .run("file.newTab", json!({ "activateIndex": index }))
                    .is_some();
            if shown && self.save_as() {
                saved += 1;
            } else {
                asking = false;
                left.push(self.tab_title(index as usize));
            }
        }
        self.run("file.newTab", json!({ "activateIndex": current }));
        self.status = Some(match (saved, left.len()) {
            (0, 0) => tr("没有需要保存的修改").into(),
            (n, 0) => message("已保存 {} 份", &[&n]),
            (n, m) => message("已保存 {} 份，还有 {} 份没有保存", &[&n, &m]),
        });
        if !left.is_empty() {
            self.show_result("file.saveAll", &json!({ "unsaved": left }));
        }
    }

    /// 标签页的中心主题。
    fn tab_title(&self, index: usize) -> String {
        let tab = self.session.tabs().nth(index);
        tab.and_then(|t| t.doc().topic(t.doc().sheets().first()?.root))
            .map(|t| t.title_str().to_string())
            .unwrap_or_default()
    }
}
