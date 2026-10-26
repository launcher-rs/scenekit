//! 解析碰撞体与分组过滤。

use scenekit_math::{Aabb, Transform, Vec3};

/// 可用的碰撞体形状。
///
/// 盒子只支持轴对齐：对齐盒子能被精确且确定地求解，而旋转 OBB 的 SAT 会让
/// scenekit 面向的场景（成排物体、地面、触发区）求解成本与不确定度成倍增加。
/// 需要旋转体积时请改用胶囊与球。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ColliderShape {
    /// 带半径的解析球。
    Sphere(f32),
    /// 轴对齐盒子，以各轴的半长给出。
    Box(Vec3),
    /// 沿局部 `Y` 轴的胶囊：线段半高度加半径。
    Capsule {
        /// 两个端帽中心之间距离的一半。
        half_height: f32,
        /// 绕轴的半径。
        radius: f32,
    },
    /// 平面（局部 `Y = 0` 处的无限地面）。
    Plane,
}

impl ColliderShape {
    /// 单位球碰撞体。
    #[inline]
    #[must_use]
    pub const fn sphere(radius: f32) -> Self {
        Self::Sphere(radius.max(0.001))
    }

    /// 由半长构造盒子碰撞体。
    #[inline]
    #[must_use]
    pub const fn boxy(half_x: f32, half_y: f32, half_z: f32) -> Self {
        Self::Box(Vec3::new(
            half_x.abs().max(0.001),
            half_y.abs().max(0.001),
            half_z.abs().max(0.001),
        ))
    }

    /// 竖直方向的胶囊碰撞体。
    #[inline]
    #[must_use]
    pub const fn capsule(radius: f32, half_height: f32) -> Self {
        Self::Capsule {
            half_height: half_height.max(0.0),
            radius: radius.max(0.001),
        }
    }

    /// 打包形状标记，便于轻量地内嵌进 `PhysicsBody`。
    #[inline]
    #[must_use]
    pub const fn as_packed_key(&self) -> u64 {
        match self {
            Self::Sphere(_) => 1,
            Self::Box(_) => 2,
            Self::Capsule { .. } => 3,
            Self::Plane => 4,
        }
    }

    /// 形状在局部空间的 AABB 包围盒。
    #[must_use]
    pub fn local_aabb(&self) -> Aabb {
        match self {
            Self::Sphere(radius) => Aabb::new(
                Vec3::new(-*radius, -*radius, -*radius),
                Vec3::new(*radius, *radius, *radius),
            ),
            Self::Box(half) => Aabb::new(-*half, *half),
            Self::Capsule {
                half_height,
                radius,
            } => Aabb::new(
                Vec3::new(-*radius, -(*half_height + *radius), -*radius),
                Vec3::new(*radius, *half_height + *radius, *radius),
            ),
            Self::Plane => Aabb::new(
                Vec3::new(-1.0e5, -0.01, -1.0e5),
                Vec3::new(1.0e5, 0.01, 1.0e5),
            ),
        }
    }

    /// `transform` 下的世界空间 AABB（计入逐轴缩放）。
    #[must_use]
    pub fn world_aabb(&self, transform: &Transform) -> Aabb {
        let local = self.local_aabb();
        let half = local.half_extents().mul_elements(transform.scale);
        let center = transform.translation;
        Aabb::new(center - half, center + half)
    }

    /// 形状的最大半径，供宽相的包围球使用。
    #[must_use]
    pub const fn bounding_radius(&self) -> f32 {
        match self {
            Self::Sphere(radius) => *radius,
            Self::Box(half) => half.x.max(half.y).max(half.z),
            Self::Capsule {
                half_height,
                radius,
            } => half_height.abs() + *radius,
            Self::Plane => 1.0e5,
        }
    }
}

/// 碰撞分组过滤；掩码相互命中的刚体可自由碰撞。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColliderGroup {
    /// 该碰撞体所属分组的位掩码。
    pub membership: u32,
    /// 该碰撞体需要扫描的分组的位掩码。
    pub filter: u32,
}

impl ColliderGroup {
    /// 全部成员、全部过滤：默认的沙盒行为。
    #[inline]
    #[must_use]
    pub const fn all() -> Self {
        Self {
            membership: u32::MAX,
            filter: u32::MAX,
        }
    }

    /// 返回设置了新成员掩码的分组。
    #[inline]
    #[must_use]
    pub const fn with_membership(mut self, membership: u32) -> Self {
        self.membership = membership;
        self
    }

    /// 返回设置了新过滤掩码的分组。
    #[inline]
    #[must_use]
    pub const fn with_filter(mut self, filter: u32) -> Self {
        self.filter = filter;
        self
    }

    /// 依据彼此的过滤掩码判断 `self` 与 `other` 是否应当相互作用。
    #[inline]
    #[must_use]
    pub const fn interacts_with(&self, other: &Self) -> bool {
        let a = (self.membership & other.filter) != 0;
        let b = (other.membership & self.filter) != 0;
        a && b
    }
}

/// 碰撞体把形状与面向求解器的表面参数耦合在一起。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Collider {
    /// 不透明的碰撞体标识。
    pub id: scenekit_core::ColliderId,
    /// 碰撞体跟随其变换的所属刚体。
    pub body_id: scenekit_core::PhysicsBodyId,
    /// 几何形状。
    pub shape: ColliderShape,
    /// 用于宽相候选的分组过滤。
    pub group: ColliderGroup,
    /// 传感器碰撞体只上报命中，从不参与解算。
    pub sensor: bool,
    /// 逐碰撞体的弹性覆盖值；`< 0` 表示沿用刚体的值。
    pub restitution: f32,
    /// 逐碰撞体的摩擦覆盖值；`< 0` 表示沿用刚体的值。
    pub friction: f32,
}

impl Collider {
    /// 为 `body_id` 创建使用默认表面的碰撞体。
    #[must_use]
    pub fn new(body_id: scenekit_core::PhysicsBodyId, shape: ColliderShape) -> Self {
        Self {
            id: scenekit_core::ColliderId::new(1),
            body_id,
            shape,
            group: ColliderGroup::all(),
            sensor: false,
            restitution: -1.0,
            friction: -1.0,
        }
    }

    /// 返回设置了新 id 的碰撞体。
    #[inline]
    #[must_use]
    pub const fn with_id(mut self, id: scenekit_core::ColliderId) -> Self {
        self.id = id;
        self
    }

    /// 返回按 `group` 掩码受限的碰撞体。
    #[inline]
    #[must_use]
    pub const fn with_group(mut self, group: ColliderGroup) -> Self {
        self.group = group;
        self
    }

    /// 返回标记为触发体积的碰撞体。
    #[inline]
    #[must_use]
    pub const fn as_sensor(mut self) -> Self {
        self.sensor = true;
        self
    }

    /// 求解器与对方碰撞时应使用的表面弹性。
    #[inline]
    #[must_use]
    pub const fn resolved_restitution(&self, body: &crate::bodies::PhysicsBody) -> f32 {
        if self.restitution < 0.0 {
            body.restitution
        } else {
            self.restitution
        }
    }

    /// 求解器在这两个刚体之间应使用的表面摩擦。
    #[inline]
    #[must_use]
    pub const fn resolved_friction(&self, body: &crate::bodies::PhysicsBody) -> f32 {
        if self.friction < 0.0 {
            body.friction
        } else {
            self.friction
        }
    }
}
