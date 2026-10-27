use std::f32::consts::PI;

use scenekit_math::{Ray3, Transform, Vec3};

/// Gizmo 轴句柄的世界空间长度，从其原点向外延伸。
pub const GIZMO_HALF_LENGTH: f32 = 1.0;

/// 指针射线与句柄轴之间的最大世界空间距离，在此之内该轴被视为被拾取。
pub const GIZMO_PICK_THRESHOLD: f32 = 0.08;

/// 默认的平移吸附步长（世界单位，0 表示禁用吸附）。
pub const TRANSLATE_SNAP_STEP: f32 = 0.5;

/// 默认的旋转吸附步长（弧度，15 度）。
pub const ROTATE_SNAP_RADIANS: f32 = PI / 12.0;

/// 默认的缩放吸附步长，以每次触摸的乘数增量表示。
pub const SCALE_SNAP_STEP: f32 = 0.1;

/// Gizmo 拖拽时激活的是哪种变换工具。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GizmoMode {
    /// 移动节点。
    Translate,
    /// 旋转节点。
    Rotate,
    /// 缩放节点。
    Scale,
}

/// 正在拖拽的是哪个 Gizmo 句柄。
///
/// `Screen` 涵盖广告牌句柄（屏幕空间的旋转/缩放）；沿它的平移属于宿主的
/// 相机运算，因此求解器不改动平移。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GizmoAxis {
    /// 世界 +X 句柄。
    X,
    /// 世界 +Y 句柄。
    Y,
    /// 世界 +Z 句柄。
    Z,
    /// 视平面内的广告牌句柄。
    Screen,
}

impl GizmoAxis {
    /// 世界空间的轴方向；[`GizmoAxis::Screen`] 没有方向。
    pub fn direction(self) -> Option<Vec3> {
        match self {
            Self::X => Some(Vec3::X),
            Self::Y => Some(Vec3::Y),
            Self::Z => Some(Vec3::Z),
            Self::Screen => None,
        }
    }
}

/// 应用于 Gizmo 的吸附步长。为零则禁用对应通道。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GizmoSettings {
    /// 平移吸附（世界单位）。
    pub translate_step: f32,
    /// 旋转吸附（弧度）。
    pub rotate_step: f32,
    /// 缩放吸附，以乘数增量表示。
    pub scale_step: f32,
}

impl GizmoSettings {
    /// 不吸附——每次拖拽求解都是自由的。
    pub const FREE: Self = Self {
        translate_step: 0.0,
        rotate_step: 0.0,
        scale_step: 0.0,
    };

    /// 默认网格吸附：半单位平移、15° 旋转、0.1 缩放。
    pub const SNAPPED: Self = Self {
        translate_step: TRANSLATE_SNAP_STEP,
        rotate_step: ROTATE_SNAP_RADIANS,
        scale_step: SCALE_SNAP_STEP,
    };

    /// 把原始量吸附到 `step` 网格上（`step <= 0.0` 禁用吸附）。
    pub fn snap(&self, value: f32, step: f32) -> f32 {
        if step > 0.0 {
            (value / step).round() * step
        } else {
            value
        }
    }
}

impl Default for GizmoSettings {
    fn default() -> Self {
        Self::SNAPPED
    }
}

/// 一个已求解的 Gizmo 增量，以记录形式保留，便于宿主针对任意变换记录或重放
/// 一步拖拽。
///
/// 对于 `(mode, axis)` 组合不触及的通道，相应字段保持零/单位；
/// [`TransformDelta::apply_to`] 会复合整条记录。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TransformDelta {
    /// 吸附后的世界空间平移（仅平移模式）。
    pub translation: Vec3,
    /// 逐轴旋转量（弧度），依次为 X、Y、Z 通道。
    pub rotation_radians: [f32; 3],
    /// 逐轴缩放乘数。
    pub scale_multiplier: Vec3,
}

impl TransformDelta {
    /// 无变化。
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation_radians: [0.0; 3],
        scale_multiplier: Vec3::ONE,
    };

    /// 把原始拖拽量求解为 `mode` + `axis` 的吸附增量。
    pub fn resolve(
        mode: GizmoMode,
        axis: GizmoAxis,
        amount: f32,
        settings: &GizmoSettings,
    ) -> Self {
        let mut delta = Self::IDENTITY;
        match mode {
            GizmoMode::Translate => {
                if let Some(direction) = axis.direction() {
                    delta.translation = direction * settings.snap(amount, settings.translate_step);
                }
            }
            GizmoMode::Rotate => {
                if let Some(lane) = axis_lane(axis) {
                    delta.rotation_radians[lane] = settings.snap(amount, settings.rotate_step);
                }
            }
            GizmoMode::Scale => {
                let factor = 1.0 + settings.snap(amount, settings.scale_step);
                delta.scale_multiplier = match axis {
                    GizmoAxis::X => Vec3::new(factor, 1.0, 1.0),
                    GizmoAxis::Y => Vec3::new(1.0, factor, 1.0),
                    GizmoAxis::Z => Vec3::new(1.0, 1.0, factor),
                    // 屏幕缩放会等比调整所有轴。
                    GizmoAxis::Screen => Vec3::new(factor, factor, factor),
                };
            }
        }
        delta
    }

    /// 把增量复合到当前变换上。
    ///
    /// 旋转绕世界轴施加（`delta * current`），这正是屏幕驱动的 Gizmo 所承诺的：
    /// 无论节点当前朝向如何，拖拽红色圆环总是绕世界 X 倾斜。
    pub fn apply_to(self, current: Transform) -> Transform {
        let [x, y, z] = self.rotation_radians;
        let mut rotation = current.rotation;
        if x != 0.0 {
            rotation = quat_about_x(x) * rotation;
        }
        if y != 0.0 {
            rotation = quat_about_y(y) * rotation;
        }
        if z != 0.0 {
            rotation = quat_about_z(z) * rotation;
        }
        Transform {
            translation: current.translation + self.translation,
            rotation,
            scale: current.scale.mul_elements(self.scale_multiplier),
        }
    }
}

#[inline]
fn axis_lane(axis: GizmoAxis) -> Option<usize> {
    match axis {
        GizmoAxis::X => Some(0),
        GizmoAxis::Y => Some(1),
        GizmoAxis::Z => Some(2),
        GizmoAxis::Screen => None,
    }
}

// 这些小辅助函数让 apply_to 的各分支免于重复的轴运算，同时保持无分配。
#[inline]
fn quat_about_x(radians: f32) -> scenekit_math::Quat {
    scenekit_math::Quat::from_axis_angle(Vec3::X, radians)
}

#[inline]
fn quat_about_y(radians: f32) -> scenekit_math::Quat {
    scenekit_math::Quat::from_axis_angle(Vec3::Y, radians)
}

#[inline]
fn quat_about_z(radians: f32) -> scenekit_math::Quat {
    scenekit_math::Quat::from_axis_angle(Vec3::Z, radians)
}

/// 对平移向量的每个分量分别吸附。
///
/// 为自行计算整平面拖拽的宿主提供便利；[`TransformDelta::resolve`] 已经会
/// 吸附单轴的量。
pub fn snap_translation(delta: Vec3, settings: &GizmoSettings) -> Vec3 {
    Vec3::new(
        settings.snap(delta.x, settings.translate_step),
        settings.snap(delta.y, settings.translate_step),
        settings.snap(delta.z, settings.translate_step),
    )
}

/// 基于最近距离的 Gizmo 轴拾取。
///
/// 对每条世界轴句柄（从原点到 `origin + dir * GIZMO_HALF_LENGTH`），该函数
/// 计算 `ray` 与句柄直线的最近接近点；先满足 [`GIZMO_PICK_THRESHOLD`] 且距离
/// 最小的轴胜出。返回该轴以及最近接近处的句柄参数 `t`（0 到
/// [`GIZMO_HALF_LENGTH`]），以便宿主按句柄长度调整拖拽速率。无分配。
pub fn axis_pick(ray: Ray3, origin: Vec3) -> Option<(GizmoAxis, f32)> {
    let mut best: Option<(GizmoAxis, f32, f32)> = None;
    for (axis, direction) in [
        (GizmoAxis::X, Vec3::X),
        (GizmoAxis::Y, Vec3::Y),
        (GizmoAxis::Z, Vec3::Z),
    ] {
        // 两条单位方向直线之间标准的线-线最近接近。
        let w0 = ray.origin - origin;
        let b = ray.direction.dot(direction);
        let d = ray.direction.dot(w0);
        let e = direction.dot(w0);
        let denom = 1.0 - b * b;
        if denom.abs() < 1.0e-6 {
            continue; // 平行：指针无法把它区分为不同的句柄。
        }
        let ray_t = (b * e - d) / denom;
        // 轴参数是 (a*e - b*d)/denom 在 a=c=1 时的化简，即 e + b*ray_t。
        let axis_t = e + b * ray_t;

        // 句柄是一段有限线段，而非无限直线。
        if !(0.0..=GIZMO_HALF_LENGTH).contains(&axis_t) {
            continue;
        }
        let ray_point = ray.origin + ray.direction * ray_t;
        let axis_point = origin + direction * axis_t;
        let distance = (ray_point - axis_point).length();
        if distance > GIZMO_PICK_THRESHOLD {
            continue;
        }
        if best.is_none_or(|(_, _, best_distance)| distance < best_distance) {
            best = Some((axis, axis_t, distance));
        }
    }
    best.map(|(axis, t, _)| (axis, t))
}

/// 针对 `mode` + `axis` 将一个 Gizmo 步长应用到变换上。
///
/// 是在会话层对 [`TransformDelta::resolve`] 加 [`TransformDelta::apply_to`]
/// 的便捷封装。
pub fn apply_axis_delta(
    current: Transform,
    mode: GizmoMode,
    axis: GizmoAxis,
    amount: f32,
    settings: &GizmoSettings,
) -> Transform {
    TransformDelta::resolve(mode, axis, amount, settings).apply_to(current)
}
