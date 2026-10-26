# `scenekit-helpers`

## 角色

调试线几何、常驻变换手柄、编辑器选择视觉、吸附网格，以及可选的 egui 检查器适配器。

## 依赖权重

轻量 `no_std`；外观的默认功能。

## 安装

```toml
[dependencies]
scenekit-helpers = "0.2"
```

## 关键公共 API

`LineGeometry`、`GridHelper`、`AxesHelper`、`BoundingBoxHelper`、`ArrowHelper`、`CameraHelper`、灯光辅助器、`SkeletonHelper`、`TransformGizmoHelper`、`GizmoGeometry`、`SelectionHelper`、`BoundsGizmoHelper`、`SnapGridHelper`、`egui` 后面的 `show_inspector`，以及 v1.9.0 新增：`PoseAxesHelper`（始终启用）、带 `HAND_LINKS`/`HAND_JOINT_COUNT` 的 `HandSkeletonHelper`，以及 `physics` 功能后面的 `ColliderDebugHelper`。

## 常见用法

```rust
use scenekit_helpers::AxesHelper;
let axes = AxesHelper::new(1.0).geometry();
# let _ = axes;
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

v1.9.0 新增三个调试表面：始终启用（不依赖 `scenekit-xr`）的 `PoseAxesHelper` 为控制器和头部姿态绘制有向 RGB 三轴加一根白色 `-Z` 前向杆，`HandSkeletonHelper` 通过 `HAND_LINKS` 串联 26 槽手部轮廓（腕 0 连入五个手指链，腕骨不连），并在新的 `physics` 功能后面通过 `world_to_geometry` 用实心青色和传感器橙色以线框绘制世界碰撞体。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [变换手柄示例](../examples/transform-gizmo.md)
- [编辑器检查器示例](../examples/editor-inspector.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
