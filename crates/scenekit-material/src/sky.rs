//! 天空背景材质描述符（scenekit v1.8.0）。
//!
//! [`SkyMaterial`] 打包了渲染器 `sky_dome` WGSL 管线所消费的渐变加太阳状态：
//! 程序化大气求值（`FEATURE_ATMOSPHERE`）或带地面的渐变回退，并带有可选的
//! 太阳耀斑圆盘。太阳光数据源自 `scenekit-light::SunLight` /
//! `scenekit_sky::SunPosition`；该材质保持不含光照，只承载视觉部分。

use scenekit_core::Color;
use scenekit_math::Vec3;

use crate::traits::double_sided_bit;
use crate::{FEATURE_ATMOSPHERE, Material, PipelineAlphaMode, PipelineKey, ShaderKind};

/// 天空背景材质。
///
/// 渐变的端点在 `y == 0` 处取 `horizon_color`；其上方天空向 `top_color` 插值，
/// 下方则向 `ground_color` 插值（源自 `scenekit_sky::GroundedSkybox` 的
/// 带地天空盒约定）。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SkyMaterial {
    /// 天顶颜色。
    pub top_color: Color,
    /// 地平线颜色。
    pub horizon_color: Color,
    /// 地平线以下的地面颜色。
    pub ground_color: Color,
    /// 单位太阳方向；驱动耀斑圆盘的位置。
    pub sun_direction: Vec3,
    /// 太阳耀斑色调。
    pub sun_color: Color,
    /// 耀斑光晕强度 `0..=1`（`0` 禁用太阳圆盘路径）。
    pub glare_strength: f32,
    /// 带地淡出开始的归一化 `y`（通常为负）。
    pub fade_start: f32,
    /// 带地淡出的宽度（归一化单位）。
    pub fade_range: f32,
    /// 是否运行程序化大气路径（而非平面渐变）。
    pub atmosphere: bool,
    /// 穹顶是否渲染背面（天空球通常从内部观看）。
    pub double_sided: bool,
}

impl SkyMaterial {
    /// 一个宜人的默认天空，大气路径开启。
    #[inline]
    #[must_use]
    pub fn clear_day() -> Self {
        Self {
            top_color: Color::rgb(0.10, 0.30, 0.78),
            horizon_color: Color::rgb(0.78, 0.70, 0.55),
            ground_color: Color::rgb(0.15, 0.14, 0.13),
            sun_direction: Vec3::new(0.35, 0.62, 0.71),
            sun_color: Color::rgb(1.0, 0.92, 0.72),
            glare_strength: 0.55,
            fade_start: -0.02,
            fade_range: 0.12,
            atmosphere: true,
            double_sided: true,
        }
    }

    /// 返回带渐变端点 `(top, horizon, ground)` 的天空。
    #[inline]
    #[must_use]
    pub const fn with_gradient(
        mut self,
        top_color: Color,
        horizon_color: Color,
        ground_color: Color,
    ) -> Self {
        self.top_color = top_color;
        self.horizon_color = horizon_color;
        self.ground_color = ground_color;
        self
    }

    /// 返回带太阳耀斑参数 `(direction, color,
    /// strength)` 的天空。
    #[inline]
    #[must_use]
    pub const fn with_sun(
        mut self,
        sun_direction: Vec3,
        sun_color: Color,
        glare_strength: f32,
    ) -> Self {
        self.sun_direction = sun_direction;
        self.sun_color = sun_color;
        self.glare_strength = glare_strength.clamp(0.0, 1.0);
        self
    }

    /// 返回带自定义带地淡出带的天空。
    #[inline]
    #[must_use]
    pub const fn with_fade(mut self, fade_start: f32, fade_range: f32) -> Self {
        self.fade_start = fade_start;
        self.fade_range = fade_range;
        self
    }

    /// 返回切换程序化大气路径的天空。
    #[inline]
    #[must_use]
    pub const fn with_atmosphere(mut self, atmosphere: bool) -> Self {
        self.atmosphere = atmosphere;
        self
    }

    /// 返回显式设置背面剔除的天空。
    #[inline]
    #[must_use]
    pub const fn with_double_sided(mut self, double_sided: bool) -> Self {
        self.double_sided = double_sided;
        self
    }
}

impl Material for SkyMaterial {
    fn pipeline_key(&self) -> PipelineKey {
        let mut bits = double_sided_bit(self.double_sided);
        if self.atmosphere {
            bits |= FEATURE_ATMOSPHERE;
        }
        PipelineKey::new(ShaderKind::Sky, PipelineAlphaMode::Opaque, bits)
    }

    #[inline]
    fn is_transparent(&self) -> bool {
        false
    }

    #[inline]
    fn double_sided(&self) -> bool {
        self.double_sided
    }

    #[inline]
    fn alpha_cutoff(&self) -> Option<f32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::SkyMaterial;
    use crate::{FEATURE_ATMOSPHERE, Material, ShaderKind};
    use scenekit_core::Color;
    use scenekit_math::Vec3;

    #[test]
    fn sky_pipeline_routes_atmosphere_and_gradient() {
        let sky = SkyMaterial::clear_day();
        assert_eq!(sky.pipeline_key().shader, ShaderKind::Sky);
        assert!(sky.pipeline_key().has_feature(FEATURE_ATMOSPHERE));
        assert!(!sky.is_transparent());
        assert!(sky.double_sided());
        assert_eq!(sky.alpha_cutoff(), None);

        let flat = sky.with_atmosphere(false);
        assert!(!flat.pipeline_key().has_feature(FEATURE_ATMOSPHERE));

        let tuned = sky.with_gradient(
            Color::BLACK,
            Color::rgb(0.6, 0.6, 0.6),
            Color::rgb(0.1, 0.1, 0.1),
        );
        assert_eq!(tuned.top_color, Color::BLACK);
        let clamped = sky.with_sun(Vec3::new(0.0, 1.0, 0.0), Color::WHITE, 9.0);
        assert_eq!(clamped.glare_strength, 1.0);
        let faded = sky.with_fade(-0.3, 0.4);
        assert_eq!((faded.fade_start, faded.fade_range), (-0.3, 0.4));
    }
}
