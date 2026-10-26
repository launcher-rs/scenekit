# `scenekit-physics`

## 角色

刚体模拟的确定性 CPU 权威来源：一个 scenekit 原生的基于罚函数的求解器（不依赖外部引擎）、碰撞体分组与传感器、空间查询、休眠，以及运动学角色控制器（v1.9.0）。

## 依赖权重

基于 `scenekit-core`、`scenekit-math` 和 `scenekit-mesh` 的轻量 `no_std`。

## 安装

```toml
[dependencies]
scenekit-physics = "0.2"
```

## 关键公共 API

`PhysicsWorld`、`PhysicsBody`、`RigidBodyKind`、`Collider`、`ColliderShape`、`ColliderGroup`、`Contact`、`ContactEvent`、`WorldEvent`、`SpatialQueryHit`、`CharacterState`、`CharacterInput`、`CharacterStepResult`、`GroundContact`、`PhysicsTransformSync`、`SyncQueue`、`SyncEntry`、`debug_wireframe`、`debug_wireframe_world`、`wireframe_box`、`wireframe_capsule`、`wireframe_sphere`、`WireframeSeg`、`GRAVITY_DEFAULT`、`MAX_SUBSTEPS`、`MAX_SUBSTEP_DT`、`CONTACT_SLOP`、`CONTACT_RESOLVE_PERCENT`、`REST_CONTACT_VELOCITY`、`SLEEP_FRAME_THRESHOLD`、`SLEEP_MOTION_THRESHOLD`、`PHYSICS_GROUND_REATTACH_SPEED`、`PHYSICS_DEFAULT_STEP_OFFSET`、`PHYSICS_MAX_CLIMBABLE_SLOPE`

## 常见用法

```rust
use scenekit_math::{Transform, Vec3};
use scenekit_physics::{ColliderShape, PhysicsBody, PhysicsWorld, RigidBodyKind};

let mut world = PhysicsWorld::earth();
let _floor = world.add_solid(
    PhysicsBody::new(Transform::IDENTITY).with_kind(RigidBodyKind::Static),
    ColliderShape::boxy(8.0, 0.5, 8.0),
);
let overlapping = world.overlap_sphere(Vec3::new(0.0, 2.0, 0.0), 0.5);
let _ = overlapping;
```

## 注意事项

v1.9.0 添加此 crate。盒体始终保持与世界坐标轴对齐，从而让解析式窄相阶段的分支保持稀少；接触在求解恢复系数与库仑摩擦时，附加一个 Baumgarte 位置推挤（`CONTACT_RESOLVE_PERCENT` 0.2 的增益，作用于 5 毫米的 `CONTACT_SLOP`）。子步最多按 `MAX_SUBSTEPS` 重新对齐时长超过 `≤ MAX_SUBSTEP_DT` 的帧，休眠基于帧数阈值并带有唤醒事件，并且 `Contact.a` 始终是 id 较小的刚体，法线方向由 a 指向 b。`scenekit-helpers` 的 `physics` 功能会消费 `debug_wireframe` 来完成碰撞体线框通道。

## 相关文档

- [Crate 依赖关系图](../reference/crate-dependency-map.md)
