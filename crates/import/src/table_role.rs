//! 表格各列变成什么：按列名认，没有列名时看内容。认不出的列当自定义属性，不丢。

use crate::table::{Cell, Table};
use crate::table_value::{Order, typed};
use std::collections::HashSet;

/// 一列变成什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Title,
    /// 从左到右一列一层，例如「省、市、区」。
    Level,
    /// 数字，第几层。
    Depth,
    /// 上级主题的标题。
    Parent,
    Note,
    Label,
    Assignee,
    Start,
    Due,
    Progress,
    Priority,
    Status,
    Link,
    /// 自定义属性，名字是列名。
    Field,
    Skip,
}

/// 角色、参数里的写法、认得的列名（小写）。
const ROLES: &[(Role, &str, &str)] = &[
    (
        Role::Title,
        "title",
        "标题|標題|主题|主題|任务|任務|任务名称|任務名稱|名称|名稱|事项|事項|title|topic|task|task name|name|subject|summary|item|件名|タイトル|제목|작업|titel|aufgabe|titre|título|tarea|tarefa|titolo|название|задача",
    ),
    (Role::Level, "level", ""),
    (
        Role::Depth,
        "depth",
        "层级|層級|深度|大纲级别|大綱級別|大綱階層|level|depth|outline level",
    ),
    (
        Role::Parent,
        "parent",
        "父级|父級|父主题|父主題|上级|上級|父任务|父任務|上级任务|上級任務|parent|parent task|parent topic",
    ),
    (
        Role::Note,
        "note",
        "备注|備註|笔记|筆記|说明|說明|描述|note|notes|description|comment|comments|remarks|メモ|메모|notizen|notas",
    ),
    (
        Role::Label,
        "label",
        "标签|標籤|label|labels|tag|tags|タグ|태그|etiketten|étiquettes|etiquetas",
    ),
    (
        Role::Assignee,
        "assignee",
        "负责人|負責人|责任人|責任人|资源|資源|资源名称|資源名稱|经办人|經辦人|assignee|assignees|owner|resource|resources|resource names|assigned to|担当者|담당자|verantwortlich|responsable|responsável|responsabile|ответственный",
    ),
    (
        Role::Start,
        "start",
        "开始|開始|开始日期|開始日期|开始时间|開始時間|start|start date|begin|開始日|시작일|beginn|début|inicio|início|inizio|начало",
    ),
    (
        Role::Due,
        "due",
        "截止|截止日期|截止时间|截止時間|到期|到期日|结束|結束|结束日期|結束日期|完成日期|due|due date|deadline|end|end date|finish|finish date|期限|마감일|fällig|ende|échéance|fin|vencimiento|prazo|scadenza|срок",
    ),
    (
        Role::Progress,
        "progress",
        "进度|進度|完成度|完成率|完成百分比|progress|% complete|percent complete|進捗|진행률|fortschritt|progression|progreso|progresso|прогресс",
    ),
    (
        Role::Priority,
        "priority",
        "优先级|優先級|優先順序|priority|優先度|우선순위|priorität|priorité|prioridad|prioridade|priorità|приоритет",
    ),
    (
        Role::Status,
        "status",
        "状态|狀態|是否完成|status|state|done|completed|状態|상태|statut|estado|stato|статус",
    ),
    (
        Role::Link,
        "link",
        "链接|連結|网址|網址|url|link|website|リンク|링크|lien|enlace|collegamento|ссылка",
    ),
    (Role::Field, "field", ""),
    (Role::Skip, "skip", ""),
];

impl Role {
    pub fn as_str(self) -> &'static str {
        let found = ROLES.iter().find(|r| r.0 == self);
        found.map_or("field", |r| r.1)
    }

    pub fn parse(text: &str) -> Option<Self> {
        ROLES.iter().find(|r| r.1 == text).map(|r| r.0)
    }

    /// 全部角色，供界面列出来选。
    pub fn all() -> impl Iterator<Item = Self> {
        ROLES.iter().map(|r| r.0)
    }

    /// 按列名认，只认整个名字。
    fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        if name.is_empty() {
            return None;
        }
        if is_level_name(&name) {
            return Some(Role::Level);
        }
        let found = ROLES.iter().find(|r| r.2.split('|').any(|n| n == name));
        found.map(|r| r.0)
    }
}

/// 「一级」「第 2 级」「三级标题」「Level 1」「L2」。
fn is_level_name(name: &str) -> bool {
    let number = |s: &str| (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(rest) = name
        .strip_prefix("level")
        .or_else(|| name.strip_prefix('l'))
    {
        return number(rest.trim());
    }
    let rest = name.strip_prefix('第').unwrap_or(name);
    let mut chars = rest.chars().filter(|c| !c.is_whitespace());
    chars
        .next()
        .is_some_and(|c| "一二三四五六七八九123456789".contains(c))
        && chars.next().is_some_and(|c| "级級层層".contains(c))
}

/// 第一行是不是列名，各列叫什么、变成什么。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub header: bool,
    pub columns: Vec<(String, Role)>,
}

impl Plan {
    /// 自己认。`header` 指定第一行是不是列名，不指定就看内容。
    pub fn guess(table: &Table, header: Option<bool>) -> Self {
        let width = table.columns();
        let first: Vec<String> = (0..width).map(|c| table.cell(0, c).text()).collect();
        let header = header.unwrap_or_else(|| {
            let known = first.iter().any(|n| Role::named(n).is_some());
            table.rows.len() > 1 && (known || looks_like_names(table, width))
        });
        let mut columns: Vec<(String, Role)> = Vec::with_capacity(width);
        let names = unique_names(&first, header);
        for (raw, name) in first.iter().zip(names) {
            if !header || raw.trim().is_empty() {
                columns.push((name, Role::Field));
                continue;
            }
            let role = Role::named(raw).unwrap_or(Role::Field);
            // 同一种内容只取第一列，其余的当属性，免得互相盖掉。
            let many = matches!(role, Role::Level | Role::Label | Role::Field);
            let taken = !many && columns.iter().any(|(_, r)| *r == role);
            columns.push((name, if taken { Role::Field } else { role }));
        }
        let mut plan = Self { header, columns };
        if !header {
            plan.guess_without_names(table);
        }
        let titled = |c: &(String, Role)| matches!(c.1, Role::Title | Role::Level);
        if !plan.columns.iter().any(titled) {
            let free = plan.columns.iter().position(|c| c.1 == Role::Field);
            if let Some(column) = plan.columns.get_mut(free.unwrap_or(0)) {
                column.1 = Role::Title;
            }
        }
        plan
    }

    fn guess_without_names(&mut self, table: &Table) {
        // 每行只有一格有字：位置越靠右，层级越深。
        let one = |r: &Vec<Cell>| r.iter().filter(|c| !c.is_empty()).count() == 1;
        if self.columns.len() > 1 && table.rows.iter().all(one) {
            for column in &mut self.columns {
                column.1 = Role::Level;
            }
            return;
        }
        // 千枝自己导出的 Excel：第几层、标题、备注。
        let mut last = -1.0;
        let depths = table.rows.iter().all(|row| {
            let depth = match row.first().map(|c| typed(c, Order::Unknown)) {
                Some(Cell::Number(n)) if n.fract() == 0.0 && n >= 0.0 && n <= last + 1.0 => n,
                _ => return false,
            };
            last = depth;
            true
        });
        if depths && self.columns.len() >= 2 {
            let roles = [Role::Depth, Role::Title, Role::Note];
            for (column, role) in self.columns.iter_mut().zip(roles) {
                column.1 = role;
            }
        }
    }
}

/// 第一行全是字，下面同一列却有数字或日期。
fn looks_like_names(table: &Table, width: usize) -> bool {
    let kind = |r: usize, c: usize| typed(table.cell(r, c), Order::Unknown);
    let value = |r, c| matches!(kind(r, c), Cell::Number(_) | Cell::Date(_));
    width > 1
        && (0..width).all(|c| matches!(kind(0, c), Cell::Text(_)))
        && (1..table.rows.len().min(20)).any(|r| (0..width).any(|c| value(r, c)))
}

/// 各列的名字，互不相同。按名字取属性时不分大小写、只认第一个，
/// 所以后面的同名列加编号（「金额 2」），没有列名的用 A、B、C，也不和已有的撞上。
fn unique_names(first: &[String], header: bool) -> Vec<String> {
    let clean = |n: &String| n.split_whitespace().collect::<Vec<_>>().join(" ");
    let written: Vec<String> = match header {
        true => first.iter().map(clean).collect(),
        false => vec![String::new(); first.len()],
    };
    // 写在表里的名字先占住，编号不会占掉后面真叫「金额 2」的列。
    let all: HashSet<String> = written.iter().map(|n| n.to_lowercase()).collect();
    let mut used = HashSet::new();
    let mut names = Vec::with_capacity(written.len());
    for (c, name) in written.into_iter().enumerate() {
        let own = !name.is_empty();
        let base = if own { name } else { letters(c) };
        let key = base.to_lowercase();
        let free = |k: &String, used: &HashSet<String>| !all.contains(k) && !used.contains(k);
        if (own && !used.contains(&key)) || free(&key, &used) {
            used.insert(key);
            names.push(base);
            continue;
        }
        let mut n = 2;
        while !free(&format!("{key} {n}"), &used) {
            n += 1;
        }
        used.insert(format!("{key} {n}"));
        names.push(format!("{base} {n}"));
    }
    names
}

/// 列号写成 A、B……Z、AA。
fn letters(column: usize) -> String {
    let mut out = Vec::new();
    let mut left = Some(column);
    while let Some(n) = left {
        out.push(char::from(b'A' + u8::try_from(n % 26).unwrap_or(0)));
        left = (n / 26).checked_sub(1);
    }
    out.iter().rev().collect()
}
