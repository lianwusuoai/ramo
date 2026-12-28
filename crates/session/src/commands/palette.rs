//! 本项目原创色板。字段依据 real 中的 clockwise-summary 样本，切换行为未经原版确认。
use super::fields::{Owner, object_field, set_field, unknown_shape};
use super::palette_table::GENERATED;
use super::{CommandError, Session};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    pub paper: &'static str,
    pub ink: &'static str,
    pub main: &'static str,
    pub lines: &'static str,
}

/// 全部内置配色：先是逐个挑的一组，再是按色系生成的四种深浅。
pub const PALETTES: &[Palette] = &ALL;

const ALL: [Palette; PICKED.len() + GENERATED.len()] = {
    let mut all = [PICKED[0]; PICKED.len() + GENERATED.len()];
    let mut i = 0;
    while i < all.len() {
        all[i] = if i < PICKED.len() {
            PICKED[i]
        } else {
            GENERATED[i - PICKED.len()]
        };
        i += 1;
    }
    all
};

/// 配色的分组，按界面上的顺序。
pub const PALETTE_GROUPS: [&str; 5] = ["精选", "白底", "浅底", "浓彩", "深底"];

const PICKED: &[Palette] = &[
    Palette {
        id: "bay",
        name: "海湾",
        paper: "#f0f5fa",
        ink: "#1a2a3a",
        main: "#cce6fa",
        lines: "#2277ac #138687 #5765ad #b16636",
    },
    Palette {
        id: "mist",
        name: "松雾",
        paper: "#f2f7f4",
        ink: "#1a2e22",
        main: "#ccebd7",
        lines: "#2c8558 #537831 #207779 #97732a",
    },
    Palette {
        id: "clay",
        name: "陶土",
        paper: "#faf3ef",
        ink: "#3a2a1a",
        main: "#f6d9c8",
        lines: "#b54936 #965078 #b57222 #576e86",
    },
    Palette {
        id: "ink",
        name: "水墨",
        paper: "#fafaf8",
        ink: "#26282b",
        main: "#e3e4e1",
        lines: "#5b6066 #8a4b3a #4a6b62 #7a6a3f",
    },
    Palette {
        id: "berry",
        name: "浆果",
        paper: "#fdf4f8",
        ink: "#4a1230",
        main: "#f8d3e3",
        lines: "#b8346e #7d4bb0 #c2552f #2f7f8f",
    },
    Palette {
        id: "citrus",
        name: "柑橘",
        paper: "#fffaf0",
        ink: "#4a2a06",
        main: "#ffe2b0",
        lines: "#c2620a #93720a #5a8020 #b5452f",
    },
    Palette {
        id: "sky",
        name: "晴空",
        paper: "#f3f9ff",
        ink: "#0e2c4f",
        main: "#cfe4ff",
        lines: "#1f6fd1 #0f85a0 #6a5fd0 #c0567a",
    },
    Palette {
        id: "orchid",
        name: "兰紫",
        paper: "#f8f5fd",
        ink: "#2f1d52",
        main: "#e2d6f8",
        lines: "#7549c4 #b0418f #3d72c4 #a3662a",
    },
    Palette {
        id: "meadow",
        name: "草甸",
        paper: "#f7faee",
        ink: "#25340d",
        main: "#dcebb8",
        lines: "#5b8514 #2f8a5a #a0740f #4c78a8",
    },
    Palette {
        id: "harbor",
        name: "港口",
        paper: "#f2f8f8",
        ink: "#0f3238",
        main: "#c5e6e6",
        lines: "#12808a #2c69a8 #b0602f #6c7a1f",
    },
    Palette {
        id: "brick",
        name: "红砖",
        paper: "#fcf5f3",
        ink: "#451812",
        main: "#f5cec5",
        lines: "#b83a28 #a8641a #7a4f8f #3f7a6a",
    },
    Palette {
        id: "sand",
        name: "沙丘",
        paper: "#fbf8f1",
        ink: "#3b3020",
        main: "#ecdfc4",
        lines: "#957038 #ad5538 #5f7d4a #5574a0",
    },
    Palette {
        id: "candy",
        name: "糖果",
        paper: "#fffafd",
        ink: "#33204a",
        main: "#ffe0ee",
        lines: "#d0417f #7a5ae0 #0c8896 #b96a08",
    },
    Palette {
        id: "night",
        name: "夜航",
        paper: "#161b26",
        ink: "#dfe8f7",
        main: "#2b3850",
        lines: "#6fa8ff #5fd0b5 #ffb56b #e58ad0",
    },
    Palette {
        id: "forest-night",
        name: "林夜",
        paper: "#141d19",
        ink: "#dff0e6",
        main: "#28402f",
        lines: "#7cd39a #d9c65c #6fc3d8 #f09a7a",
    },
    Palette {
        id: "ember",
        name: "余烬",
        paper: "#1f1714",
        ink: "#f7e6dc",
        main: "#47291f",
        lines: "#ff9166 #ffc65c #e57fa0 #8fc0e0",
    },
];

/// 一套配色的四样东西，内置和自定义的配色都换成它再上色。
pub(super) struct Colors {
    pub paper: String,
    pub ink: String,
    pub main: String,
    pub lines: String,
}

impl Palette {
    /// 属于 [`PALETTE_GROUPS`] 里的哪一组。
    pub fn group(&self) -> &'static str {
        self.name.split_once('·').map_or("精选", |(_, group)| group)
    }

    pub(super) fn colors(&self) -> Colors {
        Colors {
            paper: self.paper.into(),
            ink: self.ink.into(),
            main: self.main.into(),
            lines: self.lines.into(),
        }
    }
}

/// 给画布风格换颜色，形状、线形和字体不动。
pub(super) fn recolor(
    s: &mut Session,
    index: usize,
    id: Option<&str>,
    colors: &Colors,
) -> Result<bool, CommandError> {
    let owner = Owner::Sheet(index);
    let mut theme = load_theme(s, owner)?;
    paint(&mut theme, colors)?;
    if let (Some(id), Some(map)) = (id, theme.as_object_mut()) {
        map.insert("colorThemeId".into(), json!(id));
    }
    set_field(s, owner, "theme", Some(theme))
}

pub(super) fn apply(
    s: &mut Session,
    index: usize,
    palette_id: &str,
    args: &super::Args,
) -> Result<Value, CommandError> {
    let palette = PALETTES
        .iter()
        .find(|p| p.id == palette_id)
        .ok_or_else(|| CommandError::BadArgs(format!("未知配色方案 {palette_id}")))?;

    let changed = recolor(s, index, None, &palette.colors())?;
    let own = super::own_style::settle(s, index, super::own_style::Scope::Colors, args)?;
    super::look::remember(s, "colorTheme", palette.id);
    Ok(json!({"sheetIndex":index,"palette":palette.id,"changed":changed,"ownStyles":own}))
}

pub(super) fn put(
    theme: &mut Value,
    class: &str,
    key: &str,
    value: &str,
) -> Result<(), CommandError> {
    let props = theme
        .as_object_mut()
        .ok_or_else(|| unknown_shape("theme"))?
        .entry(class)
        .or_insert_with(|| json!({}));
    let props = props
        .as_object_mut()
        .ok_or_else(|| unknown_shape("theme"))?
        .entry("properties")
        .or_insert_with(|| json!({}));
    let props = props
        .as_object_mut()
        .ok_or_else(|| unknown_shape("theme"))?;
    if props.get(key).is_some_and(|v| !v.is_string()) {
        return Err(unknown_shape("theme"));
    }
    props.insert(key.into(), json!(value));
    Ok(())
}

fn paint(theme: &mut Value, p: &Colors) -> Result<(), CommandError> {
    put(theme, "map", "svg:fill", &p.paper)?;
    put(theme, "map", "multi-line-colors", &p.lines)?;
    put(theme, "centralTopic", "svg:fill", &p.ink)?;
    // 深色配色的墨色是浅的，中心主题的字反过来用底色。
    let light_ink = mm_layout::Color::parse(&p.ink).is_some_and(|c| !c.is_dark());
    let on_ink = if light_ink {
        p.paper.as_str()
    } else {
        "#FFFFFF"
    };
    put(theme, "centralTopic", "fo:color", on_ink)?;
    put(theme, "centralTopic", "line-color", &p.ink)?;
    put(theme, "mainTopic", "svg:fill", &p.main)?;
    put(theme, "mainTopic", "fo:color", &p.ink)?;
    put(theme, "subTopic", "fo:color", &p.ink)?;
    Ok(())
}

pub(super) fn load_theme(s: &Session, owner: Owner) -> Result<Value, CommandError> {
    Ok(object_field(s, owner, "theme")?
        .map(Value::Object)
        .unwrap_or_else(mm_layout::builtin_theme))
}

/// 各分支依次用的颜色，空格隔开。
pub(super) fn line_colors(s: &mut Session, sheet: usize, lines: &str) -> Result<(), CommandError> {
    let owner = Owner::Sheet(sheet);
    let mut theme = load_theme(s, owner)?;
    put(&mut theme, "map", "multi-line-colors", lines)?;
    set_field(s, owner, "theme", Some(theme)).map(|_| ())
}

pub(super) fn colored_branch(s: &mut Session, args: &super::Args) -> Result<Value, CommandError> {
    let idx = super::sheet(s, args)?;
    let owner = Owner::Sheet(idx);
    let name = super::text(args, "value").unwrap_or("");
    let lines: &str = if name == "none" {
        "none"
    } else {
        PALETTES
            .iter()
            .find(|p| p.id == name)
            .ok_or_else(|| CommandError::BadArgs(format!("未知分支配色 {name}")))?
            .lines
    };
    if super::fields::field(s, owner, "style")
        .and_then(|v| v.pointer("/properties/multi-line-colors"))
        .is_some()
    {
        return Err(CommandError::BadArgs(
            "画布已有手动分支配色，暂不支持覆盖".to_string(),
        ));
    }
    let mut t = load_theme(s, owner)?;
    put(&mut t, "map", "multi-line-colors", lines)?;
    let changed = set_field(s, owner, "theme", Some(t))?;
    Ok(json!({"changed": changed, "sheetIndex": idx}))
}
