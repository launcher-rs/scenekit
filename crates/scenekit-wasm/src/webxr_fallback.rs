//! WebXR 运行时回退规划。
//!
//! 当 `navigator.xr` 缺失、无法授予会话，或用户在权限提示中拒绝时，前端仍需
//! 一个确定性的呈现决策以及一套模拟的头盔相机装置，演示才能继续可用。本模块把
//! 会话请求的结果转换成 CPU 侧方案；真正的运行时探测与 DOM 接线由浏览器胶水层
//! 负责。

use scenekit_camera::{XrCameraRig, XrEyeProjection};
use scenekit_math::{Quat, Transform, Vec3};
use scenekit_xr::XrPose;

/// 浏览器运行时探测之后的呈现决策。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WebXrFallbackPlan {
    /// 存活的运行时已授予会话；由 scenekit-xr 计划驱动各帧。
    #[default]
    RuntimeGranted,
    /// 没有运行时：画布继续用桌面相机渲染，并提供一个由键盘/指针输入驱动的
    /// 模拟控制器停靠位。
    EmulatedDesktop,
}

impl WebXrFallbackPlan {
    /// 管线是否应推送两条沉浸式眼部通道。
    #[inline]
    #[must_use]
    pub const fn immersive(self) -> bool {
        matches!(self, Self::RuntimeGranted)
    }

    /// 模拟控制器是否应镜像桌面光标。
    #[inline]
    #[must_use]
    pub const fn emulated_controller(self) -> bool {
        matches!(self, Self::EmulatedDesktop)
    }

    /// 加载提示气泡上显示的标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::RuntimeGranted => "xr-runtime",
            Self::EmulatedDesktop => "xr-emulated-desktop",
        }
    }
}

/// 依据会话请求的结果解析对应的呈现方案。
///
/// `granted` 对应 `navigator.xr.requestSession(...)`：已授予的请求走沉浸式呈现，
/// 其余情况一律退回确定性的桌面模拟，因此缺失运行时绝不会阻塞演示渲染。
#[inline]
#[must_use]
pub const fn webxr_fallback_plan(granted: bool) -> WebXrFallbackPlan {
    if granted {
        WebXrFallbackPlan::RuntimeGranted
    } else {
        WebXrFallbackPlan::EmulatedDesktop
    }
}

/// 构建没有运行时授予会话时使用的模拟桌面头盔相机装置。
///
/// 头部停在站姿桌面高度、距原点 2.4 m 处，沿 `-Z` 看向场景中心；双眼共用给定的
/// 投影，并采用头盔标准的 64 mm 瞳距。
#[must_use]
pub fn emulated_headset_rig(projection: XrEyeProjection) -> XrCameraRig {
    XrCameraRig::new()
        .with_head(Transform::new(
            Vec3::new(0.0, 1.6, 2.4),
            Quat::IDENTITY,
            Vec3::ONE,
        ))
        .with_eye(projection)
        .with_eye_separation(0.064)
}

/// 回退停靠位上模拟的右手控制器姿态：沿头部自身轴向，从头部向前下方伸出约一条
/// 手臂的长度。
#[must_use]
pub fn emulated_controller_pose(head: &Transform) -> XrPose {
    let forward = head.rotation.mul_vec3(Vec3::NEG_Z);
    let down = head.rotation.mul_vec3(-Vec3::Y);
    XrPose {
        position: head.translation + forward * 0.7 + down * 0.35,
        orientation: head.rotation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn granted_sessions_go_immersive() {
        let granted = webxr_fallback_plan(true);
        assert!(granted.immersive());
        assert!(!granted.emulated_controller());
        assert_eq!(granted.label(), "xr-runtime");

        let denied = webxr_fallback_plan(false);
        assert!(!denied.immersive());
        assert!(denied.emulated_controller());
        assert_eq!(denied.label(), "xr-emulated-desktop");
    }

    #[test]
    fn emulated_rig_and_controller_are_desktop_deterministic() {
        let rig = emulated_headset_rig(XrEyeProjection::symmetric(1.2, 1.0, 0.05, 50.0));
        assert_eq!(
            rig.head.translation,
            Vec3::new(0.0, 1.6, 2.4),
            "the emulated head parks at the standing desk pose"
        );
        assert!((rig.eye_separation - 0.064).abs() < 1.0e-6);

        let pose = emulated_controller_pose(&rig.head);
        assert!((pose.position.z - (2.4 - 0.7)).abs() < 1.0e-5);
        assert!((pose.position.y - (1.6 - 0.35)).abs() < 1.0e-5);
        assert_eq!(pose.orientation, rig.head.rotation);
    }
}
