//! 太阳位置辅助工具：将高度角/方位角表示打包进 [`SunLight`]，
//! 以及 scenekit-sky 暴露的场景光照面。

use scenekit_light::{DirectionalLight, SunLight, sun_direction};
use scenekit_math::Vec3;

/// 太阳高度角/方位角对（弧度）。
///
/// 角度辅助工具让工具链操作更顺手；弧度驱动数学计算与 GPU uniform。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SunPosition {
    /// 高于地平线的高度角（弧度）。
    pub elevation: f32,
    /// 绕 `+Y` 的方位角（弧度）。
    pub azimuth: f32,
}

impl SunPosition {
    /// 创建基于弧度的位置。
    #[inline]
    pub const fn radians(elevation: f32, azimuth: f32) -> Self {
        Self { elevation, azimuth }
    }

    /// 创建基于角度的位置；角度会转换为弧度。
    #[must_use]
    pub fn degrees(elevation_deg: f32, azimuth_deg: f32) -> Self {
        Self {
            elevation: elevation_deg.to_radians(),
            azimuth: azimuth_deg.to_radians(),
        }
    }

    /// 从太阳朝向天空照射的单位方向向量。
    #[must_use]
    #[inline]
    pub fn direction(&self) -> Vec3 {
        sun_direction(self.elevation, self.azimuth)
    }

    /// 组合的“太阳与天空”描述符：一个 [`SunLight`] 加上用于注册的
    /// 无 panic [`DirectionalLight`] 转换。
    #[must_use]
    pub fn sun_light(&self, intensity: f32) -> SunLight {
        SunLight::from_direction(self.direction(), intensity)
    }

    /// 直接转换为已注册的方向光。
    #[must_use]
    pub fn directional_light(&self, intensity: f32) -> DirectionalLight {
        self.sun_light(intensity).to_directional_light()
    }
}

#[cfg(test)]
mod tests {
    use super::SunPosition;

    #[test]
    fn degree_and_radian_positions_agree() {
        let deg = SunPosition::degrees(30.0, 60.0);
        let rad = SunPosition::radians(core::f32::consts::FRAC_PI_6, core::f32::consts::FRAC_PI_3);
        // 高度角 30 度精确映射到 FRAC_PI_6；方位角 60 度到 FRAC_PI_3 ——
        // 两者都是精确的浮点二进制，因此紧比较。
        assert!((deg.direction().y - rad.direction().y).abs() < 1.0e-6);
        assert!((deg.direction().x - rad.direction().x).abs() < 1.0e-6);
    }

    #[test]
    fn sun_position_builds_light_state() {
        let position = SunPosition::radians(0.75, 1.2);
        let sun = position.sun_light(2.4);
        assert!((sun.direction.length() - 1.0).abs() < 1.0e-5);
        assert!((sun.intensity - 2.4).abs() < 1.0e-6);
        let directional = position.directional_light(2.4);
        assert!((directional.intensity - 2.4).abs() < 1.0e-6);
        assert_eq!(directional.color, sun.color);
    }
}
