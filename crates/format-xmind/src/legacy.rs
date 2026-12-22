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
            other => run.skip(other),
        }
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
                    if let (Some(x), Some(y)) = (
                        attr(item, "x").and_then(number),
                        attr(item, "y").and_then(number),
                    ) {
                        let position = json!({"x": number_value(x), "y": number_value(y)});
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
        if html.is_some_and(|h| {
            h.descendants()
                .any(|n| n.has_tag_name_local("img") || attr(n, "style-id").is_some())
        }) {
            self.skip("笔记里的图片和文字格式");
        }
        let content = plain.filter(|p| !p.trim().is_empty()).or_else(|| {
            let lines: Vec<String> = elements(html?).map(text).collect();
            Some(lines.join("\n"))
        });
        if let Some(content) = content.filter(|c| !c.trim().is_empty()) {
            topic.insert("notes".into(), json!({"plain": {"content": content}}));
        }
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
