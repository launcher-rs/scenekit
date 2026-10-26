# `scenekit-camera`

## 角色

透视、正交、立方相机、视锥、控制器，以及 XR 立体表面。

## 依赖权重

轻量 `no_std`；外观的默认功能。

## 安装

```toml
[dependencies]
scenekit-camera = "0.2"
```

## 关键公共 API

`PerspectiveCamera`、`OrthographicCamera`、`CubeCamera`、`Frustum`、`OrbitController`、`FlyController`、`ArcballController`、`TrackballController`、`MapController`、`FirstPersonController`、`PointerLockController`，以及 v1.9.0 的立体表面：`XrFov`、`XrEyeProjection`、`XrCameraRig`。

## 常见用法

```rust
use scenekit_camera::{ArcballController, PerspectiveCamera};
use scenekit_input::InputState;
use scenekit_math::Vec3;

let input = InputState::default();
let mut controls = ArcballController::new(Vec3::ZERO, 5.0);
let mut camera = PerspectiveCamera::default();
controls.update_from_input(&input, 1.0 / 60.0);
controls.apply_to_perspective(&mut camera);
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

v1.9.0 新增立体表面：`XrFov` 存储 WebXR 运行时报告的非对称四角眼视锥，`XrEyeProjection` 据此构建 WebGPU 约定的投影矩阵（外加一个 `symmetric` 辅助函数），`XrCameraRig` 将带跟踪的头部 `Transform` 与瞳距结合，生成左/右视图及视图-投影矩阵。`scenekit-xr` 的 `XrFramePlan::camera_rig` 和 `scenekit-xr` 的 `XrSessionPlan::camera_rig` 直接将 rig 交给渲染器。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [交互和编辑器原语](../concepts/interaction-and-editor.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
