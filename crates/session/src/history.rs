use mm_model::Op;

/// 事务来源：用于区分人工编辑与智能体编辑，防止 AI 审阅撤回误伤人工改动。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TxnOrigin {
    User,
    Ai,
}

/// 智能体事务的审阅状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReviewStatus {
    Pending,
    Accepted,
}

impl ReviewStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
        }
    }
}

/// 一次命令产生的全部操作。`backward[i]` 是 `forward[i]` 的逆操作。
#[derive(Default)]
pub(crate) struct Txn {
    pub forward: Vec<Op>,
    pub backward: Vec<Op>,
    pub changes: Vec<String>,
    pub reverses: Option<u64>,
    pub touched: crate::stamps::Touched,
}

pub(crate) struct Entry {
    pub command_id: &'static str,
    pub label: &'static str,
    pub origin: TxnOrigin,
    pub base_state: u64,
    pub review: ReviewStatus,
    pub txn: Txn,
    serial: u64,
}

impl Entry {
    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn txn_id(&self) -> String {
        format!("ai-txn-{}", self.serial)
    }
}

/// 撤销和重做栈。一条命令对应一个条目，一次撤销整条命令。
#[derive(Default)]
pub(crate) struct History {
    pub undo: Vec<Entry>,
    pub redo: Vec<Entry>,
    last_serial: u64,
}

impl History {
    pub fn push(
        &mut self,
        command_id: &'static str,
        label: &'static str,
        origin: TxnOrigin,
        txn: Txn,
    ) -> u64 {
        let base_state = self.state();
        self.last_serial += 1;
        let serial = self.last_serial;
        self.redo.clear();
        self.undo.push(Entry {
            command_id,
            label,
            origin,
            base_state,
            review: ReviewStatus::Pending,
            txn,
            serial,
        });
        serial
    }

    /// 标识文档当前内容的编号。撤销回到保存时的状态后，编号也回到保存时的值，
    /// 所以「改了再撤销」不算有未保存的修改。
    pub fn state(&self) -> u64 {
        self.undo.last().map_or(0, |e| e.serial)
    }
}

impl Txn {
    /// 提交时记录文案，后续人工改名不能改写当时的建议。限制单条预览的占用。
    pub fn describe(&mut self, doc: &mm_model::Document) {
        let brief = |s: &str| -> String {
            let mut chars = s.chars();
            let mut out: String = chars.by_ref().take(96).collect();
            if chars.next().is_some() {
                out.push('…');
            }
            out
        };
        let name = |k| {
            doc.topic(k)
                .map(|t| brief(t.title_str()))
                .unwrap_or_default()
        };
        for (op, undo) in self.forward.iter().zip(&self.backward).take(12) {
            let text = match (op, undo) {
                (Op::SetTitle { title: to, .. }, Op::SetTitle { title: from, .. }) => format!(
                    "改名  {} → {}",
                    brief(from.as_deref().unwrap_or_default()),
                    brief(to.as_deref().unwrap_or_default())
                ),
                (Op::Attach { topic, parent, .. }, _) => {
                    format!("新增  {} › {}", name(*parent), name(*topic))
                }
                (Op::InsertParent { topic, new }, _) => {
                    format!("新增  {} › {}", name(*new), name(*topic))
                }
                (Op::Detach { topic } | Op::Dissolve { topic }, _) => {
                    format!("移除  {}", name(*topic))
                }
                (Op::Move { topic, parent, .. }, _) => {
                    format!("移动  {} → {}", name(*topic), name(*parent))
                }
                (Op::Float { topic }, _) => format!("移出  {}", name(*topic)),
                (Op::SetFolded { topic, folded }, _) => format!(
                    "{}  {}",
                    if *folded { "折叠" } else { "展开" },
                    name(*topic)
                ),
                (Op::SetTopicField { topic, key, .. }, _) => {
                    format!("修改  {} · {}", name(*topic), brief(key))
                }
                _ => continue,
            };
            self.changes.push(text);
        }
    }
}

impl History {
    /// 逆向扫过撤销栈。只允许穿过其他主题的简单改名，碰到结构或富文本变化即停。
    pub fn independent_titles(&self) -> std::collections::HashSet<u64> {
        let mut seen = std::collections::HashSet::new();
        let mut allowed = std::collections::HashSet::new();
        for e in self.undo.iter().rev() {
            let [Op::SetTitle { topic, .. }] = e.txn.forward.as_slice() else {
                break;
            };
            if seen.insert(*topic)
                && e.origin == TxnOrigin::Ai
                && e.review == ReviewStatus::Pending
                && e.serial() != self.state()
            {
                allowed.insert(e.serial());
            }
        }
        allowed
    }
    pub fn reversed(&self) -> std::collections::HashSet<u64> {
        self.undo.iter().filter_map(|e| e.txn.reverses).collect()
    }
}
