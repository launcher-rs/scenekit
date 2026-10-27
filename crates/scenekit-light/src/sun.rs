//! 面向天空与环境系统的太阳-方向光桥接
//! （scenekit v1.8.0 "Terrain, Sky, And Water"）。
//!
//! [`SunLight`] 将一个仰角转化为场景光照所期望的颜色/强度渐变：接近零的
//! 仰角向红色转暖，正午阳光向悦目的白色转冷。`scenekit-sky` 为其程序化太阳
//! 辅助函数封装了此逻辑，调用者也可直接将其应用到
//! [`DirectionalLight`]。

use scenekit_core::Color;
use scenekit_math::Vec3;
use scenekit_math::float::{asin, cos, sin, sqrt};

use crate::directional::DirectionalLight;

/// 用于低仰角的暖色光谱渐变。
const SUNRISE: Color = Color {
    r: 1.0,
    g: 0.42,
    b: 0.15,
    a: 1.0,
};

/// 由天空仰角导出的方向光太阳表示。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SunLight {
    /// 光线照射的方向（归一化，指向地面）。
    pub direction: Vec3,
    /// 物理太阳圆盘的角半径（弧度，地球尺度约为 `0.00935`）。
    pub angular_radius: f32,
    /// 线性光辐射颜色。
    pub color: Color,
    /// 标量强度乘数。
    pub intensity: f32,
}

impl SunLight {
    /// 由**指向太阳**的单位方向与强度构建一个太阳。
    ///
    /// `sunward` 会被归一化；零方向视为太阳位于天顶。仰角为正时 `sunward.y`
    /// 为正，因此 [`SunLight::direction`] 存为其反向——场景光照与着色器一致
    /// 要求的行进方向（指向地面）。
    #[inline]
    #[must_use]
    pub fn from_direction(sunward: Vec3, intensity: f32) -> Self {
        let sunward = sunward.normalize();
        let sunward = if sunward.length_squared() < 1.0e-12 {
            Vec3::new(0.0, 1.0, 0.0)
        } else {
            sunward
        };
        Self {
            color: sun_color_from_elevation(asin(sunward.y.clamp(-1.0, 1.0))),
            direction: sunward * -1.0,
            intensity: intensity.max(0.0),
            angular_radius: 0.009_35,
        }
    }

    /// 由地平线以下(-)的仰角和方位角构建一个太阳。
    #[inline]
    #[must_use]
    pub fn from_elevation(elevation_rad: f32, azimuth_rad: f32, intensity: f32) -> Self {
        Self::from_direction(sun_direction(elevation_rad, azimuth_rad), intensity)
    }

    /// 返回带物理角半径的此太阳。
    #[inline]
    #[must_use]
    pub const fn with_angular_radius(mut self, angular_radius: f32) -> Self {
        self.angular_radius = angular_radius.max(1.0e-5);
        self
    }

    /// 返回带显式光照颜色的此太阳。
    #[inline]
    #[must_use]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 返回带强度的此太阳。
    #[inline]
    #[must_use]
    pub const fn with_intensity(mut self, intensity: f32) -> Self {
        self.intensity = intensity.max(0.0);
        self
    }

    /// 转换为方向光，供已注册的渲染器光照使用。
    #[must_use]
    pub fn to_directional_light(&self) -> DirectionalLight {
        DirectionalLight::new(self.direction, self.color, self.intensity)
    }
}

/// 计算位于 `(elevation, azimuth)`（弧度）的太阳单位方向。仰角在 XZ
/// 地平线之上测量；方位角顺时针旋转（从 +Y 俯视）。
#[must_use]
#[inline]
pub fn sun_direction(elevation_rad: f32, azimuth_rad: f32) -> Vec3 {
    let elevation_sin = sin(elevation_rad);
    let horizontal = 1.0 - elevation_sin * elevation_sin;
    let horizontal = sqrt(horizontal.max(0.0));
    Vec3::new(
        horizontal * cos(azimuth_rad),
        elevation_sin,
        horizontal * sin(azimuth_rad),
    )
}

/// 太阳仰角（`弧度`）对应的光谱渐变。
///
/// 地平线以下渐变饱和为日出的红色；正上方则收敛到用于正午场景的接近白色
/// 的高太阳颜色。
#[must_use]
pub fn sun_color_from_elevation(elevation_rad: f32) -> Color {
    // Negative elevations clamp so below-horizon suns stay sunrise.
    let t = (elevation_rad / (core::f32::consts::FRAC_PI_2)).clamp(-0.08, 1.0);
    let warm = (t / 0.28).clamp(0.0, 1.0);
    let noon = Color::rgb(1.0, 0.97, 0.90);
    if warm <= 0.0 {
        SUNRISE
    } else {
        SUNRISE.lerp(noon, warm)
    }
}

#[cfg(test)]
mod tests {
    use super::{SunLight, sun_color_from_elevation, sun_direction};
    use scenekit_math::Vec3;

    #[test]
    fn directions_track_elevation_and_azimuth() {
        let up = sun_direction(core::f32::consts::FRAC_PI_2, 0.0);
        assert!((up.y - 1.0).abs() < 1.0e-5);
        let east = sun_direction(0.0, 0.0);
        assert!((east.x - 1.0).abs() < 1.0e-5);
        let south = sun_direction(0.0, core::f32::consts::FRAC_PI_2);
        assert!((south.z - 1.0).abs() < 1.0e-5);
        assert!((sun_direction(0.25, 0.7).length() - 1.0).abs() < 1.0e-5);
    }

    #[test]
    fn sun_colors_warm_at_low_elevations() {
        let noon = sun_color_from_elevation(core::f32::consts::FRAC_PI_2);
        let dawn = sun_color_from_elevation(0.02);
        // Reds saturate at 1.0 for both; green/blue prove the warm ramp.
        assert!(noon.g > dawn.g + 0.4 && noon.b > dawn.b + 0.5);
        assert!(dawn.r >= 0.99, "low sun keeps full red");
        let below = sun_color_from_elevation(-1.0);
        assert_eq!(below.g, 0.42, "below-horizon suns clamp to sunrise");
    }

    #[test]
    fn sun_light_maps_into_directional_lights() {
        let sun = SunLight::from_elevation(0.9, 1.4, 3.0).with_angular_radius(0.02);
        assert!(sun.intensity > 0.0);
        let directional = sun.to_directional_light();
        assert!((directional.direction.length() - 1.0).abs() < 1.0e-5);
        assert!((directional.intensity - 3.0).abs() < 1.0e-5);
        assert_eq!(directional.color, sun.color);

        let zero = SunLight::from_direction(Vec3::ZERO, 1.0);
        assert!((zero.direction.y + 1.0).abs() < 1.0e-5);
    }

    #[test]
    fn high_suns_light_from_above_and_are_not_sunrise_red() {
        // 仰角 0.9 rad 的太阳必须把光从上方打下来（direction.y < 0），且颜色
        // 已离开日出的暖色端——两条约定都曾在此错位：字段语义与入参语义相反，
        // 而仰角又被喂成了带反号的 sin 分量。
        let sun = SunLight::from_elevation(0.9, 1.4, 3.0);
        assert!(sun.direction.y < 0.0, "正午太阳必须向下照射");
        assert!(
            sun.color.g > 0.8 && sun.color.b > 0.6,
            "高仰角不应停在日出红：{:?}",
            sun.color
        );

        // 地平线以下保持日出红，且不越过地平线变成向上照。
        let dusk = SunLight::from_elevation(-0.2, 0.0, 1.0);
        assert!(dusk.direction.y > 0.0);
        assert!(
            dusk.color.g < 0.5 && dusk.color.b < 0.2,
            "地平线以下的太阳应停在日出红：{:?}",
            dusk.color
        );
    }
}
