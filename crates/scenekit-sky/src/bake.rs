//! 从程序化 [`SkyModel`] 进行 CPU 环境贴图烘焙。
//!
//! 烘焙产出 scenekit 直接使用的三种输出：
//!
//! * 等距柱状投影的 RGB 网格行集（供纹理上传与场景检查器预览），
//! * 通过 `scenekit-light` 现有系数路径进行的 [`LightProbe`] SH 投影，以及
//! * 用于环境提示的小型“天空亮度”颜色摘要。

use alloc::vec::Vec;

use scenekit_light::LightProbe;
use scenekit_math::Vec3;
use scenekit_math::float::{cos, sin};

use crate::sky::SkyModel;
use crate::sun::SunPosition;

/// 将模型烘焙为等距柱状投影的经纬网格。
///
/// 行从北极起计数纬度；列从 -X 起逆时针环绕。行主序 `width × height`
/// 布局与 scenekit 纹理上传匹配；值为简单线性 RGB（`f32` 通道）。
#[must_use]
pub fn bake_equirectangular(
    model: &SkyModel,
    sun: &SunPosition,
    width: u32,
    height: u32,
) -> Vec<[f32; 3]> {
    let width = width.max(4);
    let height = height.max(4);
    let sun_direction = sun.direction();
    let mut samples = Vec::with_capacity((width * height) as usize);
    for row in 0..height {
        // 自上而下的纬度：v=0 → 正上方。
        let pitch = (row as f32 + 0.5) / height as f32;
        let latitude = core::f32::consts::FRAC_PI_2 - pitch * core::f32::consts::PI;
        for column in 0..width {
            let longitude = column as f32 / width as f32 * core::f32::consts::TAU;
            let horizontal = cos(latitude).max(0.0);
            let direction = Vec3::new(
                horizontal * cos(longitude),
                sin(latitude),
                horizontal * sin(longitude),
            );
            samples.push(model.rgb_at(direction, sun_direction));
        }
    }
    samples
}

/// 从程序化天空为光照探针烘焙 SH 系数。
///
/// # 错误
/// 当 `scenekit-light` 的 `SH` 投影对退化网格无效时返回 `ValidationError`；
/// 网格尺寸在内部会被钳制，因此成功调用总是有效的探针。
#[allow(clippy::missing_errors_doc)]
pub fn bake_light_probe(
    model: &SkyModel,
    sun: &SunPosition,
    width: u32,
    height: u32,
    intensity: f32,
) -> Result<LightProbe, scenekit_core::ValidationError> {
    let width = width.clamp(8, 32);
    let height = height.clamp(8, 32);
    let samples = bake_equirectangular(model, sun, width, height);
    let radian_samples: Vec<Vec3> = samples
        .iter()
        .map(|sample| Vec3::new(sample[0], sample[1], sample[2]))
        .collect();
    LightProbe::from_equirectangular_samples(&radian_samples, width, height, intensity)
}

/// 已烘焙天空的单一环境色 + 强度摘要。
///
/// 编辑器和示例按半球拆分显示平均天空颜色，使匹配的
/// `scenekit_light::HemisphereLight` 获得合理的默认值，
/// 无需操作者猜测数值。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SkyAmbient {
    /// 上半球平均辐射亮度。
    pub sky: [f32; 3],
    /// 下半球平均辐射亮度（地面反弹）。
    pub ground: [f32; 3],
}

/// 将已烘焙的等距柱状图汇总为半球平均值。
#[must_use]
pub fn bake_ambient(samples: &[[f32; 3]], width: u32, height: u32) -> SkyAmbient {
    if width == 0 || height == 0 || samples.is_empty() {
        return SkyAmbient {
            sky: [0.0; 3],
            ground: [0.0; 3],
        };
    }
    let half_rows = (height / 2).max(1) as usize;
    let mut sky = [0.0_f32; 3];
    let mut ground = [0.0_f32; 3];
    let mut sky_cells = 0.0_f32;
    let mut ground_cells = 0.0_f32;
    for (index, sample) in samples.iter().enumerate() {
        let row = index / width as usize;
        let is_sky = row < half_rows;
        if is_sky {
            sky_cells += 1.0;
            for (channel, value) in sky.iter_mut().zip(sample) {
                *channel += value;
            }
        } else {
            ground_cells += 1.0;
            for (channel, value) in ground.iter_mut().zip(sample) {
                *channel += value;
            }
        }
    }
    if sky_cells > 0.0 {
        for channel in &mut sky {
            *channel /= sky_cells;
        }
    }
    if ground_cells > 0.0 {
        for channel in &mut ground {
            *channel /= ground_cells;
        }
    }
    SkyAmbient { sky, ground }
}

#[cfg(test)]
mod tests {
    use super::{SkyAmbient, bake_ambient, bake_equirectangular, bake_light_probe};
    use crate::sky::SkyModel;
    use crate::sun::SunPosition;

    #[test]
    fn equirect_bake_is_row_ordered_and_deterministic() {
        let model = SkyModel::clear_day();
        let sun = SunPosition::radians(0.8, 1.1);
        let a = bake_equirectangular(&model, &sun, 9, 5);
        let b = bake_equirectangular(&model, &sun, 9, 5);
        assert_eq!(a.len(), 45);
        assert_eq!(a, b, "equal inputs replay exactly");

        // 第一行是上半球的蓝色。
        assert!(a[0][2] > a[0][0]);
        // 最后一行位于地平线以下（钳制的天空视图）。
        assert!(a.last().expect("rows")[1] <= a[0][1] + 0.5);
    }

    #[test]
    fn light_probe_projection_succeeds_for_bakes() {
        let model = SkyModel::clear_day();
        let sun = SunPosition::radians(1.0, 0.4);
        let probe = bake_light_probe(&model, &sun, 16, 16, 1.4).expect("valid probe");
        // 非零的 SH 抽头证明烘焙的等距柱状图提供了真实系数。
        let visited: f32 = probe
            .sh_coefficients
            .iter()
            .map(|c| c.x.abs() + c.y.abs() + c.z.abs())
            .sum();
        assert!(visited > 0.0, "SH projection must carry sky radiance");
    }

    #[test]
    fn ambient_summary_splits_sky_and_ground() {
        let model = SkyModel::clear_day();
        let sun = SunPosition::radians(1.0, 0.0);
        let samples = bake_equirectangular(&model, &sun, 8, 8);
        let summary: SkyAmbient = bake_ambient(&samples, 8, 8);
        assert!(summary.sky.iter().sum::<f32>() > 0.0);
        assert!(summary.ground.iter().sum::<f32>() > 0.0);
    }
}
