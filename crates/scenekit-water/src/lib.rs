#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 的 CPU 端水面系统。
//!
//! 本 crate 是 `v1.8.0` 的水面层：Gerstner 波场、可变形表面几何、
//! Schlick 菲涅耳反射率、波峰泡沫遮罩、水下视图色调，以及平面反射
//! 辅助工具。它**不含任何 GPU 代码** —— 渲染器的 `environment` 特性
//! 将波/色调状态打包进其 `water_surface` WGSL 管线，并采样已注册的
//! 反射/折射渲染目标。
//!
//! # 快速开始
//!
//! ```rust
//! use scenekit_water::{ReflectionSetup, WaveField, WaterSurface, mirror_transform, reflected_camera};
//! use scenekit_camera::PerspectiveCamera;
//! use scenekit_math::Vec3;
//!
//! let surface = WaterSurface::new(WaveField::ocean_shore())
//!     .with_config(scenekit_water::WaterConfig::new(64.0, 64.0, 32, 0.0));
//!
//! // CPU 高度预览（可复用于物理/碰撞）：
//! let crest = surface.height_at(2.0, -3.0, 0.75);
//! assert!(crest.is_finite());
//!
//! // 反射通道装配（渲染器特性采样这些目标）：
//! let setup = ReflectionSetup::minimal(11);
//! let mirror = mirror_transform(surface.config.plane_height);
//! let camera = PerspectiveCamera::new(60.0, 16.0 / 9.0, 0.1, 400.0)
//!     .position(Vec3::new(0.0, 8.0, 14.0))
//!     .target(Vec3::new(0.0, 2.0, 0.0));
//! let mirrored = reflected_camera(&camera, surface.config.plane_height);
//! assert!((mirrored.position.y + camera.position.y).abs() < 1.0e-5);
//! ```
//!
//! # 特性标志
//!
//! | 特性 | 作用 |
//! |---------|--------|
//! | `std`（默认） | 启用全工作区共享的 std 分配器路径 |
//! | `serde` | 序列化波场、泡沫、水下视图与水面 |
//!
//! # 渲染器集成
//!
//! `register_water_surface`（渲染器 `environment` 特性）消费一个
//! [`WaterSurface`]：波参数、色调/菲涅耳/泡沫状态，以及可选的
//! 反射/折射目标对。参见 docs/api/scenekit-water.md。

extern crate alloc;

pub mod foam;
pub mod fresnel;
pub mod reflection;
pub mod surface;
pub mod underwater;
pub mod waves;

pub use foam::FoamParams;
pub use fresnel::FresnelParams;
pub use reflection::{ReflectionSetup, mirror_transform, reflected_camera};
pub use surface::{WaterConfig, WaterSurface};
pub use underwater::UnderwaterView;
pub use waves::{GerstnerWave, MAX_WAVES, WaveField, WaveSample};

#[cfg(test)]
mod tests {
    use super::*;
    use scenekit_math::Vec2;

    #[test]
    fn crate_surface_routes_from_waves_to_foam() {
        let surface = WaterSurface::new(WaveField::ocean_shore());
        let sample = surface.waves.evaluate(Vec2::new(1.0, 2.0), 0.4);
        let coverage = surface.foam.mask(sample.crest);
        assert!((0.0..=1.0).contains(&coverage));
        assert_eq!(MAX_WAVES, 4);
    }
}
