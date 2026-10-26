//! 关节手部跟踪帧。

use scenekit_input::{XrHand, XrTrackingStatus};
use scenekit_math::{Quat, Vec3};

use crate::controllers::XrPose;

/// XR 手部跟踪配置所暴露的关节数量。
pub const XR_HAND_JOINT_COUNT: usize = 26;

/// 常用捏合/抓握检测所预测的关节槽位索引。
pub const JOINT_THUMB_TIP: usize = 4;
pub const JOINT_INDEX_TIP: usize = 8;
/// 手腕在关节列表中的位置。
pub const JOINT_WRIST: usize = 0;

/// 单个跟踪到的手部关节：姿态加接触半径。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrJointPose {
    /// 跟踪空间中的关节姿态。
    pub pose: XrPose,
    /// 估计接触半径，米。
    pub radius: f32,
    /// 运行时当前是否报告该关节已被跟踪。
    pub tracked: bool,
}

impl XrJointPose {
    /// 创建带半径的已跟踪关节姿态。
    #[inline]
    #[must_use]
    pub const fn tracked(pose: XrPose, radius: f32) -> Self {
        Self {
            pose,
            radius,
            tracked: true,
        }
    }

    /// 创建未跟踪的占位关节。
    #[inline]
    #[must_use]
    pub const fn untracked() -> Self {
        Self {
            pose: XrPose::new(Vec3::ZERO, Quat::IDENTITY),
            radius: 0.0,
            tracked: false,
        }
    }
}

/// 单手骨骼帧，附握持/捏合预测值。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrHandFrame {
    /// 本帧描述的是哪只手。
    pub hand: XrHand,
    /// 各关节姿态，索引与运行时的关节列表一一对应。
    ///
    /// 槽位 `0` 是手腕，随后是腕骨，再之后是手指。
    pub joints: [XrJointPose; XR_HAND_JOINT_COUNT],
    /// 握拳分类器给出的握持强度 `0..=1`。
    pub grip_strength: f32,
    /// 拇指-食指距离分类器给出的捏合强度 `0..=1`。
    pub pinch_strength: f32,
    /// 本帧上报的姿态质量。
    pub tracking: XrTrackingStatus,
}

impl XrHandFrame {
    /// 为 `hand` 创建未跟踪的手部帧。
    #[inline]
    #[must_use]
    pub fn idle(hand: XrHand) -> Self {
        Self {
            hand,
            joints: core::array::from_fn(|_| XrJointPose::untracked()),
            grip_strength: 0.0,
            pinch_strength: 0.0,
            tracking: XrTrackingStatus::Untracked,
        }
    }

    /// 返回 `index` 对应的关节姿态；越界或未跟踪时返回 `None`。
    #[inline]
    #[must_use]
    pub fn joint(&self, index: usize) -> Option<&XrJointPose> {
        self.joints.get(index).filter(|joint| joint.tracked)
    }

    /// 替换指定关节的姿态并将其标记为已跟踪。
    #[inline]
    pub fn track_joint(&mut self, index: usize, pose: XrPose, radius: f32) {
        if let Some(slot) = self.joints.get_mut(index) {
            *slot = XrJointPose::tracked(pose, radius);
        }
    }

    /// 返回拇指尖到食指尖的距离，米；任一端点未跟踪时返回 `None`。
    #[inline]
    #[must_use]
    pub fn thumb_index_distance(&self) -> Option<f32> {
        let thumb = self.joint(JOINT_THUMB_TIP)?.pose.position;
        let index = self.joint(JOINT_INDEX_TIP)?.pose.position;
        Some((index - thumb).length())
    }

    /// 返回本帧被跟踪的关节数量。
    #[inline]
    #[must_use]
    pub fn tracked_joints(&self) -> usize {
        self.joints.iter().filter(|joint| joint.tracked).count()
    }

    /// 返回所有被跟踪关节的世界位置，按最近优先并从左到右排列，以保证顺序确定。
    #[must_use]
    pub fn tracked_positions(&self) -> alloc::vec::Vec<Vec3> {
        let mut positions: alloc::vec::Vec<Vec3> = self
            .joints
            .iter()
            .filter(|joint| joint.tracked)
            .map(|joint| joint.pose.position)
            .collect();
        positions.sort_by(|a, b| {
            a.x.total_cmp(&b.x)
                .then(a.y.total_cmp(&b.y))
                .then(a.z.total_cmp(&b.z))
        });
        positions
    }

    /// 返回该手的握持分类器是否已强触发。
    #[inline]
    #[must_use]
    pub fn is_gripping(&self) -> bool {
        self.grip_strength >= 0.5
    }

    /// 返回拇指-食指捏合分类器是否已强触发。
    #[inline]
    #[must_use]
    pub fn is_pinching(&self) -> bool {
        self.pinch_strength >= 0.5
    }
}

impl Default for XrHandFrame {
    #[inline]
    fn default() -> Self {
        Self::idle(XrHand::Left)
    }
}
