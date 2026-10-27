//! 确定性世界步进：宽相、窄相、接触解算、休眠与空间查询。
//!
//! # 求解器设计
//!
//! * 积分：半隐式欧拉。`step(dt)` 把 `dt` 拆成至多 [`MAX_SUBSTEPS`] 个不超过
//!   1/120 秒的固定切片，因此不论帧节奏如何，录制都保持稳定。
//! * 宽相：按索引排序的 O(n²) AABB 扫描，并做分组过滤。密集而确定的顺序正是
//!   双遍录像能够对齐重放的关键；树结构更快，但对顺序敏感。
//! * 窄相：球/盒/胶囊/平面的解析测试，法线总是由刚体 `a` 指向刚体 `b`。
//!   盒-盒对两个世界对齐的盒子采用最小穿透轴分离；胶囊-盒则近似取线段到盒
//!   中心的最近点，这是处理地面滑动时的业界标准折中。
//! * 接触：沿法线的弹性冲量加上 Baumgarte 位置修正（增益 `0.2`、余量
//!   `5 mm`），之后再施加钳制过的摩擦。

use alloc::vec::Vec;

use scenekit_core::{ColliderId, PhysicsBodyId};
use scenekit_math::float::sqrt;
use scenekit_math::{Ray3, Transform, Vec3};

use crate::bodies::{MAX_SUBSTEPS, PhysicsBody};
use crate::colliders::{Collider, ColliderGroup, ColliderShape};

/// 刚体槽位的硬性上限，让平铺循环保持缓存友好。
pub const WORLD_MAX_BODIES: usize = 4_096;

/// Baumgarte 位置修正的增益。
pub const CONTACT_RESOLVE_PERCENT: f32 = 0.2;

/// 低于该穿透量就不再做位置修正，米。
pub const CONTACT_SLOP: f32 = 0.005;

/// 低于该阈值的反弹速度会被归零，以免家具持续抖动。
pub const REST_CONTACT_VELOCITY: f32 = 0.4;

/// 摩擦系数下限，避免表面变得过分光滑。
pub const MIN_FRICTION: f32 = 0.02;

/// 求解器采用的最长子步，秒。
pub const MAX_SUBSTEP_DT: f32 = 1.0 / 120.0;

/// 窄相解算出的一个接触。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Contact {
    /// 第一个刚体（总是 id 较小者）。
    pub a: PhysicsBodyId,
    /// 第二个刚体（总是 id 较大者）。
    pub b: PhysicsBodyId,
    /// 由 `a` 指向 `b` 的接触法线。
    pub normal: Vec3,
    /// 穿透深度，米，非负。
    pub penetration: f32,
}

/// 供引擎跨多帧跟踪接触稳定性的配对别名。
pub type ContactEvent = (PhysicsBodyId, PhysicsBodyId);

/// 每次 `step()` 调用产生的确定性事件账目。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum WorldEvent {
    /// 本步中该配对开始接触。
    ContactStarted {
        /// 第一个刚体。
        a: PhysicsBodyId,
        /// 第二个刚体。
        b: PhysicsBodyId,
    },
    /// 本步中该配对停止接触。
    ContactEnded {
        /// 第一个刚体。
        a: PhysicsBodyId,
        /// 第二个刚体。
        b: PhysicsBodyId,
    },
    /// 本步进入了某个传感器碰撞体的体积。
    SensorEntered {
        /// 该传感器碰撞体。
        sensor: ColliderId,
        /// 进入传感器的刚体。
        other: PhysicsBodyId,
    },
    /// 本步有刚体越过休眠阈值。
    BodySlept {
        /// 进入休眠的刚体。
        body: PhysicsBodyId,
    },
    /// 本步有刚体被冲量或接触唤醒。
    BodyWoke {
        /// 被唤醒的刚体。
        body: PhysicsBodyId,
    },
}

/// 空间查询的一次命中。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpatialQueryHit {
    /// 被击中的刚体。
    pub body: PhysicsBodyId,
    /// 被击中的碰撞体。
    pub collider: ColliderId,
    /// 沿查询射线或球体推进的距离，米。
    pub distance: f32,
    /// 命中处的表面法线。
    pub normal: Vec3,
}

/// 确定性物理世界：刚体状态的唯一可信来源。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PhysicsWorld {
    /// 重力向量，m/s²。
    pub gravity: Vec3,
    bodies: Vec<PhysicsBody>,
    colliders: Vec<Collider>,
    contacts: Vec<Contact>,
    prior_contacts: Vec<u64>,
    events: Vec<WorldEvent>,
    next_body_id: u64,
    next_collider_id: u64,
}

impl PhysicsWorld {
    /// 创建具有指定重力的世界。
    #[must_use]
    pub fn new(gravity: Vec3) -> Self {
        Self {
            gravity,
            bodies: Vec::new(),
            colliders: Vec::new(),
            contacts: Vec::new(),
            prior_contacts: Vec::new(),
            events: Vec::new(),
            next_body_id: 1,
            next_collider_id: 1,
        }
    }

    /// 采用地球重力的世界。
    #[inline]
    #[must_use]
    pub fn earth() -> Self {
        Self::new(Vec3::new(0.0, -9.81, 0.0))
    }

    /// 零重力世界。
    #[inline]
    #[must_use]
    pub fn zero_g() -> Self {
        Self::new(Vec3::ZERO)
    }

    /// 添加刚体并取得其密集 id；id 由世界分配，因此调用方无法让多个槽位共用一个 id。
    #[must_use]
    pub fn add_body(&mut self, mut body: PhysicsBody) -> PhysicsBodyId {
        let id = PhysicsBodyId::new(self.next_body_id);
        self.next_body_id = self.next_body_id.saturating_add(1);
        body.id = id;
        if body.mass <= 0.0 {
            body.mass = 1.0;
        }
        self.bodies.push(body);
        id
    }

    /// 为刚体附加一个碰撞体。
    #[must_use]
    pub fn attach_collider(&mut self, body_id: PhysicsBodyId, shape: ColliderShape) -> ColliderId {
        let id = ColliderId::new(self.next_collider_id);
        self.next_collider_id = self.next_collider_id.saturating_add(1);
        self.colliders
            .push(Collider::new(body_id, shape).with_id(id));
        id
    }

    /// 附加一个完全预先配置好的碰撞体（自定义分组、传感器标记或表面覆盖值）。
    ///
    /// 世界总会盖上全新的 id，传入碰撞体自带的 id 会被替换，因此不可能出现重复
    /// 标识。
    #[must_use]
    pub fn insert_collider(&mut self, mut collider: Collider) -> ColliderId {
        let id = ColliderId::new(self.next_collider_id);
        self.next_collider_id = self.next_collider_id.saturating_add(1);
        collider = collider.with_id(id);
        self.colliders.push(collider);
        id
    }

    /// 一次性添加一个刚体及其单个碰撞体。
    #[must_use]
    pub fn add_solid(&mut self, body: PhysicsBody, shape: ColliderShape) -> PhysicsBodyId {
        let id = self.add_body(body);
        let _collider = self.attach_collider(id, shape);
        id
    }

    /// 移除刚体及其碰撞体；失效的 id 此后再也无法解析。
    pub fn remove_body(&mut self, id: PhysicsBodyId) -> bool {
        let index = self.bodies.iter().position(|body| body.id == id);
        let Some(index) = index else {
            return false;
        };
        self.bodies.remove(index);
        self.colliders.retain(|collider| collider.body_id != id);
        self.contacts
            .retain(|contact| contact.a != id && contact.b != id);
        self.prior_contacts.retain(|&key| !touches(key, id));
        true
    }

    /// 按 id 查找刚体。
    #[inline]
    #[must_use]
    pub fn body(&self, id: PhysicsBodyId) -> Option<&PhysicsBody> {
        self.bodies.iter().find(|body| body.id == id)
    }

    /// 按 id 可变查找刚体。
    #[inline]
    #[must_use]
    pub fn body_mut(&mut self, id: PhysicsBodyId) -> Option<&mut PhysicsBody> {
        self.bodies.iter_mut().find(|body| body.id == id)
    }

    /// `index` 处的槽位刚体（刚体为密集存储）。
    #[inline]
    #[must_use]
    pub fn body_at(&self, index: usize) -> Option<&PhysicsBody> {
        self.bodies.get(index)
    }

    /// 现有刚体数量。
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.bodies.len()
    }

    /// 世界中没有刚体时为 true。
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }

    /// 按确定槽位顺序排列的刚体。
    #[inline]
    #[must_use]
    pub fn bodies(&self) -> &[PhysicsBody] {
        &self.bodies
    }

    /// 按确定槽位顺序排列的碰撞体。
    #[inline]
    #[must_use]
    pub fn colliders(&self) -> &[Collider] {
        &self.colliders
    }

    /// 上一次完成的步进得到的接触。
    #[inline]
    #[must_use]
    pub fn contacts(&self) -> &[Contact] {
        &self.contacts
    }

    /// 取出并清空上一步的事件账目。
    #[inline]
    pub fn take_events(&mut self) -> Vec<WorldEvent> {
        core::mem::take(&mut self.events)
    }

    /// 结合碰撞体统计的全世界刚体清单，供引擎视图使用。
    #[must_use]
    pub fn body_pair_count(&self) -> usize {
        self.bodies.len() * (self.bodies.len().saturating_sub(1)) / 2
    }

    /// 按上一步的结果判断两个刚体是否接触。
    #[inline]
    #[must_use]
    pub fn are_touching(&self, a: PhysicsBodyId, b: PhysicsBodyId) -> bool {
        self.contacts
            .iter()
            .any(|contact| (contact.a == a && contact.b == b) || (contact.a == b && contact.b == a))
    }

    /// 若两个刚体接触，返回它们之间最深的穿透。
    #[must_use]
    pub fn contact_depth(&self, a: PhysicsBodyId, b: PhysicsBodyId) -> Option<f32> {
        self.contacts
            .iter()
            .filter(|contact| {
                (contact.a == a && contact.b == b) || (contact.a == b && contact.b == a)
            })
            .map(|contact| contact.penetration)
            .fold(None::<f32>, |best, depth| {
                Some(match best {
                    Some(best) if best >= depth => best,
                    _ => depth,
                })
            })
    }

    /// 在 `dt` 秒内执行一次确定性世界步进。
    pub fn step(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.25);
        if dt <= 0.0 || self.bodies.is_empty() {
            self.contacts.clear();
            return;
        }
        let substeps =
            (scenekit_math::float::ceil(dt / MAX_SUBSTEP_DT) as usize).clamp(1, MAX_SUBSTEPS);
        let sub_dt = dt / substeps as f32;

        for _ in 0..substeps {
            self.integrate(sub_dt);
            self.resolve();
        }
        self.poll_sleep();
        self.emit_contact_events();
    }

    /// 供玩法层设置重力的接口。
    #[inline]
    pub fn set_gravity(&mut self, gravity: Vec3) {
        self.gravity = gravity;
    }

    /// 半隐式欧拉的速度与变换积分。
    fn integrate(&mut self, dt: f32) {
        for body in self.bodies.iter_mut() {
            if body.sleep.asleep {
                continue;
            }
            body.integrate_velocity(self.gravity, dt);
            body.transform = body.advance_transform(dt);
        }
    }

    /// 一个子步内的宽相、窄相与接触解算。
    fn resolve(&mut self) {
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for i in 0..self.bodies.len() {
            for j in (i + 1)..self.bodies.len() {
                if self.pair_passable(i, j) {
                    pairs.push((i, j));
                }
            }
        }

        self.contacts.clear();
        for (i, j) in pairs {
            let (a_shape, b_shape) = match (self.shape_of_index(i), self.shape_of_index(j)) {
                (Some(a_shape), Some(b_shape)) => (a_shape, b_shape),
                _ => continue,
            };
            let a_transform = self.bodies[i].transform;
            let b_transform = self.bodies[j].transform;
            let mut contact = Contact {
                a: self.bodies[i].id,
                b: self.bodies[j].id,
                normal: Vec3::ZERO,
                penetration: 0.0,
            };
            if narrow_phase(a_shape, &a_transform, b_shape, &b_transform, &mut contact) {
                self.contacts.push(contact);
            }
        }
        self.apply_contacts();
    }

    /// 判断一对刚体是否通过 AABB 重叠与分组过滤。
    fn pair_passable(&self, i: usize, j: usize) -> bool {
        let (Some(a), Some(b)) = (self.bodies.get(i), self.bodies.get(j)) else {
            return false;
        };
        let (Some(shape_a), Some(shape_b)) = (self.shape_of_index(i), self.shape_of_index(j))
        else {
            return false;
        };
        if !shape_a
            .world_aabb(&a.transform)
            .intersects_aabb(shape_b.world_aabb(&b.transform))
        {
            return false;
        }
        if !self
            .collider_group_of(i)
            .interacts_with(&self.collider_group_of(j))
        {
            return false;
        }
        !(a.sleep.asleep && b.sleep.asleep)
    }

    /// 指定槽位索引的碰撞体形状。
    #[inline]
    #[must_use]
    fn shape_of_index(&self, index: usize) -> Option<ColliderShape> {
        let body = self.bodies.get(index)?;
        self.colliders
            .iter()
            .find(|c| c.body_id == body.id)
            .map(|c| c.shape)
    }

    /// 指定槽位索引的碰撞体分组。
    #[inline]
    #[must_use]
    fn collider_group_of(&self, index: usize) -> ColliderGroup {
        self.bodies
            .get(index)
            .and_then(|body| {
                self.colliders
                    .iter()
                    .find(|c| c.body_id == body.id)
                    .map(|c| c.group)
            })
            .unwrap_or(ColliderGroup::all())
    }

    /// 用冲量加 Baumgarte 推移解算收集到的每个接触。
    fn apply_contacts(&mut self) {
        for contact in self.contacts.clone().iter().copied() {
            self.apply_contact(contact);
        }
    }

    /// 为一个接触施加冲量与位置修正。
    fn apply_contact(&mut self, contact: Contact) {
        let a_index = self.bodies.iter().position(|b| b.id == contact.a);
        let b_index = self.bodies.iter().position(|b| b.id == contact.b);
        let (Some(a_index), Some(b_index)) = (a_index, b_index) else {
            return;
        };

        // 传感器碰撞体只记录命中，从不参与解算。
        let sensor = self
            .colliders
            .iter()
            .any(|c| (c.body_id == contact.a || c.body_id == contact.b) && c.sensor);
        if sensor {
            for collider in &self.colliders {
                if collider.sensor
                    && (collider.body_id == contact.a || collider.body_id == contact.b)
                {
                    let other = if collider.body_id == contact.a {
                        contact.b
                    } else {
                        contact.a
                    };
                    self.events.push(WorldEvent::SensorEntered {
                        sensor: collider.id,
                        other,
                    });
                }
            }
            return;
        }

        let mass_a = effective_mass(&self.bodies[a_index]);
        let mass_b = effective_mass(&self.bodies[b_index]);
        let restitution = contact_restitution(self, a_index, b_index);
        let friction = contact_friction(self, a_index, b_index);
        let normal = contact.normal;

        let rel_velocity =
            self.bodies[b_index].linear_velocity - self.bodies[a_index].linear_velocity;
        let along_normal = rel_velocity.dot(normal);
        let denom = inv_mass(mass_a) + inv_mass(mass_b);
        // 只有足够显著的冲击才打扰休眠；静止时的重力渗漏始终低于阈值，因此
        // 已经沉稳的堆叠能保持休眠。
        let impacts_sleep = -along_normal >= REST_CONTACT_VELOCITY;
        if denom > 1.0e-9 && along_normal < 0.0 {
            let restitution_effective = if -along_normal < REST_CONTACT_VELOCITY {
                0.0
            } else {
                restitution
            };
            let impulse_magnitude = (-(1.0 + restitution_effective) * along_normal) / denom;
            if impulse_magnitude.is_finite() && impulse_magnitude > 0.0 {
                let impulse = normal * impulse_magnitude;
                if mass_a > 0.0 {
                    let body = &mut self.bodies[a_index];
                    body.linear_velocity -= impulse * inv_mass(mass_a);
                    if impacts_sleep {
                        let woke = body.sleep.wake();
                        if woke {
                            self.events.push(WorldEvent::BodyWoke { body: body.id });
                        }
                    }
                }
                if mass_b > 0.0 {
                    let body = &mut self.bodies[b_index];
                    body.linear_velocity += impulse * inv_mass(mass_b);
                    if impacts_sleep {
                        let woke = body.sleep.wake();
                        if woke {
                            self.events.push(WorldEvent::BodyWoke { body: body.id });
                        }
                    }
                }

                // 切平面上的库仑摩擦。
                let post = effective_relative_velocity(
                    &self.bodies[a_index],
                    &self.bodies[b_index],
                    normal,
                );
                let tangent = post * -1.0;
                let tangent_speed = tangent.length();
                if tangent_speed > 1.0e-6 && friction > MIN_FRICTION {
                    let direction = tangent * (1.0 / tangent_speed);
                    let max_friction = impulse_magnitude * friction;
                    let applied = tangent_speed.min(max_friction);
                    let friction_impulse = direction * applied;
                    if mass_a > 0.0 {
                        self.bodies[a_index].linear_velocity -= friction_impulse * inv_mass(mass_a);
                    }
                    if mass_b > 0.0 {
                        self.bodies[b_index].linear_velocity += friction_impulse * inv_mass(mass_b);
                    }
                }
            }
        }

        // Baumgarte 位置修正，按质量加权，每对只推一次。
        let correction_depth = (contact.penetration - CONTACT_SLOP).max(0.0);
        if correction_depth > 0.0 && denom > 1.0e-9 {
            let correction = correction_depth * CONTACT_RESOLVE_PERCENT;
            if mass_a > 0.0 {
                let share = inv_mass(mass_a) / denom;
                let body = &mut self.bodies[a_index];
                body.transform.translation -= normal * (correction * share);
            }
            if mass_b > 0.0 {
                let share = inv_mass(mass_b) / denom;
                let body = &mut self.bodies[b_index];
                body.transform.translation += normal * (correction * share);
            }
        }
    }

    /// 每完成一帧执行一次休眠记账。
    fn poll_sleep(&mut self) {
        for body in self.bodies.iter_mut() {
            if body.kind.is_dynamically_forced()
                && !body.sleep.asleep
                && body.sleep.tally(body.motion_speed())
            {
                body.linear_velocity = Vec3::ZERO;
                self.events.push(WorldEvent::BodySlept { body: body.id });
            }
        }
    }

    /// 对照上一步把接触转换为 Started/Ended 事件。
    fn emit_contact_events(&mut self) {
        let current: Vec<u64> = self
            .contacts
            .iter()
            .map(|c| contact_key(c.a, c.b))
            .collect();
        for &key in &current {
            if !self.prior_contacts.contains(&key) {
                let (a, b) = unpair(key);
                self.events.push(WorldEvent::ContactStarted { a, b });
            }
        }
        for &key in &self.prior_contacts {
            if !current.contains(&key) {
                let (a, b) = unpair(key);
                self.events.push(WorldEvent::ContactEnded { a, b });
            }
        }
        self.prior_contacts = current;
    }

    // ── 空间查询 ──────────────────────────────────────────────

    /// 向所有碰撞体投射射线，返回最先命中的接触。
    #[must_use]
    pub fn cast_ray(&self, ray: Ray3, max_distance: f32) -> Option<SpatialQueryHit> {
        self.cast_ray_excluding(ray, max_distance, PhysicsBodyId::new(u64::MAX))
    }

    /// 与 [`PhysicsWorld::cast_ray`] 相同，但会跳过 `skip` 的全部碰撞体，这样
    /// 控制器就能探测自身胶囊下方的地面而不打中自己的外壳（胶囊内的射线会打中
    /// 出射面，从而破坏地面探测结果）。
    #[must_use]
    pub fn cast_ray_excluding(
        &self,
        ray: Ray3,
        max_distance: f32,
        skip: PhysicsBodyId,
    ) -> Option<SpatialQueryHit> {
        let span = max_distance.max(0.0);
        let mut best: Option<(f32, PhysicsBodyId, ColliderId, Vec3)> = None;
        for collider in &self.colliders {
            if collider.body_id == skip {
                continue;
            }
            let Some(body) = self.body(collider.body_id) else {
                continue;
            };
            let Some((distance, normal)) =
                ray_collider(ray, &collider.shape, &body.transform, span)
            else {
                continue;
            };
            if distance > span {
                continue;
            }
            if best
                .map(|(current, _, _, _)| distance < current)
                .unwrap_or(true)
            {
                best = Some((distance, collider.body_id, collider.id, normal));
            }
        }
        best.map(|(distance, body, collider, normal)| SpatialQueryHit {
            body,
            collider,
            distance,
            normal,
        })
    }

    /// 球体相交测试：返回形状与该球相交的所有刚体。
    #[must_use]
    pub fn overlap_sphere(&self, center: Vec3, radius: f32) -> Vec<PhysicsBodyId> {
        let mut hits = Vec::new();
        for collider in &self.colliders {
            let Some(body) = self.body(collider.body_id) else {
                continue;
            };
            let intersects = match collider.shape {
                ColliderShape::Sphere(shape_radius) => {
                    distance(body.transform.translation, center) <= shape_radius + radius
                }
                ColliderShape::Box(half) => box_overlaps_sphere(
                    body.transform.translation,
                    half.mul_elements(body.transform.scale),
                    center,
                    radius,
                ),
                ColliderShape::Capsule {
                    half_height,
                    radius: cap_radius,
                } => {
                    let closest =
                        closest_point_on_capsule_axis(&body.transform, half_height, center);
                    distance(closest, center) <= cap_radius + radius
                }
                ColliderShape::Plane => {
                    body.transform.translation.y - radius < 0.0
                        && center.y <= body.transform.translation.y + radius
                }
            };
            if intersects && !hits.contains(&collider.body_id) {
                hits.push(collider.body_id);
            }
        }
        hits
    }
}

impl Default for PhysicsWorld {
    #[inline]
    fn default() -> Self {
        Self::earth()
    }
}

// ── 质量与系数协商 ───────────────────────────────────────────────────

/// 求解器计入的刚体质量；静态刚体贡献为零。
#[inline]
#[must_use]
fn effective_mass(body: &PhysicsBody) -> f32 {
    if body.kind.can_be_pushed() {
        body.mass
    } else {
        0.0
    }
}

#[inline]
#[must_use]
fn inv_mass(mass: f32) -> f32 {
    if mass > 1.0e-9 { 1.0 / mass } else { 0.0 }
}

/// 弹性协商：碰撞体的覆盖值优先于刚体系数。
#[must_use]
fn contact_restitution(world: &PhysicsWorld, a_index: usize, b_index: usize) -> f32 {
    let body_a = &world.bodies[a_index];
    let body_b = &world.bodies[b_index];
    let pick = |index: usize| {
        world
            .colliders
            .iter()
            .find(|c| c.body_id == world.bodies[index].id)
            .map(|c| c.restitution)
            .unwrap_or(-1.0)
    };
    let mut resolved = body_a.restitution.max(body_b.restitution);
    let a_override = pick(a_index);
    let b_override = pick(b_index);
    if a_override >= 0.0 {
        resolved = resolved.max(a_override);
    }
    if b_override >= 0.0 {
        resolved = resolved.max(b_override);
    }
    resolved.clamp(0.0, 1.0)
}

/// 摩擦协商；取 `max` 能在混合覆盖值下保持墙面足够粗糙。
#[must_use]
fn contact_friction(world: &PhysicsWorld, a_index: usize, b_index: usize) -> f32 {
    let body_a = &world.bodies[a_index];
    let body_b = &world.bodies[b_index];
    let pick = |index: usize| {
        world
            .colliders
            .iter()
            .find(|c| c.body_id == world.bodies[index].id)
            .map(|c| c.friction)
            .unwrap_or(-1.0)
    };
    let mut resolved = body_a.friction.max(body_b.friction);
    let a_override = pick(a_index);
    let b_override = pick(b_index);
    if a_override >= 0.0 {
        resolved = resolved.max(a_override);
    }
    if b_override >= 0.0 {
        resolved = resolved.max(b_override);
    }
    resolved.max(MIN_FRICTION)
}

/// 冲量之后沿 `normal` 的相对速度，供摩擦计算使用。
#[inline]
#[must_use]
fn effective_relative_velocity(a: &PhysicsBody, b: &PhysicsBody, normal: Vec3) -> Vec3 {
    let full = b.linear_velocity - a.linear_velocity;
    let along = full.dot(normal);
    full - normal * along
}

/// 确定的接触配对键（id 较小者在前）。
#[inline]
#[must_use]
fn contact_key(a: PhysicsBodyId, b: PhysicsBodyId) -> u64 {
    let (a, b) = if a.get() <= b.get() {
        (a.get(), b.get())
    } else {
        (b.get(), a.get())
    };
    (a << 32) | b
}

/// 把配对键还原成两个 id。
#[inline]
#[must_use]
fn unpair(key: u64) -> (PhysicsBodyId, PhysicsBodyId) {
    (
        PhysicsBodyId::new(key >> 32),
        PhysicsBodyId::new(key & 0xFFFF_FFFF),
    )
}

/// 判断配对键是否涉及刚体 `id`。
#[inline]
#[must_use]
fn touches(key: u64, id: PhysicsBodyId) -> bool {
    let (a, b) = unpair(key);
    a == id || b == id
}

// ── 几何辅助函数 ─────────────────────────────────────────────────

/// 两点之间的欧氏距离。
#[inline]
#[must_use]
fn distance(a: Vec3, b: Vec3) -> f32 {
    sqrt((b - a).length_squared())
}

/// 归一化为单位向量；退化输入返回 +Y（世界以地面为先）。
#[inline]
#[must_use]
fn normalize_or_unit(vector: Vec3) -> Vec3 {
    let scale = vector.length_squared();
    if scale <= 1.0e-12 {
        Vec3::Y
    } else {
        vector * (1.0 / sqrt(scale))
    }
}

/// 取坐标符号：负为 `-1`，正为 `+1`，零为 `0`。
#[inline]
#[must_use]
fn signed(value: f32) -> f32 {
    if value < 0.0 {
        -1.0
    } else if value > 0.0 {
        1.0
    } else {
        0.0
    }
}

/// 胶囊轴在世界空间中的两个端点。
#[must_use]
fn capsule_axis(transform: &Transform, half_height: f32) -> (Vec3, Vec3) {
    let axis = transform.rotation * Vec3::Y;
    let offset = axis * half_height;
    (
        transform.translation - offset,
        transform.translation + offset,
    )
}

/// 胶囊轴线段上距 `point` 最近的点。
#[must_use]
fn closest_point_on_capsule_axis(transform: &Transform, half_height: f32, point: Vec3) -> Vec3 {
    let (a, b) = capsule_axis(transform, half_height);
    closest_point_on_segment(a, b, point)
}

/// Ericson 的线段最近点算法。
#[must_use]
fn closest_point_on_segment(a: Vec3, b: Vec3, point: Vec3) -> Vec3 {
    let ab = b - a;
    let length_sq = ab.length_squared();
    if length_sq <= 1.0e-12 {
        return a;
    }
    let t = ((point - a).dot(ab) / length_sq).clamp(0.0, 1.0);
    a + ab * t
}

/// Ericson 的线段-线段最近点对算法。
#[must_use]
fn closest_segment_segment(a1: Vec3, b1: Vec3, a2: Vec3, b2: Vec3) -> (Vec3, Vec3) {
    let d1 = b1 - a1;
    let d2 = b2 - a2;
    let r = a1 - a2;
    let a = d1.length_squared();
    let e = d2.length_squared();
    let f = d2.dot(r);
    if a <= 1.0e-12 && e <= 1.0e-12 {
        return (a1, a2);
    }
    if a <= 1.0e-12 {
        let s = (f / e).clamp(0.0, 1.0);
        return (a1, a2 + d2 * s);
    }
    let c = d1.dot(r);
    if e <= 1.0e-12 {
        let t = (-c / a).clamp(0.0, 1.0);
        return (a1 + d1 * t, a2);
    }
    let b = d1.dot(d2);
    let denom = a * e - b * b;
    let mut s = if denom.abs() > 1.0e-12 {
        ((b * f - c * e) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let t = (b * s + f) / e;
    let t_clamped;
    if t < 0.0 {
        s = (-c / a).clamp(0.0, 1.0);
        t_clamped = 0.0;
    } else if t > 1.0 {
        s = ((b - c) / a).clamp(0.0, 1.0);
        t_clamped = 1.0;
    } else {
        t_clamped = t;
    }
    (a1 + d1 * s, a2 + d2 * t_clamped)
}

/// 供查询使用的盒-球相交：扩展平板测试。
#[inline]
#[must_use]
fn box_overlaps_sphere(center: Vec3, half: Vec3, point: Vec3, radius: f32) -> bool {
    let delta = point - center;
    let abs = Vec3::new(delta.x.abs(), delta.y.abs(), delta.z.abs());
    abs.x <= half.x + radius && abs.y <= half.y + radius && abs.z <= half.z + radius
}

// ── 窄相 ─────────────────────────────────────────────────────

/// 窄相派发；法线总是由 `a` 指向 `b`。
fn narrow_phase(
    a_shape: ColliderShape,
    a_transform: &Transform,
    b_shape: ColliderShape,
    b_transform: &Transform,
    contact: &mut Contact,
) -> bool {
    match (a_shape, b_shape) {
        (ColliderShape::Sphere(ra), ColliderShape::Sphere(rb)) => sphere_sphere(
            a_transform.translation,
            ra,
            b_transform.translation,
            rb,
            contact,
        ),
        (ColliderShape::Sphere(r), ColliderShape::Box(half)) => sphere_box(
            a_transform.translation,
            r,
            b_transform.translation,
            half,
            Sign::Flipped,
            contact,
        ),
        (ColliderShape::Box(half), ColliderShape::Sphere(r)) => sphere_box(
            b_transform.translation,
            r,
            a_transform.translation,
            half,
            Sign::Direct,
            contact,
        ),
        (
            ColliderShape::Sphere(r),
            ColliderShape::Capsule {
                half_height,
                radius,
            },
        ) => sphere_capsule(
            a_transform.translation,
            r,
            b_transform,
            half_height,
            radius,
            Sign::Direct,
            contact,
        ),
        (
            ColliderShape::Capsule {
                half_height,
                radius,
            },
            ColliderShape::Sphere(r),
        ) => sphere_capsule(
            b_transform.translation,
            r,
            a_transform,
            half_height,
            radius,
            Sign::Flipped,
            contact,
        ),
        (
            ColliderShape::Capsule {
                half_height: ah,
                radius: ar,
            },
            ColliderShape::Capsule {
                half_height: bh,
                radius: br,
            },
        ) => capsule_capsule(a_transform, ah, ar, b_transform, bh, br, contact),
        (ColliderShape::Box(ha), ColliderShape::Box(hb)) => {
            box_box(a_transform, ha, b_transform, hb, contact)
        }
        (
            ColliderShape::Capsule {
                half_height: ah,
                radius: ar,
            },
            ColliderShape::Box(hb),
        ) => capsule_box(a_transform, ah, ar, b_transform, hb, Sign::Flipped, contact),
        (
            ColliderShape::Box(ha),
            ColliderShape::Capsule {
                half_height: bh,
                radius: br,
            },
        ) => capsule_box(b_transform, bh, br, a_transform, ha, Sign::Direct, contact),
        (ColliderShape::Plane, _) => shape_vs_plane(
            b_shape,
            b_transform,
            plane_ground(a_transform),
            Sign::Direct,
            contact,
        ),
        (_, ColliderShape::Plane) => shape_vs_plane(
            a_shape,
            a_transform,
            plane_ground(b_transform),
            Sign::Flipped,
            contact,
        ),
    }
}

/// 用于翻转派发的法线朝向控制。
#[derive(Clone, Copy, PartialEq)]
enum Sign {
    Direct,
    Flipped,
}

impl Sign {
    #[inline]
    fn apply(self, normal: Vec3) -> Vec3 {
        match self {
            Self::Direct => normal,
            Self::Flipped => normal * -1.0,
        }
    }

    #[inline]
    const fn is_flipped(self) -> bool {
        matches!(self, Self::Flipped)
    }
}

/// 平面的地面高度；平面沿用所属刚体的 `Y`。
#[inline]
#[must_use]
const fn plane_ground(transform: &Transform) -> f32 {
    transform.translation.y
}

/// 两个球的近距离相交；法线由前者指向后者。
fn sphere_sphere(
    center_a: Vec3,
    radius_a: f32,
    center_b: Vec3,
    radius_b: f32,
    contact: &mut Contact,
) -> bool {
    let delta = center_b - center_a;
    let distance_sq = delta.length_squared();
    let sum = radius_a + radius_b;
    if distance_sq >= sum * sum {
        return false;
    }
    let distance = sqrt(distance_sq);
    if distance <= 1.0e-6 {
        contact.normal = Vec3::Y;
        contact.penetration = sum;
    } else {
        contact.normal = delta * (1.0 / distance);
        contact.penetration = sum - distance;
    }
    true
}

/// 球与世界对齐盒子的相交，在盒子自身坐标系中计算。
fn sphere_box(
    center: Vec3,
    radius: f32,
    box_center: Vec3,
    half: Vec3,
    sign: Sign,
    contact: &mut Contact,
) -> bool {
    let relative = center - box_center;
    // 半长是公开变体的输入；负值会让 clamp 的 min > max 触发断言。
    let half = Vec3::new(half.x.abs(), half.y.abs(), half.z.abs());
    let clamped = Vec3::new(
        relative.x.clamp(-half.x, half.x),
        relative.y.clamp(-half.y, half.y),
        relative.z.clamp(-half.z, half.z),
    );
    let to_center = relative - clamped;
    let distance_sq = to_center.length_squared();
    if distance_sq > radius * radius {
        return false;
    }
    if distance_sq > 1.0e-12 {
        let punch = sqrt(distance_sq);
        contact.normal = sign.apply(to_center * (1.0 / punch));
        contact.penetration = radius - punch;
    } else {
        // 球心位于盒内：沿最小穿透轴退出。
        let dx = half.x - relative.x.abs();
        let dy = half.y - relative.y.abs();
        let dz = half.z - relative.z.abs();
        let mut depth = dx;
        let mut axis = 0u8;
        if dy < depth {
            depth = dy;
            axis = 1;
        }
        if dz < depth {
            depth = dz;
            axis = 2;
        }
        let normal = match axis {
            0 => Vec3::X * signed(relative.x),
            1 => Vec3::Y * signed(relative.y),
            _ => Vec3::Z * signed(relative.z),
        };
        contact.normal = sign.apply(normal);
        contact.penetration = depth + radius;
    }
    true
}

/// 球对胶囊：化为球与轴线段上的球-球测试。
fn sphere_capsule(
    sphere_center: Vec3,
    radius: f32,
    capsule_transform: &Transform,
    half_height: f32,
    capsule_radius: f32,
    sign: Sign,
    contact: &mut Contact,
) -> bool {
    let mut probe = Contact {
        a: contact.a,
        b: contact.b,
        normal: Vec3::ZERO,
        penetration: 0.0,
    };
    let closest = closest_point_on_capsule_axis(capsule_transform, half_height, sphere_center);
    if !sphere_sphere(sphere_center, radius, closest, capsule_radius, &mut probe) {
        return false;
    }
    if sign.is_flipped() {
        // 首轮翻转了法线：需要重新定向 `a` 侧的法线。
        contact.normal = probe.normal * -1.0;
        contact.penetration = probe.penetration;
    } else {
        contact.normal = probe.normal;
        contact.penetration = probe.penetration;
    }
    true
}

/// 胶囊对胶囊：借助线段-线段最近点对。
fn capsule_capsule(
    a_transform: &Transform,
    a_half: f32,
    a_radius: f32,
    b_transform: &Transform,
    b_half: f32,
    b_radius: f32,
    contact: &mut Contact,
) -> bool {
    let (a1, b1) = capsule_axis(a_transform, a_half);
    let (a2, b2) = capsule_axis(b_transform, b_half);
    let (closest_a, closest_b) = closest_segment_segment(a1, b1, a2, b2);
    sphere_sphere(closest_a, a_radius, closest_b, b_radius, contact)
}

/// 世界对齐的盒子对：沿最小穿透轴分离。
fn box_box(
    a_transform: &Transform,
    half_a: Vec3,
    b_transform: &Transform,
    half_b: Vec3,
    contact: &mut Contact,
) -> bool {
    let delta = b_transform.translation - a_transform.translation;
    let dx = half_a.x + half_b.x - delta.x.abs();
    let dy = half_a.y + half_b.y - delta.y.abs();
    let dz = half_a.z + half_b.z - delta.z.abs();
    if dx <= 0.0 || dy <= 0.0 || dz <= 0.0 {
        return false;
    }
    if dx <= dy && dx <= dz {
        contact.normal = Vec3::X * signed(delta.x);
        contact.penetration = dx;
    } else if dy <= dz {
        contact.normal = Vec3::Y * signed(delta.y);
        contact.penetration = dy;
    } else {
        contact.normal = Vec3::Z * signed(delta.z);
        contact.penetration = dz;
    }
    true
}

/// 胶囊对世界对齐盒子：先探测轴线，再做球-盒测试。
fn capsule_box(
    capsule_transform: &Transform,
    half_height: f32,
    radius: f32,
    box_transform: &Transform,
    half_box: Vec3,
    sign: Sign,
    contact: &mut Contact,
) -> bool {
    let probe =
        closest_point_on_capsule_axis(capsule_transform, half_height, box_transform.translation);
    let mut unit = Contact {
        a: contact.a,
        b: contact.b,
        normal: Vec3::ZERO,
        penetration: 0.0,
    };
    if !sphere_box(
        probe,
        radius,
        box_transform.translation,
        half_box,
        Sign::Direct,
        &mut unit,
    ) {
        return false;
    }
    let raw = if sign.is_flipped() {
        unit.normal * -1.0
    } else {
        unit.normal
    };
    contact.normal = raw;
    contact.penetration = unit.penetration;
    true
}

/// 任意形状对无限平面，采用 `+Y` 约定。
fn shape_vs_plane(
    shape: ColliderShape,
    transform: &Transform,
    plane_y: f32,
    sign: Sign,
    contact: &mut Contact,
) -> bool {
    let (penetration, normal) = match shape {
        ColliderShape::Sphere(radius) => {
            let bottom = transform.translation.y - radius;
            if bottom >= plane_y {
                return false;
            }
            (plane_y - bottom, Vec3::Y)
        }
        ColliderShape::Box(half) => {
            let reach = half.y * transform.scale.y;
            let bottom = transform.translation.y - reach;
            if bottom >= plane_y {
                return false;
            }
            (plane_y - bottom, Vec3::Y)
        }
        ColliderShape::Capsule {
            half_height,
            radius,
        } => {
            let (a, b) = capsule_axis(transform, half_height);
            let lowest = a.y.min(b.y) - radius;
            if lowest >= plane_y {
                return false;
            }
            (plane_y - lowest, Vec3::Y)
        }
        ColliderShape::Plane => return false,
    };
    contact.normal = sign.apply(normal);
    contact.penetration = penetration;
    true
}

// ── 射线查询 ──────────────────────────────────────────────────────

/// 射线对单个碰撞体，考虑其世界变换。
#[must_use]
fn ray_collider(
    ray: Ray3,
    shape: &ColliderShape,
    transform: &Transform,
    span: f32,
) -> Option<(f32, Vec3)> {
    match shape {
        ColliderShape::Sphere(radius) => {
            ray_sphere(ray, transform.translation, *radius, span).map(|distance| {
                let point = ray.origin + ray.direction * distance;
                let delta = point - transform.translation;
                let normal = normalize_or_unit(delta);
                (distance, normal)
            })
        }
        ColliderShape::Box(half) => ray_box(ray, transform.translation, *half, span),
        ColliderShape::Capsule {
            half_height,
            radius,
        } => {
            let (a, b) = capsule_axis(transform, *half_height);
            ray_capsule(ray, a, b, *radius, span)
        }
        ColliderShape::Plane => {
            let ground = transform.translation.y;
            if ray.direction.y.abs() <= 1.0e-8 {
                return None;
            }
            let rising = ray.direction.y > 0.0;
            if (ray.origin.y >= ground && rising) || (ray.origin.y <= ground && !rising) {
                return None;
            }
            let hit = (ground - ray.origin.y) / ray.direction.y;
            if hit >= 0.0 && hit <= span {
                Some((hit, Vec3::Y))
            } else {
                None
            }
        }
    }
}

/// 射线与球：返回跨度内最近的根。
#[must_use]
fn ray_sphere(ray: Ray3, center: Vec3, radius: f32, span: f32) -> Option<f32> {
    let offset = ray.origin - center;
    let b = offset.dot(ray.direction);
    let c = offset.length_squared() - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let root = sqrt(disc);
    let mut t = -b - root;
    if t < 0.0 {
        t = -b + root;
    }
    if t >= 0.0 && t <= span { Some(t) } else { None }
}

/// 射线与胶囊：先测两个端帽球，再测柱体平板。
#[must_use]
fn ray_capsule(ray: Ray3, a: Vec3, b: Vec3, radius: f32, span: f32) -> Option<(f32, Vec3)> {
    let cap_hit = |endpoint: Vec3| -> Option<(f32, Vec3)> {
        ray_sphere(ray, endpoint, radius, span).map(|distance| {
            let point = ray.origin + ray.direction * distance;
            let delta = point - endpoint;
            (distance, normalize_or_unit(delta))
        })
    };
    let first = cap_hit(a);
    let second = cap_hit(b);
    match (first, second) {
        (Some(hit), None) => Some(hit),
        (None, Some(hit)) => Some(hit),
        (Some(left), Some(right)) => Some(if left.0 <= right.0 { left } else { right }),
        (None, None) => {
            let axis = b - a;
            let height = axis.length();
            if height <= 1.0e-8 {
                return None;
            }
            let unit = axis * (1.0 / height);
            let dn = ray.direction.dot(unit);
            if dn.abs() <= 1.0e-8 {
                return None;
            }
            let on = (ray.origin - a).dot(unit);
            let mut t0 = -on / dn;
            let mut t1 = (height - on) / dn;
            if t0 > t1 {
                core::mem::swap(&mut t0, &mut t1);
            }
            let t = t0.max(0.0);
            if t0 <= span && t1 >= 0.0 && t <= t1 {
                let point = ray.origin + ray.direction * t;
                Some((
                    t,
                    normalize_or_unit(point - closest_point_on_segment(a, b, point)),
                ))
            } else {
                None
            }
        }
    }
}

/// 射线与 AABB 的平板测试，并给出面法线。
#[must_use]
fn ray_box(ray: Ray3, center: Vec3, half: Vec3, span: f32) -> Option<(f32, Vec3)> {
    let min = center - half;
    let max = center + half;
    let mut t_min = 0.0f32;
    let mut t_max = span;
    let mut normal_axis = 0u8;
    let mut normal_sign = 1.0f32;
    for axis in 0..3u8 {
        let o = axis_value(ray.origin, axis);
        let d = axis_value(ray.direction, axis);
        let lo = axis_value(min, axis);
        let hi = axis_value(max, axis);
        if d.abs() <= 1.0e-9 {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let mut t0 = (lo - o) / d;
        let mut t1 = (hi - o) / d;
        if t0 > t1 {
            core::mem::swap(&mut t0, &mut t1);
        }
        if t0 > t_min {
            t_min = t0;
            normal_axis = axis;
            normal_sign = if d > 0.0 { -1.0 } else { 1.0 };
        }
        if t1 < t_max {
            t_max = t1;
        }
        if t_min > t_max {
            return None;
        }
    }
    if t_min < 0.0 || t_min > span {
        return None;
    }
    let normal = match normal_axis {
        0 => Vec3::X * normal_sign,
        1 => Vec3::Y * normal_sign,
        _ => Vec3::Z * normal_sign,
    };
    Some((t_min, normal))
}

#[inline]
#[must_use]
fn axis_value(vector: Vec3, axis: u8) -> f32 {
    match axis {
        0 => vector.x,
        1 => vector.y,
        _ => vector.z,
    }
}

#[cfg(test)]
mod tests {
    use super::{Contact, PhysicsWorld, Sign, sphere_box};
    use crate::bodies::PhysicsBody;
    use scenekit_math::{Transform, Vec3};

    #[test]
    fn negative_box_half_extents_do_not_panic() {
        // ColliderShape::Box 是公开变体，负半长会直接进 clamp(-half, half)。
        let mut world = PhysicsWorld::earth();
        let id = world.add_body(PhysicsBody::new(Transform::IDENTITY));
        let mut contact = Contact {
            a: id,
            b: id,
            normal: Vec3::ZERO,
            penetration: 0.0,
        };
        let hit = sphere_box(
            Vec3::ZERO,
            1.0,
            Vec3::ZERO,
            Vec3::new(-1.0, 1.0, 1.0),
            Sign::Direct,
            &mut contact,
        );
        assert!(hit, "a sphere inside the mirrored box still collides");
        assert!(contact.penetration.is_finite());
    }
}
