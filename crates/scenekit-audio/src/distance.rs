//! 确定的距离衰减模型。

/// 定位声源可用的增益模型。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum AttenuationModel {
    /// `min..max` 之间的简单线性衰减。
    Linear,
    /// `1 / (1 + rolloff * (d - min))`，有物理依据。
    Inverse,
    /// `1 / d^2`，最激进的真实衰减。
    #[default]
    InverseSquare,
}

impl AttenuationModel {
    /// 用 `min`/`max` 边界计算距离 `d` 的增益，钳制到
    /// `0..=1`。
    ///
    /// `max <= 0` 完全关闭远端钳制（纯模型增益）。
    #[must_use]
    pub fn gain(self, d: f32, min: f32, max: f32, rolloff: f32) -> f32 {
        let distance = if d.is_finite() { d.max(0.0) } else { 0.0 };
        let min = min.max(0.0);
        let effective = distance.max(min);
        let high_floor = if max > min && max > 0.0 {
            min / max
        } else {
            0.0
        };
        let gain = match self {
            Self::Linear => {
                if max <= min {
                    1.0
                } else {
                    (1.0 - (effective - min) / (max - min)).max(0.0)
                }
            }
            Self::Inverse => 1.0 / (1.0 + rolloff.max(0.0) * (effective - min)),
            Self::InverseSquare => {
                if effective <= 1.0e-6 {
                    1.0
                } else {
                    1.0 / (effective * effective)
                }
            }
        };
        if high_floor > 0.0 {
            gain.max(high_floor).min(1.0)
        } else {
            gain.min(1.0)
        }
    }

    /// 不含 `max` 下限的原始单模型增益，供研究用剖面使用。
    #[must_use]
    pub fn raw_gain(self, d: f32, min: f32, rolloff: f32) -> f32 {
        let distance = if d.is_finite() { d.max(min) } else { min };
        match self {
            Self::Linear => 0.0,
            Self::Inverse => 1.0 / (1.0 + rolloff.max(0.0) * (distance - min)),
            Self::InverseSquare => {
                if distance <= 1.0e-6 {
                    1.0
                } else {
                    1.0 / (distance * distance)
                }
            }
        }
    }
}

/// 单个声源到双耳的距离增益。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DistanceGain {
    /// 较远耳的乘数，钳制到 `[0, 1]`。
    pub far: f32,
    /// 较近耳的乘数，钳制到 `[0, 1]`。
    pub near: f32,
}

impl DistanceGain {
    /// 平坦、无滤波的一对增益。
    #[inline]
    #[must_use]
    pub const fn flat(gain: f32) -> Self {
        Self {
            far: gain,
            near: gain,
        }
    }

    /// `Lfe`/`Center` 路由使用的平均增益。
    #[inline]
    #[must_use]
    pub fn center(&self) -> f32 {
        (self.far + self.near) * 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_square_attenuates_monotonically() {
        let near = AttenuationModel::InverseSquare.raw_gain(1.0, 0.5, 1.0);
        let far = AttenuationModel::InverseSquare.raw_gain(4.0, 0.5, 1.0);
        assert!(near > far);
        assert!((near - 1.0).abs() < 1.0e-4);
        assert!(far > 0.0 && far < 1.0);
    }

    #[test]
    fn linear_model_falls_to_zero_at_max() {
        let model = AttenuationModel::Linear;
        assert!((model.gain(0.0, 0.0, 10.0, 1.0) - 1.0).abs() < 1.0e-6);
        assert!(
            model.gain(10.0, 0.0, 10.0, 1.0) <= 1.0e-6,
            "linear rolls to zero at max distance"
        );
        // 无界的 Linear 把整个可达范围当作满音量。
        assert!((model.gain(4.0, 0.0, -1.0, 1.0) - 1.0).abs() < 1.0e-6);
    }

    #[test]
    fn inverse_model_uses_rolloff() {
        assert!((AttenuationModel::Inverse.raw_gain(1.0, 1.0, 0.0) - 1.0).abs() < 1.0e-6);
        let rolled = AttenuationModel::Inverse.raw_gain(3.0, 1.0, 1.0);
        assert!((rolled - 1.0 / 3.0).abs() < 1.0e-6, "1/(1 + r*(d-min))");
        // 远端钳制绝不会把增益抬到基础曲线之上。
        let clamped = AttenuationModel::Inverse.gain(3.0, 1.0, 6.0, 1.0);
        assert!((1.0 / 6.0..=0.5).contains(&clamped));
    }

    #[test]
    fn degenerate_distances() {
        assert!((AttenuationModel::InverseSquare.raw_gain(0.0, 0.0, 1.0) - 1.0).abs() < 1.0e-6);
        assert!(
            !AttenuationModel::InverseSquare
                .raw_gain(f32::NAN, 0.5, 1.0)
                .is_nan()
        );
        assert!(
            (AttenuationModel::InverseSquare.gain(f32::NAN, 0.5, 0.0, 1.0) - 1.0).abs() < 1.0e-3,
            "NaN distance clamps to min-distance gain"
        );
        assert_eq!(DistanceGain::flat(0.5).center(), 0.5);
    }
}
