//! 仅在选定目录中按概念、上下文和可选的本地词向量召回。不建立持久索引。
use super::{Args, flag, index, required_topic, text};
use crate::{CommandError, Session, library, map_link};
use mm_model::{Document, Topic};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Read, path::Path};
type Result<T> = std::result::Result<T, CommandError>;
fn bad(msg: &str) -> CommandError {
    CommandError::BadArgs(msg.into())
}

// 每行一个概念，首词用于解释召回依据。可通过 expand 提供领域用语。
const CONCEPTS: &str = "
预算 成本 经费 花费 开支 支出 费用 资金 价钱 价格 造价 报价 多少钱 budget expense cost spending
收入 收益 营收 销售额 revenue income
盈利 利润 毛利 profit
增长 拉新 获客 引流 推广 投放 营销 growth marketing
留存 复购 回访 活跃度 retention
用户 客户 顾客 消费者 user customer client
满意度 口碑 评价 好评 satisfaction
反馈 投诉 建议 意见 feedback
排期 工期 时间表 时间线 日程 进度 计划 里程碑 schedule timeline milestone
截止 到期 期限 最晚 deadline due
延期 逾期 超期 延误 推迟 delay overdue
发布 上线 发版 部署 上架 launch release deployment
交付 验收 交接 delivery acceptance
质量 质检 测试 回归 验证 test testing qa
故障 问题 缺陷 异常 报错 崩溃 修复 bug crash fix
风险 隐患 障碍 阻塞 威胁 风险点 risk blocker
安全 防护 隐私 权限 保密 security privacy
性能 速度 耗时 卡顿 延迟 提速 优化 performance latency
设计 交互 原型 界面 视觉 design prototype ui ux
研发 编程 编码 开发 实现 engineering development coding
需求 功能 特性 requirement feature
研究 调研 分析 调查 research study
分工 责任人 负责人 负责 谁来 人员 指派 owner assignee
招聘 人才 面试 岗位 hiring recruitment
会议 例会 周会 纪要 meeting minutes
待办 行动项 下一步 任务 清单 todo task action
目标 目的 指标 关键结果 goal objective okr kpi
成果 产出 结果 总结 复盘 回顾 summary retrospective
学习 复习 备考 培训 课程 教学 study learning training
笔记 知识 资料 文档 文献 notes documentation
人工智能 大模型 机器学习 智能体 ai llm agent
数据 统计 报表 图表 analytics data
存储 备份 归档 保存 backup storage
健康 医疗 诊疗 保健 health
运动 健身 锻炼 跑步 exercise fitness
出行 旅行 旅游 行程 travel trip
交通 车票 航班 机票 通勤 transport flight
住宿 酒店 民宿 hotel accommodation
餐饮 饮食 美食 食物 food dining
环保 低碳 节能 可持续 sustainability
";
fn contains(value: &str, token: &str) -> bool {
    if !token.is_ascii() {
        return value.contains(token);
    }
    value.match_indices(token).any(|(i, _)| {
        let edge = |c: char| c.is_ascii_alphanumeric();
        !value[..i].ends_with(edge) && !value[i + token.len()..].starts_with(edge)
    })
}
fn normalized(s: &str, max: usize) -> String {
    s.chars().take(max).flat_map(char::to_lowercase).collect()
}
fn tags(t: &Topic) -> String {
    t.extra
        .get("labels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(64)
        .map(|s| normalized(s, 128))
        .collect::<Vec<_>>()
        .join(" ")
}
fn note(t: &Topic) -> String {
    normalized(
        t.extra
            .get("notes")
            .and_then(|n| n.pointer("/plain/content"))
            .and_then(Value::as_str)
            .unwrap_or_default(),
        4096,
    )
}
struct Terms(BTreeMap<String, (u32, String)>);
impl Terms {
    fn add(&mut self, word: &str, weight: u32, why: &str) {
        let word = word.trim();
        if word.is_empty() {
            return;
        }
        let e = self.0.entry(word.into()).or_default();
        if e.0 < weight {
            *e = (weight, why.to_owned());
        }
    }
    fn query(&mut self, q: &str, weight: u32) {
        let q = q.trim();
        if q.is_empty() {
            return;
        }
        self.add(q, weight, q);
        for word in q
            .split(|c: char| c.is_whitespace() || "，、。！？：,;?！".contains(c))
            .filter(|s| !s.is_empty())
        {
            if !matches!(
                word,
                "the" | "and" | "of" | "to" | "for" | "a" | "is" | "in" | "on" | "的" | "和"
            ) {
                self.add(word, weight * 9 / 10, word);
            }
        }
        for line in CONCEPTS.lines() {
            if line.split_whitespace().any(|term| contains(q, term)) {
                let concept = line.split_whitespace().next().unwrap_or_default();
                for term in line.split_whitespace() {
                    self.add(term, weight * 4 / 5, concept);
                }
            }
        }
        let chars = q.chars().take(96).collect::<Vec<_>>();
        for pair in chars.windows(2) {
            if pair.iter().all(|c| ('一'..='鿿').contains(c)) {
                let part = pair.iter().collect::<String>();
                if !matches!(
                    part.as_str(),
                    "什么"
                        | "如何"
                        | "哪些"
                        | "相关"
                        | "关于"
                        | "我们"
                        | "一个"
                        | "这个"
                        | "是否"
                        | "可以"
                        | "帮我"
                        | "查找"
                        | "有关"
                        | "需要"
                        | "主题"
                        | "问题"
                        | "内容"
                ) {
                    self.add(&part, weight / 2, &part);
                }
            }
        }
    }
    fn score(&self, fields: &[(String, u32)]) -> Option<(u32, String)> {
        let mut hits = BTreeMap::new();
        for (word, (weight, why)) in &self.0 {
            for (value, scale) in fields {
                if !value.is_empty() && contains(value, word) {
                    let n = weight * scale / 100;
                    let e = hits.entry(why.as_str()).or_insert((0, word));
                    if n > e.0 {
                        *e = (n, word)
                    }
                    break;
                }
            }
        }
        let mut ranked = hits.into_iter().collect::<Vec<_>>();
        ranked.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
        let mut score = ranked.first()?.1.0;
        let mut why = Vec::new();
        for (i, (name, (n, w))) in ranked.into_iter().take(3).enumerate() {
            if i > 0 {
                score += n / 8
            }
            why.push(if name == w {
                name.to_owned()
            } else {
                format!("{name} ↔ {w}")
            });
        }
        (score >= 30).then(|| (score.min(100), why.join(" · ")))
    }
}
pub(super) fn search(s: &mut Session, a: &Args) -> Result<Value> {
    scan(s.doc(), s.path(), a, false, &|| false)
}
pub(super) fn recommend(s: &mut Session, a: &Args) -> Result<Value> {
    required_topic(s, a, "topic")?;
    scan(s.doc(), s.path(), a, true, &|| false)
}
pub fn scan(
    doc: &Document,
    path: Option<&Path>,
    a: &Args,
    related: bool,
    stop: &dyn Fn() -> bool,
) -> Result<Value> {
    let notes = flag(a, "notes") == Some(true);
    let mut terms = Terms(BTreeMap::new());
    let mut skip = std::collections::HashSet::new();
    let q = if related {
        let key = text(a, "topic")
            .and_then(|id| doc.find(id))
            .ok_or_else(|| bad("请先选择参考主题"))?;
        let t = doc.topic(key).ok_or_else(|| bad("找不到参考主题"))?;
        skip.insert(key);
        if let Some(k) = t.parent() {
            skip.insert(k);
        }
        terms.query(&normalized(&tags(t), 256), 95);
        if notes {
            terms.query(&normalized(&note(t), 96), 55);
        }
        skip.extend(t.children().iter().copied());
        for &child in t.children().iter().take(6) {
            if let Some(c) = doc.topic(child) {
                terms.query(&normalized(c.title_str(), 40), 55);
            }
        }
        normalized(t.title_str(), 256)
    } else {
        let query = text(a, "query")
            .map(str::trim)
            .filter(|q| !q.is_empty() && q.chars().count() <= 256)
            .ok_or_else(|| bad("请输入 1 至 256 个字符"))?;
        query.to_lowercase()
    };
    terms.query(&q, 100);
    if let Some(extra) = a.get("expand") {
        for v in extra
            .as_array()
            .filter(|v| v.len() <= 12)
            .ok_or_else(|| bad("最多 12 条扩展词"))?
        {
            let term = v
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty() && v.len() <= 160)
                .ok_or_else(|| bad("扩展词无效"))?;
            terms.add(&term.to_lowercase(), 85, "扩展词");
        }
    }
    if terms.0.is_empty() {
        return Err(bad("该主题没有可用于推荐的内容"));
    }
    let vectors = if let Some(file) = text(a, "vectors") {
        expand_vectors(&mut terms, &q, Path::new(file), stop)?
    } else {
        0
    };
    let limit = index(a, "limit").unwrap_or(30);
    if !(1..=100).contains(&limit) {
        return Err(bad("结果数需在 1 到 100 之间"));
    }
    let (mut files, mut cut) = if let Some(folder) = text(a, "folder") {
        let dir = Path::new(folder);
        if !dir.is_dir() {
            return Err(bad("请选择有效文件夹"));
        }
        library::collect(&[], &[dir.canonicalize()?])
    } else {
        (Vec::new(), false)
    };
    files.sort();
    let mut hits = Vec::new();
    let mut failed = Vec::new();
    let mut seen = 0;
    let mut total = 0usize;
    let mut count = 0;
    'maps: for file in std::iter::once(None).chain(files.iter().map(Some)) {
        if stop() {
            cut = true;
            break;
        }
        let loaded;
        let (current, source) = if let Some(f) = file {
            if path.is_some_and(|p| map_link::same_file(p, f)) {
                continue;
            }
            let Some(other) = library::read_map(f) else {
                failed.push(f);
                continue;
            };
            loaded = other;
            (&loaded, Some(f.as_path()))
        } else {
            (doc, path)
        };
        seen += 1;
        for sheet in current.sheets() {
            for key in current.walk(sheet.root) {
                count += 1;
                if stop() || count > 250_000 {
                    cut = true;
                    break 'maps;
                }
                let Some(t) = current.topic(key) else {
                    continue;
                };
                if (file.is_none() && skip.contains(&key)) || t.title_str().trim().is_empty() {
                    continue;
                }
                let under = t
                    .parent()
                    .and_then(|k| current.topic(k))
                    .map(|p| p.title_str())
                    .unwrap_or_default();
                let mut fields = vec![(normalized(t.title_str(), 1024), 100), (tags(t), 95)];
                if notes {
                    fields.push((note(t), 70));
                }
                fields.push((normalized(under, 128), 40));
                if let Some((score, reason)) = terms.score(&fields) {
                    total += 1;
                    hits.push((score,json!({"title":t.title_str(),"topic":t.id,"sheet":sheet.title,"source":source,"current":file.is_none(),"under":under,"score":score,"reason":reason})));
                    if hits.len() >= 2 * limit {
                        hits.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
                        hits.truncate(limit);
                    }
                }
            }
        }
    }
    hits.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    let items = hits
        .into_iter()
        .take(limit)
        .map(|(_, v)| v)
        .collect::<Vec<_>>();
    Ok(
        json!({"items":items,"total":total,"files":seen,"unreadable":failed,"incomplete":cut||total>limit,"vectorTerms":vectors}),
    )
}

// 读用户自选的 UTF-8 word2vec 文本子集。只在内存计算查询向量的最近邻。
fn expand_vectors(
    terms: &mut Terms,
    q: &str,
    file: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<usize> {
    const MAX: u64 = 64 * 1024 * 1024;
    if !file.is_file()
        || file
            .extension()
            .is_none_or(|v| !v.eq_ignore_ascii_case("vec"))
    {
        return Err(bad("请选择 .vec 词向量文本文件"));
    }
    let mut raw = String::new();
    std::fs::File::open(file)?
        .take(MAX + 1)
        .read_to_string(&mut raw)?;
    if raw.len() > MAX as usize {
        return Err(bad("词向量文件不能超过 64 MiB"));
    }
    let mut lines = raw.lines();
    let mut head = lines.next().unwrap_or_default().split_whitespace();
    let parse = |v: &str| v.parse::<usize>().ok();
    let error = || bad("词向量格式无效，首行应为词数和维数");
    let count = head
        .next()
        .and_then(parse)
        .filter(|v| (1..=200_000).contains(v))
        .ok_or_else(error)?;
    let dims = head
        .next()
        .and_then(parse)
        .filter(|v| (2..=1024).contains(v))
        .ok_or_else(error)?;
    if head.next().is_some() || count * dims > 12_000_000 {
        return Err(error());
    }
    let mut rows = Vec::new();
    let mut query = vec![0.0f64; dims];
    let norm = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    for line in lines.filter(|s| !s.is_empty()) {
        if stop() {
            return Err(bad("已停止搜索"));
        }
        if rows.len() >= count {
            return Err(error());
        }
        let mut fields = line.split_whitespace();
        let word = fields
            .next()
            .filter(|s| s.len() <= 160)
            .ok_or_else(error)?
            .to_lowercase();
        let vector: Vec<_> = fields
            .take(dims + 1)
            .map(|v| v.parse::<f64>().map_err(|_| error()))
            .collect::<Result<_>>()?;
        let length = norm(&vector);
        if vector.len() != dims || !length.is_finite() || length == 0.0 {
            return Err(error());
        }
        if contains(q, &word) {
            for (dst, x) in query.iter_mut().zip(&vector) {
                *dst += x / length;
            }
        }
        rows.push((word, vector, length));
    }
    if rows.len() != count {
        return Err(error());
    }
    let n = norm(&query);
    if n == 0.0 {
        return Ok(0);
    }
    let mut nearest = Vec::new();
    for (word, v, length) in rows {
        if contains(q, &word) {
            continue;
        }
        let cos = query.iter().zip(v).map(|(x, y)| x * y).sum::<f64>() / (length * n);
        if cos >= 0.65 {
            nearest.push((word, cos));
        }
    }
    nearest.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (word, sim) in nearest.iter().take(24) {
        terms.add(word, (sim * 88.0).round() as u32, "词向量");
    }
    Ok(nearest.len().min(24))
}
