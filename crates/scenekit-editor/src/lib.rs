//! 面向 scenekit 的离线 CPU 侧编辑器工具集。
//!
//! 本 crate 将各引擎 crate 拼成编辑器所需的外形：一个 [`EditorSession`]
//! 拥有 [`scenekit_scene::SceneGraph`] 及一棵由具体 [`EditCommand`] 构成的撤销
//! 历史、Gizmo 拖拽运算、场景树与检查器的面板模型、材质字段编辑、基于
//! `scenekit-loader` 的资源浏览、基于 `scenekit-animato` 的时间轴预览，
//! 以及一份小型的带版本项目元数据交换格式。
//!
//! 本 crate 不做任何绘制也不打开任何窗口。它是宿主界面——egui 门面示例、
//! HTML 工具与原生窗口——背后的确定性模型层，因此对同一输入流，每个宿主都在
//! 像素求解、选择规则和撤销粒度上达成一致。重量级集成（`scenekit-loader`、
//! `scenekit-animato`、`scenekit-material`）留在 feature 之后，
//! 使裸机或 Web 工具构建保持精简。
//!
//! - `shell`：会话状态机、标准面板堆栈、Gizmo 拖拽。
//! - `history`：带逆计算的具体编辑命令。
//! - `gizmo`：轴拾取与吸附增量应用。
//! - `panels`：带深度、选择与锁定状态的场景树行。
//! - `inspector`：选中节点行加编辑路由（feature `inspector`）。
//! - `material_editor`：带钳制的 PBR/物理字段写入（feature `material`）。
//! - `assets`：基于加载器状态的浏览器行（feature `assets`）。
//! - `timeline`：基于 animato 循环求解器的播放预览（feature `timeline`）。
//! - `project`：带版本的项目元数据交换。

mod gizmo;
mod history;
mod panels;
mod project;
mod shell;

#[cfg(feature = "assets")]
mod assets;
#[cfg(feature = "inspector")]
mod inspector;
#[cfg(feature = "material")]
mod material_editor;
#[cfg(feature = "timeline")]
mod timeline;

/// 由编辑器会话与项目元数据报告的 crate 版本。
pub const EDITOR_VERSION: &str = "1.10.0";

pub use gizmo::{
    GIZMO_HALF_LENGTH, GIZMO_PICK_THRESHOLD, GizmoAxis, GizmoMode, GizmoSettings,
    ROTATE_SNAP_RADIANS, SCALE_SNAP_STEP, TRANSLATE_SNAP_STEP, TransformDelta, apply_axis_delta,
    axis_pick, snap_translation,
};
pub use history::{
    COALESCE_WINDOW_TICKS, EditCommand, EditHistory, HISTORY_DEFAULT_CAP, HistoryEntry,
};
pub use panels::{SCENE_PANEL_ROW_LIMIT, ScenePanelRow, kind_short_name, scene_rows};
pub use project::{PROJECT_SCHEMA_VERSION, ProjectError, ProjectMetadata, SceneRoute};
pub use shell::{
    ActiveGizmo, EditorSession, GIZMO_COALESCE_KEY, PANEL_ASSETS, PANEL_INSPECTOR, PANEL_MATERIAL,
    PANEL_SCENE_TREE, PANEL_TIMELINE, standard_panels,
};

#[cfg(feature = "assets")]
pub use assets::{
    AssetBrowserModel, AssetBrowserRow, AssetStatusClass, BROWSER_LABEL_CAP, BROWSER_ROW_LIMIT,
};
#[cfg(feature = "inspector")]
pub use inspector::{INSPECTOR_ROW_LIMIT, InspectorEdit};
#[cfg(feature = "material")]
pub use material_editor::{
    MATERIAL_IOR_MAX, MATERIAL_IOR_MIN, MATERIAL_LOG_DEFAULT_CAP, MATERIAL_UNIT_MAX,
    MaterialChange, MaterialEditorLog, PbrField, PhysicalField, TextureSlot, apply_pbr_field,
    apply_physical_field, assign_texture,
};
#[cfg(feature = "timeline")]
pub use timeline::{
    TIMELINE_RATE_MAX, TIMELINE_RATE_MIN, TIMELINE_SNAP_FPS, TimelineFrame, TimelinePreview,
};
