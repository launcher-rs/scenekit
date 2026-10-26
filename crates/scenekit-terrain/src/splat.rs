//! 地形材质混合所用的权重贴片图层与归一化权重图。
//!
//! [`SplatMap`] 为每个格点单元存一条权重通道；四条通道对应四个地形
//! 材质图层。着色器侧权重以一张 RGBA 权重贴片纹理的形式到达；CPU 侧
//! 也可以通过 `TerrainGrid::chunk_geometry_with_splat`，把权重搭在
//! 顶点颜色通道上。

use alloc::vec::Vec;

use scenekit_core::Color;

/// 权重贴片的 RGB 通道数，以及与之对应的 RGBA 纹理通道。
pub const SPLAT_LAYER_COUNT: usize = 4;

/// 单个地形材质图层描述符：纹理表面外观，以及渲染器把它在整张地图上
/// 重复铺设时所用的平铺量。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SplatLayer {
    /// 图层反照率（未绑定纹理时也作为回退值）。
    pub albedo: Color,
    /// 表面粗糙度，钳制到 `0.05..=1.0`。
    pub roughness: f32,
    /// 纹理在整张地图上的重复次数；`1.0` 表示权重贴片布局的每个格点
    /// 平铺一次，`0.0` 表示不重复。
    pub tiling: f32,
}

impl SplatLayer {
    /// 创建图层，粗糙度已钳制且平铺量非负。
    #[inline]
    pub fn new(albedo: Color, roughness: f32, tiling: f32) -> Self {
        Self {
            albedo,
            roughness: roughness.clamp(0.05, 1.0),
            tiling: tiling.max(0.0),
        }
    }

    /// 中等草绿色的地面图层。
    #[inline]
    #[must_use]
    pub const fn default_grass() -> Self {
        Self {
            albedo: Color::rgb(0.28, 0.42, 0.16),
            roughness: 0.92,
            tiling: 24.0,
        }
    }

    /// 灰蓝色岩石图层。
    #[inline]
    #[must_use]
    pub const fn default_rock() -> Self {
        Self {
            albedo: Color::rgb(0.46, 0.45, 0.43),
            roughness: 0.78,
            tiling: 18.0,
        }
    }

    /// 棕色土壤图层。
    #[inline]
    #[must_use]
    pub const fn default_dirt() -> Self {
        Self {
            albedo: Color::rgb(0.38, 0.28, 0.18),
            roughness: 0.85,
            tiling: 20.0,
        }
    }

    /// 浅白沙地图层。
    #[inline]
    #[must_use]
    pub const fn default_sand() -> Self {
        Self {
            albedo: Color::rgb(0.80, 0.72, 0.50),
            roughness: 0.95,
            tiling: 16.0,
        }
    }

    /// 按权重贴片通道顺序排列的四个常用环境图层。
    #[must_use]
    pub fn defaults() -> [Self; SPLAT_LAYER_COUNT] {
        [
            Self::default_grass(),
            Self::default_rock(),
            Self::default_dirt(),
            Self::default_sand(),
        ]
    }
}

/// 矩形格点上的归一化 4 图层权重图。
///
/// 单元排布与 [`crate::Heightmap`] 一样是行主序；未归一化的输入会由
/// [`SplatMap::normalize_in_place`] 就地重新归一化。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SplatMap {
    /// 权重图宽度（单元数）。
    pub width: u32,
    /// 权重图深度（单元数）。
    pub depth: u32,
    /// 每个单元一条 `[w0, w1, w2, w3]` 通道，行主序。
    pub weights: Vec<[f32; SPLAT_LAYER_COUNT]>,
}

impl SplatMap {
    /// 构建权重贴图；每个权重都钳制到 `[0, 1]`。
    #[must_use]
    pub fn from_fn(
        width: u32,
        depth: u32,
        fill: impl Fn(u32, u32) -> [f32; SPLAT_LAYER_COUNT],
    ) -> Self {
        let mut weights = Vec::with_capacity((width * depth) as usize);
        for iz in 0..depth {
            for ix in 0..width {
                let channels = fill(ix, iz);
                let mut clamped = [0.0_f32; SPLAT_LAYER_COUNT];
                for (target, source) in clamped.iter_mut().zip(&channels) {
                    *target = source.clamp(0.0, 1.0);
                }
                weights.push(clamped);
            }
        }
        Self {
            width,
            depth,
            weights,
        }
    }

    /// 权重全部落在图层 0 的权重贴片（仅草地的分布）。
    #[must_use]
    pub fn default_flat(width: u32, depth: u32) -> Self {
        Self::from_fn(width, depth, |_, _| [1.0, 0.0, 0.0, 0.0])
    }

    /// 重新缩放每个单元，使其四个权重之和为 1。
    ///
    /// 全零单元回退为图层 0 权重 1.0，因此着色器不会收到未定义的
    /// 混合结果。
    pub fn normalize_in_place(&mut self) {
        for channels in &mut self.weights {
            let total: f32 = channels.iter().sum();
            if total <= f32::EPSILON {
                *channels = [1.0, 0.0, 0.0, 0.0];
                continue;
            }
            for weight in channels.iter_mut() {
                *weight /= total;
            }
        }
    }

    /// 在与世界无关、归一化到地图矩形内的纹理坐标上对权重贴片做
    /// 双线性采样；超出地图范围的输入钳制到边缘。
    #[must_use]
    pub fn sample(&self, u: f32, v: f32) -> [f32; SPLAT_LAYER_COUNT] {
        if self.width == 0 || self.depth == 0 {
            return [1.0, 0.0, 0.0, 0.0];
        }
        // scaled/fractions are non-negative, so truncation equals floor.
        let scaled_u = u.clamp(0.0, 1.0) * (self.width as f32 - 1.0);
        let scaled_v = v.clamp(0.0, 1.0) * (self.depth as f32 - 1.0);
        let fx = scaled_u as u32 as f32;
        let fz = scaled_v as u32 as f32;
        let ix = (fx as u32).min(self.width - 1);
        let iz = (fz as u32).min(self.depth - 1);
        let ix1 = (ix + 1).min(self.width - 1);
        let iz1 = (iz + 1).min(self.depth - 1);
        let tx = scaled_u - fx;
        let tz = scaled_v - fz;
        let mut blended = [0.0_f32; SPLAT_LAYER_COUNT];
        for (index, item) in blended.iter_mut().enumerate() {
            let corner = self.weights[(iz * self.width + ix) as usize][index].max(0.0);
            let corner_right = self.weights[(iz * self.width + ix1) as usize][index].max(0.0);
            let corner_down = self.weights[(iz1 * self.width + ix) as usize][index].max(0.0);
            let corner_far = self.weights[(iz1 * self.width + ix1) as usize][index].max(0.0);
            let top = corner + (corner_right - corner) * tx;
            let bottom = corner_down + (corner_far - corner_down) * tx;
            *item = (top + (bottom - top) * tz).clamp(0.0, 1.0);
        }
        let total: f32 = blended.iter().sum();
        if total <= f32::EPSILON {
            blended = [1.0, 0.0, 0.0, 0.0];
        } else {
            for item in &mut blended {
                *item /= total;
            }
        }
        blended
    }
}

#[cfg(test)]
mod tests {
    use scenekit_core::Color;

    use super::{SplatLayer, SplatMap};

    #[test]
    fn default_layers_carry_valid_material_fields() {
        for layer in SplatLayer::defaults() {
            assert!(layer.roughness >= 0.05 && layer.roughness <= 1.0);
            assert!(layer.tiling > 0.0);
            assert!(layer.albedo != Color::WHITE);
        }
        assert_eq!(SplatLayer::new(Color::BLACK, 9.0, -1.0).roughness, 1.0);
        assert_eq!(SplatLayer::new(Color::BLACK, 9.0, -1.0).tiling, 0.0);
    }

    #[test]
    fn normalize_and_sample_produce_weighted_blends() {
        let mut splat = SplatMap::from_fn(2, 2, |ix, iz| {
            if ix == 0 && iz == 0 {
                [2.0, 2.0, 0.0, 0.0]
            } else {
                [0.0, 0.0, 0.0, 0.0]
            }
        });
        splat.normalize_in_place();
        // Every other cell is an all-zero -> fallback layer 0.
        let back = splat.weights[3];
        assert_eq!(back[0], 1.0);
        let corner = splat.sample(0.0, 0.0);
        assert!((corner[0] - 0.5).abs() < 1.0e-6);
        assert!((corner[1] - 0.5).abs() < 1.0e-6);

        let flat = SplatMap::default_flat(3, 3);
        let far = flat.sample(0.9, 0.9);
        assert_eq!(far[0], 1.0);
        assert_eq!(
            flat.weights[2][0], 1.0,
            "cell 2 keeps its pure layer-0 weight"
        );
    }
}
