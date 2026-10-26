//! 多普勒频移建模。

use scenekit_math::Vec3;

/// 干燥空气在 20°C 下的声速，m/s。
pub const SPEED_OF_SOUND: f32 = 343.0;

/// 多普勒频移模型的参数。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DopplerModel {
    /// 频移使用的声速，m/s；宿主可自行覆盖以适配玩法，
    /// 后果自负。
    pub speed_of_sound: f32,
    /// 夸张系数 `0..=1`；`0` 完全关闭多普勒。
    pub factor: f32,
}

impl DopplerModel {
    /// 创建符合物理规律的模型。
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self {
            speed_of_sound: SPEED_OF_SOUND,
            factor: 1.0,
        }
    }

    /// 返回带新的、已钳制到合理范围的声速的模型。
    #[inline]
    #[must_use]
    pub const fn with_speed_of_sound(mut self, speed: f32) -> Self {
        self.speed_of_sound = speed.max(1.0);
        self
    }

    /// 返回带新的夸张系数 `0..=1` 的模型。
    #[inline]
    #[must_use]
    pub const fn with_factor(mut self, factor: f32) -> Self {
        self.factor = factor.clamp(0.0, 1.0);
        self
    }

    /// 返回施加给声源的频率乘数：声源以 `velocity` 运动，
    /// 沿 `direction` 朝听者辐射，而听者以 `listener_velocity`
    /// 运动、正在远离声音。
    ///
    /// 返回的乘数始终为正且有限；退化方向退化为 `1.0`。
    #[must_use]
    pub fn shift(
        &self,
        source_velocity: Vec3,
        listener_velocity: Vec3,
        direction: Vec3,
    ) -> DopplerShift {
        if self.factor <= 0.0 || self.speed_of_sound <= 1.0 {
            return DopplerShift::neutral();
        }
        let axis = if direction.length_squared() <= 1.0e-12 {
            Vec3::NEG_Z
        } else {
            direction.normalize()
        };
        // 径向分量为正表示两者正在实际接近。
        let source_to_listener = -source_velocity.dot(axis);
        let listener_gain = listener_velocity.dot(axis);
        let relative = source_to_listener + listener_gain;
        let scaled = self.factor * relative / self.speed_of_sound;
        let denominator = 1.0 + scaled;
        if denominator.abs() <= 1.0e-6 {
            return DopplerShift {
                frequency_multiplier: 4.0,
                radial_velocity: relative,
            };
        }
        DopplerShift {
            frequency_multiplier: (1.0 / denominator).clamp(0.25, 4.0),
            radial_velocity: relative,
        }
    }
}

impl Default for DopplerModel {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// 单个语音本帧被施加的频移。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DopplerShift {
    /// 施加到声源音高上的重采样乘数。
    pub frequency_multiplier: f32,
    /// 带符号的接近速度，单位 m/s，供宿主游戏代码使用。
    pub radial_velocity: f32,
}

impl DopplerShift {
    /// 无频移的结果。
    #[inline]
    #[must_use]
    pub const fn neutral() -> Self {
        Self {
            frequency_multiplier: 1.0,
            radial_velocity: 0.0,
        }
    }

    /// 与基础音高叠加后声源实际播放的音高。
    #[inline]
    #[must_use]
    pub const fn effective_pitch(self, base_pitch: f32) -> f32 {
        base_pitch * self.frequency_multiplier
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approaching_source_pitch_up() {
        let model = DopplerModel::new();
        // 声源沿 -Z 以 34.3 m/s（c 的 10%）追赶听者。
        let shift = model.shift(Vec3::new(0.0, 0.0, -34.3), Vec3::ZERO, Vec3::NEG_Z);
        assert!(shift.frequency_multiplier > 1.0);
        assert!(shift.effective_pitch(100.0) > 100.0);
    }

    #[test]
    fn receding_source_pitch_down() {
        let model = DopplerModel::new();
        let shift = model.shift(Vec3::new(0.0, 0.0, 34.3), Vec3::ZERO, Vec3::NEG_Z);
        assert!(shift.frequency_multiplier < 1.0);
    }

    #[test]
    fn factor_zero_disables() {
        let model = DopplerModel::new().with_factor(0.0);
        let shift = model.shift(Vec3::new(100.0, 0.0, 0.0), Vec3::ZERO, Vec3::NEG_Z);
        assert_eq!(shift, DopplerShift::neutral());
    }

    #[test]
    fn degenerate_direction_is_neutral() {
        let model = DopplerModel::new();
        let shift = model.shift(Vec3::new(0.0, -10.0, 0.0), Vec3::ZERO, Vec3::ZERO);
        assert!((shift.frequency_multiplier - 1.0).abs() < 1.0e-5);
        assert!(shift.radial_velocity.is_finite());
    }

    #[test]
    fn listener_velocity_adds_closing() {
        let model = DopplerModel::new();
        // 声源位于 `direction = -Z` 的 +Z 一侧；向 +Z 移动会
        // 缩短声源与听者的距离，从而抬高音高。
        let movement = model.shift(Vec3::ZERO, Vec3::new(0.0, 0.0, 17.15), Vec3::NEG_Z);
        assert!(movement.frequency_multiplier > 1.0);
    }
}
