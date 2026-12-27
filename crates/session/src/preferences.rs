use crate::{CommandError, Session, store};
use serde_json::{Map, Value};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// 自建主题、教过的词都存在设置里，一套主题就有好几千字节，所以给得宽一些。
const MAX_SIZE: usize = 4 * 1024 * 1024;

/// 未绑定路径时只保存在会话内。
#[derive(Clone, Debug, Default)]
pub(crate) struct Preferences {
    system_language: Option<&'static str>,
    path: Option<PathBuf>,
    data: Map<String, Value>,
}

impl Preferences {
    /// 偏好设置文件所在的文件夹。
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.path.as_deref().and_then(Path::parent)
    }
}

/// 从指定路径读取偏好设置文件。
/// 文件不存在时返回空 Map；超过 `MAX_SIZE` 时返回错误；
/// 反序列化失败时返回错误，绝不忽略坏配置。
fn read(path: &Path) -> Result<Map<String, Value>, CommandError> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Map::new());
        }
        Err(e) => return Err(e.into()),
    };

    let mut buf = Vec::new();
    file.take(MAX_SIZE as u64 + 1).read_to_end(&mut buf)?;

    if buf.len() > MAX_SIZE {
        return Err(CommandError::Io("偏好设置文件超过 4 MB".to_string()));
    }

    let map: Map<String, Value> =
        serde_json::from_slice(&buf).map_err(|e| CommandError::Io(e.to_string()))?;
    Ok(map)
}

/// 只用于新建内容。打开文件、切换语言和撤销时绝不重写已有标题。
pub(crate) struct NewNames {
    /// 模板内容用哪一列译文：0 简体、1 繁体、2 英文。
    pub template_column: usize,
    pub sheet: &'static str,
    pub central: &'static str,
    pub main: &'static str,
    pub sub: &'static str,
    pub blank: &'static str,
    pub floating: &'static str,
    pub callout: &'static str,
    pub summary: &'static str,
}

impl NewNames {
    pub fn for_language(code: &str) -> Self {
        let [sheet, central, main, sub, blank, floating, callout, summary] = match code {
            "zh-TW" => [
                "畫布",
                "中心主題",
                "分支主題",
                "子主題",
                "空白心智圖",
                "自由主題",
                "標註",
                "概要",
            ],
            "en" => [
                "Sheet",
                "Central Topic",
                "Main Topic",
                "Subtopic",
                "Blank Map",
                "Floating Topic",
                "Callout",
                "Summary",
            ],
            "ja" => [
                "シート",
                "中心トピック",
                "メイントピック",
                "サブトピック",
                "空白のマップ",
                "フローティングトピック",
                "吹き出し",
                "要約",
            ],
            "ko" => [
                "시트",
                "중심 주제",
                "주요 주제",
                "하위 주제",
                "빈 맵",
                "자유 주제",
                "설명선",
                "요약",
            ],
            "de" => [
                "Blatt",
                "Zentralthema",
                "Hauptthema",
                "Unterthema",
                "Leere Map",
                "Freies Thema",
                "Hinweis",
                "Zusammenfassung",
            ],
            "fr" => [
                "Feuille",
                "Sujet central",
                "Sujet principal",
                "Sous-sujet",
                "Carte vierge",
                "Sujet flottant",
                "Bulle",
                "Résumé",
            ],
            "es" => [
                "Hoja",
                "Tema central",
                "Tema principal",
                "Subtema",
                "Mapa en blanco",
                "Tema flotante",
                "Llamada",
                "Resumen",
            ],
            "pt" => [
                "Folha",
                "Tópico central",
                "Tópico principal",
                "Subtópico",
                "Mapa em branco",
                "Tópico flutuante",
                "Chamada",
                "Resumo",
            ],
            "ru" => [
                "Лист",
                "Центральная тема",
                "Главная тема",
                "Подтема",
                "Пустая карта",
                "Плавающая тема",
                "Выноска",
                "Сводка",
            ],
            "it" => [
                "Foglio",
                "Tema centrale",
                "Tema principale",
                "Sottoargomento",
                "Mappa vuota",
                "Tema libero",
                "Richiamo",
                "Riepilogo",
            ],
            "nl" => [
                "Blad",
                "Centraal onderwerp",
                "Hoofdonderwerp",
                "Subonderwerp",
                "Lege kaart",
                "Zwevend onderwerp",
                "Tekstballon",
                "Samenvatting",
            ],
            "th" => [
                "แผ่นงาน",
                "หัวข้อกลาง",
                "หัวข้อหลัก",
                "หัวข้อย่อย",
                "แผนผังเปล่า",
                "หัวข้ออิสระ",
                "คำอธิบาย",
                "สรุป",
            ],
            "vi" => [
                "Trang",
                "Chủ đề trung tâm",
                "Chủ đề chính",
                "Chủ đề con",
                "Sơ đồ trống",
                "Chủ đề tự do",
                "Chú thích",
                "Tóm tắt",
            ],
            "id" => [
                "Lembar",
                "Topik pusat",
                "Topik utama",
                "Subtopik",
                "Peta kosong",
                "Topik bebas",
                "Keterangan",
                "Ringkasan",
            ],
            _ => [
                "画布",
                "中心主题",
                "分支主题",
                "细分主题",
                "空白导图",
                "自由主题",
                "标注",
                "概要",
            ],
        };
        let template_column = match code {
            "zh-CN" => 0,
            "zh-TW" => 1,
            _ => 2,
        };
        Self {
            template_column,
            sheet,
            central,
            main,
            sub,
            blank,
            floating,
            callout,
            summary,
        }
    }
}

impl Session {
    /// 宿主提供已解析的系统语言，不写配置文件。用户的显式选择仍由 pref.language 控制。
    pub fn set_system_language(&mut self, code: &'static str) {
        self.prefs.system_language = Some(code);
    }

    pub(crate) fn new_names(&self) -> NewNames {
        NewNames::for_language(self.language_code())
    }

    /// 现在用的界面语言，如 `zh-CN`。
    pub(crate) fn language_code(&self) -> &str {
        match self.preference("language").and_then(Value::as_str) {
            Some(code) if code != "auto" => code,
            _ => self.prefs.system_language.unwrap_or("zh-CN"),
        }
    }

    /// 绑定桌面配置路径。读取失败时保留现有偏好，后续保存仍须先读回原文件。
    pub fn load_preferences(&mut self, path: PathBuf) -> Result<(), CommandError> {
        let data = read(&path);
        self.prefs.path = Some(path);
        self.prefs.data = data?;
        // 程序一启动就在的那张空白导图，也按设置套上风格。
        if self.is_untouched_blank() {
            self.dress_new();
        }
        self.apply_default_zoom();
        Ok(())
    }

    /// 同上，但文件内容坏了时把它改名留在原处，换一份新的重新开始，返回留下的文件。
    /// 否则之后改任何设置都会失败，用户也不知道该去删哪个文件。
    pub fn load_or_reset_preferences(
        &mut self,
        path: PathBuf,
    ) -> Result<Option<PathBuf>, CommandError> {
        let Err(error) = self.load_preferences(path.clone()) else {
            return Ok(None);
        };
        // 没有权限之类的读不出来，不是内容坏了，不去动它。
        if std::fs::read(&path).is_err() {
            return Err(error);
        }
        let kept = (1..100)
            .map(|n| path.with_extension(format!("damaged-{n}.json")))
            .find(|kept| !kept.exists())
            .ok_or(error)?;
        std::fs::rename(&path, &kept)?;
        self.load_preferences(path)?;
        Ok(Some(kept))
    }

    pub fn always_guideline(&self) -> bool {
        self.prefs
            .data
            .get("guideline")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn show_guideline(&self) -> bool {
        self.always_guideline() || self.view().smart_guideline
    }

    /// 读取 addTopicButton 偏好值，默认 true。
    pub fn add_topic_button(&self) -> bool {
        self.prefs
            .data
            .get("addTopicButton")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    /// 启动时要不要自动看一眼有没有新版本，默认要。
    pub fn update_reminder(&self) -> bool {
        self.prefs
            .data
            .get("updateReminder")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    /// 用户选了「跳过这一版」的版本号。
    pub fn skipped_update(&self) -> Option<&str> {
        self.prefs.data.get("skippedUpdate")?.as_str()
    }

    /// 现在该不该自动查一次更新（`now` 是 1970 年以来的秒数）。该查就当场记下时间，
    /// 所以没联上网也不会反复去试。记不下来就不查，免得每次启动都联网。
    pub fn claim_update_check(&mut self, now: u64) -> bool {
        const DAY: u64 = 24 * 60 * 60;
        if self.prefs.path.is_none() || !self.update_reminder() {
            return false;
        }
        let last = self
            .prefs
            .data
            .get("updateCheckedAt")
            .and_then(Value::as_u64);
        // 上次的时间比现在还晚，说明系统时钟调过，照常查。
        if last.is_some_and(|last| last <= now && now - last < DAY) {
            return false;
        }
        self.set_preference("updateCheckedAt", now.into()).is_ok()
    }

    pub(crate) fn preference(&self, key: &str) -> Option<&Value> {
        self.prefs.data.get(key)
    }

    /// 只读读取偏好键值（L6 桌面按键分派 hook 需要读取自定义快捷键映射）。
    pub fn preference_value(&self, key: &str) -> Option<&Value> {
        self.prefs.data.get(key)
    }

    pub(crate) fn prefs_dir(&self) -> Option<PathBuf> {
        self.prefs
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    /// 设置单个偏好键值。
    /// 绑定路径时先重新读取文件合并其它键再插入新键，
    /// 序列化后检查长度限制，创建父目录并原子写入，
    /// 全部成功才替换内存数据，失败时原内存不变。
    pub(crate) fn set_preference(&mut self, key: &str, value: Value) -> Result<(), CommandError> {
        self.update_preferences(|prefs| {
            prefs.insert(key.to_owned(), value);
        })
    }

    /// 一条命令的全部偏好修改共用一次原子写入，不能留下半次重置或切换。
    pub(crate) fn update_preferences(
        &mut self,
        change: impl FnOnce(&mut Map<String, Value>),
    ) -> Result<(), CommandError> {
        let mut new_map = match &self.prefs.path {
            Some(path) => read(path)?,
            None => self.prefs.data.clone(),
        };
        change(&mut new_map);

        if let Some(path) = &self.prefs.path {
            let bytes =
                serde_json::to_vec(&new_map).map_err(|e| CommandError::Io(e.to_string()))?;
            if bytes.len() > MAX_SIZE {
                return Err(CommandError::Io("偏好设置超过 4 MB".to_string()));
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            store::write_atomic(path, &bytes)?;
        }

        self.prefs.data = new_map;
        Ok(())
    }
}

impl Session {
    pub const DEFAULT_ZOOMS: [usize; 7] = [50, 80, 100, 120, 150, 200, 300];

    pub fn default_zoom(&self) -> usize {
        self.prefs
            .data
            .get("defaultZoom")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .filter(|v| Self::DEFAULT_ZOOMS.contains(v))
            .unwrap_or(100)
    }

    pub(crate) fn apply_default_zoom(&mut self) {
        let z = self.default_zoom();
        self.zoom = z as f64 / 100.0;
    }
}

impl Session {
    /// 外观模式合法值列表，供读取与写入共享
    pub(crate) const APPEARANCES: [&'static str; 3] = ["auto", "default", "dark"];

    /// 返回当前外观模式字符串。
    /// "auto" 跟随系统，"default" 浅色，"dark" 深色。
    /// 坏值或空缺回退 "auto"。
    pub fn appearance(&self) -> &str {
        self.prefs
            .data
            .get("appearance")
            .and_then(Value::as_str)
            .filter(|v| Self::APPEARANCES.contains(v))
            .unwrap_or("auto")
    }
}

impl Session {
    pub(crate) const FLOATING_MODES: [&'static str; 3] = ["always", "reclick", "never"];

    pub fn floating_toolbar_mode(&self) -> &str {
        self.prefs
            .data
            .get("floatingToolbar")
            .and_then(Value::as_str)
            .filter(|m| Self::FLOATING_MODES.contains(m))
            .unwrap_or("always")
    }
}

/// 这次启动和上次比有什么不同。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    /// 第一次用。
    First,
    /// 换了新版本后第一次打开。
    Updated,
    Same,
}

impl Session {
    /// 记下当前版本，返回是不是第一次用、是不是刚更新。没绑定偏好文件时不算。
    pub fn note_launch(&mut self, version: &str) -> Launch {
        if self.prefs.path.is_none() {
            return Launch::Same;
        }
        let known = !self.prefs.data.is_empty();
        let last = self.preference("lastVersion").and_then(Value::as_str);
        if last == Some(version) {
            return Launch::Same;
        }
        // 记不下来就当没变过，免得每次启动都提示。
        if self.set_preference("lastVersion", version.into()).is_err() {
            return Launch::Same;
        }
        if known {
            Launch::Updated
        } else {
            Launch::First
        }
    }
}
