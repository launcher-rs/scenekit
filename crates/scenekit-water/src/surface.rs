//! 可配置的水面及其变形预览几何。
//!
//! [`WaterSurface`] 持有波场、泡沫参数、平面高度，以及渲染器水面管线
//! 所期待的深水/浅水色调对。它还能烘焙 CPU 几何快照，用于预览、物理
//! 代理与无头测试；实时渲染则在顶点着色器中位移。

use alloc::vec::Vec;

use scenekit_core::Color;
use scenekit_math::{Vec2, Vec3};
use scenekit_mesh::Geometry;

use crate::foam::FoamParams;
use crate::fresnel::FresnelParams;
use crate::underwater::UnderwaterView;
use crate::waves::WaveField;

/// 一块矩形水域贴片的位置与细分参数。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WaterConfig {
    /// 沿 X 居中放置的贴片宽度（米）。
    pub width: f32,
    /// 沿 Z 居中放置的贴片深度（米）。
    pub depth: f32,
    /// 每轴的网格分辨率（`3..=256`）；`N` 产生每轴 `N+1` 个顶点和
    /// `N²` 个四边形。
    pub segments: u32,
    /// 静止平面高度（米）。
    pub plane_height: f32,
}

impl WaterConfig {
    /// 创建细分值经钳制的正方形贴片配置。
    #[inline]
    #[must_use]
    pub fn new(width: f32, depth: f32, segments: u32, plane_height: f32) -> Self {
        Self {
            width: width.max(1.0),
            depth: depth.max(1.0),
            segments: segments.clamp(3, 256),
            plane_height,
        }
    }

    /// 贴片的世界空间边界 `(min_xz, max_xz)`。
    #[inline]
    #[must_use]
    pub fn world_extents(&self) -> (Vec2, Vec2) {
        (
            Vec2::new(-self.width * 0.5, -self.depth * 0.5),
            Vec2::new(self.width * 0.5, self.depth * 0.5),
        )
    }
}

/// 可变形、带泡沫感知的水面平面。
///
/// CPU 快照（ [`WaterSurface::geometry` ] ）驱动预览与无头测试；
/// 渲染器使用打包进水面 uniform 的相同波参数，在其顶点着色器中以完全
/// 相同的方式位移。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WaterSurface {
    /// 贴片位置与细分。
    pub config: WaterConfig,
    /// 采样时求值的波栈。
    pub waves: WaveField,
    /// 波峰泡沫映射。
    pub foam: FoamParams,
    /// 菲涅耳反射率参数。
    pub fresnel: FresnelParams,
    /// 水面以下视图的色调。
    pub underwater: UnderwaterView,
    /// 深水吸收色调。
    pub deep_color: Color,
    /// 在反射掠射角附近混合的浅水色调。
    pub shallow_color: Color,
    /// 反射强度 `0..=1`（缩放镜像纹理混合）。
    pub reflection_strength: f32,
    /// 折射强度 `0..=1`（缩放采样折射目标时的畸变）。
    pub refraction_strength: f32,
}

impl WaterSurface {
    /// 以 `waves` 提供的默认 64×64 米、32 段贴片。
    #[must_use]
    pub fn new(waves: WaveField) -> Self {
        Self {
            config: WaterConfig::new(64.0, 64.0, 32, 0.0),
            waves,
            foam: FoamParams::shoreline(),
            fresnel: FresnelParams::water(),
            underwater: UnderwaterView::clear_pool(),
            deep_color: Color::rgb(0.02, 0.13, 0.18),
            shallow_color: Color::rgb(0.12, 0.42, 0.42),
            reflection_strength: 0.85,
            refraction_strength: 0.35,
        }
    }

    /// 返回带有新位置配置的水面。
    #[inline]
    #[must_use]
    pub const fn with_config(mut self, config: WaterConfig) -> Self {
        self.config = config;
        self
    }

    /// 返回带有新泡沫参数的水面。
    #[inline]
    #[must_use]
    pub const fn with_foam(mut self, foam: FoamParams) -> Self {
        self.foam = foam;
        self
    }

    /// 返回带有 `(deep, shallow)` 色调对的水面。
    #[inline]
    #[must_use]
    pub const fn with_tint(mut self, deep_color: Color, shallow_color: Color) -> Self {
        self.deep_color = deep_color;
        self.shallow_color = shallow_color;
        self
    }

    /// 返回带有强度旋钮 `(reflection, refraction)` 的水面。
    #[inline]
    #[must_use]
    pub fn with_strengths(mut self, reflection: f32, refraction: f32) -> Self {
        self.reflection_strength = reflection.clamp(0.0, 1.0);
        self.refraction_strength = refraction.clamp(0.0, 1.0);
        self
    }

    /// `(x, z)` 处的水面高度（米，波 + 平面高度）。
    #[must_use]
    #[inline]
    pub fn height_at(&self, x: f32, z: f32, time: f32) -> f32 {
        self.config.plane_height + self.waves.height(Vec2::new(x, z), time)
    }

    /// `(x, z)` 处静止平面的泡沫遮罩。
    #[must_use]
    #[inline]
    pub fn foam_at(&self, x: f32, z: f32, time: f32) -> f32 {
        let sample = self.waves.evaluate(Vec2::new(x, z), time);
        self.foam.mask(sample.crest)
    }

    /// 将变形后的贴片烘焙为 CPU 几何（预览/物理）。
    ///
    /// 顶点按行主序面向 +Y；法线由波场重建；UV 将贴片归一化到
    /// `[0, 1]`² 以便纹理映射。
    #[must_use]
    pub fn geometry(&self, time: f32) -> Geometry {
        let min = self.config.world_extents().0;
        // `segments` 只在 `WaterConfig::new` 里钳制过；字段是 pub 且可被 serde
        // 还原，因此这里再兜一次，否则 0 会让 step 变成 inf、UV 变成 0/0。
        let segments = self.config.segments.max(1);
        let step_x = self.config.width / segments as f32;
        let step_z = self.config.depth / segments as f32;

        let mut positions = Vec::with_capacity(((segments + 1) * (segments + 1)) as usize);
        let mut normals = Vec::with_capacity(positions.capacity());
        let mut uvs = Vec::with_capacity(positions.capacity());
        for row in 0..=segments {
            for column in 0..=segments {
                let x = min.x + column as f32 * step_x;
                let z = min.y + row as f32 * step_z;
                // 采样点用未位移的格点，与顶点着色器一致；位移的三个分量全部
                // 采用，只取 y 会让这块"物理代理"网格在水平方向落后于画面。
                let wave = self.waves.evaluate(Vec2::new(x, z), time);
                positions.push(Vec3::new(
                    wave.position.x,
                    self.config.plane_height + wave.position.y,
                    wave.position.z,
                ));
                normals.push(wave.normal);
                uvs.push(scenekit_math::Vec2::new(
                    column as f32 / segments as f32,
                    row as f32 / segments as f32,
                ));
            }
        }

        let mut indices = Vec::with_capacity((segments * segments * 6) as usize);
        let stride = segments + 1;
        for row in 0..segments {
            for column in 0..segments {
                let top_left = row * stride + column;
                let top_right = top_left + 1;
                let bottom_left = top_left + stride;
                let bottom_right = bottom_left + 1;
                indices.extend_from_slice(&[
                    top_left,
                    bottom_left,
                    top_right,
                    top_right,
                    bottom_left,
                    bottom_right,
                ]);
            }
        }

        Geometry {
            positions,
            normals,
            uvs,
            uvs2: Vec::new(),
            colors: Vec::new(),
            indices,
            tangents: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{WaterConfig, WaterSurface};
    use crate::waves::WaveField;

    #[test]
    fn surface_height_tracks_waves_and_plane() {
        let surface = WaterSurface::new(WaveField::ocean_shore())
            .with_config(WaterConfig::new(16.0, 16.0, 8, 2.0));
        let center = surface.height_at(0.0, 0.0, 0.4);
        let sample = surface
            .waves
            .evaluate(scenekit_math::Vec2::new(0.0, 0.0), 0.4)
            .position
            .y;
        assert!((center - (2.0 + sample)).abs() < 1.0e-5);
        assert!(surface.foam_at(0.0, 0.0, 0.4) >= 0.0);
    }

    #[test]
    fn geometry_bakes_a_displaced_grid() {
        let surface = WaterSurface::new(WaveField::ocean_shore())
            .with_config(WaterConfig::new(20.0, 20.0, 4, 0.0));
        let geometry = surface.geometry(1.1);
        assert_eq!(geometry.vertex_count(), 25);
        assert_eq!(geometry.triangle_count(), 32);
        assert_eq!(geometry.uvs.len(), 25);

        let heights: Vec<f32> = geometry.positions.iter().map(|p| p.y).collect();
        let (min, max) = heights
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), h| {
                (a.min(*h), b.max(*h))
            });
        assert!(max - min > 0.1, "waves displaced the surface");
        // 海浪岸线振幅峰值约 ±4 米；保留一个带余量的合理范围。
        assert!(max <= 5.0 && min >= -5.0, "surface stayed in a sane band");
    }

    #[test]
    fn strength_knobs_clamp() {
        let surface = WaterSurface::new(WaveField::calm()).with_strengths(4.0, -4.0);
        assert_eq!(surface.reflection_strength, 1.0);
        assert_eq!(surface.refraction_strength, 0.0);
    }
}
