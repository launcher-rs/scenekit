//! 运行时依据真实光照估算出的环境光。

use scenekit_math::Vec3;

/// 运行时光照估算的精细程度。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrLightEstimationMode {
    /// 未运行任何估算。
    #[default]
    Off,
    /// 仅发布单个环境光强度/颜色标量。
    AmbientOnly,
    /// 环境光加方向估算（太阳或最亮的窗面）。
    AmbientWithDirection,
    /// 环境光加球谐系数。
    SphericalHarmonics,
}

impl XrLightEstimationMode {
    /// 返回运行时当前是否在发布估算值。
    #[inline]
    #[must_use]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// 返回供 inspector 工具使用的简短标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::AmbientOnly => "ambient",
            Self::AmbientWithDirection => "ambient+direction",
            Self::SphericalHarmonics => "spherical-harmonics",
        }
    }
}

/// 会话活跃期间发布的一帧光照估算。
///
/// 应用可直接把 `color`/`intensity` 写入 `AmbientLight` 参数，并把可选的
/// `direction` 用于太阳平行光。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrAmbientEstimate {
    /// 线性空间的估算环境色。
    pub color: Vec3,
    /// 场景强度，取值 `0..=1`。
    pub intensity: f32,
    /// 可选的主光源方向，跟踪空间，已归一化。
    pub direction: Option<Vec3>,
    /// 产生该估算的精细模式。
    pub mode: XrLightEstimationMode,
}

impl XrAmbientEstimate {
    /// 由颜色与强度创建仅含环境光的估算。
    #[inline]
    #[must_use]
    pub fn ambient(color: Vec3, intensity: f32) -> Self {
        Self {
            color: sanitize_color(color),
            intensity: intensity.clamp(0.0, 1.0),
            direction: None,
            mode: XrLightEstimationMode::AmbientOnly,
        }
    }

    /// 创建带主光源方向的光照估算。
    #[must_use]
    pub fn with_direction(mut self, direction: Vec3) -> Self {
        if direction.length_squared() <= 1.0e-12 {
            return self;
        }
        self.direction = Some(direction.normalize());
        if self.mode == XrLightEstimationMode::AmbientOnly
            || self.mode == XrLightEstimationMode::Off
        {
            self.mode = XrLightEstimationMode::AmbientWithDirection;
        }
        self
    }

    /// 渲染器想要的衰减颜色：`color * intensity`。
    #[inline]
    #[must_use]
    pub fn linear_color(&self) -> Vec3 {
        self.color * self.intensity
    }

    /// 用于 HUD 对比度判断的亮度近似值。
    #[inline]
    #[must_use]
    pub fn luminance(&self) -> f32 {
        let rgb = self.color;
        0.2126 * rgb.x + 0.7152 * rgb.y + 0.0722 * rgb.z
    }

    /// 以 `t` 把 `self` 缓动向 `toward` 的估算；保留更精细的模式，只在完全
    /// 收敛时才替换方向。
    #[must_use]
    pub fn lerp(self, toward: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            color: self.color.lerp(sanitize_color(toward.color), t),
            intensity: self.intensity + (toward.intensity - self.intensity) * t,
            direction: if t >= 1.0 {
                toward.direction
            } else {
                self.direction
            },
            mode: if self.mode >= toward.mode {
                self.mode
            } else {
                toward.mode
            },
        }
    }
}

impl Default for XrAmbientEstimate {
    #[inline]
    fn default() -> Self {
        Self::ambient(Vec3::ONE, 1.0)
    }
}

/// 公开别名，便于应用接受任意一种估算类型。
pub type XrLightEstimate = XrAmbientEstimate;

/// 把为负或非有限的颜色通道钳制到安全的线性范围。
#[inline]
#[must_use]
fn sanitize_color(color: Vec3) -> Vec3 {
    Vec3::new(
        sanitize_channel(color.x),
        sanitize_channel(color.y),
        sanitize_channel(color.z),
    )
}

/// 逐通道清理：`NaN`/`Inf` 归为白色，负值钳到 0。
#[inline]
#[must_use]
fn sanitize_channel(channel: f32) -> f32 {
    if !channel.is_finite() {
        return 1.0;
    }
    if channel < 0.0 { 0.0 } else { channel.min(8.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_estimate_basics() {
        let estimate = XrAmbientEstimate::ambient(Vec3::new(0.5, 0.5, 0.5), 0.8);
        assert!(estimate.linear_color().x < 0.5 + 1e-6);
        assert_eq!(estimate.mode, XrLightEstimationMode::AmbientOnly);
        assert!((estimate.luminance() - 0.5).abs() < 1e-5);
        assert!(estimate.mode.is_active());
    }

    #[test]
    fn directions_upgrade_mode() {
        let estimate =
            XrAmbientEstimate::ambient(Vec3::ONE, 0.5).with_direction(Vec3::new(0.0, -2.0, 0.0));
        assert_eq!(estimate.mode, XrLightEstimationMode::AmbientWithDirection);
        let d = estimate.direction.expect("direction stored");
        assert!((d.length() - 1.0).abs() < 1e-5);

        let degenerate = XrAmbientEstimate::ambient(Vec3::ONE, 0.5);
        assert!(degenerate.with_direction(Vec3::ZERO).direction.is_none());
    }

    #[test]
    fn sanitize_handles_bad_colors() {
        let estimate = XrAmbientEstimate::ambient(Vec3::new(f32::NAN, -1.0, 12.0), 2.0);
        assert_eq!(estimate.color.x, 1.0);
        assert_eq!(estimate.color.y, 0.0);
        assert_eq!(estimate.color.z, 8.0);
        assert!((estimate.intensity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn lerp_eases_between_estimates() {
        let a = XrAmbientEstimate::ambient(Vec3::ZERO, 0.2);
        let b = XrAmbientEstimate::ambient(Vec3::ONE, 0.8);
        let mid = a.lerp(&b, 0.5);
        assert!((mid.intensity - 0.5).abs() < 1e-6);
        assert!((mid.color.x - 0.5).abs() < 1e-6);
        // 模式始终跟随更精细的那个估算。
        let rich = b.with_direction(Vec3::X);
        let poor = a.lerp(&rich, 0.4);
        assert_eq!(poor.mode, XrLightEstimationMode::AmbientWithDirection);
    }

    #[test]
    fn off_mode_is_inactive() {
        assert!(!XrLightEstimationMode::Off.is_active());
        assert_eq!(XrLightEstimationMode::Off.label(), "off");
    }
}
