//! 表格族布局：矩阵（spreadsheet）、树型表格（treetable）、网格（grid）。
//!
//! 三种结构共用一个表格求解器，规则和数值来自 docs/format/05 §9–§11，
//! 那份说明是读原版代码得出的，没有用原版样本核对过。
//! 表格里父子之间不画连线；格线几何输出在 [`crate::SheetLayout::table_cells`]。
//!
//! 坐标模型：engine 正常完成三遍排布（表格内的主题由本模块标为
//! `Family::Table`、不产生排位），之后本模块用求解器把每个表格主题的
//! 矩形改写到画布坐标。主题锚点 = 节点中心；表格左上角的位置由标题格里
//! 根节点的中心反推，保证根主题锚点留在画布原点。
//!
//! 如实记录的简化：
//! - 矩阵内容格宽按成员「分支盒宽」（节点盒与其子树的并）计算；
//!   孙主题的更深子树仍按普通结构（logic）在格内相对父主题排开，
//!   不再逐格收敛到分支盒左上角（docs §9.3 的精确堆叠规则只近似实现）。
//! - 树型表格中给后代单独指定的非表格结构仍铺进表格（按节点格处理）。
//! - 矩阵按列变体格内同标签主题横向排开（docs §9.3 注明是推断）。
//! - 网格头脑风暴的便签定宽（364/170）未强制，宽度仍按文字量出。
//!
//! 嵌在分支里的表格走 [`embed`]：只支持矩阵，在第二遍里就地求解，
//! 整个表格作为一个分支盒交给父主题摆放。

use crate::tidy::Tree;
use crate::{Color, Face, LinePattern, Placed, Rect, Shape, Structure, TextMeasurer};
use mm_model::{Document, TopicKey};

/// 一个表格单元（画布坐标），渲染层据此画格线。
#[derive(Clone, Debug, PartialEq)]
pub struct TableCell {
    /// 这个格子属于哪个表格：表格主题在 `nodes` 里的下标，中心主题自己是表格时为 0。
    pub table: usize,
    /// 格子内容对应的主题在 `nodes` 里的下标；
    /// 矩阵的引导表头、次表头格没有对应主题，为 `None`。
    pub node: Option<usize>,
    pub rect: Rect,
    pub col_span: usize,
    pub row_span: usize,
    pub kind: CellKind,
    /// 格内没有主题时应显示的文字（矩阵的次表头、引导表头）。
    pub text: Option<String>,
    /// `text` 的颜色和字号；`None` 时渲染层用中心主题的。
    pub text_look: Option<(Color, f32)>,
    /// 网格格子自己的边框与填充（docs/format/05 §11.1）；`None` 时渲染层用
    /// 表格默认画法（根的线色、1 像素格线、不填充）。
    pub style: Option<CellStyle>,
}

/// 网格格子的外观。`stroke` 为 `None` 时不画边框（标题格）。
#[derive(Clone, Debug, PartialEq)]
pub struct CellStyle {
    pub fill: Option<(crate::Color, f32)>,
    pub stroke: Option<crate::Color>,
    pub stroke_width: f32,
    pub dashed: bool,
    /// 相邻格子共用一条线：线的中心压在 `rect` 的边上，而不是画在里面。
    pub shared: bool,
}

/// 主题扩展 org.xmind.ui.extended-style 里的一个数值键（docs/format/02 §13：主题级
/// 直接是属性），数字和数字字符串都认。
fn extended_number(doc: &Document, topic: TopicKey, name: &str) -> Option<f64> {
    doc.topic(topic)?
        .extra
        .get("extensions")?
        .as_array()?
        .iter()
        .filter(|e| {
            e.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.extended-style")
        })
        .find_map(|e| {
            let v = e.get("content")?.get(name)?;
            v.as_f64().or_else(|| {
                v.as_str()
                    .and_then(|s| s.trim().trim_end_matches("pt").parse().ok())
            })
        })
}

/// 同上，文字键。
fn extended_text<'d>(doc: &'d Document, topic: TopicKey, name: &str) -> Option<&'d str> {
    doc.topic(topic)?
        .extra
        .get("extensions")?
        .as_array()?
        .iter()
        .filter(|e| {
            e.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.extended-style")
        })
        .find_map(|e| e.get("content")?.get(name)?.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// 网格的格子外观与子主题在格内的对齐（docs/format/05 §11.1）。
struct GridLook {
    border_width: f32,
    stroke: crate::Color,
    dashed: bool,
    fill: Option<(crate::Color, f32)>,
    /// 水平、竖直对齐：-1 靠左/上，0 居中，1 靠右/下。
    align: (i8, i8),
}

fn grid_look(doc: &Document, tree: &Tree) -> GridLook {
    let root = &tree.nodes[0];
    let key = root.topic;
    let border_width = if tree.children[0].is_empty() {
        0.0
    } else {
        extended_number(doc, key, "grid-cell-border-line-width")
            .map(|w| w as f32)
            .filter(|w| w.is_finite() && *w >= 0.0)
            .map_or(2.0, |w| w.min(40.0))
    };
    // 边框色默认为根的填充色，根不填充时用根的文字色。
    let stroke = extended_text(doc, key, "grid-cell-border-line-color")
        .and_then(crate::Color::parse)
        .or(root.style.fill)
        .unwrap_or(root.style.text_color);
    let dashed = extended_text(doc, key, "grid-cell-border-line-pattern")
        .is_some_and(|p| crate::LinePattern::parse(p) != crate::LinePattern::Solid);
    // 填充：默认不填（fill-pattern 默认 none）。写了填充色时按该色画；只写了
    // 填充方式时用子主题填充色、不透明度 0.2。
    let color = extended_text(doc, key, "grid-cell-fill-color").and_then(crate::Color::parse);
    let pattern = extended_text(doc, key, "grid-cell-fill-pattern");
    let fill = match (color, pattern) {
        (_, Some("none")) => None,
        (Some(c), _) => Some((c, 1.0)),
        (None, Some(_)) => tree.children[0]
            .first()
            .and_then(|&c| tree.nodes[c].style.fill)
            .map(|c| (c, 0.2)),
        (None, None) => None,
    };
    let align = match extended_text(doc, key, "grid-cell-content-align").unwrap_or("top-left") {
        "top" | "top-center" => (0, -1),
        "left" | "center-left" => (-1, 0),
        "right" | "center-right" => (1, 0),
        "center" => (0, 0),
        "bottom" | "bottom-center" => (0, 1),
        "top-right" => (1, -1),
        "bottom-left" => (-1, 1),
        "bottom-right" => (1, 1),
        _ => (-1, -1),
    };
    GridLook {
        border_width,
        stroke,
        dashed,
        fill,
        align,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    /// 标题格（表格的根）。
    Title,
    /// 矩阵主/次表头格、树型表格里带下级节点的格。
    Header,
    /// 矩阵内容格（含空格）、树型表格叶子格、网格子格。
    Content,
}

struct Cell {
    node: Option<usize>,
    kind: CellKind,
    text: Option<String>,
    row: usize,
    col: usize,
    row_span: usize,
    col_span: usize,
    content: (f32, f32),
}

struct SolvedCell {
    cell: Cell,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// docs/format/05 §9.1 的共用表格求解器。
fn solve(cells: Vec<Cell>, lw: f32) -> Vec<SolvedCell> {
    let row_count = cells.iter().map(|c| c.row + c.row_span).max().unwrap_or(0);
    let col_count = cells.iter().map(|c| c.col + c.col_span).max().unwrap_or(0);
    let mut col_w = vec![0.0f32; col_count];
    let mut row_h = vec![0.0f32; row_count];
    for c in &cells {
        if c.col_span == 1 {
            col_w[c.col] = col_w[c.col].max(c.content.0);
        }
        if c.row_span == 1 {
            row_h[c.row] = row_h[c.row].max(c.content.1);
        }
    }
    // 跨列/跨行格不够大时把差额平均加到各列/行。迭代到收敛（宽度互相影响时最多几轮）。
    for _ in 0..64 {
        let mut progressed = false;
        for c in &cells {
            if c.col_span > 1 {
                let span: f32 = col_w[c.col..c.col + c.col_span].iter().sum::<f32>()
                    + lw * (c.col_span - 1) as f32;
                if span + 0.01 < c.content.0 {
                    let extra = (c.content.0 - span) / c.col_span as f32;
                    for w in &mut col_w[c.col..c.col + c.col_span] {
                        *w += extra;
                    }
                    progressed = true;
                }
            }
            if c.row_span > 1 {
                let span: f32 = row_h[c.row..c.row + c.row_span].iter().sum::<f32>()
                    + lw * (c.row_span - 1) as f32;
                if span + 0.01 < c.content.1 {
                    let extra = (c.content.1 - span) / c.row_span as f32;
                    for h in &mut row_h[c.row..c.row + c.row_span] {
                        *h += extra;
                    }
                    progressed = true;
                }
            }
        }
        if !progressed {
            break;
        }
    }
    // 第 c 列的 x = lw×(c+1) + Σ前 c 列宽。
    let mut col_x = Vec::with_capacity(col_count);
    let mut x = 0.0;
    for w in &col_w {
        x += lw;
        col_x.push((x, *w));
        x += w;
    }
    let mut row_y = Vec::with_capacity(row_count);
    let mut y = 0.0;
    for h in &row_h {
        y += lw;
        row_y.push((y, *h));
        y += h;
    }
    cells
        .into_iter()
        .map(|c| {
            let (cx, _) = col_x.get(c.col).copied().unwrap_or((lw, 0.0));
            let (ry, _) = row_y.get(c.row).copied().unwrap_or((lw, 0.0));
            let w: f32 = col_x
                .get(c.col..c.col + c.col_span)
                .unwrap_or(&[])
                .iter()
                .map(|(_, w)| w)
                .sum::<f32>()
                + lw * c.col_span.saturating_sub(1) as f32;
            let h: f32 = row_y
                .get(c.row..c.row + c.row_span)
                .unwrap_or(&[])
                .iter()
                .map(|(_, h)| h)
                .sum::<f32>()
                + lw * c.row_span.saturating_sub(1) as f32;
            SolvedCell {
                cell: c,
                x: cx,
                y: ry,
                w,
                h,
            }
        })
        .collect()
}

/// 矩阵/网格内容部件的内边距（docs §9.3，按根的类别）。
fn pad_of(central: bool, part: CellKind) -> (f32, f32) {
    match (central, part) {
        (true, CellKind::Title) => (35.0, 20.0),
        (true, CellKind::Header) => (24.0, 16.0),
        (false, CellKind::Title) => (24.0, 16.0),
        _ => (8.0, 8.0),
    }
}

/// 孙主题的标签组合：排序去重。`labels` 不是字符串数组时按无标签处理。
fn label_set(doc: &Document, key: TopicKey) -> Vec<String> {
    let mut labels: Vec<String> = doc
        .topic(key)
        .and_then(|t| t.extra.get("labels"))
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    labels.sort();
    labels.dedup();
    labels
}

/// Xmind 27 显示《金字塔原理》时，折叠的内嵌矩阵仍占多行。
/// 降级预览只画标题，分侧时补估缺少的高度，不在画布上制造等高的空白。
/// 按 05 §9.3–4 的未合并单元格估算，精确行高未经原版确认。
pub(crate) fn matrix_balance_extra(doc: &Document, node: &crate::Placed) -> Option<f32> {
    let topic = doc.topic(node.topic)?;
    if !topic.folded || topic.children().is_empty() {
        return None;
    }
    let mut rows = 0;
    for &key in topic.children() {
        let row = doc.topic(key)?;
        // 不同标签属于并排的列，只计最高列的堆叠行数。
        let mut columns = std::collections::HashMap::new();
        for &child in row.children() {
            let labels = label_set(doc, child);
            *columns.entry(labels).or_insert(0usize) += 1;
        }
        rows += columns.values().copied().max().unwrap_or(1);
    }
    let title = node.text.h + 2. * 16. + 1.;
    let cell = node.text.h + 2. * 8. + 1.;
    Some((title + (1 + rows) as f32 * cell - node.rect.h).max(0.))
}

// 矩阵扩展的解析用内联闭包完成：serde_json 不在本 crate 的直接依赖里
//（分层白名单限制），通过 mm_model::Extra 里的值经类型推断调用其方法，
// 避免在函数签名里写出具体类型。两个调用点各自内联一遍查找逻辑。

/// 在根主题扩展 org.xmind.ui.spreadsheet 里找 matrixData 的内容对象。
fn matrix_data(doc: &Document, root: TopicKey) -> Option<&mm_model::Extra> {
    let extensions = doc.topic(root)?.extra.get("extensions")?.as_array()?;
    for ext in extensions {
        if ext.get("provider").and_then(|p| p.as_str()) != Some("org.xmind.ui.spreadsheet") {
            continue;
        }
        let entry = ext
            .get("content")?
            .as_array()?
            .iter()
            .find(|e| e.get("name").and_then(|n| n.as_str()) == Some("matrixData"))?;
        return entry.get("content")?.as_object();
    }
    None
}

/// 列的另一种存法（docs/format/02 §13，公开样本里都是这种）：名为 `columns` 的条目，
/// 里面每个 `column` 是一列，`leading-column` 是引导表头。一列有多个标签时用
/// 中文或英文逗号隔开；没有内容的 `column` 是没有标题的列。
/// 返回（各列的标签, 引导表头的标签）。
fn listed_columns(doc: &Document, root: TopicKey) -> (Vec<Vec<String>>, Vec<String>) {
    let (mut columns, mut leading) = (Vec::new(), Vec::new());
    let entries = doc
        .topic(root)
        .and_then(|t| t.extra.get("extensions")?.as_array())
        .into_iter()
        .flatten()
        .filter(|e| e.get("provider").and_then(|p| p.as_str()) == Some("org.xmind.ui.spreadsheet"))
        .filter_map(|e| e.get("content")?.as_array())
        .flatten()
        .filter(|e| e.get("name").and_then(|n| n.as_str()) == Some("columns"))
        .filter_map(|e| e.get("content")?.as_array())
        .flatten();
    for entry in entries {
        let mut labels: Vec<String> = entry
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or_default()
            .split([',', '，'])
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        match entry.get("name").and_then(|n| n.as_str()) {
            Some("column") => {
                // 和单元格的标签比较时不分先后，两边都排序。
                labels.sort();
                labels.dedup();
                if !columns.contains(&labels) {
                    columns.push(labels);
                }
            }
            Some("leading-column") => leading = labels,
            _ => {}
        }
    }
    (columns, leading)
}

/// 矩阵登记列：matrixData.secondaryColumns，没有时看 `columns`。
fn registered_columns(doc: &Document, root: TopicKey) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let Some(data) = matrix_data(doc, root) else {
        return listed_columns(doc, root).0;
    };
    if let Some(cols) = data.get("secondaryColumns").and_then(|v| v.as_array()) {
        for col in cols {
            let labels: Vec<String> = col
                .get("labels")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            if !out.contains(&labels) {
                out.push(labels);
            }
        }
    }
    out
}

fn leading_text(doc: &Document, root: TopicKey) -> String {
    let labels: Vec<String> = match matrix_data(doc, root) {
        Some(data) => data
            .get("leadingColumn")
            .and_then(|lc| lc.get("labels"))
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        None => listed_columns(doc, root).1,
    };
    if labels.is_empty() {
        " ".to_string()
    } else {
        labels.join(", ")
    }
}

/// 次表头文字尺寸：字号 18（根为中心主题）按字符估算，与 EstimateMeasurer 同口径。
fn measure_header(text: &str) -> (f32, f32) {
    let font = 18.0f32;
    let w: f32 = text
        .chars()
        .map(|c| if (c as u32) >= 0x2E80 { 1.0 } else { 0.56 })
        .sum::<f32>()
        * font;
    (w, font * 1.4)
}

/// 网格列数：根主题 extended-style 的 grid-number-of-columns（docs/format/05 §11.1），
/// 默认 2，范围 1–999。旧写法 org.xmind.ui.grid 的 name/content 条目仍兼容读取
/// （那种写法未经原版确认）。
fn grid_columns(doc: &Document, root: TopicKey) -> usize {
    let mut value = extended_number(doc, root, "grid-number-of-columns")
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|n| n as u64);
    if let Some(extensions) = doc
        .topic(root)
        .and_then(|t| t.extra.get("extensions"))
        .and_then(|v| v.as_array())
        .filter(|_| value.is_none())
    {
        'found: for ext in extensions {
            if ext.get("provider").and_then(|p| p.as_str()) != Some("org.xmind.ui.grid") {
                continue;
            }
            let Some(entries) = ext.get("content").and_then(|c| c.as_array()) else {
                continue;
            };
            for entry in entries {
                if entry.get("name").and_then(|n| n.as_str()) != Some("grid-number-of-columns") {
                    continue;
                }
                value = entry.get("content").and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                });
                break 'found;
            }
        }
    }
    value
        .map(|n| usize::try_from(n).unwrap_or(2).clamp(1, 999))
        .unwrap_or(2)
}

/// 表格在画布里的排布。`placed` 给出每个「格内主题」的最终矩形（含根）。
/// 输出格线几何；engine 用它改写 nodes 的 rect。
pub(crate) struct TablePlan {
    pub cells: Vec<TableCell>,
    /// nodes 下标 → 最终矩形（锚点坐标系，根锚点为原点）。
    pub rects: Vec<(usize, Rect)>,
}

pub(crate) fn plan(
    doc: &Document,
    tree: &Tree,
    extent: &dyn Fn(usize) -> Rect,
    structure: Structure,
) -> Option<TablePlan> {
    let branch = &|i| {
        let b = extent(i);
        (b.w, b.h)
    };
    let root_key = tree.nodes.first()?.topic;
    let central = matches!(tree.nodes[0].style.kind, crate::Kind::Central);
    let mut cells: Vec<Cell> = Vec::new();
    let mut stacked: std::collections::BTreeMap<(usize, usize), Vec<usize>> =
        std::collections::BTreeMap::new();
    let grid = (structure == Structure::Grid).then(|| grid_look(doc, tree));
    let lw = match structure {
        Structure::Grid => grid.as_ref().map_or(2.0, |g| g.border_width),
        Structure::GridBrainstorming => 0.0,
        _ => tree.nodes[0].style.border_width.max(1.0),
    };

    match structure {
        Structure::Matrix | Structure::MatrixColumn => {
            build_matrix(
                &MatrixCtx {
                    doc,
                    root_key,
                    central,
                },
                tree,
                structure == Structure::Matrix,
                branch,
                &mut cells,
                &mut stacked,
            );
        }
        Structure::TreeTable
        | Structure::TreeTableTop
        | Structure::TreeTableRight
        | Structure::TreeTableBottom => {
            let title = match structure {
                Structure::TreeTable => TitleAt::Left,
                Structure::TreeTableTop => TitleAt::Top,
                Structure::TreeTableRight => TitleAt::Right,
                _ => TitleAt::Bottom,
            };
            build_treetable(tree, title, branch, &mut cells);
        }
        Structure::Grid | Structure::GridBrainstorming => {
            let columns = if structure == Structure::GridBrainstorming {
                2
            } else {
                grid_columns(doc, root_key)
            };
            build_grid(tree, columns, branch, &mut cells);
        }
        _ => return None,
    }
    if cells.is_empty() {
        return None;
    }

    let solved = solve(cells, lw.max(1.0));
    // 表格尺寸：lw×(列数+1) + Σ列宽。
    let width = solved.iter().map(|c| c.x + c.w).fold(0.0f32, f32::max) + lw.max(1.0);
    let height = solved.iter().map(|c| c.y + c.h).fold(0.0f32, f32::max) + lw.max(1.0);

    // 画布原点是标题格的中心，格内标题的对齐不能改变专区的坐标系。
    let title_cell = solved.iter().find(|c| c.cell.node == Some(0))?;
    let origin = (
        -(title_cell.x + title_cell.w / 2.0),
        -(title_cell.y + title_cell.h / 2.0),
    );

    let mut rects = Vec::new();
    let mut out_cells = Vec::new();
    let split = unmerged(doc, root_key);
    for c in solved {
        let rect = Rect {
            x: origin.0 + c.x,
            y: origin.1 + c.y,
            w: c.w,
            h: c.h,
        };
        out_cells.push(TableCell {
            table: 0,
            node: c.cell.node,
            rect,
            col_span: c.cell.col_span,
            row_span: c.cell.row_span,
            kind: c.cell.kind,
            text: c.cell.text.clone(),
            text_look: None,
            // 标题行不画格线（§11.1）。
            style: grid.as_ref().map(|g| CellStyle {
                fill: (c.cell.kind != CellKind::Title).then_some(g.fill).flatten(),
                stroke: (c.cell.kind != CellKind::Title && g.border_width > 0.0)
                    .then_some(g.stroke),
                stroke_width: g.border_width,
                dashed: g.dashed,
                shared: false,
            }),
        });
        // 格内主题定位：多主题内容格竖直（或横向）堆叠，其余居中。
        if let Some(node) = c.cell.node {
            let key = (c.cell.row, c.cell.col);
            let members = stacked.get(&key);
            let horizontal = structure == Structure::MatrixColumn;
            if let Some(members) = members.filter(|m| m.len() > 1) {
                let (pad, padv) = pad_of(central, CellKind::Content);
                // 拆成小格时，多出来的地方平分给每个主题的两侧，小格铺满整格。
                let spare = if split {
                    let gaps = (pad * 2.0 + 1.0) * (members.len() - 1) as f32;
                    let taken: f32 = members
                        .iter()
                        .map(|&m| if horizontal { branch(m).0 } else { branch(m).1 })
                        .sum();
                    let whole = if horizontal {
                        c.w - pad * 2.0
                    } else {
                        c.h - padv * 2.0
                    };
                    ((whole - taken - gaps) / members.len() as f32 / 2.0).max(0.0)
                } else {
                    0.0
                };
                let mut cursor = spare
                    + if horizontal {
                        rect.x + pad
                    } else {
                        rect.y + padv
                    };
                if split {
                    out_cells.pop();
                }
                let mut edge = if horizontal { rect.x } else { rect.y };
                for &m in members {
                    let size = branch(m);
                    let node_size = (tree.nodes[m].rect.w, tree.nodes[m].rect.h);
                    // 主题在自己那一支的盒子里偏下多少：下级往上伸出去的部分也要留在格子里。
                    let below = -extent(m).y - node_size.1 / 2.0;
                    // 间距必须和 content_size 用的是同一个数，否则最后几个会越出格子。
                    let gap = member_gap(doc, root_key, central);
                    let step = if split { gap + spare * 2.0 } else { gap };
                    if split {
                        let last = members.last() == Some(&m);
                        let part = if horizontal {
                            let end = if last {
                                rect.right()
                            } else {
                                cursor + size.0 + step / 2.0
                            };
                            Rect {
                                x: edge,
                                w: end - edge,
                                ..rect
                            }
                        } else {
                            let end = if last {
                                rect.bottom()
                            } else {
                                cursor + size.1 + step / 2.0
                            };
                            Rect {
                                y: edge,
                                h: end - edge,
                                ..rect
                            }
                        };
                        edge = if horizontal {
                            part.right()
                        } else {
                            part.bottom()
                        };
                        out_cells.push(TableCell {
                            table: 0,
                            node: Some(m),
                            rect: part,
                            col_span: 1,
                            row_span: 1,
                            kind: c.cell.kind,
                            text: None,
                            text_look: None,
                            style: None,
                        });
                    }
                    let placed_rect = if horizontal {
                        let r = Rect {
                            x: cursor,
                            y: rect.y + (c.h - size.1) / 2.0 + below,
                            w: node_size.0,
                            h: node_size.1,
                        };
                        cursor += size.0 + step;
                        r
                    } else {
                        let r = Rect {
                            x: rect.x + pad,
                            y: cursor + below,
                            w: node_size.0,
                            h: node_size.1,
                        };
                        cursor += size.1 + step;
                        r
                    };
                    rects.push((m, placed_rect));
                }
            } else {
                let size = (tree.nodes[node].rect.w, tree.nodes[node].rect.h);
                // 网格子格按 grid-cell-content-align 对齐，离格边 22（左右）、16（上下），
                // 默认左上（§11.1）；其余表格居中。
                let (ax, ay) = match &grid {
                    Some(g) if c.cell.kind == CellKind::Content => g.align,
                    _ => (0, 0),
                };
                let place = |start: f32, span: f32, len: f32, pad: f32, a: i8| match a {
                    -1 => start + pad.min((span - len).max(0.0) / 2.0),
                    1 => start + span - len - pad.min((span - len).max(0.0) / 2.0),
                    _ => start + (span - len) / 2.0,
                };
                let (x, y) = if matches!(structure, Structure::Grid | Structure::GridBrainstorming)
                {
                    if node == 0 {
                        // 普通网格标题按 §11.1 顶对齐，头脑风暴标题上下均分留白。
                        let title = tree.nodes[0].occupied();
                        let top = if structure == Structure::Grid {
                            0.
                        } else {
                            (c.h - title.h) / 2.
                        };
                        (rect.x + (c.w - title.w) / 2., rect.y + top)
                    } else {
                        // 网格子格按整个分支对齐。分支盒以主题中心为原点，
                        // 忽略左、上偏移会使更高的子树伸到上一行甚至盖住标题。
                        let b = extent(node);
                        (
                            place(rect.x, c.w, b.w, 22., ax) - b.x - size.0 / 2.,
                            place(rect.y, c.h, b.h, 16., ay) - b.y - size.1 / 2.,
                        )
                    }
                } else if members.is_some() {
                    // 矩阵的内容格带着下级，按整支居中。
                    let b = extent(node);
                    (
                        rect.x + (c.w - b.w) / 2. - b.x - size.0 / 2.,
                        rect.y + (c.h - b.h) / 2. - b.y - size.1 / 2.,
                    )
                } else {
                    // 树型表格只在附属文字伸出格外时往格内收。
                    let mut x = place(rect.x, c.w, size.0, 22.0, ax);
                    let mut y = place(rect.y, c.h, size.1, 16.0, ay);
                    let topic = &tree.nodes[node];
                    for child in topic
                        .labels
                        .iter()
                        .map(|(_, r)| r)
                        .chain(topic.note.as_ref().map(|n| &n.rect))
                    {
                        x = x.min(rect.right() - child.right()).max(rect.x);
                        y = y.min(rect.bottom() - child.bottom()).max(rect.y);
                    }
                    (x, y)
                };
                rects.push((
                    node,
                    Rect {
                        x,
                        y,
                        w: size.0,
                        h: size.1,
                    },
                ));
            }
        }
    }
    let _ = (width, height);
    Some(TablePlan {
        cells: out_cells,
        rects,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum TitleAt {
    Left,
    Top,
    Right,
    Bottom,
}

/// 解析表格类结构 ID，返回对应的 [`Structure`]。其余结构见 engine::parse。
pub(crate) fn parse(class: &str) -> Option<Structure> {
    let name = class.strip_prefix("org.xmind.ui.")?;
    Some(match name {
        "spreadsheet" => Structure::Matrix,
        "spreadsheet.column" => Structure::MatrixColumn,
        "treetable" => Structure::TreeTable,
        "treetable.toptitle" => Structure::TreeTableTop,
        "treetable.righttitle" => Structure::TreeTableRight,
        "treetable.bottomtitle" => Structure::TreeTableBottom,
        "grid" => Structure::Grid,
        "grid.brainstorming.root" => Structure::GridBrainstorming,
        _ => return None,
    })
}

/// 矩阵「更多边框」：同一格里的主题各占一个小格（docs/format/05 §9.4）。
fn unmerged(doc: &Document, root: TopicKey) -> bool {
    extended_text(doc, root, "matrix-cell-merging") == Some("unmerged")
}

/// 同一格里相邻主题的间距。
fn member_gap(doc: &Document, root: TopicKey, central: bool) -> f32 {
    if unmerged(doc, root) {
        // 上一个小格的下边距 + 一条线 + 下一个小格的上边距。
        pad_of(central, CellKind::Content).1 * 2.0 + 1.0
    } else {
        // 与格内 logic 列一致（major = 主分支档 26 或孙级 6，统一取 26 保守值，
        // 避免行高不足溢出格子）。
        26.0
    }
}

/// 矩阵的全部列（docs/format/05 §9.2）：登记过的在前，即使为空；其余从单元格的标签
/// 推出。至少有一列。
fn matrix_columns(
    doc: &Document,
    root: TopicKey,
    cells: impl Iterator<Item = TopicKey>,
) -> Vec<Vec<String>> {
    let mut columns = registered_columns(doc, root);
    let mut seen: std::collections::HashSet<Vec<String>> = columns.iter().cloned().collect();
    let mut rest: Vec<Vec<String>> = Vec::new();
    for cell in cells {
        let labels = label_set(doc, cell);
        if !seen.contains(&labels) {
            seen.insert(labels.clone());
            rest.push(labels);
        }
    }
    // 次表头排序（docs §9.2）：空标签最后；标签个数少的在前；
    // 个数相同逐个比较（短的在前，长度相同按字典序）。
    rest.sort_by(|a, b| {
        a.is_empty()
            .cmp(&b.is_empty())
            .then(a.len().cmp(&b.len()))
            .then_with(|| {
                for (x, y) in a.iter().zip(b.iter()) {
                    let ord = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                    if ord != std::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                std::cmp::Ordering::Equal
            })
    });
    columns.extend(rest);
    if columns.is_empty() {
        columns.push(Vec::new());
    }
    columns
}

/// 次表头的文字。没有标签的列显示为一个空格。
fn column_title(labels: &[String]) -> String {
    if labels.is_empty() {
        " ".to_string()
    } else {
        labels.join(" ")
    }
}

/// 矩阵的文档上下文：避免 build_matrix 参数过多。
struct MatrixCtx<'a> {
    doc: &'a Document,
    root_key: TopicKey,
    central: bool,
}

fn build_matrix(
    ctx: &MatrixCtx<'_>,
    tree: &Tree,
    by_row: bool,
    branch: &dyn Fn(usize) -> (f32, f32),
    cells: &mut Vec<Cell>,
    stacked: &mut std::collections::BTreeMap<(usize, usize), Vec<usize>>,
) {
    let (doc, root_key, central) = (ctx.doc, ctx.root_key, ctx.central);
    let headers: Vec<usize> = tree.children[0].clone();
    let columns = matrix_columns(
        doc,
        root_key,
        headers
            .iter()
            .flat_map(|&h| &tree.children[h])
            .map(|&g| tree.nodes[g].topic),
    );
    let col_index = |labels: &[String]| {
        columns
            .iter()
            .position(|c| c.as_slice() == labels)
            .unwrap_or(0)
    };

    let (hp, hv) = pad_of(central, CellKind::Header);
    let (cp, cpv) = pad_of(central, CellKind::Content);
    let root_size = (tree.nodes[0].rect.w, tree.nodes[0].rect.h);
    let header_text_cell = |text: String, row: usize, col: usize| {
        let size = measure_header(&text);
        Cell {
            node: None,
            kind: CellKind::Header,
            text: Some(text),
            row,
            col,
            row_span: 1,
            col_span: 1,
            content: (size.0 + hp * 2.0, size.1 + hv * 2.0),
        }
    };
    // 内容格尺寸：宽 = 成员分支盒宽最大值 + 左右 pad；高 = Σ成员盒高 + 上下 pad
    // （按列矩阵横向排时宽高互换口径，见文件头简化说明）。
    let gap = member_gap(doc, root_key, central);
    let content_size = |members: &[usize], horizontal: bool| {
        if members.is_empty() {
            return (cp * 2.0, cpv * 2.0);
        }
        if horizontal {
            let w: f32 = members.iter().map(|&m| branch(m).0).sum::<f32>()
                + gap * members.len().saturating_sub(1) as f32
                + cp * 2.0;
            let h: f32 = members.iter().map(|&m| branch(m).1).fold(0.0, f32::max) + cpv * 2.0;
            (w, h)
        } else {
            let w: f32 = members.iter().map(|&m| branch(m).0).fold(0.0, f32::max) + cp * 2.0;
            let h: f32 = members.iter().map(|&m| branch(m).1).sum::<f32>()
                + gap * members.len().saturating_sub(1) as f32
                + cpv * 2.0;
            (w, h)
        }
    };

    if by_row {
        cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: 1,
            col_span: columns.len() + 1,
            content: root_size,
        });
        cells.push(header_text_cell(leading_text(doc, root_key), 1, 0));
        for (ci, col) in columns.iter().enumerate() {
            cells.push(header_text_cell(column_title(col), 1, ci + 1));
        }
        for (hi, &h) in headers.iter().enumerate() {
            let row = hi + 2;
            cells.push(Cell {
                node: Some(h),
                kind: CellKind::Header,
                text: None,
                row,
                col: 0,
                row_span: 1,
                col_span: 1,
                content: (tree.nodes[h].rect.w, tree.nodes[h].rect.h),
            });
            let mut per_col: Vec<Vec<usize>> = vec![Vec::new(); columns.len()];
            for &g in &tree.children[h] {
                let labels = label_set(doc, tree.nodes[g].topic);
                per_col[col_index(&labels)].push(g);
            }
            for (ci, members) in per_col.iter().enumerate() {
                let key = (row, ci + 1);
                stacked.insert(key, members.clone());
                cells.push(Cell {
                    node: members.first().copied(),
                    kind: CellKind::Content,
                    text: None,
                    row,
                    col: ci + 1,
                    row_span: 1,
                    col_span: 1,
                    content: content_size(members, false),
                });
            }
        }
    } else {
        cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: 1,
            col_span: headers.len().max(1) + 1,
            content: root_size,
        });
        cells.push(header_text_cell(leading_text(doc, root_key), 1, 0));
        for (hi, &h) in headers.iter().enumerate() {
            cells.push(Cell {
                node: Some(h),
                kind: CellKind::Header,
                text: None,
                row: 1,
                col: hi + 1,
                row_span: 1,
                col_span: 1,
                content: (tree.nodes[h].rect.w, tree.nodes[h].rect.h),
            });
        }
        for (ci, col) in columns.iter().enumerate() {
            let row = ci + 2;
            cells.push(header_text_cell(column_title(col), row, 0));
            for (hi, &h) in headers.iter().enumerate() {
                let members: Vec<usize> = tree.children[h]
                    .iter()
                    .copied()
                    .filter(|&g| label_set(doc, tree.nodes[g].topic) == *col)
                    .collect();
                stacked.insert((row, hi + 1), members.clone());
                cells.push(Cell {
                    node: members.first().copied(),
                    kind: CellKind::Content,
                    text: None,
                    row,
                    col: hi + 1,
                    row_span: 1,
                    col_span: 1,
                    content: content_size(&members, true),
                });
            }
        }
    }
}

fn build_treetable(
    tree: &Tree,
    title: TitleAt,
    branch: &dyn Fn(usize) -> (f32, f32),
    cells: &mut Vec<Cell>,
) {
    // 格子只装主题自己和它的标签、说明（docs/format/05 §10：取节点尺寸），下级各有各的格。
    // 按整棵分支量的话，标题和有下级的格子会大出好几倍，把整张表撑开。
    let branch = &|i: usize| {
        if tree.children[i].is_empty() {
            return branch(i);
        }
        let own = tree.nodes[i].occupied();
        (own.w, own.h)
    };
    // 每个主题一个格，rowSpan = 它子树的行数；叶子占一行。
    let mut row_span = vec![1usize; tree.nodes.len()];
    for i in (1..tree.nodes.len()).rev() {
        if !tree.children[i].is_empty() {
            row_span[i] = tree.children[i].iter().map(|&c| row_span[c]).sum();
        }
    }
    // 行起始：父块起始 + 前面兄弟的行数之和。
    let mut starts = vec![0usize; tree.nodes.len()];
    // 父主题先于子主题出现。每个同级组只扫一次，避免宽表逐行重加前面的行数。
    for (parent, children) in tree.children.iter().enumerate() {
        let mut pos = starts[parent];
        for &child in children {
            starts[child] = pos;
            pos += row_span[child];
        }
    }
    // 收集表格体主题（根以外、先序）。
    let mut body: Vec<usize> = Vec::new();
    {
        let mut stack: Vec<usize> = tree.children[0].iter().rev().copied().collect();
        while let Some(node) = stack.pop() {
            body.push(node);
            for &c in tree.children[node].iter().rev() {
                stack.push(c);
            }
        }
    }
    let total_rows: usize = tree.children[0]
        .iter()
        .map(|&c| row_span[c])
        .sum::<usize>()
        .max(1);
    let max_depth = body.iter().map(|&b| tree.nodes[b].depth).max().unwrap_or(0);
    // 表格体列数：第 1 级在列 0（体坐标），第 depth 级在列 depth-1。
    let body_cols = max_depth.max(1);
    // 各块列数补齐到最大：加大每行最后一格的 columnSpan。
    let mut last_in_row: std::collections::BTreeMap<usize, usize> =
        std::collections::BTreeMap::new();
    for (bi, &node) in body.iter().enumerate() {
        let row = starts[node];
        last_in_row
            .entry(row)
            .and_modify(|e| {
                if tree.nodes[node].depth >= tree.nodes[body[*e]].depth {
                    *e = bi;
                }
            })
            .or_insert(bi);
    }

    let (dr, dc) = match title {
        TitleAt::Top | TitleAt::Bottom => (1usize, 0usize),
        TitleAt::Left | TitleAt::Right => (0usize, 1usize),
    };
    for (bi, &node) in body.iter().enumerate() {
        let depth = tree.nodes[node].depth;
        let col = depth - 1;
        let row = starts[node];
        let is_last = last_in_row.get(&row) == Some(&bi);
        let col_span = if is_last { body_cols - col } else { 1 };
        cells.push(Cell {
            node: Some(node),
            kind: if tree.children[node].is_empty() {
                CellKind::Content
            } else {
                CellKind::Header
            },
            text: None,
            row: row + dr,
            col: col + dc,
            row_span: row_span[node],
            col_span: col_span.max(1),
            content: branch(node),
        });
    }

    let root_size = branch(0);
    match title {
        TitleAt::Top => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: 1,
            col_span: body_cols,
            content: root_size,
        }),
        TitleAt::Bottom => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: total_rows + 1,
            col: 0,
            row_span: 1,
            col_span: body_cols,
            content: root_size,
        }),
        TitleAt::Left => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: 0,
            row_span: total_rows,
            col_span: 1,
            content: root_size,
        }),
        TitleAt::Right => cells.push(Cell {
            node: Some(0),
            kind: CellKind::Title,
            text: None,
            row: 0,
            col: body_cols + dc,
            row_span: total_rows,
            col_span: 1,
            content: root_size,
        }),
    }
}

fn build_grid(
    tree: &Tree,
    columns: usize,
    branch: &dyn Fn(usize) -> (f32, f32),
    cells: &mut Vec<Cell>,
) {
    let kids = tree.children[0].clone();
    let n_cols = columns.max(1).min(kids.len().max(1));
    // 只量标题与附属文字，不能把下面各行的高度再算进标题格。
    let root = tree.nodes[0].occupied();
    // 标题格内容 = 根节点外盒左右各扩 22、下扩 16（docs §11.1）。
    cells.push(Cell {
        node: Some(0),
        kind: CellKind::Title,
        text: None,
        row: 0,
        col: 0,
        row_span: 1,
        col_span: n_cols,
        content: (root.w + 44.0, root.h + 16.0),
    });
    // 子格内容 = 子主题分支盒四周外扩 22（左右）和 16（上下）。
    for (i, &c) in kids.iter().enumerate() {
        let size = branch(c);
        cells.push(Cell {
            node: Some(c),
            kind: CellKind::Content,
            text: None,
            row: 1 + i / n_cols,
            col: i % n_cols,
            row_span: 1,
            col_span: 1,
            content: (size.0 + 44.0, size.1 + 32.0),
        });
    }
}

/// 内嵌表格的格数上限：行数 × 列数超过它就不画成表格，照分支展开并报告降级。
/// 每个单元格的标签都不一样时格数是主题数的平方，几千个主题就能把内存用光。
const MAX_EMBEDDED_CELLS: usize = 100_000;

/// 这个矩阵嵌在分支里时画不画得下。
pub(crate) fn embeddable(doc: &Document, tree: &Tree, title: usize) -> bool {
    let key = tree.nodes[title].topic;
    let rows = &tree.children[title];
    let cells = || rows.iter().flat_map(|&r| &tree.children[r]);
    let fits = |columns: usize| rows.len().max(1).saturating_mul(columns) <= MAX_EMBEDDED_CELLS;
    // 列数不会超过登记的列加单元格数，绝大多数表格不用真的去数。
    fits(registered_columns(doc, key).len() + cells().count() + 1)
        || fits(matrix_columns(doc, key, cells().map(|&c| tree.nodes[c].topic)).len())
}

/// 一个嵌在分支里的表格排好的结果。坐标都以表格标题的中心为原点。
pub(crate) struct Embedded {
    pub cells: Vec<TableCell>,
    /// 行标题和单元格主题的中心。
    pub spots: Vec<(usize, (f32, f32))>,
    /// 整个表格连外框线占的范围。
    pub outer: Rect,
}

/// 主题盒子里实际有东西的范围（去掉内边距，连下方的标签、笔记卡片一起），
/// 相对盒子左上角。
fn content_of(node: &Placed) -> Rect {
    let inner = Rect {
        x: node.pad_x,
        y: node.pad_y,
        w: (node.rect.w - node.pad_x * 2.0).max(0.0),
        h: (node.rect.h - node.pad_y * 2.0).max(0.0),
    };
    let inner = if let Some(d) = &node.details {
        inner.union(&Rect {
            x: d.x,
            y: d.y,
            w: d.width,
            h: d.line_height * d.text.split('\n').count() as f32,
        })
    } else {
        inner
    };
    let inner = match &node.grid {
        Some(grid) => inner.union(&grid.rect()),
        None => inner,
    };
    node.labels
        .iter()
        .map(|(_, r)| r)
        .chain(node.note.as_ref().map(|n| &n.rect))
        .fold(inner, |all, r| all.union(r))
}

/// 把盒子改成格子那么大，内容摆在正中（docs/format/05 §9.1、§9.5：不足部分平均加到
/// 两侧内边距）。标题格和表头格是直角的，框线由格线代替。
fn fill_cell(node: &mut Placed, w: f32, h: f32) {
    let content = content_of(node);
    let dx = (w - content.w) / 2.0 - content.x;
    let dy = (h - content.h) / 2.0 - content.y;
    node.rect.w = w;
    node.rect.h = h;
    node.pad_x += dx;
    node.pad_y += dy;
    if let Some(d) = &mut node.details {
        d.x += dx;
        d.y += dy;
    }
    if let Some(grid) = &mut node.grid {
        grid.x += dx;
        grid.y += dy;
    }
    let mut rects = vec![&mut node.text];
    rects.extend(node.spans.iter_mut().flatten().map(|s| &mut s.rect));
    rects.extend(node.labels.iter_mut().map(|(_, r)| r));
    rects.extend(node.image.iter_mut().map(|i| &mut i.rect));
    rects.extend(node.numbering.iter_mut().map(|n| &mut n.rect));
    rects.extend(node.task.iter_mut().map(|t| &mut t.rect));
    if let Some(note) = &mut node.note {
        rects.push(&mut note.rect);
        note.text_x += dx;
        note.text_y += dy;
    }
    for rect in rects {
        rect.x += dx;
        rect.y += dy;
    }
    for marker in &mut node.markers {
        marker.x += dx;
        marker.y += dy;
    }
    node.style.shape = Shape::Rect;
    node.style.border_width = 0.0;
    node.style.border_sketch = false;
}

/// 表头格的底色：标题填充色的亮度加一成，上限 99%（docs/format/05 §9.5）。
/// 按 HSB 只改亮度，等于三个分量同乘一个倍数。
fn header_fill(title: Color) -> Color {
    let top = f32::from(title.r.max(title.g).max(title.b)) / 255.0;
    let part = |c: u8| {
        let c = if top > 0.0 {
            f32::from(c) * (top + 0.1).min(0.99) / top
        } else {
            25.5
        };
        c.round().clamp(0.0, 255.0) as u8
    };
    Color {
        r: part(title.r),
        g: part(title.g),
        b: part(title.b),
        ..title
    }
}

/// 次表头的字号（docs/format/05 §9.3：表格的根不是中心主题时）。
const HEADER_FONT: f32 = 14.0;
/// 表头格和内容格四周的内边距。
const CELL_PAD: f32 = 8.0;

/// 内嵌矩阵的格子，以及每个「行标题 × 列」里的单元格主题。
struct EmbeddedGrid {
    cells: Vec<Cell>,
    members: Vec<Vec<usize>>,
    columns: usize,
    /// 同一格里相邻主题的间距。
    gap: f32,
}

impl EmbeddedGrid {
    /// 内容格 (行, 列) 里的主题。
    fn inside(&self, by_row: bool, row: usize, col: usize) -> &[usize] {
        let (head, column) = if by_row {
            (row - 2, col - 1)
        } else {
            (col - 1, row - 2)
        };
        self.members
            .get(head * self.columns + column)
            .map_or(&[], Vec::as_slice)
    }
}

/// 列出内嵌矩阵的全部格子和内容尺寸（docs/format/05 §9.3）。
fn embedded_grid(
    doc: &Document,
    tree: &Tree,
    title: usize,
    by_row: bool,
    measurer: &dyn TextMeasurer,
    boxes: &dyn Fn(usize) -> Rect,
) -> EmbeddedGrid {
    let Tree {
        nodes, children, ..
    } = tree;
    // 概要、标注不是行也不是单元格。
    let plain = |of: usize| -> Vec<usize> {
        let kids = children[of].iter().copied();
        kids.filter(|&k| nodes[k].aux.is_none()).collect()
    };
    let key = nodes[title].topic;
    let style = &nodes[title].style;
    let heads = plain(title);
    let rows: Vec<Vec<usize>> = heads.iter().map(|&h| plain(h)).collect();
    let topics = rows.iter().flatten().map(|&c| nodes[c].topic);
    let columns = matrix_columns(doc, key, topics);
    let column_at: std::collections::HashMap<&[String], usize> = columns
        .iter()
        .enumerate()
        .map(|(i, c)| (c.as_slice(), i))
        .collect();
    let gap = if unmerged(doc, key) {
        CELL_PAD * 2.0 + style.border_width.max(1.0)
    } else {
        heads
            .first()
            .map_or(0.0, |&h| crate::spacing(&nodes[h].style).1)
    };

    let cell = |node, kind, (row, col): (usize, usize), size: (f32, f32), pad: (f32, f32)| Cell {
        node,
        kind,
        text: None,
        row,
        col,
        row_span: 1,
        col_span: 1,
        content: (size.0 + pad.0 * 2.0, size.1 + pad.1 * 2.0),
    };
    // 先按「行标题在左、列名在上」说位置，按列的矩阵把行列对调。
    let at = |across: usize, down: usize| {
        if by_row {
            (down + 1, across)
        } else {
            (across + 1, down)
        }
    };
    let pad = (CELL_PAD, CELL_PAD);
    let own = |node: usize| {
        let content = content_of(&nodes[node]);
        (content.w, content.h)
    };
    let title_pad = match style.kind {
        crate::Kind::Main | crate::Kind::Floating => (24.0, 16.0),
        _ => (16.0, 16.0),
    };
    let header = |text: String, at| {
        let size = measurer.measure_face(&text, &Face::plain(HEADER_FONT));
        Cell {
            text: Some(text),
            ..cell(None, CellKind::Header, at, (size.w, size.h), pad)
        }
    };
    let mut cells = Vec::with_capacity(2 + columns.len() + heads.len() * (columns.len() + 1));
    cells.push(Cell {
        col_span: 1 + if by_row { columns.len() } else { heads.len() },
        ..cell(Some(title), CellKind::Title, (0, 0), own(title), title_pad)
    });
    cells.push(header(leading_text(doc, key), at(0, 0)));
    for (i, column) in columns.iter().enumerate() {
        cells.push(header(column_title(column), at(i + 1, 0)));
    }
    let mut members: Vec<Vec<usize>> = Vec::with_capacity(heads.len() * columns.len());
    for (i, (&head, row)) in heads.iter().zip(&rows).enumerate() {
        cells.push(cell(
            Some(head),
            CellKind::Header,
            at(0, i + 1),
            own(head),
            pad,
        ));
        let first = members.len();
        members.resize(first + columns.len(), Vec::new());
        for &topic in row {
            let labels = label_set(doc, nodes[topic].topic);
            let column = column_at.get(labels.as_slice()).copied().unwrap_or(0);
            members[first + column].push(topic);
        }
        for (column, inside) in members[first..].iter().enumerate() {
            let mut size = (0.0f32, gap * inside.len().saturating_sub(1) as f32);
            for area in inside.iter().map(|&m| boxes(m)) {
                size = (size.0.max(area.w), size.1 + area.h);
            }
            let first = inside.first().copied();
            cells.push(cell(
                first,
                CellKind::Content,
                at(column + 1, i + 1),
                size,
                pad,
            ));
        }
    }
    EmbeddedGrid {
        cells,
        members,
        columns: columns.len(),
        gap,
    }
}

/// 排好嵌在分支里的矩阵（docs/format/05 §9），`title` 是表格主题。
/// `boxes` 给出单元格主题的整个分支盒，以它的中心为原点。
/// 标题和行标题的盒子在这里撑成格子大小。
///
/// 文档没有写明的几处，未经原版确认：按列的矩阵同一格里也竖直堆叠；表头的文字颜色取
/// 标题的；行标题的文字在表头底色上看不清时改用标题的文字颜色。
pub(crate) fn embed(
    doc: &Document,
    tree: &mut Tree,
    title: usize,
    by_row: bool,
    measurer: &dyn TextMeasurer,
    boxes: &dyn Fn(usize) -> Rect,
) -> Embedded {
    let mut grid = embedded_grid(doc, tree, title, by_row, measurer, boxes);
    let nodes = &mut tree.nodes;
    let split = unmerged(doc, nodes[title].topic);
    let look = nodes[title].style.clone();
    let lw = look.border_width.max(1.0);
    let base = look.fill.map(header_fill);
    let cell_look = |kind| CellStyle {
        // 标题格由标题主题自己铺满。
        fill: base.filter(|_| kind == CellKind::Header).map(|c| (c, 1.0)),
        stroke: (look.border_pattern != LinePattern::None).then(|| {
            look.border_color
                .filter(|_| look.border_width > 0.0)
                .unwrap_or(look.line_color)
        }),
        stroke_width: lw,
        dashed: look.border_pattern != LinePattern::Solid,
        shared: true,
    };

    let solved = solve(std::mem::take(&mut grid.cells), lw);
    let width = solved.iter().map(|c| c.x + c.w).fold(0.0, f32::max) + lw;
    let height = solved.iter().map(|c| c.y + c.h).fold(0.0, f32::max) + lw;
    // 第一格就是标题格。
    let origin = solved
        .first()
        .map_or((0.0, 0.0), |c| (c.x + c.w / 2.0, c.y + c.h / 2.0));

    let mut spots = Vec::new();
    let mut cells = Vec::with_capacity(solved.len());
    for SolvedCell { cell, x, y, w, h } in solved {
        let area = Rect {
            x: x - origin.0,
            y: y - origin.1,
            w,
            h,
        };
        let kind = cell.kind;
        let mut emit = |node, text: Option<String>, r: Rect| {
            cells.push(TableCell {
                table: title,
                node,
                // 框线的中心在格子外侧半个线宽处，和相邻的格子正好重合。
                rect: Rect {
                    x: r.x - lw / 2.0,
                    y: r.y - lw / 2.0,
                    w: r.w + lw,
                    h: r.h + lw,
                },
                col_span: cell.col_span,
                row_span: cell.row_span,
                kind,
                text_look: text.is_some().then_some((look.text_color, HEADER_FONT)),
                text,
                style: Some(cell_look(kind)),
            });
        };
        if kind != CellKind::Content {
            emit(cell.node, cell.text, area);
            let Some(node) = cell.node else { continue };
            fill_cell(&mut nodes[node], w, h);
            if node != title {
                spots.push((node, (area.x + w / 2.0, area.center_y())));
                let style = &mut nodes[node].style;
                if style.own_text_color
                    && let Some(under) = base.filter(|_| style.fill.is_none())
                    && style.text_color.contrast(under) < Color::MIN_TEXT_CONTRAST
                    && style.text_color.contrast(under) < look.text_color.contrast(under)
                {
                    style.text_color = look.text_color;
                }
            }
            continue;
        }
        let inside = grid.inside(by_row, cell.row, cell.col);
        // 「更多边框」：每个主题一个小格，多出来的高度平分到各小格的上下边距（§9.4）。
        let sub = split && inside.len() > 1;
        let pad = if sub {
            let taken: f32 = inside.iter().map(|&m| boxes(m).h).sum();
            let lines = lw * (inside.len() - 1) as f32;
            (h - taken - lines) / inside.len() as f32 / 2.0
        } else {
            emit(cell.node, None, area);
            CELL_PAD
        };
        let mut top = area.y;
        for &m in inside {
            let own = boxes(m);
            spots.push((m, (area.x + CELL_PAD - own.x, top + pad - own.y)));
            if sub {
                let part = Rect {
                    y: top,
                    h: own.h + pad * 2.0,
                    ..area
                };
                emit(Some(m), None, part);
                top = part.bottom() + lw;
            } else {
                top += own.h + grid.gap;
            }
        }
    }
    Embedded {
        cells,
        spots,
        outer: Rect {
            x: -origin.0,
            y: -origin.1,
            w: width,
            h: height,
        },
    }
}
