//! 主题的创建和修改时间：状态栏里看选中的，过滤面板里按最近改动找。

use crate::i18n::tr;
use crate::{App, versions};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

/// 过滤面板里最多列几个最近改过的主题。
const LISTED: usize = 8;

type Stamp = (u64, u64, usize);

/// 查一次要看整张图，文档和选中的主题没变就不再查。
#[derive(Default)]
pub(crate) struct Times {
    selected: Option<(Stamp, String, Value)>,
    recent: Option<(Stamp, Vec<Recent>)>,
}

#[derive(Clone)]
pub(crate) struct Recent {
    pub topic: String,
    pub title: String,
    pub at: i64,
}

/// 毫秒时间写成「几分钟前」。
pub(crate) fn ago(ms: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let at = u64::try_from(ms / 1000).unwrap_or(0);
    versions::age(now.saturating_sub(at))
}

impl App {
    fn time_stamp(&self) -> Stamp {
        (self.epoch, self.session.doc().revision(), self.sheet)
    }

    /// 选中的主题什么时候建的、改的。不知道就不写。
    pub(crate) fn selected_times(&mut self) -> Option<String> {
        let id = self.selected_id()?;
        let stamp = self.time_stamp();
        let known = &self.times.selected;
        if known
            .as_ref()
            .is_none_or(|(s, i, _)| *s != stamp || *i != id)
        {
            let args = json!({"topic": id}).as_object().cloned()?;
            let value = self.session.run("topic.times", &args).unwrap_or_default();
            self.times.selected = Some((stamp, id, value));
        }
        let (_, _, value) = self.times.selected.as_ref()?;
        let part = |name: &str, key: &str| Some(format!("{name} {}", ago(value[key].as_i64()?)));
        let parts: Vec<String> = [("创建时间", "created"), ("修改时间", "modified")]
            .into_iter()
            .filter_map(|(name, key)| part(tr(name), key))
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    /// 最近改过的主题，新的在前。
    pub(crate) fn recent_topics(&mut self) -> Vec<Recent> {
        let stamp = self.time_stamp();
        if let Some((_, rows)) = self.times.recent.as_ref().filter(|(s, _)| *s == stamp) {
            return rows.clone();
        }
        let args = json!({"sheet": self.sheet, "limit": LISTED});
        let args = args.as_object().cloned().unwrap_or_default();
        let found = self.session.run("topic.recent", &args).unwrap_or_default();
        let row = |t: &Value| {
            Some(Recent {
                topic: t["topic"].as_str()?.to_owned(),
                title: crate::listed_title(t["title"].as_str()?),
                at: t["modified"].as_i64()?,
            })
        };
        let rows: Vec<Recent> = found["topics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(row)
            .collect();
        self.times.recent = Some((stamp, rows.clone()));
        rows
    }
}
