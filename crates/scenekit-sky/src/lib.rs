#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 的程序化天空 CPU 侧系统。
//!
//! 本 crate 是 `v1.8.0` 天空层：程序化 Rayleigh/Mie 天空模型、
//! 由 `scenekit-light` 的 [`scenekit_light::SunLight`] 支撑的太阳/高度角光照
//! 辅助工具、环境贴图烘焙以及接地的天空盒渐变。求算是
//! **无需 GPU** 的 —— 渲染器的 `environment` 特性将
//! [`SkyModel`]/[`GroundedSkybox`] 状态打包进其 WGSL 天空管线。
//!
//! # 快速上手
//!
//! ```rust
//! use scenekit_sky::{SkyModel, SunPosition, bake_ambient, bake_equirectangular};
//! use scenekit_math::Vec3;
//!
//! let model = SkyModel::clear_day();
//! let sun = SunPosition::degrees(32.0, 46.0);
//!
//! // 直接求值天穹：
//! let glow = model.rgb_at(Vec3::Y, sun.direction());
//! assert!(glow[2] > glow[0]);
//!
//! // 烘焙用于场景光照 + IBL 预览：
//! let samples = bake_equirectangular(&model, &sun, 8, 8);
//! let ambient = bake_ambient(&samples, 8, 8);
//! assert!(ambient.sky.iter().sum::<f32>() > 0.0);
//! ```
//!
//! # 特性标志
//!
//! | 特性 | 作用 |
//! |---------|--------|
//! | `std`（默认） | 启用全工作区共享的 std 分配器路径 |
//! | `serde` | 序列化天空/太阳/接地天空盒描述符 |
//!
//! # 渲染器与光照集成
//!
//! [`SunPosition::directional_light`] 将单一太阳高度角转换为可注册的
//! [`scenekit_light::DirectionalLight`]；`bake_light_probe` 生成
//! `scenekit_light::LightProbe`；渲染器的 `environment` 特性通过其 `sky_dome`
//! WGSL 管线采样相同参数。参见 docs/api/scenekit-sky.md。

extern crate alloc;

pub mod bake;
pub mod sky;
pub mod skybox;
pub mod sun;

pub use bake::{SkyAmbient, bake_ambient, bake_equirectangular, bake_light_probe};
pub use sky::SkyModel;
pub use skybox::GroundedSkybox;
pub use sun::SunPosition;

#[cfg(test)]
mod tests {
    use super::*;
    use scenekit_math::Vec3;

    #[test]
    fn crate_surface_routes_from_model_to_light() {
        let model = SkyModel::clear_day();
        let sun = SunPosition::degrees(40.0, 20.0);
        let radiance = model.rgb_at(Vec3::Y, sun.direction());
        assert!(radiance.iter().all(|item| item.is_finite() && *item > 0.0));

        let sun_light = sun.sun_light(4.0);
        assert!(sun_light.intensity > 0.0);
        let directional = sun.directional_light(4.0);
        assert!((directional.direction.length() - 1.0).abs() < 1.0e-5);
    }
}
