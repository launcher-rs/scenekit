use scenekit_core::{InspectorId, InspectorItem, InspectorSnapshot, NodeId, ValidationError};
use scenekit_math::{Quat, Vec3};

use crate::history::EditCommand;
use crate::panels::kind_short_name;
use crate::shell::EditorSession;

/// 单个选中节点项在截断前暴露的行数硬性上限。
pub const INSPECTOR_ROW_LIMIT: usize = 32;

/// 从检查器行路由到会话编辑命令的编辑器意图。
///
/// 映射刻意保持浅层：可见性/布尔/层编辑映射到专门的命令，变换字段编辑读取当前
/// 变换并只替换所触及的通道，因此检查器的部分写入会与其他编辑复合，而非整个覆盖变换。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum InspectorEdit {
    /// 重命名节点。
    Rename(String),
    /// 切换可见性。
    SetVisible(bool),
    /// 替换剔除的层掩码。
    SetLayer(u32),
    /// 替换平移通道。
    SetPosition(Vec3),
    /// 替换旋转通道（宿主提供的四元数）。
    SetRotation(Quat),
    /// 替换缩放通道。
    SetScale(Vec3),
}

impl EditorSession {
    /// 为当前交互选中的节点返回扁平的检查器行。
    ///
    /// 当没有节点处于活跃交互时（`SelectionState::active`），回退到第一个选中的
    /// id；选择为空时返回 `None`，宿主将其渲染为空面板。
    pub fn inspect_selected(&self) -> Option<InspectorItem> {
        let selection = self.graph().selection();
        let id = selection
            .active
            .or_else(|| selection.selected().first().copied())?;
        self.inspect_node(id)
    }

    /// 为单个节点返回扁平的检查器行——与 v1.5 快照树所用的是同一套词汇，
    /// 只是按节点呈现以供面板使用。
    ///
    /// 变换通道以标量行输出（位置/旋转/缩放逐分量），因此宿主可把行映射到控件种类，
    /// 无需逐类型解析。锁定的元数据仍会显示（行是否置灰是宿主的事）；
    /// 变更会在 [`EditorSession::apply_inspector_edit`] 中被拒绝。
    pub fn inspect_node(&self, id: NodeId) -> Option<InspectorItem> {
        let node = self.graph().get(id)?;
        let metadata = self.graph().editor_metadata(id);
        let label = metadata
            .and_then(|meta| meta.label.clone())
            .unwrap_or_else(|| node.name.clone());
        let transform = node.transform;

        let mut item = InspectorItem::new(InspectorId(0), label, kind_short_name(&node.kind))
            .field("visible", node.visible)
            .field("layer", node.layer as u64)
            .field("position", transform.translation)
            .field("rotation_x", transform.rotation.x)
            .field("rotation_y", transform.rotation.y)
            .field("rotation_z", transform.rotation.z)
            .field("rotation_w", transform.rotation.w)
            .field("scale", transform.scale);

        if let Some(meta) = metadata {
            item = item
                .field("locked", meta.locked)
                .field("tag_count", meta.tags.len());
        }
        Some(item)
    }

    /// 由已交付的 v1.5 实现产生整图的检查器快照。
    pub fn scene_snapshot(&self) -> InspectorSnapshot {
        use scenekit_core::Inspectable;
        self.graph().inspector_snapshot()
    }

    /// 让一次检查器编辑经由会话历史路由。
    ///
    /// 被锁定的节点会以 [`ValidationError::InvalidState`] 拒绝编辑；行保留但编辑
    /// 绝不落地，因此宿主可以确定性地闪示一个"已锁定"的反馈。
    pub fn apply_inspector_edit(
        &mut self,
        id: NodeId,
        edit: InspectorEdit,
    ) -> Result<&'static str, ValidationError> {
        let locked = self
            .graph()
            .editor_metadata(id)
            .map(|meta| meta.locked)
            .unwrap_or(false);
        if locked {
            return Err(ValidationError::InvalidState);
        }

        let command = match edit {
            InspectorEdit::Rename(name) => EditCommand::RenameNode { id, name },
            InspectorEdit::SetVisible(visible) => EditCommand::SetVisibility { id, visible },
            InspectorEdit::SetLayer(layer) => EditCommand::SetLayer { id, layer },
            InspectorEdit::SetPosition(position) => {
                let mut transform = self
                    .graph()
                    .get(id)
                    .ok_or(ValidationError::InvalidId)?
                    .transform;
                transform.translation = position;
                EditCommand::SetTransform { id, transform }
            }
            InspectorEdit::SetRotation(rotation) => {
                let mut transform = self
                    .graph()
                    .get(id)
                    .ok_or(ValidationError::InvalidId)?
                    .transform;
                transform.rotation = rotation;
                EditCommand::SetTransform { id, transform }
            }
            InspectorEdit::SetScale(scale) => {
                let mut transform = self
                    .graph()
                    .get(id)
                    .ok_or(ValidationError::InvalidId)?
                    .transform;
                transform.scale = scale;
                EditCommand::SetTransform { id, transform }
            }
        };
        self.do_command(command)
    }
}
