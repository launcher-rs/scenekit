//! 控制器跟踪姿态与定容量的双槽控制器架。

use scenekit_input::{XrHand, XrTrackingStatus};
use scenekit_math::{Quat, Transform, Vec3};

/// 跟踪到的 6DoF 姿态：跟踪空间中的位置与朝向。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrPose {
    /// 会话参考空间中的位置。
    pub position: Vec3,
    /// 相对跟踪原点的朝向。
    pub orientation: Quat,
}

impl XrPose {
    /// 由位置与朝向创建姿态。
    #[inline]
    #[must_use]
    pub const fn new(position: Vec3, orientation: Quat) -> Self {
        Self {
            position,
            orientation,
        }
    }

    /// 创建仅平移、朝向为单位四元数的姿态。
    #[inline]
    #[must_use]
    pub fn from_position(position: Vec3) -> Self {
        Self::new(position, Quat::IDENTITY)
    }

    /// 将姿态转换为场景用的 `Transform`。
    #[inline]
    #[must_use]
    pub const fn to_transform(self) -> Transform {
        Transform::new(self.position, self.orientation, Vec3::ONE)
    }

    /// 用 lerp 加 slerp 向 `rhs` 插值 `t`。
    #[inline]
    #[must_use]
    pub fn lerp(self, rhs: Self, t: f32) -> Self {
        Self {
            position: self.position.lerp(rhs.position, t),
            orientation: self.orientation.slerp(rhs.orientation, t),
        }
    }

    /// 把点从姿态局部空间变换到跟踪空间。
    #[inline]
    #[must_use]
    pub fn transform_point(self, point: Vec3) -> Vec3 {
        self.orientation * point + self.position
    }

    /// 朝向对应的注视方向。
    #[inline]
    #[must_use]
    pub fn forward(self) -> Vec3 {
        self.orientation * Vec3::NEG_Z
    }

    /// 朝向对应的右轴。
    #[inline]
    #[must_use]
    pub fn right(self) -> Vec3 {
        self.orientation * Vec3::X
    }

    /// 朝向对应的上轴。
    #[inline]
    #[must_use]
    pub fn up(self) -> Vec3 {
        self.orientation * Vec3::Y
    }
}

/// XR 输入源所暴露的变换类型。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrSpace {
    /// 瞄准射线的起点；关键点映射到 `pointer` 空间。
    #[default]
    TargetRay,
    /// 握持控制器的手；握持内容挂接在此处。
    Grip,
}

impl XrSpace {
    /// 返回该空间是否用于挂载握持的渲染道具。
    #[inline]
    #[must_use]
    pub const fn is_grip(self) -> bool {
        matches!(self, Self::Grip)
    }
}

/// 单个跟踪到的控制器：姿态、运动与跟踪质量。
///
/// 按键与轴的值仍由 `scenekit-input` 的 `XrControllerInput` 承载；配对
/// 发生在应用的逐帧代码里，因此两个 crate 都不会重复对方的词汇表。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrController {
    /// 控制器所在的左手或右手。
    pub hand: XrHand,
    /// 指针射线姿态，语义为 `XrSpace::TargetRay`。
    pub pointer: XrPose,
    /// 握持姿态，语义为 `XrSpace::Grip`。
    pub grip: XrPose,
    /// 跟踪空间中的线速度，m/s。
    pub linear_velocity: Vec3,
    /// 绕各跟踪轴的角速度，rad/s。
    pub angular_velocity: Vec3,
    /// 本帧上报的姿态质量。
    pub tracking: XrTrackingStatus,
}

impl XrController {
    /// 为 `hand` 创建处于单位姿态的控制器。
    #[inline]
    #[must_use]
    pub fn idle(hand: XrHand) -> Self {
        Self {
            hand,
            pointer: XrPose::default(),
            grip: XrPose::default(),
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            tracking: XrTrackingStatus::Untracked,
        }
    }

    /// 更新控制器本帧的指针姿态与握持姿态。
    ///
    /// 握持姿态由指针姿态推导：沿射线向后旋转并镜像，使握持内容贴合到手部。
    /// 当运行时只发布 target-ray 空间时，就用这套确定性的回退算法。
    #[must_use]
    pub fn with_pose(mut self, pose: XrPose, tracking: XrTrackingStatus) -> Self {
        self.pointer = pose;
        self.tracking = tracking;
        let back = Quat::from_axis_angle(Vec3::Y, 0.35) * Quat::from_axis_angle(Vec3::X, -0.25);
        self.grip = XrPose::new(
            pose.transform_point(Vec3::new(0.0, -0.05, -0.03)),
            pose.orientation * back,
        );
        self
    }

    /// 返回 `space` 对应的姿态。
    #[inline]
    #[must_use]
    pub const fn pose(&self, space: XrSpace) -> &XrPose {
        match space {
            XrSpace::TargetRay => &self.pointer,
            XrSpace::Grip => &self.grip,
        }
    }

    /// 返回本帧该控制器的姿态是否可信。
    #[inline]
    #[must_use]
    pub const fn is_tracking(&self) -> bool {
        self.tracking.is_usable()
    }

    /// 用当前速度预测 `dt` 秒之后的指针姿态。
    #[must_use]
    pub fn predicted_pose(&self, dt: f32) -> XrPose {
        let dt = dt.clamp(0.0, 0.25);
        let dt_axis = self.angular_velocity * dt;
        let yaw = dt_axis.y * 0.5;
        let pitch = dt_axis.x * 0.5;
        let roll = dt_axis.z * 0.5;
        let drift = Quat::from_axis_angle(Vec3::Y, yaw)
            * Quat::from_axis_angle(Vec3::X, pitch)
            * Quat::from_axis_angle(Vec3::Z, roll);
        XrPose {
            position: self.pointer.position + self.linear_velocity * dt,
            orientation: drift * self.pointer.orientation,
        }
    }
}

/// 按手别索引的定容量双槽架；XR 帧循环中负责姿态的一侧。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrControllerBay {
    slots: [XrController; 2],
}

impl XrControllerBay {
    /// 创建双手均处于空闲状态的控制器架。
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: [
                XrController::idle(XrHand::Left),
                XrController::idle(XrHand::Right),
            ],
        }
    }

    /// 返回 `hand` 的控制器。
    #[inline]
    #[must_use]
    pub fn get(&self, hand: XrHand) -> &XrController {
        &self.slots[hand.index()]
    }

    /// 返回 `hand` 的可变控制器。
    #[inline]
    #[must_use]
    pub fn get_mut(&mut self, hand: XrHand) -> &mut XrController {
        &mut self.slots[hand.index()]
    }

    /// 替换 `hand` 的姿态，流程与 scenekit-input 的重置一致。
    #[inline]
    pub fn update(&mut self, hand: XrHand, pose: XrPose, tracking: XrTrackingStatus) {
        self.slots[hand.index()] = self.slots[hand.index()].with_pose(pose, tracking);
    }

    /// 以 `(origin, direction)` 形式返回 `hand` 的瞄准射线。
    #[inline]
    #[must_use]
    pub fn aim_ray(&self, hand: XrHand) -> (Vec3, Vec3) {
        let pose = self.get(hand).pose(XrSpace::TargetRay);
        (pose.position, pose.forward())
    }

    /// 返回当前正在发布可用姿态的槽位数量。
    #[inline]
    #[must_use]
    pub const fn tracked(&self) -> usize {
        let mut count = 0;
        if self.slots[0].is_tracking() {
            count += 1;
        }
        if self.slots[1].is_tracking() {
            count += 1;
        }
        count
    }

    /// 将全部槽位置为未跟踪，不改动模拟量输入状态。
    #[inline]
    pub fn reset(&mut self) {
        for hand in [XrHand::Left, XrHand::Right] {
            let slot = &mut self.slots[hand.index()];
            slot.tracking = XrTrackingStatus::Untracked;
            slot.linear_velocity = Vec3::ZERO;
            slot.angular_velocity = Vec3::ZERO;
        }
    }
}
