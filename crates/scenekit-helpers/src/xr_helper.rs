//! XR 位姿与手部骨架 gizmo 辅助工具。
//!
//! XR 硬件状态以普通的 `Vec3`/四元数位姿到达宿主应用；scenekit-helpers
//! 无需依赖 scenekit-xr 即可绘制它们（wasm inspector 和门面 crate 各自持有
//! 运行时词汇）。这些辅助工具把任意被跟踪的位姿源投影为调试线：为控制器和
//! 头部 rig 绘制带朝向的坐标轴三脚架，并为 26 槽位的手帧绘制骨架连线。

use scenekit_core::Color;
use scenekit_math::{Quat, Vec3};

use crate::{EPSILON, LineGeometry};

/// XR 手部配置暴露的手部关节数量。
///
/// 对应 scenekit-xr 的 `XR_HAND_JOINT_COUNT`：槽位 `0` 是手腕，每根手指链
/// 占四个槽位（拇指 `1..=4`、食指 `5..=8`、中指 `9..=12`、无名指 `13..=16`、
/// 小指 `17..=20`），槽位 `21..25` 存放腕掌骨而无手指链。
pub const HAND_JOINT_COUNT: usize = 26;

/// 手部关节槽位之间的骨架连线。
pub const HAND_LINKS: &[(usize, usize)] = &[
    (0, 1),
    (1, 2),
    (2, 3),
    (3, 4),
    (0, 5),
    (5, 6),
    (6, 7),
    (7, 8),
    (0, 9),
    (9, 10),
    (10, 11),
    (11, 12),
    (0, 13),
    (13, 14),
    (14, 15),
    (15, 16),
    (0, 17),
    (17, 18),
    (18, 19),
    (19, 20),
];

/// 一个被跟踪刚体位姿（控制器、头部 rig）处的带朝向坐标轴三脚架。
///
/// 绘制按位姿朝向旋转的局部 +X/+Y/+Z 轴杆，加上一根沿 `-Z` 的白色前向轴杆，
/// 即 XR 约定。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PoseAxesHelper {
    /// 三脚架的世界空间原点。
    pub position: Vec3,
    /// 被跟踪位姿的朝向。
    pub orientation: Quat,
    /// 每根轴杆的长度。
    pub size: f32,
}

impl PoseAxesHelper {
    /// 创建一个带朝向的三脚架辅助工具。
    #[inline]
    pub const fn new(position: Vec3, orientation: Quat, size: f32) -> Self {
        Self {
            position,
            orientation,
            size,
        }
    }

    /// 生成线列表几何体。
    pub fn to_geometry(&self) -> LineGeometry {
        let size = self.size.abs().max(EPSILON);
        let mut geometry = LineGeometry::new();
        let x = self.orientation.mul_vec3(Vec3::X) * size;
        let y = self.orientation.mul_vec3(Vec3::Y) * size;
        let z = self.orientation.mul_vec3(Vec3::Z) * size;
        let forward = self.orientation.mul_vec3(Vec3::NEG_Z) * (size * 0.75);
        geometry.push_segment(self.position, self.position + x, Color::RED);
        geometry.push_segment(self.position, self.position + y, Color::GREEN);
        geometry.push_segment(self.position, self.position + z, Color::BLUE);
        geometry.push_segment(self.position, self.position + forward, Color::WHITE);
        geometry
    }
}

impl Default for PoseAxesHelper {
    #[inline]
    fn default() -> Self {
        Self::new(Vec3::ZERO, Quat::IDENTITY, 1.0)
    }
}

/// 一个被跟踪的 26 槽位手帧的手部骨架线 gizmo。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HandSkeletonHelper {
    /// 按 XR 手部槽位顺序排列的世界空间关节位置。
    pub joint_positions: [Vec3; HAND_JOINT_COUNT],
    /// 连线颜色。
    pub color: Color,
}

impl HandSkeletonHelper {
    /// 以默认连线颜色创建一个手部骨架辅助工具。
    #[inline]
    pub const fn new(joint_positions: [Vec3; HAND_JOINT_COUNT]) -> Self {
        Self {
            joint_positions,
            color: Color::rgb(0.35, 0.95, 0.9),
        }
    }

    /// 设置自定义连线颜色。
    #[inline]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 沿 [`HAND_LINKS`] 生成线列表几何体。
    pub fn to_geometry(&self) -> LineGeometry {
        let mut geometry = LineGeometry::new();
        for &(from, to) in HAND_LINKS {
            geometry.push_segment(
                self.joint_positions[from],
                self.joint_positions[to],
                self.color,
            );
        }
        geometry
    }
}
