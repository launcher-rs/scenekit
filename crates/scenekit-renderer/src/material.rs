use scenekit_core::Color;
use scenekit_material::{
    LambertMaterial, Material, NormalMaterial, PbrMaterial, PhysicalMaterial, ToonMaterial,
    UnlitMaterial, WireframeMaterial,
};
use scenekit_math::Vec3;

use crate::TextureStore;

/// 共享 v1 预览着色器的材质族编码 —— 唯一权威表。
///
/// `mesh_color.wgsl` 按 `0.5..1.5`、`1.5..2.5`、`2.5..3.5` 这类区间解读
/// `material.params.z`，因此 CPU 端的每个写入者（`GpuMaterial`、
/// `RendererMaterial::preview_shader_code`、`renderer::material_uniform`）
/// 都必须引用这些常量，否则同一材质在两条上传路径上会被着色成不同族。
pub(crate) const FAMILY_PBR: f32 = 0.0;
/// 物理族（clearcoat 等扩展）的编码。
pub(crate) const FAMILY_PHYSICAL: f32 = 1.0;
/// 无光照族的编码。
pub(crate) const FAMILY_UNLIT: f32 = 2.0;
/// Lambert 族的编码。
pub(crate) const FAMILY_LAMBERT: f32 = 3.0;
/// 卡通族的编码。
pub(crate) const FAMILY_TOON: f32 = 4.0;
/// 线框族的编码。
pub(crate) const FAMILY_WIREFRAME: f32 = 5.0;
/// 法线可视化族的编码。
pub(crate) const FAMILY_NORMAL: f32 = 6.0;

/// 内置 v0.6 材质路径共享的 GPU 就绪 uniform。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MaterialUniform {
    /// 线性 RGBA 中的基础颜色或漫反射颜色。
    pub base_color: [f32; 4],
    /// 自发光颜色和 alpha 截断值。
    pub emissive_cutoff: [f32; 4],
    /// 金属度、粗糙度、着色器类型和标志位。
    pub params: [f32; 4],
}

impl MaterialUniform {
    /// 从通用参数创建材质 uniform。
    #[inline]
    pub fn new(
        base_color: Color,
        emissive: Vec3,
        metallic: f32,
        roughness: f32,
        alpha_cutoff: Option<f32>,
        shader_kind: f32,
        feature_bits: u64,
    ) -> Self {
        Self {
            base_color: base_color.to_array(),
            emissive_cutoff: [
                emissive.x,
                emissive.y,
                emissive.z,
                alpha_cutoff.unwrap_or(-1.0),
            ],
            params: [
                metallic.clamp(0.0, 1.0),
                roughness.clamp(0.0, 1.0),
                shader_kind,
                feature_bits as f32,
            ],
        }
    }
}

/// 将 CPU 端材质描述桥接到渲染器拥有的 GPU 资源。
pub trait GpuMaterial: Material {
    /// 返回此材质族使用的绑定组布局。
    fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout
    where
        Self: Sized,
    {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scenekit.material.empty_layout"),
            entries: &[],
        })
    }

    /// 将材质状态序列化为 uniform 字节。
    fn to_uniform_bytes(&self) -> Vec<u8>;

    /// 为此材质创建绑定组。
    fn create_bind_group(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        _textures: &TextureStore,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scenekit.material.bind_group"),
            layout,
            entries: &[],
        })
    }
}

impl GpuMaterial for PbrMaterial {
    fn to_uniform_bytes(&self) -> Vec<u8> {
        let uniform = MaterialUniform::new(
            self.albedo,
            self.emissive,
            self.metallic,
            self.roughness,
            self.alpha_cutoff(),
            FAMILY_PBR,
            self.pipeline_key().feature_bits,
        );
        bytemuck::bytes_of(&uniform).to_vec()
    }
}

impl GpuMaterial for UnlitMaterial {
    fn to_uniform_bytes(&self) -> Vec<u8> {
        let uniform = MaterialUniform::new(
            self.color,
            Vec3::ZERO,
            0.0,
            1.0,
            self.alpha_cutoff(),
            FAMILY_UNLIT,
            self.pipeline_key().feature_bits,
        );
        bytemuck::bytes_of(&uniform).to_vec()
    }
}

impl GpuMaterial for LambertMaterial {
    fn to_uniform_bytes(&self) -> Vec<u8> {
        let uniform = MaterialUniform::new(
            self.color,
            self.emissive,
            0.0,
            1.0,
            self.alpha_cutoff(),
            FAMILY_LAMBERT,
            self.pipeline_key().feature_bits,
        );
        bytemuck::bytes_of(&uniform).to_vec()
    }
}

impl GpuMaterial for PhysicalMaterial {
    fn to_uniform_bytes(&self) -> Vec<u8> {
        let uniform = MaterialUniform::new(
            self.base.albedo,
            self.base.emissive,
            self.base.metallic,
            self.base.roughness,
            self.alpha_cutoff(),
            FAMILY_PHYSICAL,
            self.pipeline_key().feature_bits,
        );
        bytemuck::bytes_of(&uniform).to_vec()
    }
}

impl GpuMaterial for ToonMaterial {
    fn to_uniform_bytes(&self) -> Vec<u8> {
        let uniform = MaterialUniform::new(
            self.color,
            Vec3::ZERO,
            0.0,
            1.0,
            self.alpha_cutoff(),
            FAMILY_TOON,
            self.pipeline_key().feature_bits,
        );
        bytemuck::bytes_of(&uniform).to_vec()
    }
}

impl GpuMaterial for WireframeMaterial {
    fn to_uniform_bytes(&self) -> Vec<u8> {
        let uniform = MaterialUniform::new(
            Color {
                a: self.opacity,
                ..self.color
            },
            Vec3::ZERO,
            0.0,
            1.0,
            self.alpha_cutoff(),
            FAMILY_WIREFRAME,
            self.pipeline_key().feature_bits,
        );
        bytemuck::bytes_of(&uniform).to_vec()
    }
}

impl GpuMaterial for NormalMaterial {
    fn to_uniform_bytes(&self) -> Vec<u8> {
        let uniform = MaterialUniform::new(
            Color::WHITE,
            Vec3::ZERO,
            0.0,
            1.0,
            self.alpha_cutoff(),
            FAMILY_NORMAL,
            self.pipeline_key().feature_bits,
        );
        bytemuck::bytes_of(&uniform).to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RendererMaterial;

    fn family(bytes: &[u8]) -> f32 {
        bytemuck::from_bytes::<MaterialUniform>(bytes).params[2]
    }

    #[test]
    fn family_codes_agree_with_the_renderer_table() {
        let pbr = PbrMaterial::new();
        let physical = PhysicalMaterial::new();
        let unlit = UnlitMaterial::new();
        let lambert = LambertMaterial::new();
        let toon = ToonMaterial::new();
        let wireframe = WireframeMaterial::new();
        let normal = NormalMaterial::new();

        let cases = [
            (
                family(&pbr.to_uniform_bytes()),
                RendererMaterial::Pbr(pbr).preview_shader_code(),
            ),
            (
                family(&physical.to_uniform_bytes()),
                RendererMaterial::Physical(physical).preview_shader_code(),
            ),
            (
                family(&unlit.to_uniform_bytes()),
                RendererMaterial::Unlit(unlit).preview_shader_code(),
            ),
            (
                family(&lambert.to_uniform_bytes()),
                RendererMaterial::Lambert(lambert).preview_shader_code(),
            ),
            (
                family(&toon.to_uniform_bytes()),
                RendererMaterial::Toon(toon).preview_shader_code(),
            ),
            (
                family(&wireframe.to_uniform_bytes()),
                RendererMaterial::Wireframe(wireframe).preview_shader_code(),
            ),
            (
                family(&normal.to_uniform_bytes()),
                RendererMaterial::Normal(normal).preview_shader_code(),
            ),
        ];
        for (index, (bytes, preview)) in cases.into_iter().enumerate() {
            assert_eq!(bytes, preview, "variant {index} disagrees");
        }
    }

    #[test]
    fn family_codes_land_in_their_wgsl_bands() {
        // mesh_color.wgsl: 0.5..1.5 物理、1.5..2.5 无光照、2.5..3.5 Lambert。
        let physical = family(&PhysicalMaterial::new().to_uniform_bytes());
        assert!(
            physical > 0.5 && physical < 1.5,
            "physical must not read as {physical}"
        );
        let unlit = family(&UnlitMaterial::new().to_uniform_bytes());
        assert!(unlit > 1.5 && unlit < 2.5, "unlit must not be lit");
        let lambert = family(&LambertMaterial::new().to_uniform_bytes());
        assert!(
            lambert > 2.5 && lambert < 3.5,
            "lambert must keep its diffuse band"
        );
    }
}
