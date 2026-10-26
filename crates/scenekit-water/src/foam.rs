//! 波峰与岸线的泡沫遮罩。

use alloc::vec::Vec;

/// 在 CPU 波峰求值与水面 WGSL 之间共享的泡沫带参数。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FoamParams {
    /// 泡沫开始出现的波峰系数阈值（`0..=1`）。
    pub crest_threshold: f32,
    /// 接近阈值时泡沫达到完全覆盖的锐利程度。
    pub edge_sharpness: f32,
    /// 乘入最终遮罩的标量噪声/缩放色调；`0` 表示均匀遮罩。
    pub pattern_scale: f32,
}

impl FoamParams {
    /// 中等程度的岸线泡沫预设。
    #[inline]
    #[must_use]
    pub const fn shoreline() -> Self {
        Self {
            crest_threshold: 0.55,
            edge_sharpness: 6.0,
            pattern_scale: 1.0,
        }
    }

    /// 返回带有自定义波峰阈值的参数。
    #[inline]
    #[must_use]
    pub fn with_threshold(mut self, crest_threshold: f32) -> Self {
        self.crest_threshold = crest_threshold.clamp(0.0, 1.0);
        self
    }

    /// 将原始波峰系数 `0..=1` 映射为泡沫覆盖率 `0..=1`。
    ///
    /// 在波峰阈值附近按 `edge_sharpness` 使用确定性 smoothstep，
    /// 使覆盖率增长与 WGSL 遮罩完全一致。
    #[must_use]
    pub fn mask(&self, crest: f32) -> f32 {
        let crest = crest.clamp(0.0, 1.0);
        let t = (crest - self.crest_threshold).max(0.0);
        let normalized = (t * self.edge_sharpness.max(0.001)).clamp(0.0, 1.0);
        normalized * normalized * (3.0 - 2.0 * normalized)
    }

    /// 为波形采样遮罩值；无需构建几何即可在许多世界坐标上覆盖泡沫测试。
    #[must_use]
    pub fn masks_over(&self, crest_values: &[f32]) -> Vec<f32> {
        crest_values.iter().map(|crest| self.mask(*crest)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::FoamParams;

    #[test]
    fn threshold_maps_monotonic_coverage() {
        let foam = FoamParams::shoreline();
        let none = foam.mask(0.0);
        let start = foam.mask(foam.crest_threshold);
        let full = foam.mask(1.0);
        assert_eq!(none, 0.0);
        assert_eq!(start, 0.0, "gate sits exactly at the threshold");
        assert!((full - 1.0).abs() < 1.0e-6);
        assert!(foam.mask(0.7) > foam.mask(0.6));
    }

    #[test]
    fn masks_over_preserves_order() {
        let foam = FoamParams::shoreline();
        let masks = foam.masks_over(&[0.0, 0.60, 0.65, 0.90, 1.0]);
        assert_eq!(masks.len(), 5);
        assert!((masks[0] - 0.0).abs() < 1.0e-6, "calm water stays clear");
        assert!(masks[0] < masks[1]);
        assert!(masks[1] < masks[2]);
        assert!(masks[2] < masks[3]);
        assert!((masks[3] - 1.0).abs() < 1.0e-5, "strong crests saturate");
        assert!((masks[4] - 1.0).abs() < 1.0e-5);
    }
}
