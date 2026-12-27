//! 骨架：一种结构配一套主题形状、线形和线宽。组合和名字都是本项目自己定的。

use super::fields::unknown_shape;
use crate::CommandError;
use serde_json::{Value, json};

pub struct Skeleton {
    pub id: &'static str,
    pub name: &'static str,
    /// 去掉 `org.xmind.ui.` 前缀的结构 ID。
    pub structure: &'static str,
    /// 中心、分支、细分主题的形状。
    pub shapes: [&'static str; 3],
    pub line: &'static str,
    pub line_width: &'static str,
    pub hand_drawn: bool,
}

const fn plain(
    id: &'static str,
    name: &'static str,
    structure: &'static str,
    shapes: [&'static str; 3],
    line: &'static str,
    line_width: &'static str,
) -> Skeleton {
    Skeleton {
        id,
        name,
        structure,
        shapes,
        line,
        line_width,
        hand_drawn: false,
    }
}

const fn drawn(
    id: &'static str,
    name: &'static str,
    structure: &'static str,
    shapes: [&'static str; 3],
    line: &'static str,
) -> Skeleton {
    Skeleton {
        id,
        name,
        structure,
        shapes,
        line,
        line_width: "2",
        hand_drawn: true,
    }
}

const SOFT: [&str; 3] = ["roundedRect", "roundedRect", "underline"];
const BOXES: [&str; 3] = ["rect", "rect", "rect"];
const ROUND: [&str; 3] = ["roundedRect", "roundedRect", "roundedRect"];
const PILLS: [&str; 3] = ["ellipserect", "ellipserect", "underline"];
const LINES: [&str; 3] = ["roundedRect", "underline", "underline"];

pub const SKELETONS: &[Skeleton] = &[
    plain(
        "mindMap-classic",
        "思维导图·经典",
        "map.clockwise",
        SOFT,
        "curve",
        "1.5",
    ),
    plain(
        "mindMap-lines",
        "思维导图·线条",
        "map.clockwise",
        LINES,
        "curve",
        "2.5",
    ),
    plain(
        "mindMap-boxes",
        "思维导图·方框",
        "map.clockwise",
        BOXES,
        "elbow",
        "1.5",
    ),
    plain(
        "mindMap-pills",
        "思维导图·胶囊",
        "map.clockwise",
        PILLS,
        "roundedElbow",
        "2",
    ),
    drawn(
        "mindMap-handDrawn",
        "思维导图·手绘",
        "map.clockwise",
        SOFT,
        "curve",
    ),
    plain(
        "logic-right",
        "逻辑图·向右",
        "logic.right",
        SOFT,
        "roundedElbow",
        "1.5",
    ),
    plain(
        "logic-lines",
        "逻辑图·线条",
        "logic.right",
        LINES,
        "curve",
        "2",
    ),
    plain(
        "logic-boxes",
        "逻辑图·方框",
        "logic.right",
        BOXES,
        "elbow",
        "1.5",
    ),
    drawn(
        "logic-handDrawn",
        "逻辑图·手绘",
        "logic.right",
        SOFT,
        "curve",
    ),
    plain(
        "brace-right",
        "括号图·向右",
        "brace.right",
        SOFT,
        "roundedElbow",
        "1.5",
    ),
    plain(
        "brace-boxes",
        "括号图·方框",
        "brace.right",
        BOXES,
        "roundedElbow",
        "2",
    ),
    plain(
        "org-down",
        "组织图·向下",
        "org-chart.down",
        ROUND,
        "roundedElbow",
        "1.5",
    ),
    plain(
        "org-boxes",
        "组织图·方框",
        "org-chart.down",
        BOXES,
        "elbow",
        "1.5",
    ),
    drawn(
        "org-handDrawn",
        "组织图·手绘",
        "org-chart.down",
        ROUND,
        "roundedElbow",
    ),
    plain(
        "tree-right",
        "树形图·向右",
        "tree.right",
        SOFT,
        "roundedElbow",
        "1.5",
    ),
    plain(
        "tree-boxes",
        "树形图·方框",
        "tree.right",
        BOXES,
        "elbow",
        "1.5",
    ),
    plain(
        "timeline-horizontal",
        "时间轴·水平",
        "timeline.horizontal",
        SOFT,
        "roundedElbow",
        "2",
    ),
    plain(
        "timeline-vertical",
        "时间轴·垂直",
        "timeline.vertical",
        PILLS,
        "roundedElbow",
        "2",
    ),
    plain(
        "fishbone-left",
        "鱼骨图·头向左",
        "fishbone.leftHeaded",
        SOFT,
        "straight",
        "1.5",
    ),
    plain(
        "fishbone-right",
        "鱼骨图·头向右",
        "fishbone.rightHeaded",
        LINES,
        "straight",
        "2",
    ),
    plain("treeTable", "树型表格", "treetable", BOXES, "elbow", "1"),
    plain("matrix", "矩阵", "spreadsheet", BOXES, "elbow", "1"),
    plain("grid", "网格", "grid", ROUND, "elbow", "1"),
];

/// 只写结构名时取哪一个。
const SHORT: &[(&str, &str)] = &[
    ("mindMap", "mindMap-classic"),
    ("logic", "logic-right"),
    ("brace", "brace-right"),
    ("org", "org-down"),
    ("tree", "tree-right"),
    ("timeline", "timeline-horizontal"),
    ("fishbone", "fishbone-left"),
];

pub(super) fn find(id: &str) -> Option<&'static Skeleton> {
    let id = SHORT
        .iter()
        .find(|(s, _)| *s == id)
        .map_or(id, |(_, id)| id);
    SKELETONS.iter().find(|s| s.id == id)
}

impl Skeleton {
    pub fn structure_id(&self) -> String {
        format!("org.xmind.ui.{}", self.structure)
    }

    /// 把形状、线形写进画布风格，颜色和字体不动。
    pub(super) fn dress(&self, theme: &mut Value) -> Result<(), CommandError> {
        theme
            .as_object_mut()
            .ok_or_else(|| unknown_shape("theme"))?
            .insert("skeletonId".into(), json!(self.id));
        let line = format!("org.xmind.branchConnection.{}", self.line);
        let pattern = if self.hand_drawn {
            "handdrawn-solid"
        } else {
            "solid"
        };
        let fill = if self.hand_drawn {
            "solid-hand-drawn"
        } else {
            "solid"
        };
        for (class, shape) in ["centralTopic", "mainTopic", "subTopic"]
            .iter()
            .zip(self.shapes)
        {
            let mut put = |key, value: &str| super::palette::put(theme, class, key, value);
            put("shape-class", &format!("org.xmind.topicShape.{shape}"))?;
            put("line-class", &line)?;
            put("line-width", self.line_width)?;
            put("line-pattern", pattern)?;
            put("fill-pattern", fill)?;
            put("border-line-pattern", pattern)?;
        }
        Ok(())
    }
}
