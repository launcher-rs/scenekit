//! scenekit 的 CPU 侧物理桥接层。
//!
//! 本 crate 是 `v1.9.0` 的物理层：刚体状态机、解析碰撞体（球、轴对齐盒、
//! 胶囊）、带弹性、摩擦与休眠的确定性惩罚求解世界步进、运动学角色控制器、
//! 逐帧变换同步记账，以及供调试绘制的碰撞体线框几何。这里恰好**没有 GPU
//! 代码** —— 碰撞信息通过 `body_transform` 流入场景节点，调试管线则交给
//! `scenekit_helpers`。
//!
//! # 快速开始
//!
//! ```rust
//! use scenekit_math::{Quat, Vec3};
//! use scenekit_physics::{
//!     ColliderShape, PhysicsBody, PhysicsWorld, RigidBodyKind, Transform,
//! };
//!
//! let mut world = PhysicsWorld::new(Vec3::new(0.0, -9.81, 0.0));
//! let ground = world.add_solid(
//!     PhysicsBody::new(Transform::IDENTITY).with_kind(RigidBodyKind::Static),
//!     ColliderShape::boxy(20.0, 0.5, 20.0),
//! );
//! let ball = world.add_solid(
//!     PhysicsBody::new(Transform::new(
//!         Vec3::new(0.0, 3.0, 0.0),
//!         Quat::IDENTITY,
//!         Vec3::ONE,
//!     ))
//!     .with_kind(RigidBodyKind::Dynamic)
//!     .with_mass(1.0),
//!     ColliderShape::sphere(0.5),
//! );
//! for _ in 0..240 {
//!     world.step(1.0 / 60.0); // 确定性：同样的输入，同样的世界
//! }
//! let settled = world.body(ball).expect("ball body");
//! assert!(settled.transform.translation.y > 0.5, "the ball rests above");
//! assert!(world.are_touching(ball, ground), "contacts keep the body up");
//! ```
//!
//! # 内部约定
//!
//! * 求解器是确定性的：同样的帧序列总是产生同样的接触、速度与变换。
//! * 盒子只支持轴对齐（旋转交给球与胶囊）；窄相把这一限制写进文档，
//!   而不是做近似处理。
//! * 休眠中的刚体跳过积分；唤醒会经由冲量传播，因此录制里的步进保持可逆。

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

mod bodies;
mod character;
mod colliders;
mod debug;
mod sync;
mod world;

pub use bodies::{
    GRAVITY_DEFAULT, MAX_LINEAR_VELOCITY, MAX_SUBSTEPS, MIN_BODY_MASS, PhysicsBody, RigidBodyKind,
    SLEEP_FRAME_THRESHOLD, SLEEP_MOTION_THRESHOLD, SleepState,
};
pub use character::{
    CharacterInput, CharacterState, CharacterStepResult, GroundContact,
    PHYSICS_DEFAULT_STEP_OFFSET, PHYSICS_GROUND_REATTACH_SPEED, PHYSICS_MAX_CLIMBABLE_SLOPE,
};
pub use colliders::{Collider, ColliderGroup, ColliderShape};
pub use debug::{
    WIREFRAME_SEGMENTS, WireframeSeg, debug_wireframe, debug_wireframe_world, wireframe_box,
    wireframe_capsule, wireframe_sphere,
};
pub use sync::{PhysicsTransformSync, SyncEntry, SyncQueue};
pub use world::{
    CONTACT_RESOLVE_PERCENT, CONTACT_SLOP, Contact, ContactEvent, MAX_SUBSTEP_DT, MIN_FRICTION,
    PhysicsWorld, REST_CONTACT_VELOCITY, SpatialQueryHit, WORLD_MAX_BODIES, WorldEvent,
};

/// 供物理工具报告的 crate 版本。
pub const PHYSICS_VERSION: &str = "1.10.0";

/// 重新导出数学变换，便于引擎适配器只依赖一处调用。
pub use scenekit_math::Transform;
