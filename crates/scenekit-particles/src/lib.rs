#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 的 CPU 端粒子系统。
//!
//! 本 crate 是 `v1.7.0` 的粒子层：发射器、关键帧曲线、无状态修改器模块、
//! 确定性 CPU 模拟器、翻页图集支持，以及渲染器每帧上传的可复用渲染批次。
//! 它**不含任何 GPU 代码** —— 绘制是 `scenekit-renderer` 在其 `particles`
//! feature 背后的职责（默认按批次上传、可选的计算模拟，以及有文档说明的
//! WebGL/CPU 回退路径）。
//!
//! # 快速开始
//!
//! ```rust
//! use scenekit_particles::{
//!     Drag, FlipbookConfig, Gravity, ParticleEmitter, ParticleSystem, SizeOverLifetime,
//! };
//! use scenekit_math::Vec3;
//!
//! let emitter = ParticleEmitter::new()
//!     .with_rate(240.0)
//!     .with_lifetime(0.4, 1.2)
//!     .with_modifier(Gravity::new(Vec3::new(0.0, -9.8, 0.0)))
//!     .with_modifier(Drag::new(1.5))
//!     .with_modifier(SizeOverLifetime::from_to(1.0, 0.0));
//!
//! let mut system = ParticleSystem::new(emitter, 4096, 42);
//! system.set_flipbook(Some(FlipbookConfig::full(4, 4, 24.0)));
//!
//! // Per tick: simulate and take the reusable render batch.
//! let batch = system.update(1.0 / 60.0);
//! assert!(!batch.is_empty());
//! ```
//!
//! # 特性开关
//!
//! | Feature | Effect |
//! |---------|--------|
//! | `std` (default) | 启用全工作区共享的 std 分配器路径 |
//! | `serde` | 序列化发射器描述与批次数据 |
//!
//! # 渲染器集成
//!
//! CPU 模拟器产出由世界空间四边形组成的 [`ParticleRenderBatch`]。
//! `scenekit-renderer`（在 `particles` feature 背后）按 id 注册系统，
//! 每个系统一次调用即可批量实例化公告板绘制，并且 —— 在支持计算的
//! 设备上 —— 能通过 GPU 的 `ParticleSimMode::GpuCompute` 路径运行同一发射器。
//! 完整指南见 docs/api/scenekit-particles.md。

extern crate alloc;

pub mod curve;
pub mod emitter;
pub mod flipbook;
pub mod modules;
pub mod particle;
pub mod rng;
pub mod system;

pub use curve::{ColorCurve, ColorKey, ScalarCurve, ScalarKey};
pub use emitter::{EmissionShape, ParticleEmitter};
pub use flipbook::FlipbookConfig;
pub use modules::{
    ColorOverLifetime, ConfineBox, Drag, Gravity, ParticleModifier, SizeOverLifetime, SpinOverLife,
};
pub use particle::Particle;
pub use rng::DeterministicRng;
pub use system::{PARTICLE_POOL_LIMIT, ParticleRenderBatch, ParticleRenderItem, ParticleSystem};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_surface_example_matches_the_simulation() {
        let emitter = ParticleEmitter::new()
            .with_rate(240.0)
            .with_lifetime(0.4, 1.2)
            .with_modifier(ConfineBox::elastic(scenekit_math::Vec3::ONE));
        let mut system = ParticleSystem::new(emitter, 4096, 42);
        let batch = system.update(1.0 / 60.0);
        assert!(!batch.is_empty());
        assert_eq!(system.capacity(), 4096);
    }
}
