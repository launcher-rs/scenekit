//! 水面与湿润表面的 Schlick 菲涅耳反射率。

/// 菲涅耳反射率参数（Schlick 近似）。
///
/// `base_reflectance`（`F0`）是法线掠射角处的反射率；
/// 水约为 `0.02`，玻璃约为 `0.04`，金属则远高于此。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FresnelParams {
    /// 零入射角处的反射率，`0..=1`。
    pub base_reflectance: f32,
    /// 施加于反射叶的可选粗糙度色调；`1.0` 表示仅按 Schlick 曲线本身
    /// 保持反射光泽。
    pub sheen: f32,
}

impl FresnelParams {
    /// 创建带光泽因子的经典 Schlick 配置。
    #[inline]
    #[must_use]
    pub const fn new(base_reflectance: f32) -> Self {
        Self {
            base_reflectance: base_reflectance.clamp(0.0, 1.0),
            sheen: 1.0,
        }
    }

    /// 水的默认值：折射率 -> `~0.02` 反射率。
    #[inline]
    #[must_use]
    pub const fn water() -> Self {
        Self::new(0.020_371)
    }

    /// 返回锁定为固定光泽损失 `0..=1` 的这些参数。
    #[inline]
    #[must_use]
    pub const fn with_sheen(mut self, sheen: f32) -> Self {
        self.sheen = sheen.clamp(0.0, 1.0);
        self
    }

    /// Schlick 公式 `R = F0 + (1 - F0)(1 - cosθ)^5`。
    ///
    /// `cos_theta` 钳制到 `[0, 1]` —— 对掠射表面请直接传入已钳制的
    /// `dot(normal, view)`。
    #[must_use]
    #[inline]
    pub fn reflectance(&self, cos_theta: f32) -> f32 {
        let f0 = self.base_reflectance.clamp(0.0, 1.0);
        let cosine = cos_theta.clamp(0.0, 1.0);
        let reciprocal = 1.0 - cosine;
        let power = reciprocal * reciprocal * reciprocal * reciprocal * reciprocal;
        (f0 + (1.0 - f0) * power) * self.sheen
    }
}

#[cfg(test)]
mod tests {
    use super::FresnelParams;

    #[test]
    fn schlick_curve_rises_to_grazing_angles() {
        let water = FresnelParams::water();
        let straight = water.reflectance(1.0);
        assert!((straight - water.base_reflectance).abs() < 1.0e-6);
        let grazing = water.reflectance(0.02);
        assert!(grazing > 0.5, "grazing angles approach mirror reflections");
        assert!(grazing <= 1.0);
        // 光泽线性地衰减反射。
        assert!((water.with_sheen(0.0).reflectance(0.9)).abs() < 1.0e-6);
    }
}
