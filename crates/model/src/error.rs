use std::fmt;

/// 模型拒绝一次操作的原因。被拒绝的操作不会留下半次修改。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    NoSuchTopic,
    /// 主题已经不在文档里（例如已被删除）。
    NotLive,
    IsRoot,
    WouldCycle,
    IndexOutOfRange {
        index: usize,
        len: usize,
    },
    /// 父主题的子项里有看不懂的数据。
    OrderLocked(String),
    /// 主题还被别处引用（如关系线端点、主题链接）。
    Pinned(String),
    /// 只有普通子主题支持这个操作。
    NotAttached,
    /// 移走以后，这个概要就没有覆盖的主题了。
    SummaryLeftEmpty(String),
    AlreadyAttached,
    CalloutExists(String),
    DuplicateId(String),
    NoSuchSheet,
    LastSheet,
    TooManyTopics,
    /// 这个字段有专门的操作负责，不能当作普通字段直接改。
    ReservedField(String),
    /// 只允许在文档构建阶段调用的方法被用在了已生效的主题上。
    BuilderOnly,
    /// 内部结构不一致，属于程序缺陷。
    Corrupt(&'static str),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchTopic => write!(f, "主题不存在"),
            Self::NotLive => write!(f, "主题已不在文档中"),
            Self::IsRoot => write!(f, "中心主题不能移动或删除"),
            Self::WouldCycle => write!(f, "不能把主题移到它自己或它的子主题下面"),
            Self::IndexOutOfRange { index, len } => {
                write!(f, "插入位置 {index} 超出范围（最多 {len}）")
            }
            Self::OrderLocked(id) => write!(
                f,
                "主题 {id} 的子主题里有无法识别的数据，不能增删或调整顺序"
            ),
            Self::Pinned(id) => {
                write!(f, "主题 {id} 还被别处引用，不能删除")
            }
            Self::NotAttached => write!(f, "概要、标注和自由主题没有同级主题"),
            Self::SummaryLeftEmpty(id) => write!(
                f,
                "概要 {id} 只覆盖这一个主题，请先删除概要，或把它和概要一起移到别的主题下"
            ),
            Self::AlreadyAttached => write!(f, "主题已经在文档中"),
            Self::CalloutExists(id) => write!(f, "主题 {id} 已有标注，不能重复插入"),
            Self::DuplicateId(id) => write!(f, "ID 重复或为空：{id:?}"),
            Self::NoSuchSheet => write!(f, "画布不存在"),
            Self::LastSheet => write!(f, "文档至少要保留一张画布"),
            Self::TooManyTopics => write!(f, "主题数量超出上限"),
            Self::ReservedField(key) => write!(f, "字段 {key} 有专门的操作负责，不能直接修改"),
            Self::BuilderOnly => write!(f, "该方法只能在构建文档时使用"),
            Self::Corrupt(what) => write!(f, "文档内部结构不一致：{what}"),
        }
    }
}

impl std::error::Error for ModelError {}
