use std::string::String;

use scenekit_core::{NodeId, ValidationError};
use scenekit_math::{Ray3, Transform, Vec2};
use scenekit_scene::{SceneGraph, SelectionChange, SelectionMode};
use scenekit_ui::{DockKind, DockedLayout, PanelId, PanelSpec, PanelStack, panel_placement};

use crate::gizmo::{GizmoAxis, GizmoMode, GizmoSettings, apply_axis_delta, axis_pick};
use crate::history::{EditCommand, EditHistory};
use crate::project::ProjectMetadata;

/// 标准编辑器外壳中的场景树面板 id。
pub const PANEL_SCENE_TREE: PanelId = PanelId(0);
/// 检查器面板 id。
pub const PANEL_INSPECTOR: PanelId = PanelId(1);
/// 资源浏览器面板 id。
pub const PANEL_ASSETS: PanelId = PanelId(2);
/// 时间轴面板 id。
pub const PANEL_TIMELINE: PanelId = PanelId(3);
/// 材质编辑器面板 id。
pub const PANEL_MATERIAL: PanelId = PanelId(4);

/// 每个 Gizmo 拖拽步所共用的合并键，因而在 tick 窗口有效时一次连续拖拽就是一步撤销。
pub const GIZMO_COALESCE_KEY: u8 = 1;

/// 会话启动时的标准面板布局：场景树与检查器停靠并打开，资源浏览器、时间轴与
/// 材质编辑器已注册但处于关闭，直到宿主将其打开。
pub fn standard_panels() -> PanelStack {
    let mut panels = PanelStack::new();
    panels.upsert(PanelSpec::docked(
        PANEL_SCENE_TREE,
        String::from("Scene Tree"),
        DockKind::Left,
        300.0,
    ));
    panels.upsert(PanelSpec::docked(
        PANEL_INSPECTOR,
        String::from("Inspector"),
        DockKind::Right,
        340.0,
    ));
    panels.upsert(PanelSpec::docked(
        PANEL_ASSETS,
        String::from("Assets"),
        DockKind::Bottom,
        200.0,
    ));
    panels.upsert(PanelSpec::docked(
        PANEL_TIMELINE,
        String::from("Timeline"),
        DockKind::Bottom,
        220.0,
    ));
    panels.upsert(PanelSpec::docked(
        PANEL_MATERIAL,
        String::from("Material"),
        DockKind::Right,
        320.0,
    ));
    panels.close(PANEL_ASSETS);
    panels.close(PANEL_TIMELINE);
    panels.close(PANEL_MATERIAL);
    panels
}

/// 一次活跃的 Gizmo 拖拽，从 `start` 绝对求解，因此对同一量重新 tick 总是产生相同结果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveGizmo {
    /// 正在被操作的节点。
    pub node: NodeId,
    /// 当前激活的变换工具。
    pub mode: GizmoMode,
    /// 当前激活的句柄。
    pub axis: GizmoAxis,
    /// 拖拽开始时捕获的变换。
    pub start: Transform,
}

/// 一个自有的场景图及其编辑器状态：撤销历史、面板堆栈、Gizmo 拖拽状态与会话 tick。
///
/// 该会话是编辑器界面的模型一半——宿主每帧调用一次
/// [`EditorSession::next_frame`]，通过 gizmo 与选择方法路由指针输入，并读取
/// 面板/布局以进行绘制。图内容的所有变更都经由 [`EditCommand`]（具体、可计算
/// 逆命令的编辑），因此撤销与重做都是精确的。
pub struct EditorSession {
    graph: SceneGraph,
    history: EditHistory,
    panels: PanelStack,
    title: String,
    tick: u64,
    gizmo_settings: GizmoSettings,
    gizmo: Option<ActiveGizmo>,
}

impl EditorSession {
    /// 新建名为 `title` 的会话，图为空、面板为标准布局。
    pub fn new(title: impl Into<String>) -> Self {
        Self::with_graph(title, SceneGraph::new())
    }

    /// 新建采纳 `graph` 的会话（历史从空开始）。
    pub fn with_graph(title: impl Into<String>, graph: SceneGraph) -> Self {
        Self {
            graph,
            history: EditHistory::new(),
            panels: standard_panels(),
            title: title.into(),
            tick: 0,
            gizmo_settings: GizmoSettings::SNAPPED,
            gizmo: None,
        }
    }

    /// 会话标题（窗口标题栏 / 项目默认值）。
    pub fn title(&self) -> &str {
        &self.title
    }

    /// 只读的场景图访问。
    pub fn graph(&self) -> &SceneGraph {
        &self.graph
    }

    /// 供宿主做带外（out-of-band）编辑的可变图访问；此类编辑绕过历史，
    /// 其撤销责任归宿主。
    pub fn graph_mut(&mut self) -> &mut SceneGraph {
        &mut self.graph
    }

    /// 面板堆栈（可见性、停靠、厚度）。
    pub fn panels(&self) -> &PanelStack {
        &self.panels
    }

    /// 供宿主 UI 操作使用的可变面板堆栈。
    pub fn panels_mut(&mut self) -> &mut PanelStack {
        &mut self.panels
    }

    /// 当前的 Gizmo 吸附设置。
    pub fn gizmo_settings(&self) -> GizmoSettings {
        self.gizmo_settings
    }

    /// 替换 Gizmo 吸附设置。
    pub fn set_gizmo_settings(&mut self, settings: GizmoSettings) {
        self.gizmo_settings = settings;
    }

    /// 会话 tick——宿主每帧调用一次；合并窗口与历史时间戳都使用它。
    pub fn next_frame(&mut self) {
        self.tick += 1;
    }

    /// 当前的 tick 值。
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// 针对某个视口尺寸求解停靠面板布局。
    pub fn layout(&self, viewport: Vec2) -> DockedLayout {
        panel_placement(&self.panels, viewport)
    }

    /// 通过历史应用一条编辑命令。
    ///
    /// 返回稳定的动作标签；逆命令已从变更前状态计算并排队以备撤销。
    pub fn do_command(&mut self, command: EditCommand) -> Result<&'static str, ValidationError> {
        let label = command.label();
        let inverse = command.clone().apply(&mut self.graph)?;
        self.history.record(command, inverse, None, self.tick);
        Ok(label)
    }

    /// 应用一次在 [`GIZMO_COALESCE_KEY`] 下合并的变换更新，因而在 tick 窗口有效时
    /// Gizmo 拖拽会合并为一步撤销。
    pub fn do_transform(
        &mut self,
        id: NodeId,
        transform: Transform,
    ) -> Result<&'static str, ValidationError> {
        let label = EditCommand::SetTransform { id, transform }.label();
        let command = EditCommand::SetTransform { id, transform };
        let inverse = command.clone().apply(&mut self.graph)?;
        self.history
            .record(command, inverse, Some(GIZMO_COALESCE_KEY), self.tick);
        Ok(label)
    }

    /// 撤销最新的编辑，返回其标签。
    ///
    /// 当逆命令已不再适用时（例如宿主已带外地删除了该节点），干净地失败（返回
    /// `None`），并让其余历史保持原样不动。
    pub fn undo(&mut self) -> Option<&'static str> {
        let entry = self.history.pop_undo()?;
        let label = entry.label;
        let forward = entry.applied;
        match entry.inverse.apply(&mut self.graph) {
            Ok(_) => {
                self.history.push_redo(forward);
                Some(label)
            }
            // 所记录的世界已向前；丢弃这一步而非造成损坏。
            Err(_) => None,
        }
    }

    /// 重做最近被撤销的编辑，返回其标签。
    pub fn redo(&mut self) -> Option<&'static str> {
        let command = self.history.pop_redo()?;
        let label = command.label();
        let inverse = command.clone().apply(&mut self.graph).ok()?;
        self.history.push_undo_entry(command, inverse);
        Some(label)
    }

    /// 是否存在至少一步撤销。
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// 是否存在至少一步重做。
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// 已保留的撤销步数。
    pub fn undo_len(&self) -> usize {
        self.history.undo_len()
    }

    /// 已排入队列的重做步数。
    pub fn redo_len(&self) -> usize {
        self.history.redo_len()
    }

    /// 下一步撤销的标签，用于菜单行。
    pub fn peek_undo_label(&self) -> Option<&'static str> {
        self.history.peek_undo_label()
    }

    /// 清空历史但不触碰图内容。
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// 将一个选择请求转发进图。
    pub fn select(
        &mut self,
        id: NodeId,
        mode: SelectionMode,
    ) -> Result<SelectionChange, ValidationError> {
        self.graph.select(id, mode)
    }

    /// 清除图的选择集合。
    pub fn clear_selection(&mut self) -> SelectionChange {
        self.graph.clear_selection()
    }

    /// 在 `node` 上开始一次 Gizmo 拖拽。
    ///
    /// 当节点未知（[`ValidationError::InvalidId`]）、不可变换或已被拖拽
    /// （[`ValidationError::InvalidState`]）时拒绝。
    pub fn begin_drag(
        &mut self,
        node: NodeId,
        mode: GizmoMode,
        axis: GizmoAxis,
    ) -> Result<(), ValidationError> {
        if self.gizmo.is_some() {
            return Err(ValidationError::InvalidState);
        }
        let start_transform = self
            .graph
            .get(node)
            .ok_or(ValidationError::InvalidId)?
            .transform;
        if !self.graph.is_transformable(node) {
            return Err(ValidationError::InvalidState);
        }
        self.gizmo = Some(ActiveGizmo {
            node,
            mode,
            axis,
            start: start_transform,
        });
        Ok(())
    }

    /// 针对活跃的 Gizmo 报告一次原始拖拽量（平移/缩放用世界单位，旋转用弧度）。
    ///
    /// 每次调用都从拖拽起点重新求解增量，因此重放同一量能复现出确切的变换；
    /// 每次更新都进入历史，并合并为一个手势条目。
    pub fn drag_gizmo(&mut self, amount: f32) -> Result<Transform, ValidationError> {
        let (node, mode, axis, start) = match self.gizmo {
            Some(active) => (active.node, active.mode, active.axis, active.start),
            None => return Err(ValidationError::InvalidState),
        };
        let transform = apply_axis_delta(start, mode, axis, amount, &self.gizmo_settings);
        self.do_transform(node, transform)?;
        Ok(transform)
    }

    /// 结束活跃的拖拽，返回其描述符。
    pub fn end_drag(&mut self) -> Option<ActiveGizmo> {
        self.gizmo.take()
    }

    /// 当前活跃的 Gizmo 拖拽，若有。
    pub fn active_drag(&self) -> Option<&ActiveGizmo> {
        self.gizmo.as_ref()
    }

    /// 依据指向 `node` 世界位置的指针射线拾取一个 Gizmo 轴句柄。
    /// 请事先调用 `graph.update_world_transforms()`，以确保缓存的世界变换是最新的。
    pub fn pick_gizmo(&self, ray: Ray3, node: NodeId) -> Option<(GizmoAxis, f32)> {
        let origin = self.graph.world_transform(node)?.translation;
        axis_pick(ray, origin)
    }

    /// 为本会话生成一份全新的项目元数据记录快照。
    pub fn project_metadata(&self) -> ProjectMetadata {
        ProjectMetadata::from_session(self)
    }
}
