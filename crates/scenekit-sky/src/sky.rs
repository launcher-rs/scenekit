//! 程序化天空求值（Rayleigh / Mie 解析近似）。
//!
//! 该 CPU 模型是为 scenekit 示例与背景通道调校的紧凑解析近似：它确定、
//! 廉价（每样本数次三角/指数调用），并与渲染器 `environment` 特性使用的
//! 打包 WGSL 天空着色器状态匹配。

use scenekit_math::Vec3;
use scenekit_math::float::sqrt;

/// CPU 求值与 GPU 着色器共享的程序化天空参数。
///
/// `turbidity` 缩放雾霾厚度；`rayleigh` 缩放空气散射亮度；`mie` 缩放光晕
/// 幅度；`mie_g`（通常为 `0.6..=0.99`）收紧前向光泽。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SkyModel {
    /// 雾霾厚度因子，通常为 `2..=12`。
    pub turbidity: f32,
    /// 空气分子亮度因子 `0..=3`。
    pub rayleigh: f32,
    /// Mie 散射幅度 `0..=1`。
    pub mie: f32,
    /// Mie 前向散射不对称性 `0..=1`。
    pub mie_g: f32,
}

impl SkyModel {
    /// 宜人的白天默认值（晴朗天空，轻微雾霾）。
    #[inline]
    pub const fn clear_day() -> Self {
        Self {
            turbidity: 4.0,
            rayleigh: 1.6,
            mie: 0.35,
            mie_g: 0.88,
        }
    }

    /// 多尘、低对比度的雾霾预设。
    #[inline]
    pub const fn overcast_haze() -> Self {
        Self {
            turbidity: 11.0,
            rayleigh: 0.7,
            mie: 0.75,
            mie_g: 0.72,
        }
    }

    /// 返回带有指定雾霾因子的此模型。
    #[inline]
    pub const fn with_turbidity(mut self, turbidity: f32) -> Self {
        self.turbidity = turbidity;
        self
    }

    /// 返回带有指定 Rayleigh 因子的此模型。
    #[inline]
    pub const fn with_rayleigh(mut self, rayleigh: f32) -> Self {
        self.rayleigh = rayleigh;
        self
    }

    /// 返回带有 Mie 因子对 `(mie, mie_g)` 的此模型。
    #[inline]
    pub const fn with_mie(mut self, mie: f32, mie_g: f32) -> Self {
        self.mie = mie;
        self.mie_g = mie_g;
        self
    }

    /// 针对单位视图方向求值天空辐射亮度（线性 RGB 尺度），
    /// 太阳位于 `sun_direction`（同样为单位长度）。
    ///
    /// 该模型组合三部分：按视图俯仰缩放的 Rayleigh 天顶/地平线渐变、
    /// 由雾霾驱动而在地平线附近变暖的雾霾项，以及太阳周围的 Mie 光晕。
    /// 地平线以下的视图方向会被钳制，因此天空本身从不颠倒 ——
    /// 地面处理属于 [`crate::skybox::GroundedSkybox`]。
    #[must_use]
    pub fn rgb_at(&self, view: Vec3, sun_direction: Vec3) -> [f32; 3] {
        let zenith_view = view.y.clamp(0.0, 1.0);
        let sun_elevation = sun_direction.y.clamp(-1.0, 1.0);
        let day_factor = (1.0 + sun_elevation) * 0.5;

        // Rayleigh：空气散射朝地平线方向读起来更亮。
        let falloff = sqrt(1.0 - zenith_view * zenith_view);
        let rayleigh = self.rayleigh.max(0.0);
        let air_brightness = (0.55 + 0.35 * rayleigh.min(3.0) / 3.0).max(0.2);
        let mut color = [
            (0.24 + 0.50 * falloff) * air_brightness,
            (0.32 + 0.58 * falloff) * air_brightness,
            (0.55 + 0.44 * falloff) * air_brightness,
        ];

        // 雾霾：在地平线附近变暖并降低饱和度。
        let haze = (self.turbidity.max(0.0) * 0.05) * (1.0 - zenith_view) * (1.0 - zenith_view);
        color[0] *= 1.0 + haze * 1.2;
        color[2] *= 1.0 - haze * 0.55;

        // Mie 光晕：围绕太阳方向收紧的明亮辉光。
        let cos_view_sun = view.dot(sun_direction).clamp(0.0, 1.0);
        let g = self.mie_g.clamp(0.0, 0.999);
        let g_squared = g * g;
        let cos_view_sun_term = 1.0 + g_squared - 2.0 * g * cos_view_sun;
        let htype = (1.0 + 2.0 * g_squared) * (1.0 - g_squared)
            / (4.0 * core::f32::consts::PI * sqrt(cos_view_sun_term));
        let halo = (2.0
            * core::f32::consts::PI
            * self.mie.max(0.0)
            * htype.clamp(0.0, 16.0)
            * (1.0 - g * g)
            * (1.0 + g * g - g * cos_view_sun))
            * day_factor;
        color[0] += halo * 0.55;
        color[1] += halo * 0.85;
        color[2] += halo;

        // 亮度缩放：明亮白昼、昏暗黎明、阴暗阴天。
        for item in &mut color {
            *item *= 0.35 + 0.85 * day_factor;
        }
        color
    }
}

#[cfg(test)]
mod tests {
    use scenekit_math::Vec3;

    use super::SkyModel;

    #[test]
    fn zenith_reads_blue_horisont_reads_hazy() {
        let model = SkyModel::clear_day();
        let sun = Vec3::new(0.0, 0.94, 0.34).normalize();
        let zenith = model.rgb_at(Vec3::Y, sun);
        let horizon = model.rgb_at(Vec3::new(1.0, 0.0, 0.0), sun);
        assert!(zenith[2] > zenith[0] * 1.2, "zenith stays blue");
        assert!(horizon[0] > zenith[0], "horizon warms the reds");
        for value in zenith.iter().chain(horizon.iter()) {
            assert!(value.is_finite() && *value >= 0.0);
        }
    }

    #[test]
    fn viewing_the_sun_is_brighter_than_away() {
        let model = SkyModel::clear_day();
        let sun = Vec3::new(0.0, 0.55, 0.835).normalize();
        let toward_sun = model.rgb_at(sun, sun);
        let away = model.rgb_at(Vec3::new(0.0, 0.5, -1.0).normalize(), sun);
        let toward: f32 = toward_sun.iter().sum();
        let distance: f32 = away.iter().sum();
        assert!(toward > distance, "Mie halo must lift the glow");
    }

    #[test]
    fn presets_differ_in_turbidity_and_mie() {
        let clear = SkyModel::clear_day();
        let haste = SkyModel::overcast_haze();
        assert!(haste.turbidity > clear.turbidity);
        assert!(haste.mie > clear.mie);
        let tuned = clear
            .with_turbidity(7.0)
            .with_rayleigh(2.0)
            .with_mie(0.5, 0.9);
        assert_eq!(tuned.turbidity, 7.0);
    }
}
