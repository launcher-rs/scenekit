//! 地形混合贴花材质描述符（scenekit v1.8.0 "Terrain, Sky, And
//! Water"）。
//!
//! [`TerrainMaterial`] 描述由一张 splat 贴图驱动的四层纹理表面：每层带有
//! 一个回退的反照率、粗糙度和平铺因子，而 RGBA splat 纹理（或逐顶点颜色
//! 权重）决定逐像素的混合。渲染器的 `environment` 特性绑定 splat 纹理并
//! 运行 `terrain_splat` WGSL 管线；当未绑定 splat 纹理时，来自
//! `scenekit-terrain` 的 CPU 几何体走同一顶点颜色通道。

use scenekit_core::{Color, TextureId};

use crate::traits::double_sided_bit;
use crate::{
    FEATURE_ALBEDO_TEXTURE, FEATURE_SPLAT_MAP, FEATURE_VERTEX_COLORS, Material, PipelineAlphaMode,
    PipelineKey, ShaderKind,
};

/// 一个地形表面层描述符。
///
/// `SplatLayerDesc` 是 `scenekit_terrain::SplatLayer`
/// 在材质侧的孪生类型（scenekit-material 保持依赖轻量，因此层数据像 v1.7
/// 的翻页参数那样被复制了一份）。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SplatLayerDesc {
    /// 层反照率，也是未绑定纹理时的回退值。
    pub albedo: Color,
    /// 表面粗糙度，构造时钳入 `0.05..=1.0`。
    pub roughness: f32,
    /// 纹理在整张地形图上的重复次数（`0` 禁用重复）。
    pub tiling: f32,
}

impl SplatLayerDesc {
    /// 创建一个经过钳位的层描述符。
    #[inline]
    #[must_use]
    pub fn new(albedo: Color, roughness: f32, tiling: f32) -> Self {
        Self {
            albedo,
            roughness: roughness.clamp(0.05, 1.0),
            tiling: tiling.max(0.0),
        }
    }

    /// 中等草绿色的回退层。
    #[inline]
    #[must_use]
    pub const fn default_grass() -> Self {
        Self {
            albedo: Color::rgb(0.28, 0.42, 0.16),
            roughness: 0.92,
            tiling: 24.0,
        }
    }

    /// 灰色岩石的回退层。
    #[inline]
    #[must_use]
    pub const fn default_rock() -> Self {
        Self {
            albedo: Color::rgb(0.46, 0.45, 0.43),
            roughness: 0.78,
            tiling: 18.0,
        }
    }

    /// 棕色土壤的回退层。
    #[inline]
    #[must_use]
    pub const fn default_dirt() -> Self {
        Self {
            albedo: Color::rgb(0.38, 0.28, 0.18),
            roughness: 0.85,
            tiling: 20.0,
        }
    }

    /// 浅色沙土的回退层。
    #[inline]
    #[must_use]
    pub const fn default_sand() -> Self {
        Self {
            albedo: Color::rgb(0.80, 0.72, 0.50),
            roughness: 0.95,
            tiling: 16.0,
        }
    }

    /// 按 splat 通道顺序 `(w0..w3)` 排列的四个标准层。
    #[inline]
    #[must_use]
    pub const fn defaults() -> [Self; 4] {
        [
            Self::default_grass(),
            Self::default_rock(),
            Self::default_dirt(),
            Self::default_sand(),
        ]
    }
}

/// 四层 splat 贴图的地形材质。
///
/// 绑定 splat 纹理时会启用反照率纹理特性；顶点颜色特性对应
/// `TerrainGrid::chunk_geometry_with_splat` 的 CPU 路径，那里权重走顶点颜色
/// 通道而非纹理。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TerrainMaterial {
    /// 按 splat 通道顺序排列的混合层。
    pub layers: [SplatLayerDesc; 4],
    /// 已注册的 RGBA splat 权重纹理（权重按 `1.0` 之和归一化；通道映射
    /// `r = w0`、`g = w1`、`b = w2`、`a = w3`）。
    pub splat_texture: Option<TextureId>,
    /// 可选的平铺细节纹理，乘以混合后的反照率。
    pub detail_texture: Option<TextureId>,
    /// 是否剔除背面（地形通常是双面）。
    pub double_sided: bool,
}

impl TerrainMaterial {
    /// 使用默认层色板的草/岩石/土壤/沙材质。
    #[inline]
    #[must_use]
    pub const fn default_palette() -> Self {
        Self {
            layers: SplatLayerDesc::defaults(),
            splat_texture: None,
            detail_texture: None,
            double_sided: true,
        }
    }

    /// 返回使用完全自定义层的材质。
    #[inline]
    #[must_use]
    pub const fn with_layers(mut self, layers: [SplatLayerDesc; 4]) -> Self {
        self.layers = layers;
        self
    }

    /// 返回绑定了 splat 纹理的材质。
    #[inline]
    #[must_use]
    pub const fn with_splat_texture(mut self, texture_id: TextureId) -> Self {
        self.splat_texture = Some(texture_id);
        self
    }

    /// 返回绑定了平铺细节纹理的材质。
    #[inline]
    #[must_use]
    pub const fn with_detail_texture(mut self, texture_id: TextureId) -> Self {
        self.detail_texture = Some(texture_id);
        self
    }

    /// 返回显式设置背面剔除的材质。
    #[inline]
    #[must_use]
    pub const fn with_double_sided(mut self, double_sided: bool) -> Self {
        self.double_sided = double_sided;
        self
    }

    /// 主导的预览颜色（层 0），供编辑器预览使用。
    #[inline]
    #[must_use]
    pub const fn preview_color(&self) -> Color {
        self.layers[0].albedo
    }
}

impl Material for TerrainMaterial {
    fn pipeline_key(&self) -> PipelineKey {
        let mut bits = double_sided_bit(self.double_sided);
        if self.splat_texture.is_some() {
            bits |= FEATURE_SPLAT_MAP;
        }
        if self.detail_texture.is_some() {
            bits |= FEATURE_ALBEDO_TEXTURE;
        }
        // Vertex-color splat weights are the documented CPU fallback even
        // without a splat texture.
        bits |= FEATURE_VERTEX_COLORS;
        PipelineKey::new(ShaderKind::Terrain, PipelineAlphaMode::Opaque, bits)
    }

    #[inline]
    fn is_transparent(&self) -> bool {
        false
    }

    #[inline]
    fn double_sided(&self) -> bool {
        self.double_sided
    }

    #[inline]
    fn alpha_cutoff(&self) -> Option<f32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{SplatLayerDesc, TerrainMaterial};
    use crate::{
        FEATURE_ALBEDO_TEXTURE, FEATURE_SPLAT_MAP, FEATURE_VERTEX_COLORS, Material,
        PipelineAlphaMode, ShaderKind,
    };
    use scenekit_core::{Color, TextureId};

    #[test]
    fn terrain_pipeline_routes_splat_features() {
        let bare = TerrainMaterial::default_palette();
        assert!(bare.pipeline_key().has_feature(FEATURE_VERTEX_COLORS));
        assert!(!bare.pipeline_key().has_feature(FEATURE_SPLAT_MAP));
        assert_eq!(bare.pipeline_key().shader, ShaderKind::Terrain);
        assert_eq!(bare.pipeline_key().alpha, PipelineAlphaMode::Opaque);
        assert!(!bare.is_transparent());
        assert!(bare.double_sided());
        assert_eq!(bare.alpha_cutoff(), None);

        let textured = bare
            .with_splat_texture(TextureId::new(4))
            .with_detail_texture(TextureId::new(9));
        assert!(textured.pipeline_key().has_feature(FEATURE_SPLAT_MAP));
        assert!(textured.pipeline_key().has_feature(FEATURE_ALBEDO_TEXTURE));
    }

    #[test]
    fn layers_clamp_and_order() {
        let tuned = SplatLayerDesc::new(Color::WHITE, 9.0, -2.0);
        assert_eq!((tuned.roughness, tuned.tiling), (1.0, 0.0));
        let defaults = SplatLayerDesc::defaults();
        assert_eq!(defaults.len(), 4);
        assert_ne!(defaults[0].albedo, defaults[1].albedo);
    }
}
