//! 接地天空盒：一个渐变半球，其下半部分融入地面色，
//! 使悬浮于地形上方的相机绝不会从地平线以下看穿几何接缝。
//!
//! 接地天空盒与 [`crate::SkyModel`] 搭配良好：程序化天空覆盖上天穹，
//! 而接地渐变填充地形边缘与地平线之间的空缺。

use alloc::vec::Vec;

use scenekit_core::Color;
use scenekit_math::Vec3;
use scenekit_math::float::{cos, sin};

/// 带接地渐变的渐变天球。
///
/// 上半球插值从 `horizon_color`（在 `y == fade_start` 处）运行到
/// `top_color`（在 `y == 1.0` 处）；在 `fade_start` 以下，颜色在
/// `fade_range` 归一化单位内交叉渐变到 `ground_color`。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GroundedSkybox {
    /// 天顶色。
    pub top_color: Color,
    /// 恰在地平线处的颜色。
    pub horizon_color: Color,
    /// 地平线以下使用的颜色（地面反弹近似）。
    pub ground_color: Color,
    /// 接地渐变开始的归一化 `y`（通常为负）。
    pub fade_start: f32,
    /// 从上方接近地平线时的归一化渐变距离（通常为 `0.0..=0.3`）。
    pub fade_range: f32,
}

impl GroundedSkybox {
    /// 创建带有钳制到合理范围默认值的接地天空盒。
    #[must_use]
    pub fn new(top_color: Color, horizon_color: Color, ground_color: Color) -> Self {
        Self {
            top_color,
            horizon_color,
            ground_color,
            fade_start: -0.02,
            fade_range: 0.12,
        }
    }

    /// 返回带有自定义接地渐变带的此天空盒。
    #[inline]
    #[must_use]
    pub const fn with_fade(mut self, fade_start: f32, fade_range: f32) -> Self {
        self.fade_start = fade_start;
        self.fade_range = fade_range;
        self
    }

    /// 在单位方向处求值渐变。
    #[must_use]
    pub fn rgb_at(&self, direction: Vec3) -> [f32; 3] {
        let y = direction.y.clamp(-1.0, 1.0);
        let fade_range = self.fade_range.clamp(0.001, 1.0);
        if y >= self.fade_start {
            let above = ((y - self.fade_start) / fade_range).clamp(0.0, 1.0);
            let above = above * above * (3.0 - 2.0 * above);
            let blend = self.horizon_color.lerp(self.top_color, above);
            return [blend.r, blend.g, blend.b];
        }
        let below = ((self.fade_start - y) / fade_range).clamp(0.0, 1.0);
        let blend = self.horizon_color.lerp(self.ground_color, below);
        [blend.r, blend.g, blend.b]
    }

    /// 采样一小片方向 —— 便于快速的编辑器预览或渲染器背景校验
    /// （行主序，天顶优先）。
    #[must_use]
    pub fn sample_dome(&self, width: u32, height: u32) -> Vec<[f32; 3]> {
        let width = width.max(2);
        let height = height.max(2);
        let mut samples = Vec::with_capacity((width * height) as usize);
        for row in 0..height {
            let pitch = (row as f32 + 0.5) / height as f32;
            let latitude = core::f32::consts::FRAC_PI_2 - pitch * core::f32::consts::PI;
            for column in 0..width {
                let longitude = column as f32 / width as f32 * core::f32::consts::TAU;
                let horizontal = cos(latitude).max(0.0);
                samples.push(self.rgb_at(Vec3::new(
                    horizontal * cos(longitude),
                    sin(latitude),
                    horizontal * sin(longitude),
                )));
            }
        }
        samples
    }
}

#[cfg(test)]
mod tests {
    use scenekit_core::Color;
    use scenekit_math::Vec3;

    use super::GroundedSkybox;

    #[test]
    fn gradient_blends_top_horizon_and_ground() {
        let skybox = GroundedSkybox::new(
            Color::rgb(0.10, 0.30, 0.80),
            Color::rgb(0.90, 0.70, 0.45),
            Color::rgb(0.16, 0.14, 0.12),
        );
        let top = skybox.rgb_at(Vec3::Y);
        let horizon = skybox.rgb_at(Vec3::new(1.0, 0.0, 0.0));
        let ground = skybox.rgb_at(Vec3::new(0.0, -1.0, 0.0));

        assert!(
            (top[2] - 0.80).abs() < 1.0e-5,
            "zenith stays near the top color"
        );
        assert!(horizon[0] > 0.7, "horizon leans warm");
        assert!(ground[2] < 0.2, "ground fade closes into the ground color");
    }

    #[test]
    fn dome_sampling_is_order_preserving() {
        let skybox = GroundedSkybox::new(
            Color::rgb(0.1, 0.2, 0.7),
            Color::rgb(0.8, 0.6, 0.4),
            Color::rgb(0.1, 0.1, 0.1),
        )
        .with_fade(-0.05, 0.1);
        let samples = skybox.sample_dome(4, 2);
        assert_eq!(samples.len(), 8);
        // 第 0 行（天顶带）保持蓝色；第 1 行低带偏向暖色。
        assert!(samples[0][2] > samples[samples.len() - 1][2]);
    }
}
