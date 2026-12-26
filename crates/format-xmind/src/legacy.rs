//! XMind 8 及更早的 XML 格式：把 `content.xml` 转成现代文档。
//!
//! 只产生新的文档和资源，从不改动原包。映射依据 docs/format/04 §3，能对上的字段
//! 逐项转换，对不上的不猜，按名称计数后交给调用方如实告诉用户。
//!
//! 遍历一律用显式栈：外部文件的嵌套深度不可信。

use crate::{FormatError, Package, read};
use mm_model::Document;
use roxmltree::{Node, ParsingOptions};
use serde_json::{Map, Value, json};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

/// 主题嵌套上限，中心主题为第 0 层。
const MAX_DEPTH: usize = 1_000;
const MAX_XML_NODES: u32 = 5_000_000;

const FO: &str = "http://www.w3.org/1999/XSL/Format";
const SVG: &str = "http://www.w3.org/2000/svg";

/// 转换结果。`package` 是可编辑的新包，已带上文档用到的图片和附件。
pub struct Converted {
    pub package: Package,
    pub document: Document,
    /// 没有转换的内容：名称 → 出现次数。
    pub skipped: BTreeMap<String, usize>,
}

/// `entry` 按名称取原包条目，没有时返回 `None`。
pub(crate) fn convert(
    mut entry: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Result<Converted, FormatError> {
    let bad = |reason: &str| FormatError::ReadOnly(reason.to_owned());
    let encrypted = entry("META-INF/manifest.xml").is_some_and(|raw| {
        raw.windows(b"encryption-data".len())
            .any(|w| w == b"encryption-data")
    });
    if encrypted {
        return Err(bad("早期 XML 格式的加密文件，暂时不能打开"));
    }
    let content = entry("content.xml").ok_or_else(|| bad("文件包里没有 content.xml"))?;
    let mut skipped = BTreeMap::new();
    let styles_raw = entry("styles.xml").unwrap_or_default();
    let styles_text = clean_text(&styles_raw).unwrap_or(Cow::Borrowed(""));
    // 样式表坏了只丢样式，内容照样转。
    let styles_xml = parse(&styles_text).ok();
    let styles = styles_xml.as_ref().map(Styles::read).unwrap_or_default();
    if styles_xml.is_none() && !styles_raw.is_empty() {
        skip(&mut skipped, "样式表无法读取");
    }
    let comments = entry("comments.xml")
        .and_then(|raw| Some(read_comments(&clean_text(&raw)?)))
        .unwrap_or_default();

    let content_text =
        clean_text(&content).ok_or_else(|| bad("content.xml 不是 UTF-8 编码的文本"))?;
    let xml = parse(&content_text).map_err(|e| bad(&format!("XML 解析失败：{e}")))?;
    let mut run = Conversion {
        entry: &mut entry,
        styles,
        comments,
        package: Package::blank(),
        resources: HashMap::new(),
        topic_ids: HashSet::new(),
        sheet_ids: HashSet::new(),
        renamed: 0,
        skipped,
    };
    let mut sheets = Vec::new();
    for node in elements(xml.root_element()) {
        match name(&node) {
            "sheet" => sheets.push(run.sheet(node)?),
            // 旧版会留下只有名字、没有内容的扩展，不算丢东西。
            "extensions" if elements(node).all(|ext| !ext.has_children()) => {}
            other => run.skip(other),
        }
    }
    // 剩下的批注挂在画布或已经不存在的主题上，没有地方放。
    for _ in run.comments.values().flatten() {
        skip(&mut run.skipped, "不属于任何主题的批注");
    }
    if (run.entry)("markers/markerSheet.xml").is_some() {
        run.skip("自定义标记的图片");
    }
    let built = read::build(Value::Array(sheets)).map_err(FormatError::ReadOnly)?;
    if !built.blockers.is_empty() {
        return Err(FormatError::ReadOnly(built.blockers.join("；")));
    }
    Ok(Converted {
        package: run.package,
        document: built.doc,
        skipped: run.skipped,
    })
}

/// 去掉 XML 不允许的控制字符和指向它们的字符引用。真实文件里出现过，
/// 严格的解析器会因此拒绝整个文件。
fn clean_text(raw: &[u8]) -> Option<Cow<'_, str>> {
    let text = std::str::from_utf8(raw).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let allowed = |c: char| {
        matches!(c, '\t' | '\n' | '\r') || (' '..'\u{fffe}').contains(&c) || c > '\u{ffff}'
    };
    if text.chars().all(allowed) && !text.contains("&#") {
        return Some(Cow::Borrowed(text));
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("&#") {
        out.extend(rest[..at].chars().filter(|c| allowed(*c)));
        rest = &rest[at..];
        // 最长的合法引用是 `&#x10FFFF;`，前面补零的也放宽到 16 字节。
        let end = rest.bytes().take(16).position(|b| b == b';');
        let code = end.and_then(|end| {
            let body = rest.get(2..end)?;
            match body.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => body.parse().ok(),
            }
        });
        let valid = code.and_then(char::from_u32).is_some_and(allowed);
        let step = match (end, code) {
            (Some(end), Some(_)) => end + 1,
            _ => 2,
        };
        if valid || code.is_none() {
            out.push_str(&rest[..step]);
        }
        rest = &rest[step..];
    }
    out.extend(rest.chars().filter(|c| allowed(*c)));
    Some(Cow::Owned(out))
}

/// 不接受 DTD，避免实体展开攻击。
fn parse(text: &str) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_XML_NODES,
        ..ParsingOptions::default()
    };
    roxmltree::Document::parse_with_options(text, options)
}

fn name<'a>(node: &Node<'a, '_>) -> &'a str {
    node.tag_name().name()
}

fn elements<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

fn child<'a, 'i>(node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    elements(node).find(|n| n.tag_name().name() == tag)
}

/// 属性按本地名取。旧版写过带前缀和不带前缀两种写法。
fn attr<'a>(node: Node<'a, '_>, local: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == local)
        .map(|a| a.value())
}

/// 元素里的全部文字，去掉回车。
fn text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect::<String>()
        .replace('\r', "")
}

/// 长度，允许带单位（`200`、`12.5px`）。
fn number(value: &str) -> Option<f64> {
    let value = value.trim();
    let end = value
        .find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+'))
        .unwrap_or(value.len());
    value[..end].parse::<f64>().ok().filter(|n| n.is_finite())
}

fn number_value(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 1e12 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

fn skip(skipped: &mut BTreeMap<String, usize>, what: &str) {
    *skipped.entry(what.to_owned()).or_default() += 1;
}

/// 样式表：样式 id → 样式对象，主题（配色）id → 主题对象。
#[derive(Default)]
struct Styles {
    styles: HashMap<String, Value>,
    themes: HashMap<String, Value>,
}

impl Styles {
    fn read(xml: &roxmltree::Document<'_>) -> Self {
        let mut found = Self::default();
        let mut themes = Vec::new();
        for node in xml.descendants().filter(|n| n.has_tag_name_local("style")) {
            let (Some(id), Some(kind)) = (attr(node, "id"), attr(node, "type")) else {
                continue;
            };
            if kind == "theme" {
                themes.push((id, node));
                continue;
            }
            let mut properties = Map::new();
            for a in elements(node)
                .filter(|n| name(n).ends_with("-properties"))
                .flat_map(|n| n.attributes())
            {
                let prefix = match a.namespace() {
                    Some(FO) => "fo:",
                    Some(SVG) => "svg:",
                    _ => "",
                };
                properties.insert(format!("{prefix}{}", a.name()), json!(a.value()));
            }
            let style = json!({"id": id, "type": kind, "properties": properties});
            found.styles.insert(id.to_owned(), style);
        }
        for (id, node) in themes {
            let mut theme = Map::new();
            for item in node
                .descendants()
                .filter(|n| n.has_tag_name_local("default-style"))
            {
                if let (Some(family), Some(style)) = (
                    attr(item, "style-family"),
                    attr(item, "style-id").and_then(|id| found.styles.get(id)),
                ) {
                    theme.insert(family.to_owned(), style.clone());
                }
            }
            if !theme.is_empty() {
                theme.insert("id".into(), json!(id));
                theme.insert(
                    "title".into(),
                    json!(attr(node, "name").unwrap_or_default()),
                );
                found.themes.insert(id.to_owned(), Value::Object(theme));
            }
        }
        found
    }
}

trait LocalName {
    fn has_tag_name_local(&self, tag: &str) -> bool;
}

impl LocalName for Node<'_, '_> {
    fn has_tag_name_local(&self, tag: &str) -> bool {
        self.is_element() && self.tag_name().name() == tag
    }
}

/// 批注：主题 id → 批注列表。
fn read_comments(raw: &str) -> HashMap<String, Vec<Value>> {
    let mut found: HashMap<String, Vec<Value>> = HashMap::new();
    let Ok(xml) = parse(raw) else {
        return found;
    };
    for node in xml
        .descendants()
        .filter(|n| n.has_tag_name_local("comment"))
    {
        let Some(id) = attr(node, "object-id") else {
            continue;
        };
        let mut comment = Map::new();
        if let Some(time) = attr(node, "time").and_then(number) {
            comment.insert("creationTime".into(), number_value(time));
        }
        if let Some(author) = attr(node, "author") {
            comment.insert("author".into(), json!(author));
        }
        let content = child(node, "content").map(text).unwrap_or_default();
        comment.insert("content".into(), json!(content));
        let list = found.entry(id.to_owned()).or_default();
        list.push(Value::Object(comment));
    }
    found
}

/// 写进 HTML 文字或属性里，换行变成 `<br/>`。
fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br/>"),
            '\r' => {}
            other => out.push(other),
        }
    }
}

fn position(node: Node<'_, '_>) -> Option<Value> {
    let x = attr(node, "x").and_then(number)?;
    let y = attr(node, "y").and_then(number)?;
    Some(json!({"x": number_value(x), "y": number_value(y)}))
}

/// 图例：是否显示、位置和每个标记的说明。一项都没有时返回 `None`。
fn legend(node: Node<'_, '_>) -> Option<Value> {
    let mut legend = Map::new();
    if let Some(value) = attr(node, "visibility") {
        legend.insert("visibility".into(), json!(value));
    }
    if let Some(place) = child(node, "position").and_then(position) {
        legend.insert("position".into(), place);
    }
    let markers: BTreeMap<&str, Value> = child(node, "marker-descriptions")
        .into_iter()
        .flat_map(elements)
        .filter_map(|n| {
            let name = attr(n, "description")?;
            Some((attr(n, "marker-id")?, json!({"name": name})))
        })
        .collect();
    if !markers.is_empty() {
        legend.insert("markers".into(), json!(markers));
    }
    (!legend.is_empty()).then_some(Value::Object(legend))
}

/// 扩展内容的「名称 / 内容」嵌套列表。
fn extension_content(node: Node<'_, '_>, depth: usize) -> Vec<Value> {
    elements(node)
        .map(|item| {
            let content = if depth < 16 && elements(item).next().is_some() {
                Value::Array(extension_content(item, depth + 1))
            } else {
                Value::String(text(item))
            };
            json!({"name": name(&item), "content": content})
        })
        .collect()
}

/// 转好的主题，和它挂在哪个上级的哪一类下面（中心主题没有）。
type Finished = (Map<String, Value>, Option<(usize, String)>);

struct Conversion<'e> {
    entry: &'e mut dyn FnMut(&str) -> Option<Vec<u8>>,
    styles: Styles,
    comments: HashMap<String, Vec<Value>>,
    package: Package,
    /// 原条目名 → 新包里的 URI；原包里没有时为 `None`。
    resources: HashMap<String, Option<String>>,
    topic_ids: HashSet<String>,
    sheet_ids: HashSet<String>,
    renamed: usize,
    skipped: BTreeMap<String, usize>,
}

impl Conversion<'_> {
    fn skip(&mut self, what: &str) {
        skip(&mut self.skipped, what);
    }

    /// 原 id 尽量保留，关系线和主题链接都靠它。缺失或重复时另起一个。
    fn unique(&mut self, id: Option<&str>, sheet: bool) -> String {
        let taken = |run: &Self, id: &str| {
            if sheet {
                run.sheet_ids.contains(id)
            } else {
                run.topic_ids.contains(id)
            }
        };
        let mut chosen = id.unwrap_or_default().to_owned();
        while chosen.is_empty() || taken(self, &chosen) {
            self.renamed += 1;
            chosen = format!("legacy-{}", self.renamed);
        }
        let ids = if sheet {
            &mut self.sheet_ids
        } else {
            &mut self.topic_ids
        };
        ids.insert(chosen.clone());
        chosen
    }

    fn style(&mut self, node: Node<'_, '_>, into: &mut Map<String, Value>) {
        if let Some(id) = attr(node, "style-id") {
            match self.styles.styles.get(id) {
                Some(style) => {
                    into.insert("style".into(), style.clone());
                }
                None => self.skip("找不到的样式"),
            }
        }
    }

    /// `xap:` 引用改指新包里的资源，其他地址原样保留。
    fn link(&mut self, uri: &str) -> String {
        let Some(path) = uri.strip_prefix("xap:") else {
            return uri.to_owned();
        };
        if !self.resources.contains_key(path) {
            let staged = (self.entry)(path).map(|bytes| {
                let hint = path.rsplit('/').next();
                self.package.stage_resource(bytes, hint).1
            });
            self.resources.insert(path.to_owned(), staged);
        }
        match self.resources.get(path) {
            Some(Some(new)) => new.clone(),
            _ => {
                self.skip("缺失的附件或图片");
                uri.to_owned()
            }
        }
    }

    fn sheet(&mut self, node: Node<'_, '_>) -> Result<Value, FormatError> {
        let mut sheet = Map::new();
        let id = self.unique(attr(node, "id"), true);
        sheet.insert("id".into(), json!(id));
        sheet.insert("class".into(), json!("sheet"));
        self.style(node, &mut sheet);
        if let Some(theme) = attr(node, "theme").and_then(|id| self.styles.themes.get(id)) {
            sheet.insert("theme".into(), theme.clone());
        }
        let mut root = None;
        for item in elements(node) {
            match name(&item) {
                "title" => {
                    sheet.insert("title".into(), json!(text(item)));
                }
                "topic" if root.is_none() => root = Some(self.tree(item)?),
                "relationships" => {
                    let list: Vec<Value> = elements(item)
                        .filter(|n| name(n) == "relationship")
                        .map(|n| self.relationship(n))
                        .collect();
                    sheet.insert("relationships".into(), Value::Array(list));
                }
                "legend" => match legend(item) {
                    Some(legend) => {
                        sheet.insert("legend".into(), legend);
                    }
                    None => self.skip("legend"),
                },
                other => self.skip(other),
            }
        }
        let root =
            root.ok_or_else(|| FormatError::ReadOnly("有一张画布没有中心主题".to_owned()))?;
        sheet.insert("rootTopic".into(), root);
        Ok(Value::Object(sheet))
    }

    /// 先序收集全部主题，再从后往前把子主题装进父主题。
    fn tree(&mut self, root: Node<'_, '_>) -> Result<Value, FormatError> {
        type Groups = BTreeMap<String, Vec<Value>>;
        let mut done: Vec<Finished> = Vec::new();
        let mut stack = vec![(root, None::<(usize, String)>, 0usize)];
        while let Some((node, parent, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                return Err(FormatError::TooDeep {
                    depth,
                    max: MAX_DEPTH,
                });
            }
            let index = done.len();
            let topic = self.topic(node);
            done.push((topic, parent));
            let mut children = Vec::new();
            for group in elements(node)
                .filter(|n| name(n) == "children")
                .flat_map(elements)
                .filter(|n| name(n) == "topics")
            {
                let kind = attr(group, "type").unwrap_or("attached");
                for item in elements(group).filter(|n| name(n) == "topic") {
                    children.push((item, Some((index, kind.to_owned())), depth + 1));
                }
            }
            stack.extend(children.into_iter().rev());
        }
        let mut groups: Vec<Groups> = Vec::new();
        groups.resize_with(done.len(), Groups::new);
        while let Some((mut topic, parent)) = done.pop() {
            let mut children = groups.pop().unwrap_or_default();
            for list in children.values_mut() {
                list.reverse();
            }
            if !children.is_empty() {
                // 直接移进去。`json!` 会把整棵子树递归地重新序列化，深的文件会栈溢出。
                let children = children.into_iter().map(|(k, v)| (k, Value::Array(v)));
                topic.insert("children".into(), Value::Object(children.collect()));
            }
            match parent {
                None => return Ok(Value::Object(topic)),
                Some((index, kind)) => {
                    if let Some(slot) = groups.get_mut(index) {
                        slot.entry(kind).or_default().push(Value::Object(topic));
                    }
                }
            }
        }
        Err(FormatError::ReadOnly("有一张画布没有中心主题".to_owned()))
    }

    /// 一个主题自己的字段，不含子主题。
    fn topic(&mut self, node: Node<'_, '_>) -> Map<String, Value> {
        let mut topic = Map::new();
        let original = attr(node, "id");
        let id = self.unique(original, false);
        if original == Some(id.as_str())
            && let Some(comments) = self.comments.remove(&id)
        {
            topic.insert("comments".into(), Value::Array(comments));
        }
        topic.insert("id".into(), json!(id));
        topic.insert("class".into(), json!("topic"));
        for (from, to) in [("structure-class", "structureClass"), ("branch", "branch")] {
            if let Some(value) = attr(node, from) {
                topic.insert(to.into(), json!(value));
            }
        }
        if let Some(href) = attr(node, "href") {
            let href = self.link(href);
            topic.insert("href".into(), json!(href));
        }
        self.style(node, &mut topic);
        let mut extensions = Vec::new();
        for item in elements(node) {
            match name(&item) {
                "children" => (),
                "title" => {
                    topic.insert("title".into(), json!(text(item)));
                    if let Some(width) = attr(item, "width").and_then(number)
                        && width > 0.0
                    {
                        topic.insert("customWidth".into(), number_value(width));
                    }
                }
                "position" => {
                    if let Some(position) = position(item) {
                        topic.insert("position".into(), position);
                    }
                }
                "img" => self.image(item, &mut topic),
                "notes" => self.notes(item, &mut topic),
                "labels" => {
                    let labels: Vec<String> = elements(item).map(text).collect();
                    topic.insert("labels".into(), json!(labels));
                }
                "marker-refs" => {
                    let markers: Vec<Value> = elements(item)
                        .filter_map(|n| attr(n, "marker-id"))
                        .map(|id| json!({"markerId": id}))
                        .collect();
                    topic.insert("markers".into(), Value::Array(markers));
                }
                "boundaries" => {
                    let list: Vec<Value> = elements(item).map(|n| self.range(n)).collect();
                    topic.insert("boundaries".into(), Value::Array(list));
                }
                "summaries" => {
                    let list: Vec<Value> = elements(item).map(|n| self.range(n)).collect();
                    topic.insert("summaries".into(), Value::Array(list));
                }
                "numbering" => extensions.extend(self.numbering(item)),
                "extensions" => {
                    for ext in elements(item) {
                        let Some(provider) = attr(ext, "provider") else {
                            continue;
                        };
                        // 附件的登记方式没有真实样本可对照，先如实计数。
                        for _ in ext
                            .descendants()
                            .filter(|n| n.has_tag_name_local("resource-ref"))
                        {
                            self.skip("扩展里的附件");
                        }
                        let content = child(ext, "content")
                            .map(|n| extension_content(n, 0))
                            .unwrap_or_default();
                        extensions.push(json!({"provider": provider, "content": content}));
                    }
                }
                other => self.skip(other),
            }
        }
        if !extensions.is_empty() {
            topic.insert("extensions".into(), Value::Array(extensions));
        }
        topic
    }

    fn image(&mut self, node: Node<'_, '_>, topic: &mut Map<String, Value>) {
        let Some(src) = attr(node, "src") else {
            return self.skip("没有地址的图片");
        };
        let mut image = Map::new();
        image.insert("src".into(), json!(self.link(src)));
        for key in ["width", "height"] {
            if let Some(n) = attr(node, key).and_then(number) {
                image.insert(key.into(), number_value(n));
            }
        }
        if let Some(align) = attr(node, "align") {
            image.insert("align".into(), json!(align));
        }
        topic.insert("image".into(), Value::Object(image));
    }

    fn notes(&mut self, node: Node<'_, '_>, topic: &mut Map<String, Value>) {
        let plain = child(node, "plain").map(text);
        let html = child(node, "html");
        let rich = html.and_then(|h| self.rich_note(h));
        let content = plain.filter(|p| !p.trim().is_empty()).or_else(|| {
            let lines: Vec<String> = elements(html?).map(text).collect();
            Some(lines.join("\n"))
        });
        if let Some(content) = content.filter(|c| !c.trim().is_empty()) {
            let mut notes = json!({"plain": {"content": content}});
            if let (Some(rich), Some(notes)) = (rich, notes.as_object_mut()) {
                notes.insert("realHTML".into(), json!({"content": rich}));
            }
            topic.insert("notes".into(), notes);
        }
    }

    /// 笔记的格式版本：加粗、斜体、下划线、删除线和网页链接。没有这些格式时返回
    /// `None`，只写纯文本，笔记照样能直接编辑。其余格式按类别计数。
    ///
    /// 标签写法和 `note.richText` 相同；原版会把旧笔记转成什么样，未经原版确认。
    fn rich_note(&mut self, html: Node<'_, '_>) -> Option<String> {
        let mut out = String::new();
        let mut formatted = false;
        let mut looks = false;
        // 待处理的节点，或一个元素处理完后要补的结束标签。
        let mut stack: Vec<Result<Node<'_, '_>, String>> = html.children().rev().map(Ok).collect();
        while let Some(next) = stack.pop() {
            let node = match next {
                Ok(node) => node,
                Err(end) => {
                    out.push_str(&end);
                    continue;
                }
            };
            if node.is_text() {
                escape_into(&mut out, node.text().unwrap_or_default());
                continue;
            }
            if !node.is_element() {
                continue;
            }
            let block = node.parent() == Some(html);
            let (mut tags, rest) = self.note_tags(node);
            looks |= rest;
            formatted |= !tags.is_empty();
            if block {
                tags.insert(0, "p");
            }
            let mut end = String::new();
            for tag in tags {
                out.push_str(&format!("<{tag}>"));
                end.insert_str(0, &format!("</{tag}>"));
            }
            if let Some(href) = attr(node, "href").map(str::trim) {
                let lower = href.to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    out.push_str("<a href=\"");
                    escape_into(&mut out, href);
                    out.push_str("\">");
                    end.insert_str(0, "</a>");
                    formatted = true;
                } else {
                    self.skip("笔记里不能识别的链接");
                }
            }
            if node.has_tag_name_local("img") {
                self.skip("笔记里的图片");
            }
            if (block && !node.has_children()) || node.has_tag_name_local("br") {
                out.push_str("<br/>");
            }
            stack.push(Err(end));
            stack.extend(node.children().rev().map(Ok));
        }
        if looks {
            self.skip("笔记里的颜色、字体和对齐");
        }
        formatted.then_some(out)
    }

    /// 样式里能用标签表达的部分，以及是否还有表达不了的。
    fn note_tags(&self, node: Node<'_, '_>) -> (Vec<&'static str>, bool) {
        let mut tags = Vec::new();
        let mut rest = false;
        let style = attr(node, "style-id").and_then(|id| self.styles.styles.get(id));
        let properties = style.and_then(|s| s["properties"].as_object());
        for (key, value) in properties.into_iter().flatten() {
            let value = value.as_str().unwrap_or_default();
            match (key.as_str(), value) {
                ("fo:font-weight" | "fo:font-style" | "fo:text-decoration", "normal" | "none") => {}
                ("fo:font-weight", "bold") => tags.push("strong"),
                ("fo:font-style", "italic") => tags.push("em"),
                ("fo:text-decoration", lines) => {
                    for line in lines.split_whitespace() {
                        match line {
                            "underline" => tags.push("u"),
                            "line-through" => tags.push("s"),
                            _ => rest = true,
                        }
                    }
                }
                _ => rest = true,
            }
        }
        // 属性在文件里的先后不影响结果。
        tags.sort_by_key(|tag| ["strong", "em", "u", "s"].iter().position(|t| t == tag));
        tags.dedup();
        (tags, rest)
    }

    /// 概要和外框：都是「范围 + 标题 + 样式」，概要另有指向概要主题的 id。
    fn range(&mut self, node: Node<'_, '_>) -> Value {
        let mut item = Map::new();
        for (from, to) in [("id", "id"), ("range", "range"), ("topic-id", "topicId")] {
            if let Some(value) = attr(node, from) {
                item.insert(to.into(), json!(value));
            }
        }
        if let Some(title) = child(node, "title") {
            item.insert("title".into(), json!(text(title)));
        }
        self.style(node, &mut item);
        Value::Object(item)
    }

    fn numbering(&mut self, node: Node<'_, '_>) -> Option<Value> {
        if ["prefix", "suffix"]
            .iter()
            .filter_map(|tag| child(node, tag))
            .any(|n| !matches!(text(n).trim(), "" | "."))
        {
            self.skip("编号的前缀和后缀");
        }
        let format = attr(node, "number-format").unwrap_or_default();
        let pattern = match format.rsplit('.').next().unwrap_or_default() {
            "arabic" => "numeral-arabic",
            "roman" => "numeral-roman",
            "uppercase" => "alphabet-uppercase",
            "lowercase" => "alphabet-lowercase",
            "none" => return None,
            _ => {
                self.skip("编号格式");
                return None;
            }
        };
        let mut content = json!({"pattern": pattern});
        if attr(node, "prepending-numbers").is_some_and(|v| v != "none")
            && let Some(content) = content.as_object_mut()
        {
            content.insert("tiered".into(), json!(true));
        }
        Some(json!({"provider": "org.xmind.ui.numbering", "content": content}))
    }

    fn relationship(&mut self, node: Node<'_, '_>) -> Value {
        let mut item = Map::new();
        for (from, to) in [("id", "id"), ("end1", "end1Id"), ("end2", "end2Id")] {
            if let Some(value) = attr(node, from) {
                item.insert(to.into(), json!(value));
            }
        }
        if let Some(title) = child(node, "title") {
            item.insert("title".into(), json!(text(title)));
        }
        let mut points = Map::new();
        for point in child(node, "control-points").into_iter().flat_map(elements) {
            let Some(index) = attr(point, "index") else {
                continue;
            };
            let mut value = Map::new();
            let place = child(point, "position").unwrap_or(point);
            for (from, key) in [
                (point, "amount"),
                (point, "angle"),
                (place, "x"),
                (place, "y"),
            ] {
                if let Some(n) = attr(from, key).and_then(number) {
                    value.insert(key.into(), number_value(n));
                }
            }
            points.insert(index.to_owned(), Value::Object(value));
        }
        if !points.is_empty() {
            item.insert("controlPoints".into(), Value::Object(points));
        }
        self.style(node, &mut item);
        Value::Object(item)
    }
}
