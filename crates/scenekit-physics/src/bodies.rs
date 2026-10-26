//! 刚体状态，含休眠与确定性积分输入。

use scenekit_math::{Quat, Transform, Vec3};

/// 地球上的默认世界重力，m/s^2（大小）。
pub const GRAVITY_DEFAULT: f32 = 9.81;

/// 求解器钳制的速度大小上限，用以维持世界稳定。
pub const MAX_LINEAR_VELOCITY: f32 = 1_000.0;

/// 每次 `step` 中世界最多执行的积分子步数。
pub const MAX_SUBSTEPS: usize = 4;

/// 动态刚体可携带的最小质量（kg）。
pub const MIN_BODY_MASS: f32 = 0.0001;

/// 刚体在世界步进中的行为类型。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum RigidBodyKind {
    /// 永不移动；运动学锚点与静态布景。
    #[default]
    Static,
    /// 只通过显式写入速度移动；变换由动画器掌控。
    KinematicPosition,
    /// 完全模拟；受重力与冲量作用。
    Dynamic,
}

impl RigidBodyKind {
    /// 返回求解器是否对该类型积分重力。
    #[inline]
    #[must_use]
    pub const fn is_dynamically_forced(self) -> bool {
        matches!(self, Self::Dynamic)
    }

    /// 返回求解器是否允许该类型被接触解算出的位置推移。
    #[inline]
    #[must_use]
    pub const fn can_be_pushed(self) -> bool {
        matches!(self, Self::Dynamic)
    }

    /// 返回该刚体是否会通过速度计算驱动其他刚体。
    #[inline]
    #[must_use]
    pub const fn pushes_others(self) -> bool {
        matches!(self, Self::Dynamic | Self::KinematicPosition)
    }

    /// 返回供 inspector 工具使用的简短标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::KinematicPosition => "kinematic",
            Self::Dynamic => "dynamic",
        }
    }
}

/// 供求解器热循环使用的休眠记账。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SleepState {
    /// 低于运动阈值的连续帧数。
    pub still_frames: u32,
    /// 刚体当前是否处于休眠。
    pub asleep: bool,
}

/// 开始计入休眠判定的运动阈值，m/s。
pub const SLEEP_MOTION_THRESHOLD: f32 = 0.05;

/// 刚体进入休眠前需要保持静止的帧数。
pub const SLEEP_FRAME_THRESHOLD: u32 = 60;

impl SleepState {
    /// 逐帧休眠记账；刚转入休眠时返回 true。
    #[must_use]
    pub fn tally(&mut self, motion: f32) -> bool {
        if motion < SLEEP_MOTION_THRESHOLD {
            self.still_frames = self.still_frames.saturating_add(1);
            if !self.asleep && self.still_frames >= SLEEP_FRAME_THRESHOLD {
                self.asleep = true;
                return true;
            }
        } else {
            self.still_frames = 0;
            self.asleep = false;
        }
        false
    }

    /// 唤醒刚体；返回本次是否真的唤醒了休眠中的刚体。
    #[inline]
    pub fn wake(&mut self) -> bool {
        let was = self.asleep;
        self.asleep = false;
        self.still_frames = 0;
        was
    }
}

/// 世界槽位数组中的一个刚体。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PhysicsBody {
    /// 世界分配的不透明刚体标识。
    pub id: scenekit_core::PhysicsBodyId,
    /// 行为类型。
    pub kind: RigidBodyKind,
    /// 当前的世界变换。
    pub transform: Transform,
    /// 线速度，m/s。
    pub linear_velocity: Vec3,
    /// 角速度（绕各跟踪轴），rad/s。
    pub angular_velocity: Vec3,
    /// 质量，kg；静态刚体忽略它。
    pub mass: f32,
    /// 重力缩放倍数 `>= 0`。
    pub gravity_scale: f32,
    /// 每秒施加的线速度阻尼。
    pub linear_damping: f32,
    /// 每秒施加的角速度阻尼。
    pub angular_damping: f32,
    /// 该刚体撞上其他刚体时使用的弹性系数 `0..=1`。
    pub restitution: f32,
    /// 摩擦系数 `0..=1`。
    pub friction: f32,
    /// 休眠记账。
    pub sleep: SleepState,
    /// 本步累加的力（若多个系统同时写入则顺序不确定；需遵守单写者约定）。
    pub force_accumulator: Vec3,
    /// 应用挂载的随体数据（网格 id 等）。
    pub payload: u64,
}

impl PhysicsBody {
    /// 创建静态布景的占位刚体。
    #[must_use]
    pub fn new(transform: Transform) -> Self {
        Self {
            id: scenekit_core::PhysicsBodyId::new(0),
            kind: RigidBodyKind::Static,
            transform,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            mass: 1.0,
            gravity_scale: 1.0,
            linear_damping: 0.01,
            angular_damping: 0.01,
            restitution: 0.0,
            friction: 0.5,
            sleep: SleepState::default(),
            force_accumulator: Vec3::ZERO,
            payload: 0,
        }
    }

    /// 返回设置了新行为类型的刚体。
    #[inline]
    #[must_use]
    pub const fn with_kind(mut self, kind: RigidBodyKind) -> Self {
        self.kind = kind;
        self
    }

    /// 返回带碰撞体形状提示的刚体（由世界读取）。
    #[inline]
    #[must_use]
    pub const fn with_shape(mut self, shape: crate::colliders::ColliderShape) -> Self {
        self.payload = shape.as_packed_key();
        self
    }

    /// 返回设置了新质量的刚体，质量不低于 [`MIN_BODY_MASS`]。
    #[inline]
    #[must_use]
    pub const fn with_mass(mut self, mass: f32) -> Self {
        self.mass = if mass < MIN_BODY_MASS {
            MIN_BODY_MASS
        } else {
            mass
        };
        self
    }

    /// 返回设置了新重力缩放的刚体。
    #[inline]
    #[must_use]
    pub const fn with_gravity_scale(mut self, scale: f32) -> Self {
        self.gravity_scale = scale.max(0.0);
        self
    }

    /// 返回设置了新表面系数的刚体。
    #[inline]
    #[must_use]
    pub const fn with_surface(mut self, restitution: f32, friction: f32) -> Self {
        self.restitution = restitution.clamp(0.0, 1.0);
        self.friction = friction.clamp(0.0, 1.0);
        self
    }

    /// 返回设置了新阻尼系数的刚体。
    #[inline]
    #[must_use]
    pub const fn with_damping(mut self, linear: f32, angular: f32) -> Self {
        self.linear_damping = linear.max(0.0);
        self.angular_damping = angular.max(0.0);
        self
    }

    /// 返回写入了应用随体数据（`mesh id` 等）的刚体。
    #[inline]
    #[must_use]
    pub const fn with_payload(mut self, payload: u64) -> Self {
        self.payload = payload;
        self
    }

    /// 每帧依据该刚体的运动能量做休眠记账。
    #[inline]
    #[must_use]
    pub fn motion_speed(&self) -> f32 {
        self.linear_velocity.length()
    }

    /// 经过 `dt` 并施加阻尼后的积分速度；由世界的子步直接调用（唯一消费者）。
    pub fn integrate_velocity(&mut self, gravity: Vec3, dt: f32) {
        if self.kind.is_dynamically_forced() {
            let accel = gravity * self.gravity_scale;
            let force_accel = self.force_accumulator * (1.0 / self.mass.max(MIN_BODY_MASS));
            self.linear_velocity += (accel + force_accel) * dt;
        }
        self.linear_velocity *= damp_factor(self.linear_damping, dt);
        self.angular_velocity *= damp_factor(self.angular_damping, dt);
        let speed = self.linear_velocity.length();
        if speed > MAX_LINEAR_VELOCITY {
            let scale = MAX_LINEAR_VELOCITY / speed;
            self.linear_velocity *= scale;
        }
        self.force_accumulator = Vec3::ZERO;
    }

    /// 用当前速度在 `dt` 内推进变换。
    #[must_use]
    pub fn advance_transform(&self, dt: f32) -> Transform {
        if dt <= 0.0 {
            return self.transform;
        }
        let delta = self.linear_velocity * dt;
        let spin = self.angular_velocity;
        let yaw = spin.y * dt;
        let pitch = spin.x * dt;
        let roll = spin.z * dt;
        let drift = euler_blend(pitch, yaw, roll);
        Transform::new(
            self.transform.translation + delta,
            drift * self.transform.rotation,
            self.transform.scale,
        )
    }

    /// 施加一个世界空间冲量；会唤醒刚体。
    #[inline]
    pub fn apply_impulse(&mut self, impulse: Vec3) {
        self.linear_velocity += impulse * (1.0 / self.mass.max(MIN_BODY_MASS));
        self.sleep.wake();
    }

    /// 为下一步累加一个力；会唤醒刚体。
    #[inline]
    pub fn apply_force(&mut self, force: Vec3) {
        self.force_accumulator += force;
        self.sleep.wake();
    }

    /// 瞬移刚体（运动学需另行设置速度）。
    #[inline]
    pub fn set_transform(&mut self, transform: Transform) {
        self.transform = transform;
        self.sleep.wake();
    }
}

/// 每秒指数阻尼系数，钳制到合理的帧范围内。
#[inline]
#[must_use]
fn damp_factor(damping: f32, dt: f32) -> f32 {
    if damping <= 0.0 || dt <= 0.0 {
        1.0
    } else {
        (1.0 / (1.0 + damping * dt)).max(0.01)
    }
}

/// 用于积分自转的确定性小角度欧拉混合。
#[inline]
#[must_use]
fn euler_blend(pitch: f32, yaw: f32, roll: f32) -> Quat {
    let y_axis = scenekit_math::Vec3::Y;
    let x_axis = scenekit_math::Vec3::X;
    let z_axis = scenekit_math::Vec3::Z;
    Quat::from_axis_angle(y_axis, yaw)
        .mul_quat(Quat::from_axis_angle(x_axis, pitch))
        .mul_quat(Quat::from_axis_angle(z_axis, roll))
}
