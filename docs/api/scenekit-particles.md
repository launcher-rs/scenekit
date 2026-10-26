# `scenekit-particles`

## 角色

可选的确定性粒子系统：发射器配置、带种子的 CPU 模拟、生命周期修改器模块、翻页图集批次，以及 GPU 广告牌/计算的集成点。在 scenekit v1.7.0 中添加。

## 依赖权重

轻量 `no_std` crate（按需添加 `std` 和/或 `serde` 功能）；仅依赖 `scenekit-math`、`scenekit-core` 和 `scenekit-material`。它不是默认的外观 crate；通过 `particles` 功能启用它。

## 安装

```toml
[dependencies]
scenekit = { version = "0.2", features = ["particles"] }
# 或者专注的 crate：
scenekit-particles = "0.2"
```

## 关键公共 API

- 系统：`ParticleSystem::new(emitter, capacity, seed)`、`update(dt) -> &ParticleRenderBatch`、`spawn_burst(count)`、`set_flipbook(Some(FlipbookConfig))`、`particles()`（用于 GPU 播种的池快照），以及 `alive`/`total_spawned` 计数器。
- 发射器：`ParticleEmitter` 构建器（`with_rate`、`with_lifetime`、`with_size`、`with_speed`、`at`、`toward`、`with_shape`、`with_modifier`）和 `EmissionShape`（`Point`、`Sphere`、`Cone`、`Box`）。
- 修改器：位于 `ParticleModifier` trait 之后的 `Gravity`、`Drag`、`ColorOverLifetime`、`SizeOverLifetime`、`SpinOverLife`、`ConfineBox`。
- 曲线：`ColorCurve`/`ColorKey` 与 `ScalarCurve`/`ScalarKey`——由多个修改器复用的确定性关键值衰减。
- 批次：`Particle`、`ParticleRenderBatch` 和 `ParticleRenderItem`（`position`、`size`、`color`、翻页 `uv_rect`、`rotation`）。
- 翻页图集：`FlipbookConfig`（帧率/循环）与 `scenekit-texture::FlipbookGrid` 的帧数学保持一致；`PARTICLE_POOL_LIMIT`（262,144）是池的硬性上限。
- 渲染器表面（渲染器上的 `particles` 功能）：`register_particles`、`update_particles`、`register_particle_compute`、`simulate_particles_compute`、`read_particle_pool`、`read_particle_ring`，以及 `unregister_particles`。

## 常见用法

```rust
use scenekit_particles::{
    ColorCurve, ColorOverLifetime, Drag, EmissionShape, Gravity, ParticleEmitter,
    ParticleSystem, SizeOverLifetime,
};
use scenekit_math::Vec3;

let emitter = ParticleEmitter::new()
    .with_rate(240.0)
    .with_lifetime(0.9, 1.6)
    .at(Vec3::new(0.0, 0.0, 0.0))
    .toward(Vec3::new(0.0, 1.0, 0.0))
    .with_shape(EmissionShape::Cone { radius: 0.15, height: 0.35 })
    .with_modifier(Gravity::new(Vec3::new(0.0, -12.0, 0.0)))
    .with_modifier(Drag::new(0.15))
    .with_modifier(ColorOverLifetime::new(ColorCurve::from_to(
        [1.0, 0.85, 0.35, 1.0],
        [0.9, 0.15, 0.0, 0.0],
    )))
    .with_modifier(SizeOverLifetime::from_to(1.15, 0.05));

let mut system = ParticleSystem::new(emitter, 1_024, 2021018);
for _ in 0..60 {
    let batch = system.update(1.0 / 60.0);
}
assert!(system.total_spawned() >= 240);
```

使用外观时，同样的表面可通过 `scenekit::ParticleEmitter` 等获得（参见 [ARCHITECTURE.md](../../ARCHITECTURE.md) 中精选的外观再导出列表）。渲染器绘制需要堆栈上开启 `particles` 功能：`Renderer::register_particles` 加上 `Renderer::update_particles` 绘制朝向相机的广告牌，而 `Renderer::register_particle_compute` 借助 `ParticleComputeParams` 把模拟搬到 GPU 上。

## 确定性

模拟由种子驱动。相同的发射器配置、容量、种子和步数，在每台主机以及每次重置上都会产生完全相同的粒子池；这正是 `tests/particles_batches.rs` 要从头重跑各个场景以校验记账的原因。

## GPU 计算注意事项

`register_particle_compute` 会把每个槽位 64 字节的存储池推送到 GPU；`simulate_particles_compute` 运行一次积分通道（来自 `ParticleComputeParams` 的重力、阻力、尺寸/颜色淡出），外加一次确定性的、单次调用的环形窗口重生通道——不使用 GPU 原子操作。通过 `update_particles` 进行的 CPU 更新总会把该槽位切回绘制路径。回读（`read_particle_pool`、`read_particle_ring`）会在设备上阻塞，因此它们是测试/编辑器钩子，而不是帧循环里的用法。

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate；构建应用程序时使用 `scenekit` 外观。配套类型通过各自的 glob 落地：来自 `scenekit-material` 的 `ParticleMaterial`/`ShaderKind::Particles`、来自 `scenekit-texture` 的 `FlipbookGrid`、来自 `scenekit-mesh` 的 `quad_geometry`，以及来自 `scenekit-scene` 的 `NodeKind::Particles`。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
