//! Word 文档（.docx）。
//!
//! 标题成为主题，层级按标题级别；列表项是所在标题的下级主题；其余正文进所在主题的备注；
//! 表格成为一个主题，每行一个下级主题。目录和页眉页脚不导入。
//! 整篇没有标题也没有列表时，按段落缩进分层，每段一个主题。
//! 对应规则是本软件自定的，未经原版确认。

use crate::xml::{document, name};
use crate::{Builder, ImportError, Outline};
use roxmltree::Node;
use std::collections::HashMap;

/// 文档包里用得到的几个部件。
pub struct WordParts<'a> {
    /// `word/document.xml`
    pub document: &'a [u8],
    /// `word/styles.xml`。样式编号随 Word 的语言变（中文版「标题 1」的编号就是 `1`），
    /// 要靠它才知道哪个编号是标题。
    pub styles: Option<&'a [u8]>,
    /// `word/_rels/document.xml.rels`，超链接的地址在这里。
    pub links: Option<&'a [u8]>,
}

#[derive(Debug)]
pub struct WordOutline {
    pub outline: Outline,
    pub tables: usize,
    pub cells: usize,
}

/// 段落是什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Title,
    /// 从 1 起。
    Heading(u32),
    /// 从 0 起。
    List(u32),
    /// 目录行。
    Contents,
    Body,
}

struct Paragraph {
    kind: Kind,
    text: String,
    link: Option<String>,
    /// 左缩进，单位是二十分之一磅。没写就是 `None`。
    indent: Option<u32>,
    italic: bool,
}

enum Block {
    Paragraph(Paragraph),
    /// 每行一组单元格文字。
    Table(Vec<Vec<String>>),
}

/// `fallback` 是没有标题时的中心主题；`table_word` 是「表格」在界面语言里的写法。
pub fn parse(
    parts: &WordParts<'_>,
    fallback: &str,
    table_word: &str,
) -> Result<WordOutline, ImportError> {
    let styles = match parts.styles {
        Some(bytes) => read_styles(utf8(bytes)?)?,
        None => HashMap::new(),
    };
    let links = match parts.links {
        Some(bytes) => read_links(utf8(bytes)?)?,
        None => HashMap::new(),
    };
    let text = utf8(parts.document)?;
    let xml = document(text)?;
    let body = xml
        .root_element()
        .children()
        .find(|n| name(n) == "body")
        .ok_or_else(|| ImportError::Malformed("Word 文档没有正文".into()))?;
    let mut out = Builder::new();
    let mut blocks = read_blocks(body, &styles, &links, &mut out);
    // 空标题多半是随手留下的空行，不要；但下一个标题比它低一级时它是真的一层，要占住位置。
    let level = |b: &Block| match b {
        Block::Paragraph(p) => match p.kind {
            Kind::Title => Some((0, p.text.trim().is_empty())),
            Kind::Heading(n) => Some((n, p.text.trim().is_empty())),
            _ => None,
        },
        Block::Table(_) => None,
    };
    let mut next = None;
    let mut keep: Vec<bool> = Vec::with_capacity(blocks.len());
    for block in blocks.iter().rev() {
        let Some((own, empty)) = level(block) else {
            keep.push(true);
            continue;
        };
        let used = !empty || next.is_some_and(|below| below > own);
        if used {
            next = Some(own);
        }
        keep.push(used);
    }
    blocks.retain(|_| keep.pop().unwrap_or(true));

    let (mut tables, mut cells) = (0, 0);
    let structured = blocks.iter().any(
        |b| matches!(b, Block::Paragraph(p) if !matches!(p.kind, Kind::Body | Kind::Contents)),
    );
    // 从中心到当前位置的一串主题，每个带一个级别；新主题挂在最近的、级别更小的主题下。
    // 标题 n 的级别是 n×20，中间留给它下面的各级列表。
    let mut path: Vec<(u32, usize)> = Vec::new();
    for block in blocks {
        match block {
            Block::Table(rows) => {
                tables += 1;
                cells += rows.iter().map(Vec::len).sum::<usize>();
                leave_lists(&mut path);
                let parent = path.last().map_or(0, |(_, node)| *node);
                let table = out.push(parent, format!("{table_word} {tables}"))?;
                for row in rows {
                    out.push(table, row.join(" ｜ "))?;
                }
            }
            Block::Paragraph(p) => {
                let level = match p.kind {
                    Kind::Contents => {
                        out.skip("目录");
                        continue;
                    }
                    Kind::Title => 0,
                    Kind::Heading(n) => n * 20,
                    Kind::List(n) => {
                        let above = path.last().map_or(0, |(level, _)| level / 20 * 20);
                        above + 1 + n.min(18)
                    }
                    Kind::Body if structured => {
                        // 没缩进的正文回到标题下面，不算最后一个列表项的。
                        if p.indent.unwrap_or(0) == 0 {
                            leave_lists(&mut path);
                        }
                        let holder = path.last().map_or(0, |(_, node)| *node);
                        out.note_line(holder, p.text);
                        continue;
                    }
                    Kind::Body => {
                        let level = p.indent.map_or(1, |twips| twips.saturating_add(180) / 360);
                        // 0.16 及以前导出的 Word：备注是紧跟着主题、缩进相同的一段斜体。
                        if p.italic
                            && let Some((above, node)) = path.last()
                            && *above == level
                        {
                            out.note_line(*node, p.text);
                            continue;
                        }
                        level
                    }
                };
                while path.last().is_some_and(|(above, _)| *above >= level) {
                    path.pop();
                }
                let parent = path.last().map_or(0, |(_, node)| *node);
                let node = out.push(parent, p.text)?;
                if let Some(made) = out.node_mut(node) {
                    made.link = p.link;
                }
                path.push((level, node));
            }
        }
    }
    let outline = out.finish(None, fallback);
    if outline.nodes.len() == 1
        && outline
            .nodes
            .iter()
            .all(|n| n.title == fallback && n.note.is_none())
    {
        return Err(ImportError::Malformed(
            "Word 文档中没有可导入的段落文本".into(),
        ));
    }
    Ok(WordOutline {
        outline,
        tables,
        cells,
    })
}

fn leave_lists(path: &mut Vec<(u32, usize)>) {
    while path.last().is_some_and(|(level, _)| level % 20 != 0) {
        path.pop();
    }
}

fn utf8(bytes: &[u8]) -> Result<&str, ImportError> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    std::str::from_utf8(bytes).map_err(|_| ImportError::NotUtf8)
}

fn child<'a, 'i>(node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| n.is_element() && name(n) == tag)
}

fn attribute<'a>(node: Node<'a, '_>, key: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == key)
        .map(|a| a.value())
}

/// 子元素 `tag` 的 `val`。
fn value<'a>(node: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    child(node, tag).and_then(|n| attribute(n, "val"))
}

/// 段落属性或样式里直接写明的种类。
fn stated(properties: Node<'_, '_>) -> Option<Kind> {
    if let Some(level) = value(properties, "outlineLvl").and_then(|v| v.parse::<u32>().ok()) {
        return Some(if level < 9 {
            Kind::Heading(level + 1)
        } else {
            Kind::Body
        });
    }
    let list = child(properties, "numPr")?;
    // 编号 0 表示取消了样式带来的列表。
    if value(list, "numId") == Some("0") {
        return Some(Kind::Body);
    }
    let level = value(list, "ilvl").and_then(|v| v.parse().ok());
    Some(Kind::List(level.unwrap_or(0)))
}

/// 按样式的英文内部名（或编号）认出标题和目录。
fn known(name: &str) -> Option<Kind> {
    let lower = name.trim().to_ascii_lowercase();
    if lower == "title" {
        return Some(Kind::Title);
    }
    for word in ["heading", "topic"] {
        if let Some(n) = lower.strip_prefix(word)
            && let Ok(n) = n.trim().parse::<u32>()
            && (1..=1000).contains(&n)
        {
            return Some(Kind::Heading(n));
        }
    }
    let contents = lower
        .strip_prefix("toc")
        .is_some_and(|rest| rest.trim() == "heading" || rest.trim().parse::<u32>().is_ok());
    contents.then_some(Kind::Contents)
}

fn read_styles(text: &str) -> Result<HashMap<String, Kind>, ImportError> {
    let xml = document(text)?;
    let mut own: HashMap<&str, (Option<Kind>, Option<&str>)> = HashMap::new();
    for style in xml.root_element().children().filter(|n| name(n) == "style") {
        let Some(id) = attribute(style, "styleId") else {
            continue;
        };
        let kind = value(style, "name")
            .and_then(known)
            .or_else(|| known(id))
            .or_else(|| child(style, "pPr").and_then(stated));
        own.insert(id, (kind, value(style, "basedOn")));
    }
    let mut found = HashMap::new();
    for id in own.keys() {
        // 自定义样式常常基于「标题 1」。顺着找上去，步数有限，防止互相引用。
        let mut at = Some(*id);
        for _ in 0..32 {
            let Some((kind, parent)) = at.and_then(|id| own.get(id)) else {
                break;
            };
            if let Some(kind) = kind {
                found.insert((*id).to_owned(), *kind);
                break;
            }
            at = *parent;
        }
    }
    Ok(found)
}

fn read_links(text: &str) -> Result<HashMap<String, String>, ImportError> {
    let xml = document(text)?;
    Ok(xml
        .root_element()
        .children()
        .filter(|n| attribute(*n, "TargetMode") == Some("External"))
        .filter_map(|n| Some((attribute(n, "Id")?.into(), attribute(n, "Target")?.into())))
        .filter(|(_, to): &(String, String)| {
            ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| to.starts_with(scheme))
        })
        .collect())
}

/// 把正文拆成一段段文字和一张张表格。显式栈，不递归。
fn read_blocks(
    body: Node<'_, '_>,
    styles: &HashMap<String, Kind>,
    links: &HashMap<String, String>,
    out: &mut Builder,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut stack: Vec<Node<'_, '_>> = body.children().rev().collect();
    while let Some(node) = stack.pop() {
        match name(&node) {
            "p" => {
                let p = read_paragraph(node, styles, links, out);
                if !p.text.trim().is_empty() || matches!(p.kind, Kind::Title | Kind::Heading(_)) {
                    blocks.push(Block::Paragraph(p));
                }
            }
            "tbl" => {
                let rows = read_table(node, styles, links, out);
                match rows.as_slice() {
                    [] => {}
                    // 只有一格的表格多半是给文字加个框，里面照正文读。
                    [only] if only.len() == 1 => {
                        let cell = node.descendants().find(|n| name(n) == "tc");
                        stack.extend(cell.into_iter().flat_map(|c| c.children().rev()));
                    }
                    _ => blocks.push(Block::Table(rows)),
                }
            }
            // 修订中删掉的内容不要；内容控件、修订插入这类外壳拆开看里面。
            "del" | "moveFrom" | "sectPr" => {}
            _ => stack.extend(node.children().rev()),
        }
    }
    blocks
}

fn read_table(
    table: Node<'_, '_>,
    styles: &HashMap<String, Kind>,
    links: &HashMap<String, String>,
    out: &mut Builder,
) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    for row in table.children().filter(|n| name(n) == "tr") {
        let mut cells = Vec::new();
        for cell in row.children().filter(|n| name(n) == "tc") {
            let texts: Vec<String> = cell
                .descendants()
                .filter(|n| name(n) == "p")
                .map(|p| read_paragraph(p, styles, links, out).text.trim().to_owned())
                .filter(|text| !text.is_empty())
                .collect();
            cells.push(texts.join(" "));
        }
        if cells.iter().any(|c| !c.is_empty()) {
            rows.push(cells);
        }
    }
    rows
}

fn read_paragraph(
    node: Node<'_, '_>,
    styles: &HashMap<String, Kind>,
    links: &HashMap<String, String>,
    out: &mut Builder,
) -> Paragraph {
    let properties = child(node, "pPr");
    let style = properties.and_then(|p| value(p, "pStyle"));
    let styled = style.and_then(|id| styles.get(id).copied().or_else(|| known(id)));
    let direct = properties.and_then(stated);
    let kind = match (styled, direct) {
        // 带编号的标题仍然是标题；目录行不管写了什么都是目录。
        (
            Some(kind @ (Kind::Title | Kind::Heading(_) | Kind::Contents)),
            None | Some(Kind::List(_)),
        ) => kind,
        (Some(Kind::Contents), _) => Kind::Contents,
        (styled, direct) => direct.or(styled).unwrap_or(Kind::Body),
    };
    let mut text = String::new();
    let mut link = None;
    let (mut runs, mut italics) = (0, 0);
    let mut stack: Vec<Node<'_, '_>> = node.children().rev().collect();
    while let Some(part) = stack.pop() {
        match name(&part) {
            "t" => text.push_str(part.text().unwrap_or_default()),
            "tab" => text.push('\t'),
            "br" | "cr" => text.push('\n'),
            "noBreakHyphen" => text.push('-'),
            "drawing" | "pict" | "object" => out.skip("图片或图形"),
            "oMath" => out.skip("公式"),
            // 域代码、修订删除的文字、给旧软件看的替身都不是正文。
            "instrText" | "del" | "delText" | "moveFrom" | "Fallback" | "pPr" | "rPr" => {}
            tag => {
                if tag == "r" {
                    runs += 1;
                    italics +=
                        usize::from(child(part, "rPr").and_then(|r| child(r, "i")).is_some());
                }
                if tag == "hyperlink" && link.is_none() {
                    link = attribute(part, "id").and_then(|id| links.get(id)).cloned();
                }
                stack.extend(part.children().rev());
            }
        }
    }
    Paragraph {
        kind,
        text: text.trim_matches(['\n', '\r', '\t']).to_owned(),
        link,
        indent: properties
            .and_then(|p| child(p, "ind"))
            .and_then(|i| attribute(i, "left").or_else(|| attribute(i, "start")))
            .and_then(|v| v.parse().ok()),
        italic: runs > 0 && runs == italics,
    }
}
