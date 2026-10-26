# `scenekit-editor`

## 角色

用于 scenekit 的离线 CPU 编辑器工具（v1.10.0）：一个拥有 `SceneGraph` 的 `EditorSession`，具备基于精确逆命令的撤销/重做、小工具拾取与拖动数学、场景树行模型、所选节点的检查器界面、带钳制的材质字段编辑、通过 loader 提供的资产浏览器行、由 animato 自身循环求解器驱动的时间轴预览，以及带版本的项目元数据交换格式（v1）。

## 依赖权重

仅依赖标准库的工具 crate，构建在 `scenekit-core`、`scenekit-math`、`scenekit-scene` 和 `scenekit-ui` 之上；可选 `scenekit-loader`（`assets`）、`scenekit-material`（`material`）、`scenekit-animato`（`timeline`）和 `serde`（JSON 项目交换）。因为它是一个工具 crate，所以会链接 `std` 和 `serde_json`——它所驱动的那些引擎 crate 仍然保持 `no_std` 能力。

## 安装

```toml
[dependencies]
scenekit-editor = "0.2"
```

或者通过外观 crate（`editor` 功能同样隐含 `ui`，因为会话拥有一个面板栈）：

```toml
[dependencies]
scenekit = { version = "0.2", features = ["editor"] }
```

## 关键公共 API

`EditorSession`、`EditCommand`、`EditHistory`、`HistoryEntry`、`ActiveGizmo`、`GizmoMode`、`GizmoAxis`、`GizmoSettings`、`TransformDelta`、`apply_axis_delta`、`axis_pick`、`snap_translation`、`standard_panels`、`PANEL_SCENE_TREE` … `PANEL_MATERIAL`、`ScenePanelRow`、`scene_rows`、`kind_short_name`、`InspectorEdit`、`PbrField`、`PhysicalField`、`TextureSlot`、`MaterialEditorLog`、`apply_pbr_field`、`apply_physical_field`、`assign_texture`、`TimelinePreview`、`TimelineFrame`、`AssetBrowserModel`、`AssetBrowserRow`、`ProjectMetadata`、`SceneRoute`、`ProjectError`、`PROJECT_SCHEMA_VERSION`、`HISTORY_DEFAULT_CAP`、`COALESCE_WINDOW_TICKS`、`EDITOR_VERSION`

## 常见用法

```rust
use scenekit_editor::{EditCommand, EditorSession, GizmoAxis, GizmoMode, InspectorEdit};
use scenekit_scene::{SceneNode, SelectionMode};

let mut session = EditorSession::new("Editor");
let root = session.graph_mut().add(SceneNode::group("Hero"));
session.select(root, SelectionMode::Replace)?;
session
    .apply_inspector_edit(root, InspectorEdit::SetPosition((2.0, 0.0, 1.0).into()))?;
session.begin_drag(root, GizmoMode::Translate, GizmoAxis::X)?;
session.drag_gizmo(0.4)?;
session.end_drag();
session.undo()?; // 精确恢复拖动前的变换
```

## 注意事项

- 每一次修改都要经过一个 `EditCommand`，其逆命令由应用之前的图计算得到，因此撤销和重做是精确的，而不是近似的。
- 连续的小工具更新会在同一个键加时间刻度窗口（`COALESCE_WINDOW_TICKS`）内合并，因此整次拖动只是一个撤销步骤，并会恢复拖动前的姿态。
- 连续的小工具更新会在同一个键加时间刻度窗口（`COALESCE_WINDOW_TICKS`）内合并，因此整次拖动只是一个撤销步骤，并会恢复拖动前的姿态。
- 材质编辑是乐观的：材质是主机拥有的资源，编辑会立即生效并记录到 `MaterialEditorLog`，供主机侧撤销使用。
- 通过 `graph_mut` 进行带外图修改的主机需要自行承担撤销责任；会话历史只保证它自己记录过的内容。
