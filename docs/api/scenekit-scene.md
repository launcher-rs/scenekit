# `scenekit-scene`

## 角色

场景图节点、层级、变换、遍历、雾、精灵、LOD 辅助、选择状态、图层策略、吸附，以及稀疏的编辑器元数据。

## 依赖权重

轻量 `no_std`；外观的默认功能。

## 安装

```toml
[dependencies]
scenekit-scene = "0.2"
```

## 关键公共 API

`SceneGraph`、`SceneNode`、`NodeKind`、`SelectionState`、`SelectionMode`、`NodeEditorMetadata`、`LayerMask`、`LayerPolicy`、`TransformMode`、`TransformSpace`、`TransformConstraint`、`SnapSettings`、`Fog`、`LodGroup` 和 `Sprite`。

## 常见用法

```rust
use scenekit::{MaterialId, MeshId, SceneGraph, SceneNode, box_geometry};

let mesh_id = MeshId::new(1);
let material_id = MaterialId::new(1);
let geometry = box_geometry(1.0, 1.0, 1.0, 1, 1, 1);

let mut scene = SceneGraph::new();
let cube = scene.add(SceneNode::mesh("cube", mesh_id, material_id));
scene.select(cube, scenekit::SelectionMode::Replace).unwrap();
scene.update_world_transforms();
# let _ = geometry;
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

## 新增内容

v1.7.0 新增 `NodeKind::Particles { system_id }`，带有 `SceneNode::particles` 构造函数和 `"particles"` 检查器标签。

v1.8.0 新增 `NodeKind::{Terrain, Sky, Water}`，带有 `SceneNode::terrain`、`SceneNode::sky` 和 `SceneNode::water` 构造函数及其检查器标签；每个节点通过节点材质 id 索引其渲染器环境槽位。

v1.9.0 新增 CPU 桥接搭载节点——`NodeKind::XrAnchor { anchor_id }`、`NodeKind::AudioSource { source_id, listener_id }` 和 `NodeKind::PhysicsBody { body_id, collider_id }`。这些载荷位于 CPU 侧（渲染器的剔除遍历用一个空操作分支匹配它们，因此不提交绘制），宿主通过 `scenekit-xr`、`scenekit-audio` 和 `scenekit-physics` crate 驱动它们，其中 `PhysicsTransformSync` 将 body→节点键的写入列表批处理。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [交互和编辑器原语](../concepts/interaction-and-editor.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
