//! 带地面检测与斜坡支持的运动学角色控制器。

use scenekit_math::{Transform, Vec3};

use crate::colliders::ColliderShape;
use crate::world::PhysicsWorld;

/// 默认台阶偏移，米。
pub const PHYSICS_DEFAULT_STEP_OFFSET: f32 = 0.35;

/// 可攀爬的最陡坡度，弧度（约 50°）。
pub const PHYSICS_MAX_CLIMBABLE_SLOPE: f32 = 0.8727;

/// 竖直速度低于该值时，地面探测命中才算作站立。
///
/// 若刚体上升速度快过该值时探测才命中，那是起飞帧而非着地支撑：此时重新
/// 贴地会让跳跃分支每帧都被重新触发，角色就会带着起飞速度一直飞出去。
pub const PHYSICS_GROUND_REATTACH_SPEED: f32 = 0.1;

/// 控制器每帧消费的玩家输入快照。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CharacterInput {
    /// 世界空间中的期望水平方向，单位长度或零向量。
    pub wish_direction: Vec3,
    /// 期望的地面移动速度，m/s。
    pub speed: f32,
    /// 本帧的跳跃触发。
    pub jump: bool,
    /// 世界时间步长，秒。
    pub dt: f32,
}

impl CharacterInput {
    /// 空操作的一帧。
    #[inline]
    #[must_use]
    pub const fn idle(dt: f32) -> Self {
        Self {
            wish_direction: Vec3::ZERO,
            speed: 0.0,
            jump: false,
            dt,
        }
    }

    /// 经过清理的移动指令。
    #[must_use]
    pub fn move_towards(direction: Vec3, speed: f32, dt: f32) -> Self {
        Self {
            wish_direction: if direction.length_squared() <= 1.0e-12 {
                Vec3::ZERO
            } else {
                direction.normalize()
            },
            speed: speed.max(0.0),
            jump: false,
            dt,
        }
    }
}

/// 上一帧的地面接触状态。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GroundContact {
    /// 本帧是否站在几何体上。
    pub landed: bool,
    /// 着地时为地面法线，否则为 `+Y`。
    pub normal: Vec3,
    /// 上一帧是否腾空；用于产生落地事件。
    pub just_landed: bool,
}

impl GroundContact {
    /// 腾空状态。
    #[inline]
    #[must_use]
    pub const fn airborne() -> Self {
        Self {
            landed: false,
            normal: Vec3::Y,
            just_landed: false,
        }
    }

    /// 由地面法线求出的坡度角，弧度。
    #[inline]
    #[must_use]
    pub fn slope(&self) -> f32 {
        let cos = self.normal.dot(Vec3::Y);
        scenekit_authored_acos(cos)
    }
}

/// 先钳制再求 acos，避免定义域问题；确定性 CPU 路径。
#[inline]
#[must_use]
fn scenekit_authored_acos(value: f32) -> f32 {
    scenekit_math::float::acos(value.clamp(-1.0, 1.0))
}

/// 作用于单个 `PhysicsWorld` 的运动学胶囊控制器。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CharacterState {
    /// 控制器驱动的刚体 id；需在外部用胶囊碰撞体创建。
    pub body: scenekit_core::PhysicsBodyId,
    /// 期望该刚体碰撞体具有的胶囊尺寸。
    pub radius: f32,
    /// 胶囊内部线段的半高度。
    pub half_height: f32,
    /// 移动相关设置。
    pub step_offset: f32,
    /// 可攀爬的最大坡度角，弧度。
    pub max_slope: f32,
    /// 腾空时的重力大小，m/s²。
    pub gravity: f32,
    /// 跳跃冲量对应的速度，m/s。
    pub jump_speed: f32,
    /// 地面记账。
    pub ground: GroundContact,
}

impl CharacterState {
    /// 基于已有的胶囊刚体构建控制器计划。
    #[must_use]
    pub fn new(body: scenekit_core::PhysicsBodyId, radius: f32, half_height: f32) -> Self {
        Self {
            body,
            radius,
            half_height,
            step_offset: PHYSICS_DEFAULT_STEP_OFFSET,
            max_slope: PHYSICS_MAX_CLIMBABLE_SLOPE,
            gravity: 9.81,
            jump_speed: 5.0,
            ground: GroundContact::airborne(),
        }
    }

    /// 返回设置了新台阶偏移的控制器。
    #[inline]
    #[must_use]
    pub const fn with_step_offset(mut self, offset: f32) -> Self {
        self.step_offset = offset.max(0.0);
        self
    }

    /// 返回设置了新重力大小的控制器。
    #[inline]
    #[must_use]
    pub const fn with_gravity(mut self, gravity: f32) -> Self {
        self.gravity = gravity.max(0.0);
        self
    }

    /// 返回设置了新跳跃速度的控制器。
    #[inline]
    #[must_use]
    pub const fn with_jump_speed(mut self, speed: f32) -> Self {
        self.jump_speed = speed.max(0.0);
        self
    }

    /// 确定性地执行一帧 `move_and_slide`。
    ///
    /// 移动先处理水平方向（期望速度），再处理竖直方向（重力或跳跃）。地面位置
    /// 由射线探测恢复，使角色紧贴斜坡而不会穿透。
    pub fn move_and_slide(
        &mut self,
        world: &mut PhysicsWorld,
        input: &CharacterInput,
    ) -> CharacterStepResult {
        let dt = input.dt.clamp(0.0, 0.25);
        if dt <= 0.0 {
            return CharacterStepResult::idle(self.ground.landed);
        }
        let body = match world.body(self.body) {
            Some(body) => *body,
            None => return CharacterStepResult::idle(false),
        };

        // 由期望方向得到的水平位移。
        let horizontal = input.wish_direction * input.speed * dt;
        let was_landed = self.ground.landed;

        // 只经由世界碰撞体探测脚下的地面（起点位于自身胶囊内的射线总会打中
        // 自身的出射面，从而把角色钉在半空中）。
        let origin = body.transform.translation;
        let foot_probe = origin + Vec3::new(0.0, -(self.half_height + self.radius * 0.5), 0.0);
        let probe = scenekit_math::Ray3::new(foot_probe, Vec3::new(0.0, -1.0, 0.0));
        let ground_hit = world
            .cast_ray_excluding(probe, self.radius + self.step_offset, self.body)
            .map(|hit| (hit.distance, hit.normal));

        // 只在并未继续上升时重新贴地：刚体上升速度快过
        // [`PHYSICS_GROUND_REATTACH_SPEED`] 时的探测命中属于起飞帧，不是站立支撑。
        let mut landed =
            ground_hit.is_some() && body.linear_velocity.y <= PHYSICS_GROUND_REATTACH_SPEED;
        let ground_normal = ground_hit.map(|(_, normal)| normal).unwrap_or(Vec3::Y);

        // 坡度限制会挡掉陡墙面上的期望移动。
        let slope = angle_between(ground_normal, Vec3::Y);
        let climbable = !landed || slope <= self.max_slope;

        // 竖直方向：从地面起跳，否则受重力下拽。
        let mut vertical_velocity = body.linear_velocity.y;
        if input.jump && landed {
            vertical_velocity = self.jump_speed;
            landed = false;
        } else if !landed {
            vertical_velocity -= self.gravity * dt;
        } else if vertical_velocity < 0.0 {
            vertical_velocity = 0.0;
        }

        // 组装并提交速度；由世界在 step() 中积分。
        let wish_velocity = if climbable {
            horizontal * (1.0 / dt)
        } else {
            Vec3::ZERO
        };
        if let Some(body) = world.body_mut(self.body) {
            // 用探测结果恢复竖直位置，使台阶边缘与斜坡把脚贴到表面上而不是悬空：
            // 探测起点位于胶囊底部上方 `radius * 0.5` 处，因此 `pad - hit.distance`
            // 就是吸附到地面所需的量。
            if let Some((distance, _)) = ground_hit
                && landed
            {
                let pad = self.radius * 0.5;
                // step_offset 是 pub 字段，可绕过 with_step_offset 的钳制。
                let step_limit = if self.step_offset.is_finite() {
                    self.step_offset.abs()
                } else {
                    0.0
                };
                let snap = (pad - distance).clamp(-step_limit, step_limit);
                body.transform.translation.y = clamp_finite(body.transform.translation.y + snap);
            }
            body.linear_velocity = Vec3::new(
                clamp_finite(wish_velocity.x),
                clamp_finite(vertical_velocity),
                clamp_finite(wish_velocity.z),
            );
            // 控制器每帧都会重新驱动其胶囊，物理层不会在游戏逻辑脚下把刚体休眠。
            body.sleep.wake();
        }

        self.ground = GroundContact {
            landed,
            normal: ground_normal,
            just_landed: landed && !was_landed,
        };

        CharacterStepResult {
            moved: input.wish_direction * input.speed * dt,
            landed: self.ground.landed,
            just_landed: self.ground.just_landed,
            grounded_slope: slope,
        }
    }

    /// 控制器刚体的胶囊形状；转由世界查询。
    #[must_use]
    pub fn capsule_shape(&self) -> ColliderShape {
        ColliderShape::capsule(self.radius, self.half_height)
    }

    /// 瞬移之后重置控制器记账。
    #[inline]
    pub fn respawn(&mut self, transform: Transform, world: &mut PhysicsWorld) {
        self.ground = GroundContact::airborne();
        if let Some(body) = world.body_mut(self.body) {
            body.set_transform(transform);
            body.linear_velocity = Vec3::ZERO;
            body.angular_velocity = Vec3::ZERO;
        }
    }
}

/// 一帧 `move_and_slide` 的结果集合。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CharacterStepResult {
    /// 本帧的水平位移。
    pub moved: Vec3,
    /// 这一帧之后的着地状态。
    pub landed: bool,
    /// 本帧是否出现落地沿变。
    pub just_landed: bool,
    /// 当前地面的坡度，弧度。
    pub grounded_slope: f32,
}

impl CharacterStepResult {
    #[inline]
    #[must_use]
    pub const fn idle(landed: bool) -> Self {
        Self {
            moved: Vec3::ZERO,
            landed,
            just_landed: false,
            grounded_slope: 0.0,
        }
    }
}

/// 两个近似单位向量之间的夹角，不使用四元数。
#[inline]
#[must_use]
fn angle_between(from: Vec3, to: Vec3) -> f32 {
    let from_len = from.length_squared();
    let to_len = to.length_squared();
    if from_len <= 1.0e-12 || to_len <= 1.0e-12 {
        return 0.0;
    }
    let cos =
        from.dot(to) / scenekit_math::float::sqrt(from_len) / scenekit_math::float::sqrt(to_len);
    scenekit_math::float::acos(cos.clamp(-1.0, 1.0))
}

/// 逐分量钳制，非有限输入直接归零。
#[inline]
#[must_use]
fn clamp_finite(component: f32) -> f32 {
    if component.is_finite() {
        component.clamp(-1.0e4, 1.0e4)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::{CharacterInput, CharacterState};
    use crate::bodies::{PhysicsBody, RigidBodyKind};
    use crate::colliders::ColliderShape;
    use crate::world::PhysicsWorld;
    use scenekit_math::{Quat, Transform, Vec3};

    #[test]
    fn negative_step_offset_does_not_panic() {
        // step_offset 是 pub 字段；负值绕过了 with_step_offset 的钳制。
        let mut world = PhysicsWorld::earth();
        let _ground = world.add_solid(
            PhysicsBody::new(Transform::IDENTITY).with_kind(RigidBodyKind::Static),
            ColliderShape::boxy(20.0, 0.5, 20.0),
        );
        let player = world.add_body(
            PhysicsBody::new(Transform::new(
                Vec3::new(0.0, 1.4, 0.0),
                Quat::IDENTITY,
                Vec3::ONE,
            ))
            .with_kind(RigidBodyKind::KinematicPosition),
        );
        let _collider = world.attach_collider(player, ColliderShape::capsule(0.35, 0.55));
        let mut state = CharacterState::new(player, 0.35, 0.55);
        // 小幅负值仍能探测到地面（探测距离为 radius + step_offset），因此会走到
        // 台阶吸附的 clamp；更小的负值会先让探测距离失效。
        state.step_offset = -0.1;

        let dt = 1.0 / 60.0;
        let idle = CharacterInput::idle(dt);
        for _ in 0..90 {
            state.move_and_slide(&mut world, &idle);
            world.step(dt);
        }
        assert!(
            state.ground.landed,
            "the floor probe still catches the character"
        );
    }
}
