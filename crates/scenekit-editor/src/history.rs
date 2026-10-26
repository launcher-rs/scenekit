use std::string::String;
use std::vec::Vec;

use scenekit_core::{NodeId, ValidationError};
use scenekit_math::Transform;
use scenekit_scene::SceneGraph;

/// [`EditHistory`] 保留的默认最大撤销步数。
pub const HISTORY_DEFAULT_CAP: usize = 128;

/// 类 Gizmo 的合并键会持续合并多少个会话 tick。
///
/// 连续拖拽每秒会产生数十次 `SetTransform` 更新；按键加上 tick 窗口把它们
/// 合并起来，使撤销栈保持在手势粒度，而非被每次指针移动一步所淹没。
pub const COALESCE_WINDOW_TICKS: u64 = 30;

/// 一个具体、可逆的场景编辑。
///
/// 命令是枚举而非 trait：它们保持 `Clone` + `PartialEq`（并在 `serde` feature
/// 下可 serde 序列化），因此会话能够记录、重放并持久化设计者所执行的确切编辑序列。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EditCommand {
    /// 重命名节点。
    RenameNode { id: NodeId, name: String },
    /// 显示或隐藏节点及其负载。
    SetVisibility { id: NodeId, visible: bool },
    /// 指派相机剔除的层掩码。
    SetLayer { id: NodeId, layer: u32 },
    /// 替换局部变换（位置、旋转、缩放）。
    SetTransform { id: NodeId, transform: Transform },
    /// 将节点移到新的父节点下（`None` 表示重父到某个根）。
    ReparentNode { id: NodeId, parent: Option<NodeId> },
}

impl EditCommand {
    /// 供历史行与遥测使用的稳定标签。
    pub fn label(&self) -> &'static str {
        match self {
            Self::RenameNode { .. } => "rename_node",
            Self::SetVisibility { .. } => "set_node_visibility",
            Self::SetLayer { .. } => "set_node_layer",
            Self::SetTransform { .. } => "set_node_transform",
            Self::ReparentNode { .. } => "reparent_node",
        }
    }

    /// `self` 与 `other` 是否可以合并为一条历史条目。
    ///
    /// 只有同一节点的变换更新才会合并：重命名、可见性翻转与重父各自都是值得
    /// 记录的事件。
    pub fn coalesces_with(&self, other: &EditCommand) -> bool {
        matches!(
            (self, other),
            (Self::SetTransform { id: a, .. }, Self::SetTransform { id: b, .. }) if a == b
        )
    }

    /// 将命令应用到 `graph`，返回可恢复先前状态的逆命令。
    ///
    /// 读发生在写之前，因此即使当前值等于命令的目标值，`undo` 依然有效。
    /// 定位节点的失败会在任何变更发生前以 [`ValidationError::InvalidId`] 呈现。
    pub fn apply(self, graph: &mut SceneGraph) -> Result<EditCommand, ValidationError> {
        match self {
            Self::RenameNode { id, name } => {
                let node = graph.get_mut(id).ok_or(ValidationError::InvalidId)?;
                let inverse = Self::RenameNode {
                    id,
                    name: node.name.clone(),
                };
                node.name = name;
                Ok(inverse)
            }
            Self::SetVisibility { id, visible } => {
                let node = graph.get_mut(id).ok_or(ValidationError::InvalidId)?;
                let inverse = Self::SetVisibility {
                    id,
                    visible: node.visible,
                };
                node.visible = visible;
                Ok(inverse)
            }
            Self::SetLayer { id, layer } => {
                let node = graph.get_mut(id).ok_or(ValidationError::InvalidId)?;
                let inverse = Self::SetLayer {
                    id,
                    layer: node.layer,
                };
                node.layer = layer;
                Ok(inverse)
            }
            Self::SetTransform { id, transform } => {
                let inverse = Self::SetTransform {
                    id,
                    transform: graph.get(id).ok_or(ValidationError::InvalidId)?.transform,
                };
                graph.set_local_transform(id, transform)?;
                Ok(inverse)
            }
            Self::ReparentNode { id, parent } => {
                let inverse = Self::ReparentNode {
                    id,
                    parent: graph.parent(id),
                };
                graph.reparent(id, parent)?;
                Ok(inverse)
            }
        }
    }
}

/// 一条撤销条目：应用了什么、什么恢复先前状态，以及连续编辑如何分组。
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    /// 所应用命令的稳定标签。
    pub label: &'static str,
    /// 正向命令（由重做重新应用）。
    pub applied: EditCommand,
    /// 逆命令（由撤销应用）。
    pub inverse: EditCommand,
    /// 当条目属于某个连续手势时的合并键。
    pub coalesce: Option<u8>,
    /// 记录该条目时的会话 tick。
    pub tick: u64,
}

/// 有界的场景编辑撤销/重做栈。
///
/// 溢出时最先丢弃最旧的条目（仅在罕见的溢出时 `remove(0)`），每条新命令都会
/// 清空重做，且连续的类 Gizmo 输入按键加 tick 窗口合并，因此一次拖拽就是一步撤销。
#[derive(Clone, Debug, Default)]
pub struct EditHistory {
    undo: Vec<HistoryEntry>,
    redo: Vec<EditCommand>,
    cap: usize,
}

impl EditHistory {
    /// 具有 [`HISTORY_DEFAULT_CAP`] 步撤销容量的历史。
    pub fn new() -> Self {
        Self::with_capacity(HISTORY_DEFAULT_CAP)
    }

    /// 自定义撤销上限的历史。
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            cap,
        }
    }

    /// 记录一次已应用的编辑及其逆命令。
    ///
    /// `coalesce` 把连续的命令（相同键、相同节点、tick 相差在
    /// [`COALESCE_WINDOW_TICKS`] 之内）归并到已有条目中，并保留*首个*逆命令，
    /// 以便撤销时恢复到手势开始前的场景。
    pub fn record(
        &mut self,
        applied: EditCommand,
        inverse: EditCommand,
        coalesce: Option<u8>,
        tick: u64,
    ) {
        let label = applied.label();
        if let (Some(key), Some(top)) = (coalesce, self.undo.last_mut())
            && top.coalesce == Some(key)
            && tick.saturating_sub(top.tick) <= COALESCE_WINDOW_TICKS
            && top.applied.coalesces_with(&applied)
        {
            top.applied = applied;
            top.tick = tick;
            self.redo.clear();
            return;
        }
        self.undo.push(HistoryEntry {
            label,
            applied,
            inverse,
            coalesce,
            tick,
        });
        if self.undo.len() > self.cap {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// 弹出最新的撤销条目，把两个方向都交给会话。
    pub fn pop_undo(&mut self) -> Option<HistoryEntry> {
        self.undo.pop()
    }

    /// 为重做排入一条正向命令。
    pub fn push_redo(&mut self, command: EditCommand) {
        self.redo.push(command);
    }

    /// 弹出最新的重做命令。
    pub fn pop_redo(&mut self) -> Option<EditCommand> {
        self.redo.pop()
    }

    /// 压入一条撤销条目，且不触碰重做栈。
    ///
    /// 仅供重做重放使用：重做命令已被弹出并应用，其新近计算出的逆命令在此记录，
    /// 而其余重做步骤仍留在队列中。
    pub fn push_undo_entry(&mut self, applied: EditCommand, inverse: EditCommand) {
        let label = applied.label();
        self.undo.push(HistoryEntry {
            label,
            applied,
            inverse,
            coalesce: None,
            tick: 0,
        });
        if self.undo.len() > self.cap {
            self.undo.remove(0);
        }
    }

    /// 当前保留的撤销条目数。
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// 当前排入队列的重做命令数。
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// 是否存在至少一步撤销。
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// 是否存在至少一步重做。
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// 下一步撤销的标签，用于菜单行。
    pub fn peek_undo_label(&self) -> Option<&'static str> {
        self.undo.last().map(|entry| entry.label)
    }

    /// 清空两个方向（宿主已更换场景图）。
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
