use scenekit_core::Color;

use crate::traits::double_sided_bit;
use crate::{
    AlphaMode, FEATURE_ALBEDO_TEXTURE, FEATURE_FLIPBOOK, FEATURE_SIZE_ATTENUATION,
    FEATURE_SOFT_PARTICLES, Material, PipelineAlphaMode, PipelineKey, ShaderKind,
};

/// 粒子渲染的混合行为。
///
/// 粒子通常按 alpha 混合，但加性辉光累积也是常见选择；两者会各自构建
/// 不同的管线。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ParticleBlend {
    /// 标准 alpha 混合（`src * alpha + dst * (1 - alpha)`）。
    #[default]
    Alpha,
    /// 加性混合（`src + dst`），用于辉光、火花和魔法效果。
    Additive,
}

impl ParticleBlend {
    /// 返回此混合是否应排入透明通道。
    #[inline]
    pub const fn is_transparent(self) -> bool {
        matches!(self, Self::Alpha | Self::Additive)
    }
}

/// 粒子图集采样的翻页动画参数。
///
/// 翻页动画把粒子纹理视为均匀的帧网格；每帧渲染器将粒子年龄映射到一个
/// 网格单元。编辑图集时，请与 `scenekit-texture` 的 `FlipbookGrid` 数据
/// 配对使用网格。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FlipbookParams {
    /// 网格列数。
    pub columns: u32,
    /// 网格行数。
    pub rows: u32,
    /// 动画停止前使用的帧数；`0` 表示选取 `columns * rows`。
    pub frame_count: u32,
    /// 每秒帧数。
    pub fps: f32,
    /// 采样到最后一帧后重新开始动画。
    pub looping: bool,
}

impl FlipbookParams {
    /// 创建覆盖整个网格的翻页参数。
    #[inline]
    pub const fn full(columns: u32, rows: u32, fps: f32) -> Self {
        Self {
            columns,
            rows,
            frame_count: 0,
            fps,
            looping: true,
        }
    }

    /// 返回钳位到网格后的有效帧数。
    #[inline]
    pub const fn effective_frame_count(&self) -> u32 {
        let grid = self.columns * self.rows;
        if grid == 0 {
            0
        } else if self.frame_count == 0 || self.frame_count > grid {
            grid
        } else {
            self.frame_count
        }
    }

    /// 返回给定粒子年龄（秒）采样的帧。
    #[inline]
    pub fn frame_at(&self, age: f32) -> u32 {
        let frames = self.effective_frame_count();
        if frames == 0 || self.fps <= 0.0 {
            return 0;
        }
        let frame = (age * self.fps) as u32;
        if self.looping {
            frame % frames
        } else {
            frame.min(frames - 1)
        }
    }
}

/// v1.7 粒子绘制路径的 CPU 端粒子材质描述。
///
/// 粒子渲染器会将它打包进共享的材质 uniform 块，并为柔化精灵采样绑定
/// 可选纹理。逐实例的粒子颜色随实例缓冲区传递；`color` 作为色调。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParticleMaterial {
    /// 乘以实例颜色和纹理的色调颜色。
    pub color: Color,
    /// 精灵纹理；`None` 绑定默认的白色纹理。
    pub texture: Option<TextureIdRef>,
    /// 在绑定纹理上的翻页动画。
    pub flipbook: Option<FlipbookParams>,
    /// 柔边淡出（填充精灵边缘；实际的深度图柔化需要一个场景深度绑定，
    /// 计划在后续版本推出）。
    pub soft_particles: bool,
    /// 世界空间尺寸是否随距离衰减。
    ///
    /// v1.7 粒子 WGSL 始终渲染世界空间尺寸；此标志是给工具用的、镜像进
    /// 管线 key 的 CPU 元数据。
    pub size_attenuation: bool,
    /// Alpha 行为。
    pub alpha_mode: AlphaMode,
    /// 混合行为。
    pub blend: ParticleBlend,
}

// `TextureId` is re-imported through `scenekit_core`; alias keeps the doc
// signature short in published docs.
use scenekit_core::TextureId as TextureIdRef;

impl ParticleMaterial {
    /// 创建默认的 alpha 混合白色粒子材质。
    #[inline]
    pub const fn new() -> Self {
        Self {
            color: Color::WHITE,
            texture: None,
            flipbook: None,
            soft_particles: false,
            size_attenuation: true,
            alpha_mode: AlphaMode::Blend,
            blend: ParticleBlend::Alpha,
        }
    }

    /// 返回带色调颜色的此材质。
    #[inline]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 返回带精灵纹理的此材质。
    #[inline]
    pub fn with_texture(mut self, texture: Option<TextureIdRef>) -> Self {
        self.texture = texture;
        self
    }

    /// 返回带翻页参数的此材质。
    #[inline]
    pub fn with_flipbook(mut self, flipbook: Option<FlipbookParams>) -> Self {
        self.flipbook = flipbook;
        self
    }

    /// 返回采用加性混合的此材质。
    #[inline]
    pub const fn additively_blended(mut self) -> Self {
        self.blend = ParticleBlend::Additive;
        self
    }

    /// 返回此材质状态对应的渲染器特性位。
    #[inline]
    pub fn feature_bits(&self) -> u64 {
        let mut bits = double_sided_bit(true);
        if self.texture.is_some() {
            bits |= FEATURE_ALBEDO_TEXTURE;
        }
        if self.flipbook.is_some() {
            bits |= FEATURE_FLIPBOOK;
        }
        if self.soft_particles {
            bits |= FEATURE_SOFT_PARTICLES;
        }
        if self.size_attenuation {
            bits |= FEATURE_SIZE_ATTENUATION;
        }
        bits
    }
}

impl Default for ParticleMaterial {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Material for ParticleMaterial {
    #[inline]
    fn pipeline_key(&self) -> PipelineKey {
        let alpha = match self.blend {
            ParticleBlend::Additive => PipelineAlphaMode::Blend,
            ParticleBlend::Alpha => self.alpha_mode.pipeline_alpha(),
        };
        PipelineKey::new(ShaderKind::Particles, alpha, self.feature_bits())
    }

    #[inline]
    fn is_transparent(&self) -> bool {
        self.blend.is_transparent() || self.alpha_mode.is_transparent()
    }

    /// 粒子精灵是朝向相机的四边形；背面可见。
    #[inline]
    fn double_sided(&self) -> bool {
        true
    }

    #[inline]
    fn alpha_cutoff(&self) -> Option<f32> {
        self.alpha_mode.cutoff()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipbook_frame_count_and_frames_track_age() {
        let flip = FlipbookParams::full(2, 2, 4.0);
        assert_eq!(flip.effective_frame_count(), 4);
        assert_eq!(flip.frame_at(0.0), 0);
        assert_eq!(flip.frame_at(0.26), 1);
        assert_eq!(flip.frame_at(1.5), 2, "looping wraps");
    }

    #[test]
    fn particle_material_reports_particle_pipeline_bits() {
        let material = ParticleMaterial::new()
            .with_texture(Some(TextureIdRef::new(3)))
            .with_flipbook(Some(FlipbookParams::full(4, 4, 8.0)));
        let bits = material.feature_bits();
        assert!(bits & FEATURE_FLIPBOOK != 0);
        assert!(bits & FEATURE_ALBEDO_TEXTURE != 0);
        let key = material.pipeline_key();
        assert!(matches!(key.shader, ShaderKind::Particles));
        assert!(material.is_transparent());
    }
}
