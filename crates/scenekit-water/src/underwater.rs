//! 水下视图色调：水面以下相机的逐米吸收、浑浊雾与深度衰减。

use scenekit_core::Color;
use scenekit_math::float::exp;

/// 水下视觉状态。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UnderwaterView {
    /// 红/绿/蓝光的吸收率（每米）。
    pub absorption: [f32; 3],
    /// 目标浑浊/雾颜色（已为线性光照）。
    pub murk_color: Color,
    /// 由视距塑造的浑浊雾密度（1/m）。
    pub murk_density: f32,
}

impl UnderwaterView {
    /// 清澈的可游泳水体（蓝绿、低浑浊）。
    #[inline]
    #[must_use]
    pub const fn clear_pool() -> Self {
        Self {
            absorption: [0.55, 0.12, 0.08],
            murk_color: Color::rgb(0.02, 0.18, 0.22),
            murk_density: 0.08,
        }
    }

    /// 浑浊的湖泊或河流水体。
    #[inline]
    #[must_use]
    pub const fn murky_river() -> Self {
        Self {
            absorption: [0.80, 0.35, 0.22],
            murk_color: Color::rgb(0.10, 0.16, 0.10),
            murk_density: 0.35,
        }
    }

    /// 返回带有自定义浑浊密度 `0..=1.5` 的视图。
    #[inline]
    #[must_use]
    pub fn with_murk(mut self, murk_density: f32) -> Self {
        self.murk_density = murk_density.clamp(0.0, 1.5);
        self
    }

    /// 沿 `distance` 米直线光路的透射率。
    #[must_use]
    pub fn transmittance(&self, distance: f32) -> [f32; 3] {
        let span = distance.max(0.0);
        [
            exp(-self.absorption[0].max(0.0) * span),
            exp(-self.absorption[1].max(0.0) * span),
            exp(-self.absorption[2].max(0.0) * span),
        ]
    }

    /// 为在水线以下 `distance` 米处的相机给表面颜色上色调，随
    /// `distance` 增大向浑浊混合。
    #[must_use]
    pub fn view_tint(&self, surface_color: Color, distance: f32) -> [f32; 3] {
        let transmittance = self.transmittance(distance);
        // 浑浊按距离占比混入。
        let murk = 1.0 - exp(-self.murk_density * distance.max(0.0));
        let color = surface_color.to_array();
        let mut result = [0.0_f32; 3];
        for (index, channel) in result.iter_mut().enumerate() {
            *channel =
                color[index] * transmittance[index] + self.murk_color.to_array()[index] * murk;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::UnderwaterView;
    use scenekit_core::Color;

    #[test]
    fn transmittance_fades_red_first() {
        let view = UnderwaterView::clear_pool();
        let faded = view.transmittance(2.0);
        assert!(faded[0] < faded[1] && faded[1] < faded[2]);
        assert!(faded[2] < 1.0);
        assert_eq!(view.transmittance(0.0), [1.0, 1.0, 1.0]);
        assert!(view.transmittance(50.0).iter().all(|item| *item < 0.1));
    }

    #[test]
    fn view_tint_pulls_toward_murk_with_distance() {
        let view = UnderwaterView::murky_river();
        let close = view.view_tint(Color::WHITE, 0.4);
        let distant = view.view_tint(Color::WHITE, 9.0);
        let murk = view.murk_color.to_array();

        // 向浑浊颜色的总漂移随距离减小。
        let drift_near: f32 = close.iter().zip(murk).map(|(v, m)| (v - m).abs()).sum();
        let drift_far: f32 = distant.iter().zip(murk).map(|(v, m)| (v - m).abs()).sum();
        assert!(
            drift_far < drift_near,
            "distance pulls the view toward murk"
        );
        assert!(
            distant[0] < close[0],
            "distance mutes the red channel first"
        );

        // 加性浑浊色调总是贡献非负的通道能量，因此更浓的浑浊不会比
        // 更淡的浑浊显得更暗。
        let murkier = view.with_murk(1.0).view_tint(Color::WHITE, 3.0);
        let clear = view.with_murk(0.05).view_tint(Color::WHITE, 3.0);
        assert!(
            murkier.iter().zip(clear).all(|(&a, b)| a >= b - 1.0e-6),
            "extra murk never darkens a channel: {murkier:?} vs {clear:?}"
        );
    }
}
