use std::string::String;
use std::vec::Vec;

use scenekit_core::NodeId;
use scenekit_scene::{NodeKind, SceneGraph};

/// 一次场景树求解所发出的行数上限。
///
/// 超大场景会超出此值而流式呈现；面板选择滚动而非无限制地增大帧开销。
/// 这个上限是 API 契约的一部分，而非一个调参常量。
pub const SCENE_PANEL_ROW_LIMIT: usize = 256;

/// 供宿主面板使用的一行展平后的场景树。
///
/// 深度决定缩进；选择/隐藏/锁定让宿主能绘制某行的样式，而无需触碰图状态本身。
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePanelRow {
    /// 该行所代表的节点。
    pub id: NodeId,
    /// 层级深度（根为零）。
    pub depth: usize,
    /// 编辑器标签：有元数据标签时用之，否则用节点名称。
    pub label: String,
    /// 用于绘制徽标的简短负载标签（`"mesh"`、`"light"`……）。
    pub kind: &'static str,
    /// 该行是否处于图的选中集合内。
    pub selected: bool,
    /// 该节点是否对渲染隐藏。
    pub hidden: bool,
    /// 该节点是否锁定了编辑器变更。
    pub locked: bool,
}

/// 节点种类的简短负载标签，与检查器词汇一致。
pub fn kind_short_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Empty => "empty",
        NodeKind::Group => "group",
        NodeKind::Mesh { .. } => "mesh",
        NodeKind::Light { .. } => "light",
        NodeKind::Camera { .. } => "camera",
        NodeKind::Sprite(_) => "sprite",
        NodeKind::Particles { .. } => "particles",
        NodeKind::Terrain { .. } => "terrain",
        NodeKind::Sky { .. } => "sky",
        NodeKind::XrAnchor { .. } => "xr_anchor",
        NodeKind::AudioSource { .. } => "audio_source",
        NodeKind::PhysicsBody { .. } => "physics_body",
        NodeKind::Water { .. } => "water",
    }
}

/// 将图展平为场景面板行，深度优先，根按顺序。
///
/// 确定性的双栈遍历（子节点保持注册顺序，根保持根顺序）；输出上限为
/// [`SCENE_PANEL_ROW_LIMIT`]。选择、隐藏与锁定标志在求解时读取，因此在会话
/// 步进之后重新运行即可刷新每一行，无需比对差异。
pub fn scene_rows(graph: &SceneGraph) -> Vec<ScenePanelRow> {
    let selected: &[NodeId] = graph.selection().selected();
    let mut stack: Vec<(NodeId, usize)> = graph.roots().iter().rev().map(|id| (*id, 0)).collect();
    let mut rows: Vec<ScenePanelRow> = Vec::new();

    while let Some((id, depth)) = stack.pop() {
        let node = match graph.get(id) {
            Some(node) => node,
            None => continue,
        };
        let metadata = graph.editor_metadata(id).cloned();
        let label = metadata
            .as_ref()
            .and_then(|meta| meta.label.clone())
            .unwrap_or_else(|| node.name.clone());
        rows.push(ScenePanelRow {
            id,
            depth,
            label,
            kind: kind_short_name(&node.kind),
            selected: selected.contains(&id),
            hidden: !node.visible,
            locked: metadata.map(|meta| meta.locked).unwrap_or(false),
        });
        if rows.len() >= SCENE_PANEL_ROW_LIMIT {
            break;
        }
        if let Some(children) = graph.children(id) {
            for child in children.iter().rev() {
                stack.push((*child, depth + 1));
            }
        }
    }
    rows
}
