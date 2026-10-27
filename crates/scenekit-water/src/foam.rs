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
    /// 乘入最终遮罩的标量噪声/缩放色调；`0` 表示关闭泡沫。仅 CPU 预览路径
    /// 生效（水面 WGSL 无对应槽位），要一致就留在 `1.0`。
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

    /// 将原始波峰系数映射为泡沫覆盖率 `0..=1`。
    ///
    /// 与 `water_surface.wgsl` 的 `foam_mask` 逐项对应：先按 `1 - threshold`
    /// 归一化超出量，再乘 `edge_sharpness` 的一半，最后 smoothstep。两侧不
    /// 能各自省略其中任何一步，否则 CPU 预览会系统性早现或晚现泡沫。
    #[must_use]
    pub fn mask(&self, crest: f32) -> f32 {
        let span = (1.0 - self.crest_threshold).max(1.0e-4);
        let normalized = ((crest - self.crest_threshold) / span).clamp(0.0, 1.0);
        let edge = (normalized * self.edge_sharpness.max(0.1) * 0.5).clamp(0.0, 1.0);
        // `pattern_scale` 只有 CPU 预览路径生效：水面 WGSL 的 uniform 里没有
        // 图案槽位。要保持与渲染输出一致就让它留在 1.0。
        (edge * edge * (3.0 - 2.0 * edge) * self.pattern_scale).clamp(0.0, 1.0)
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
    fn mask_mirrors_the_wgsl_foam_mask() {
        // 逐字翻译 water_surface.wgsl 的 foam_mask：
        //   span = max(1 - threshold, 1e-4)
        //   normalized = clamp((crest - threshold) / span, 0, 1)
        //   edge = clamp(normalized * max(sharpness, 0.1) * 0.5, 0, 1)
        //   return edge * edge * (3 - 2 * edge)
        let foam = FoamParams::shoreline();
        let wgsl = |crest: f32| {
            let span = (1.0 - foam.crest_threshold).max(1.0e-4);
            let normalized = ((crest - foam.crest_threshold) / span).clamp(0.0, 1.0);
            let edge = (normalized * foam.edge_sharpness.max(0.1) * 0.5).clamp(0.0, 1.0);
            edge * edge * (3.0 - 2.0 * edge)
        };
        for crest in [0.0, 0.4, 0.55, 0.62, 0.8, 1.0, 1.7] {
            assert!(
                (foam.mask(crest) - wgsl(crest)).abs() < 1.0e-6,
                "crest {crest} 处 CPU 与 WGSL 遮罩分叉"
            );
        }

        // 阈值接近 1 时旧的 CPU 式子永远到不了满覆盖，归一化后必须能饱和。
        let tight = FoamParams {
            crest_threshold: 0.95,
            edge_sharpness: 0.2,
            pattern_scale: 1.0,
        };
        assert!(
            (tight.mask(1.0) - wgsl_at(&tight, 1.0)).abs() < 1.0e-6,
            "紧贴阈值的泡沫也应与着色器一致"
        );
        assert!(tight.mask(1.0) > 0.0, "满波峰不该被完全吃掉");
    }

    fn wgsl_at(foam: &FoamParams, crest: f32) -> f32 {
        let span = (1.0 - foam.crest_threshold).max(1.0e-4);
        let normalized = ((crest - foam.crest_threshold) / span).clamp(0.0, 1.0);
        let edge = (normalized * foam.edge_sharpness.max(0.1) * 0.5).clamp(0.0, 1.0);
        edge * edge * (3.0 - 2.0 * edge)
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
