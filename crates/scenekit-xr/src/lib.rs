//! scenekit 的 CPU 侧 XR 会话规划。
//!
//! 本 crate 是 `v1.9.0` 的 XR 桥接层：会话计划针对 WebXR 与 OpenXR 运行时
//! 协商沉浸式 AR/VR feature，并提供控制器跟踪姿态、手部骨骼、命中测试探测、
//! 空间锚点与检测平面，以及宿主应用可以应用到场景灯光上的光照估算。
//! 它**不含 GPU 代码** —— 这里没有任何渲染器实现；双眼立体视图来自
//! `scenekit-camera` 的 `XrCameraRig`。
//!
//! # 快速开始
//!
//! ```rust
//! use scenekit_xr::{XrFeatures, XrReferenceSpace, XrSessionPlan, XrSessionState};
//!
//! let mut plan = XrSessionPlan::immersive_ar()
//!     .with_reference_space(XrReferenceSpace::BoundedFloor)
//!     .with_features(XrFeatures::mobile_ar());
//! assert!(plan.features.contains(XrFeatures::HIT_TEST | XrFeatures::ANCHORS));
//! for state in [
//!     XrSessionState::Requesting,
//!     XrSessionState::Starting,
//!     XrSessionState::Active,
//! ] {
//!     plan.advance(state).expect("legal lifecycle transition");
//! }
//! assert!(plan.is_presenting());
//! ```
//!
//! # 内部约定
//!
//! * 会话规划是确定性的 CPU 状态：同样的输入序列必然得到同样的会话状态
//!   与同样的 feature 快照。
//! * 校验是完备的：每个构造器都会钳制或拒绝非法的通道/feature 组合，因此
//!   应用无法构造出 XR 运行时在请求阶段就会拒绝的计划。

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

mod anchors;
mod controllers;
mod frames;
mod hands;
mod hit_test;
mod lighting;
mod session;

pub use anchors::{XR_ANCHOR_MAX_AGE, XrAnchor, XrAnchorStore, XrPlane, XrPlaneKind, XrPlaneStore};
pub use controllers::{XrController, XrControllerBay, XrPose, XrSpace};
pub use frames::{XR_MAX_VIEWPORT_SCALE, XrFramePlan, XrFrameStats, XrViewport};
pub use hands::{
    JOINT_INDEX_TIP, JOINT_THUMB_TIP, JOINT_WRIST, XR_HAND_JOINT_COUNT, XrHandFrame, XrJointPose,
};
pub use hit_test::{XR_HIT_MAX_RESULTS, XrHit, XrHitSurface, XrHitTestProbe};
pub use lighting::{XrAmbientEstimate, XrLightEstimate, XrLightEstimationMode};
pub use session::{
    FEATURE_NAMES, XR_FEATURE_COUNT, XrFeatureIter, XrFeatures, XrFoveation, XrReferenceSpace,
    XrSessionMode, XrSessionPlan, XrSessionPlanError, XrSessionState,
};

/// 供 XR 工具与 wasm inspector 报告的 crate 版本。
pub const XR_VERSION: &str = "1.10.0";

/// 便捷别名，把控制器与其当前输入快照配成一对。
///
/// 这里复用 `scenekit-input` 的词汇表但不重新导出：两个 crate 同时在作用域
/// 内时，`XrHand` 也只解析到一个定义。
pub type XrControllerSnapshot = scenekit_input::XrControllerInput;
