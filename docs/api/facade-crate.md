# `scenekit`

## 角色

用于希望从一个包获得稳定 v1 导入的应用程序的外观 crate。

## 依赖权重

默认 CPU 创作加可选的重系统。

## 安装

```toml
[dependencies]
scenekit = "0.2"
```

## 关键公共 API

`InputState`、`SceneGraph`、`SceneNode`、`PerspectiveCamera`、相机动画器、`Geometry`、`PbrMaterial`、`Raycaster`、拖动/变换控件、小工具、`Inspectable`、`Renderer`、`GltfLoader`、`PostStack`、`AnimationMixer`、`BrowserRenderer` 和 `WebRenderer`。启用 `nodes` 功能时，外观还按名重新导出 `NodeMaterial`、`ShaderGraph`、节点类别词汇、后端生成器和 `PostNodeEffect`（参见 [scenekit-nodes](scenekit-nodes.md)）。启用 `particles` 功能时，外观按名重新导出 `ParticleEmitter`、`ParticleSystem`、修改器词汇和 `ParticleRenderBatch`（参见 [scenekit-particles](scenekit-particles.md)）。启用 `terrain`、`sky`、`water` 和 `environment` 功能时，外观按名重新导出 `Heightmap`、`TerrainGrid`、`SkyModel`、`SunPosition`、`WaveField`、`WaterSurface` 等（参见 [scenekit-terrain](scenekit-terrain.md)、[scenekit-sky](scenekit-sky.md) 和 [scenekit-water](scenekit-water.md)）。启用 `xr`、`audio` 和 `physics` 功能（或 `bridges` 三者全部）时，外观按名重新导出 `XrSessionPlan`、`XrControllerBay`、`XrHandFrame`、`AudioListener`、`AudioSource`、`compute_spatial_decision`、`PhysicsWorld`、`CharacterState`、`PhysicsTransformSync`、`ColliderDebugHelper` 等（参见 [scenekit-xr](scenekit-xr.md)、[scenekit-audio](scenekit-audio.md) 和 [scenekit-physics](scenekit-physics.md)）。启用 `ui` 功能时，外观重新导出与渲染器无关的 UI 层——`PanelStack`、`panel_placement`、`RendererStats`、`compose_panel_overlay`、widget 词汇等（参见 [scenekit-ui](scenekit-ui.md)）。`editor` 功能（隐含 `ui`）重新导出 `EditorSession`、`EditCommand`、手柄词汇（`GizmoMode`、`GizmoAxis`、`apply_axis_delta`、`axis_pick`）、`scene_rows`、`InspectorEdit` 表面和材质字段编辑器；资产浏览器行还会出现在 `loader` 下，时间轴预览出现在 `animato` 下（参见 [scenekit-editor](scenekit-editor.md)）。

## 常见用法

```rust
use scenekit::{MaterialId, MeshId, SceneGraph, SceneNode, box_geometry};

let mesh_id = MeshId::new(1);
let material_id = MaterialId::new(1);
let geometry = box_geometry(1.0, 1.0, 1.0, 1, 1, 1);

let mut scene = SceneGraph::new();
scene.add(SceneNode::mesh("cube", mesh_id, material_id));
scene.update_world_transforms();
# let _ = geometry;
```

## 注意事项

v1.8.0 新增 `terrain`、`sky`、`water` 和 `environment` 功能；经筛选的重新导出为场景、材质和灯光 glob 保留了 `lod`/`sky`/`sun` 模块名。

v1.9.0 新增 `xr`、`audio`、`physics` 和 `bridges` 功能；桥接的重新导出是筛选后的列表，因为其模块命名空间（`xr`、`audio`、`physics`、`world`、`sync`）否则会遮蔽场景/输入的 glob。

v1.10.0 新增 `ui` 功能并扩展 `editor`：UI 的重新导出经过筛选，因为 widget/panel 名称容易与运行时 crate 未来发生冲突，且编辑器表面本就依赖 `ui`，因为会话持有标准面板栈。

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [交互和编辑器原语](../concepts/interaction-and-editor.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
