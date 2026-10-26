# `scenekit-xr`

## 角色

XR 运行时约定的确定性 CPU 权威来源：会话计划与生命周期、控制器插槽、26 槽手部帧、锚点、平面、命中测试、光照估计，以及逐帧双目统计（v1.9.0）。

## 依赖权重

基于 `scenekit-core`、`scenekit-math`、`scenekit-input` 和 `scenekit-camera` 的轻量 `no_std`。

## 安装

```toml
[dependencies]
scenekit-xr = "0.2"
```

## 关键公共 API

`XrSessionPlan`、`XrSessionState`、`XrSessionPlanError`、`XrFeatures`、`XrReferenceSpace`、`XrSessionMode`、`XrFoveation`、`FEATURE_NAMES`、`XrController`、`XrControllerBay`、`XrHandFrame`、`XrJointPose`、`XR_HAND_JOINT_COUNT`、`JOINT_WRIST`、`JOINT_THUMB_TIP`、`JOINT_INDEX_TIP`、`XrAnchor`、`XrAnchorStore`、`XR_ANCHOR_MAX_AGE`、`XrPlane`、`XrPlaneStore`、`XrHitTestProbe`、`XrLightEstimate`、`XrFramePlan`、`XrFrameStats`、`XrViewport`、`XR_MAX_VIEWPORT_SCALE`、`XR_VERSION`、`XrPose`、`XrSpace`

## 常见用法

```rust
use scenekit_xr::{
    XrFeatures, XrReferenceSpace, XrSessionPlan, XrSessionState,
};
let mut plan = XrSessionPlan::immersive_vr()
    .with_reference_space(XrReferenceSpace::Stage)
    .with_features(XrFeatures::room_scale_vr());
plan.validate()?;
for state in [XrSessionState::Requesting, XrSessionState::Starting, XrSessionState::Active] {
    plan.advance(state)?;
}
# fn main() -> Result<(), Box<dyn std::error::Error>> { let mut plan = XrSessionPlan::immersive_vr().with_reference_space(XrReferenceSpace::Stage).with_features(XrFeatures::room_scale_vr()); plan.validate()?; for state in [XrSessionState::Requesting, XrSessionState::Starting, XrSessionState::Active] { plan.advance(state)?; } Ok(()) }
```

## 注意事项

v1.9.0 添加此 crate。不依赖任何引擎或 SDK：该 crate 建模的是运行时会授予的能力，因此主机在测试中能够重放出完全相同的会话约定。`scenekit-input` 拥有共享的 `XrHand`/`XrTrackingStatus`/`XrControllerInput` 词汇表（外观通过它的 input glob 访问这些类型），而 `scenekit-wasm` 的 `xr` 功能会消费这些计划类型来支撑它的浏览器回退路径。`XrFramePlan::camera_rig` 把头部变换交给 `scenekit-camera` 的 `XrCameraRig`，用于生成双目的视图-投影矩阵。

## 相关文档

- [Crate 依赖关系图](../reference/crate-dependency-map.md)
