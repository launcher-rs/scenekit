use std::collections::HashMap;

use scenekit_core::{Color, LightId, MaterialId, MeshId, TextureId, ValidationError};
use scenekit_light::{
    AmbientLight, AreaLight, DirectionalLight, HemisphereLight, LightProbe, PointLight, SpotLight,
};
use scenekit_material::{
    AlphaMode, LambertMaterial, Material, NormalMaterial, PbrMaterial, PhysicalMaterial,
    PipelineKey, ToonMaterial, UnlitMaterial, WireframeMaterial,
};
use scenekit_math::{Aabb, Mat4, Vec2, Vec3, Vec4};
use scenekit_mesh::Geometry;
use scenekit_texture::{
    AddressMode, CompareFunction, FilterMode, Sampler, Texture2D, Texture3D, TextureCube,
    TextureFormat,
};
use wgpu::util::DeviceExt;

#[cfg(feature = "environment")]
use crate::environment_slots::EnvironmentSlot;

/// v0.6 渲染器使用的交错式 GPU 顶点布局。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PackedVertex {
    /// 顶点位置。
    pub position: [f32; 3],
    /// 顶点法线。
    pub normal: [f32; 3],
    /// 主纹理坐标。
    pub uv: [f32; 2],
    /// 顶点颜色。
    pub color: [f32; 4],
    /// 切线向量与手性。
    pub tangent: [f32; 4],
}

impl PackedVertex {
    /// 返回 wgpu 顶点缓冲区布局。
    pub const fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
            0 => Float32x3,
            1 => Float32x3,
            2 => Float32x2,
            3 => Float32x4,
            4 => Float32x4
        ];
        wgpu::VertexBufferLayout {
            array_stride: core::mem::size_of::<PackedVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRIBUTES,
        }
    }
}

/// 蒙皮顶点的每顶点关节索引与权重，占用第二个顶点缓冲槽。
///
/// `PackedVertex` 的字节布局是拾取路径与打包测试依赖的契约，所以蒙皮属性
/// 单独成缓冲，只在 `SkinningAttributes::matches(vertex_count)` 成立时上传。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkinVertex {
    /// 四个关节索引。
    pub joints: [u16; 4],
    /// 与关节索引对应的权重，调用方应归一化为总和 1。
    pub weights: [f32; 4],
}

impl SkinVertex {
    /// 由每顶点蒙皮属性打包出 GPU 顶点流。
    pub fn from_attributes(attributes: &scenekit_mesh::SkinningAttributes) -> Vec<Self> {
        attributes
            .joints
            .iter()
            .zip(attributes.weights.iter())
            .map(|(joints, weights)| Self {
                joints: *joints,
                weights: *weights,
            })
            .collect()
    }

    /// 返回蒙皮属性顶点缓冲的 wgpu 布局（属性槽 5 与 6）。
    ///
    /// 从 5 起而不是 4：`PackedVertex` 已占到 @location(4) 的切线，两个缓冲
    /// 共享同一套顶点属性槽位号，撞位会让管线创建直接校验失败。
    pub const fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
            wgpu::vertex_attr_array![5 => Uint16x4, 6 => Float32x4];
        wgpu::VertexBufferLayout {
            array_stride: core::mem::size_of::<SkinVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRIBUTES,
        }
    }
}

/// 为打包几何体选择的索引类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GpuIndexFormat {
    /// 16 位索引缓冲区。
    Uint16,
    /// 32 位索引缓冲区。
    Uint32,
}

impl GpuIndexFormat {
    /// 返回对应的 wgpu 索引格式。
    #[inline]
    pub const fn to_wgpu(self) -> wgpu::IndexFormat {
        match self {
            Self::Uint16 => wgpu::IndexFormat::Uint16,
            Self::Uint32 => wgpu::IndexFormat::Uint32,
        }
    }
}

/// 已在 CPU 端打包、可供 GPU 上传的几何体。
#[derive(Clone, Debug, PartialEq)]
pub struct PackedGeometry {
    /// 交错排列的顶点。
    pub vertices: Vec<PackedVertex>,
    /// 按 `index_format` 存放的原始索引字节。
    pub index_bytes: Vec<u8>,
    /// 索引数量。
    pub index_count: u32,
    /// 索引存储格式。
    pub index_format: GpuIndexFormat,
    /// 局部空间的几何体范围。
    pub aabb: Aabb,
}

/// 已上传的 GPU 网格缓冲区。
#[derive(Debug)]
pub struct GpuMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    packed: PackedGeometry,
}

impl GpuMesh {
    /// 从已上传的缓冲区构建网格（环境槽位）。
    #[cfg(feature = "environment")]
    #[inline]
    pub(crate) const fn from_buffers(
        vertex_buffer: wgpu::Buffer,
        index_buffer: wgpu::Buffer,
        packed: PackedGeometry,
    ) -> Self {
        Self {
            vertex_buffer,
            index_buffer,
            packed,
        }
    }

    /// 返回顶点缓冲区。
    #[inline]
    pub const fn vertex_buffer(&self) -> &wgpu::Buffer {
        &self.vertex_buffer
    }

    /// 返回索引缓冲区。
    #[inline]
    pub const fn index_buffer(&self) -> &wgpu::Buffer {
        &self.index_buffer
    }

    /// 返回打包后的几何体元数据。
    #[inline]
    pub const fn packed(&self) -> &PackedGeometry {
        &self.packed
    }
}

/// 渲染器端的材质注册表条目。
#[derive(Clone, Debug, PartialEq)]
pub enum RendererMaterial {
    /// 金属度-粗糙度材质。
    Pbr(PbrMaterial),
    /// 高级物理材质。
    Physical(PhysicalMaterial),
    /// 恒定颜色的无光照材质。
    Unlit(UnlitMaterial),
    /// 漫反射 Lambert 材质。
    Lambert(LambertMaterial),
    /// 卡通着色材质。
    Toon(ToonMaterial),
    /// 线框/调试预览材质。
    Wireframe(WireframeMaterial),
    /// 法线可视化材质。
    Normal(NormalMaterial),
}

impl RendererMaterial {
    /// 返回材质管线键。
    #[inline]
    pub fn pipeline_key(&self) -> PipelineKey {
        match self {
            Self::Pbr(material) => material.pipeline_key(),
            Self::Physical(material) => material.pipeline_key(),
            Self::Unlit(material) => material.pipeline_key(),
            Self::Lambert(material) => material.pipeline_key(),
            Self::Toon(material) => material.pipeline_key(),
            Self::Wireframe(material) => material.pipeline_key(),
            Self::Normal(material) => material.pipeline_key(),
        }
    }

    /// 返回该材质是否应与透明绘制一起进行深度排序。
    #[inline]
    pub fn is_transparent(&self) -> bool {
        match self {
            Self::Pbr(material) => material.is_transparent(),
            Self::Physical(material) => material.is_transparent(),
            Self::Unlit(material) => material.is_transparent(),
            Self::Lambert(material) => material.is_transparent(),
            Self::Toon(material) => material.is_transparent(),
            Self::Wireframe(material) => material.is_transparent(),
            Self::Normal(material) => material.is_transparent(),
        }
    }

    /// 返回稳定的 v1 渲染器路径所用的基础预览颜色。
    #[inline]
    pub fn preview_color(&self) -> Color {
        match self {
            Self::Pbr(material) => material.albedo,
            Self::Physical(material) => material.base.albedo,
            Self::Unlit(material) => material.color,
            Self::Lambert(material) => material.color,
            Self::Toon(material) => material.color,
            Self::Wireframe(material) => Color {
                a: material.opacity,
                ..material.color
            },
            Self::Normal(_) => Color::WHITE,
        }
    }

    /// 为共享的 v1 预览着色器返回一个紧凑的着色器族编码。
    #[inline]
    pub fn preview_shader_code(&self) -> f32 {
        use crate::material::{
            FAMILY_LAMBERT, FAMILY_NORMAL, FAMILY_PBR, FAMILY_PHYSICAL, FAMILY_TOON, FAMILY_UNLIT,
            FAMILY_WIREFRAME,
        };
        match self {
            Self::Pbr(_) => FAMILY_PBR,
            Self::Physical(_) => FAMILY_PHYSICAL,
            Self::Unlit(_) => FAMILY_UNLIT,
            Self::Lambert(_) => FAMILY_LAMBERT,
            Self::Toon(_) => FAMILY_TOON,
            Self::Wireframe(_) => FAMILY_WIREFRAME,
            Self::Normal(_) => FAMILY_NORMAL,
        }
    }
}

/// 渲染器端的纹理元数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuTexture {
    /// 纹理宽度。
    pub width: u32,
    /// 纹理高度。
    pub height: u32,
    /// CPU 纹理格式。
    pub format: TextureFormat,
    /// 对应的 wgpu 纹理格式（若受支持）。
    pub wgpu_format: Option<wgpu::TextureFormat>,
    /// 采样器元数据。
    pub sampler: Sampler,
    /// CPU 纹理中存储的 mip 层级数。
    pub mip_levels: u32,
}

/// `GpuMaterial` 使用的纹理元数据存储。
pub type TextureStore = HashMap<TextureId, GpuTexture>;

/// 渲染器端的光源注册表条目。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RendererLight {
    /// 环境光。
    Ambient(AmbientLight),
    /// 平行光。
    Directional(DirectionalLight),
    /// 点光源。
    Point(PointLight),
    /// 聚光灯。
    Spot(SpotLight),
    /// 半球渐变光。
    Hemisphere(HemisphereLight),
    /// 矩形面光源。
    Area(AreaLight),
    /// 球谐光照探针。
    Probe(LightProbe),
}

/// 由场景节点生成的可见绘制提交。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawSubmission {
    /// 网格资源 ID。
    pub mesh_id: MeshId,
    /// 材质资源 ID。
    pub material_id: MaterialId,
    /// 节点世界变换。
    pub world_matrix: Mat4,
    /// 用于剔除的世界空间范围。
    pub world_aabb: Aabb,
    /// 相机位置到包围盒中心的距离。
    pub distance_to_camera: f32,
    /// 该绘制是否需要透明排序。
    pub transparent: bool,
    /// 稳定的渲染顺序。
    pub render_order: u32,
}

/// 着色器节点材质的渲染器本地注册槽位（scenekit v1.6.0 "Shader Nodes And
/// Node Materials"）。
///
/// 节点材质不属于 [`RendererMaterial`]：`collect_visible_draws` 为内置枚举
/// 保留 `material(id)` 语义，而节点产物通过并行的 [`GpuScene::node_material`]
/// 查找来解析。该槽位携带生成的 WGSL 模块（管线标识）以及打包进共享材质
/// uniform 缓冲区的 CPU 状态。
#[derive(Clone, Debug)]
pub struct NodeMaterialSlot {
    /// 已校验节点图的 FNV-1a 哈希；用作 `ShaderKind::Custom` 管线标识
    /// 和节点管线缓存键。
    pub shader_hash: u64,
    /// 为该图生成的 WGSL 模块（顶点 + 片元阶段）。
    pub wgsl_source: String,
    /// 通过纹理注册表解析的漫反射纹理；`None` 绑定默认的
    /// 白色纹理。
    pub texture: Option<TextureId>,
    /// 实时基础颜色（线性 RGBA）。
    pub base_color: Color,
    /// 实时自发光颜色（线性 RGB）。
    pub emissive: Vec3,
    /// 实时金属度系数。
    pub metallic: f32,
    /// 实时粗糙度系数。
    pub roughness: f32,
    /// alpha 测试截断值；禁用 alpha 测试时为负。
    pub alpha_cutoff: f32,
    /// 透明模式；同时也是透明通道的排序依据。
    pub alpha_mode: AlphaMode,
    /// 双面管线位。
    pub double_sided: bool,
    /// 渲染器 feature 位（节点图位加上纹理/双面传播），馈入管线根。
    pub feature_bits: u64,
}

impl NodeMaterialSlot {
    /// 该绘制是否应排入透明通道。
    #[inline]
    pub const fn is_transparent(&self) -> bool {
        match self.alpha_mode {
            AlphaMode::Blend => true,
            AlphaMode::Opaque | AlphaMode::Mask(_) => false,
        }
    }
}

/// 渲染器持有的 GPU 场景资源与 CPU 元数据。
#[derive(Debug, Default)]
pub struct GpuScene {
    meshes: HashMap<MeshId, GpuMesh>,
    materials: HashMap<MaterialId, RendererMaterial>,
    textures: TextureStore,
    lights: HashMap<LightId, RendererLight>,
    shader_nodes: HashMap<MaterialId, NodeMaterialSlot>,
    #[cfg(feature = "environment")]
    environments: HashMap<MaterialId, EnvironmentSlot>,
}

impl GpuScene {
    /// 创建一个空的 GPU 场景注册表。
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// 将几何体打包为渲染器的交错顶点/索引布局。
    pub fn pack_geometry(geometry: &Geometry) -> Result<PackedGeometry, ValidationError> {
        geometry.validate()?;
        let vertex_count = geometry.positions.len();
        let mut vertices = Vec::with_capacity(vertex_count);
        for index in 0..vertex_count {
            let position = geometry.positions[index];
            let normal = geometry.normals.get(index).copied().unwrap_or(Vec3::Y);
            let uv = geometry.uvs.get(index).copied().unwrap_or(Vec2::ZERO);
            let color = geometry.colors.get(index).copied().unwrap_or(Color::WHITE);
            let tangent = geometry
                .tangents
                .get(index)
                .copied()
                .unwrap_or(Vec4::new(1.0, 0.0, 0.0, 1.0));
            vertices.push(PackedVertex {
                position: [position.x, position.y, position.z],
                normal: [normal.x, normal.y, normal.z],
                uv: [uv.x, uv.y],
                color: color.to_array(),
                tangent: [tangent.x, tangent.y, tangent.z, tangent.w],
            });
        }

        let source_indices: Vec<u32> = if geometry.indices.is_empty() {
            (0..vertex_count as u32).collect()
        } else {
            geometry.indices.clone()
        };
        let can_use_u16 = vertex_count <= u16::MAX as usize
            && source_indices.iter().all(|index| *index <= u16::MAX as u32);
        let (index_bytes, index_format) = if can_use_u16 {
            let indices: Vec<u16> = source_indices.iter().map(|index| *index as u16).collect();
            (
                bytemuck::cast_slice(&indices).to_vec(),
                GpuIndexFormat::Uint16,
            )
        } else {
            (
                bytemuck::cast_slice(source_indices.as_slice()).to_vec(),
                GpuIndexFormat::Uint32,
            )
        };

        Ok(PackedGeometry {
            vertices,
            index_bytes,
            index_count: source_indices.len() as u32,
            index_format,
            aabb: geometry.aabb(),
        })
    }

    /// 上传并存储一个网格。
    pub fn register_mesh(
        &mut self,
        device: &wgpu::Device,
        mesh_id: MeshId,
        geometry: &Geometry,
    ) -> Result<(), ValidationError> {
        if mesh_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        let packed = Self::pack_geometry(geometry)?;
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scenekit.mesh.vertices"),
            contents: bytemuck::cast_slice(packed.vertices.as_slice()),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scenekit.mesh.indices"),
            contents: packed.index_bytes.as_slice(),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.meshes.insert(
            mesh_id,
            GpuMesh {
                vertex_buffer,
                index_buffer,
                packed,
            },
        );
        Ok(())
    }

    /// 注册一个 PBR 材质。
    pub fn register_pbr_material(
        &mut self,
        material_id: MaterialId,
        material: &PbrMaterial,
    ) -> Result<(), ValidationError> {
        self.register_material(material_id, RendererMaterial::Pbr(material.clone()))
    }

    /// 注册一个物理材质。
    pub fn register_physical_material(
        &mut self,
        material_id: MaterialId,
        material: &PhysicalMaterial,
    ) -> Result<(), ValidationError> {
        self.register_material(material_id, RendererMaterial::Physical(material.clone()))
    }

    /// 注册一个无光照材质。
    pub fn register_unlit_material(
        &mut self,
        material_id: MaterialId,
        material: &UnlitMaterial,
    ) -> Result<(), ValidationError> {
        self.register_material(material_id, RendererMaterial::Unlit(material.clone()))
    }

    /// 注册一个 Lambert 材质。
    pub fn register_lambert_material(
        &mut self,
        material_id: MaterialId,
        material: &LambertMaterial,
    ) -> Result<(), ValidationError> {
        self.register_material(material_id, RendererMaterial::Lambert(material.clone()))
    }

    /// 注册一个卡通材质。
    pub fn register_toon_material(
        &mut self,
        material_id: MaterialId,
        material: &ToonMaterial,
    ) -> Result<(), ValidationError> {
        self.register_material(material_id, RendererMaterial::Toon(material.clone()))
    }

    /// 注册一个线框预览材质。
    pub fn register_wireframe_material(
        &mut self,
        material_id: MaterialId,
        material: &WireframeMaterial,
    ) -> Result<(), ValidationError> {
        self.register_material(material_id, RendererMaterial::Wireframe(*material))
    }

    /// 注册一个法线可视化材质。
    pub fn register_normal_material(
        &mut self,
        material_id: MaterialId,
        material: &NormalMaterial,
    ) -> Result<(), ValidationError> {
        self.register_material(material_id, RendererMaterial::Normal(*material))
    }

    /// 注册一个渲染器材质。
    pub fn register_material(
        &mut self,
        material_id: MaterialId,
        material: RendererMaterial,
    ) -> Result<(), ValidationError> {
        if material_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        self.materials.insert(material_id, material);
        Ok(())
    }

    /// 注册已校验的 2D 纹理元数据与采样器状态。
    pub fn register_texture2d(
        &mut self,
        texture_id: TextureId,
        texture: &Texture2D,
        sampler: Sampler,
    ) -> Result<(), ValidationError> {
        if texture_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        texture.validate()?;
        self.textures.insert(
            texture_id,
            GpuTexture {
                width: texture.width,
                height: texture.height,
                format: texture.format,
                wgpu_format: to_wgpu_texture_format(texture.format),
                sampler,
                mip_levels: texture.mip_levels.max(1),
            },
        );
        Ok(())
    }

    /// 注册已校验的立方体贴图纹理元数据与采样器状态。
    pub fn register_texture_cube(
        &mut self,
        texture_id: TextureId,
        texture: &TextureCube,
        sampler: Sampler,
    ) -> Result<(), ValidationError> {
        if texture_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        texture.validate()?;
        self.textures.insert(
            texture_id,
            GpuTexture {
                width: texture.size,
                height: texture.size,
                format: texture.format,
                wgpu_format: to_wgpu_texture_format(texture.format),
                sampler,
                mip_levels: texture.mip_levels.max(1),
            },
        );
        Ok(())
    }

    /// 注册已校验的 3D 纹理元数据与采样器状态。
    pub fn register_texture3d(
        &mut self,
        texture_id: TextureId,
        texture: &Texture3D,
        sampler: Sampler,
    ) -> Result<(), ValidationError> {
        if texture_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        texture.validate()?;
        self.textures.insert(
            texture_id,
            GpuTexture {
                width: texture.width,
                height: texture.height,
                format: texture.format,
                wgpu_format: to_wgpu_texture_format(texture.format),
                sampler,
                mip_levels: texture.mip_levels.max(1),
            },
        );
        Ok(())
    }

    /// 注册一个光源。
    pub fn register_light(
        &mut self,
        light_id: LightId,
        light: RendererLight,
    ) -> Result<(), ValidationError> {
        if light_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        self.lights.insert(light_id, light);
        Ok(())
    }

    /// 从注册表中移除一个网格。
    #[inline]
    pub fn unregister_mesh(&mut self, mesh_id: MeshId) -> bool {
        self.meshes.remove(&mesh_id).is_some()
    }

    /// 从注册表中移除一个材质。
    #[inline]
    pub fn unregister_material(&mut self, material_id: MaterialId) -> bool {
        self.materials.remove(&material_id).is_some()
    }

    /// 从注册表中移除一个着色器节点材质槽位。
    #[inline]
    pub fn unregister_node_material(&mut self, material_id: MaterialId) -> bool {
        self.shader_nodes.remove(&material_id).is_some()
    }

    /// 注册一个已校验的着色器节点材质槽位。
    ///
    /// # 错误
    /// 材质 id 为空时返回 `InvalidId`。
    pub fn register_node_material(
        &mut self,
        material_id: MaterialId,
        slot: NodeMaterialSlot,
    ) -> Result<(), ValidationError> {
        if material_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        self.shader_nodes.insert(material_id, slot);
        Ok(())
    }

    /// 返回以 `material_id` 注册的着色器节点槽位。
    #[inline]
    pub fn node_material(&self, material_id: MaterialId) -> Option<&NodeMaterialSlot> {
        self.shader_nodes.get(&material_id)
    }

    /// 已注册着色器节点材质的数量。
    #[inline]
    pub fn node_material_count(&self) -> usize {
        self.shader_nodes.len()
    }

    /// 注册一个环境槽位（scenekit v1.8.0 `environment` feature）。
    ///
    /// # 错误
    /// 材质 id 为空时返回 `InvalidId`。
    #[cfg(feature = "environment")]
    pub(crate) fn register_environment(
        &mut self,
        material_id: MaterialId,
        slot: crate::environment_slots::EnvironmentSlot,
    ) -> Result<(), ValidationError> {
        if material_id.is_null() {
            return Err(ValidationError::InvalidId);
        }
        self.environments.insert(material_id, slot);
        Ok(())
    }

    /// 返回以 `material_id` 注册的环境槽位。
    #[cfg(feature = "environment")]
    #[inline]
    pub(crate) fn environment(&self, material_id: MaterialId) -> Option<&EnvironmentSlot> {
        self.environments.get(&material_id)
    }

    /// 已注册环境槽位的数量。
    #[cfg(feature = "environment")]
    #[inline]
    pub fn environment_count(&self) -> usize {
        self.environments.len()
    }

    /// 从注册表中移除一个环境槽位。
    #[cfg(feature = "environment")]
    #[inline]
    pub fn unregister_environment(&mut self, material_id: MaterialId) -> bool {
        self.environments.remove(&material_id).is_some()
    }

    /// 迭代已注册的环境槽位（绑定组重建）。
    #[cfg(feature = "environment")]
    pub(crate) fn environments(&self) -> impl Iterator<Item = (&MaterialId, &EnvironmentSlot)> {
        self.environments.iter()
    }

    /// 从注册表中移除一个纹理元数据条目。
    #[inline]
    pub fn unregister_texture(&mut self, texture_id: TextureId) -> bool {
        self.textures.remove(&texture_id).is_some()
    }

    /// 从注册表中移除一个光源。
    #[inline]
    pub fn unregister_light(&mut self, light_id: LightId) -> bool {
        self.lights.remove(&light_id).is_some()
    }

    /// 清除所有网格资源。
    #[inline]
    pub fn clear_meshes(&mut self) {
        self.meshes.clear();
    }

    /// 清除所有材质资源。
    #[inline]
    pub fn clear_materials(&mut self) {
        self.materials.clear();
        self.shader_nodes.clear();
        #[cfg(feature = "environment")]
        self.environments.clear();
    }

    /// 清除所有纹理元数据。
    #[inline]
    pub fn clear_textures(&mut self) {
        self.textures.clear();
    }

    /// 清除所有光源资源。
    #[inline]
    pub fn clear_lights(&mut self) {
        self.lights.clear();
    }

    /// 按 ID 返回一个网格。
    #[inline]
    pub fn mesh(&self, mesh_id: MeshId) -> Option<&GpuMesh> {
        self.meshes.get(&mesh_id)
    }

    /// 按 ID 返回一个材质。
    #[inline]
    pub fn material(&self, material_id: MaterialId) -> Option<&RendererMaterial> {
        self.materials.get(&material_id)
    }

    /// 按 ID 返回纹理元数据。
    #[inline]
    pub fn texture(&self, texture_id: TextureId) -> Option<&GpuTexture> {
        self.textures.get(&texture_id)
    }

    /// 返回已注册的纹理元数据。
    #[inline]
    pub const fn textures(&self) -> &TextureStore {
        &self.textures
    }

    /// 返回已注册的光源。
    #[inline]
    pub fn lights(&self) -> impl Iterator<Item = (&LightId, &RendererLight)> {
        self.lights.iter()
    }

    /// 返回已注册光源的数量。
    #[inline]
    pub fn light_count(&self) -> usize {
        self.lights.len()
    }

    /// 返回已注册网格的数量。
    #[inline]
    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    /// 返回已注册材质的数量。
    #[inline]
    pub fn material_count(&self) -> usize {
        self.materials.len()
    }

    /// 返回网格顶点与索引缓冲区使用的大致 GPU 字节数。
    #[inline]
    pub fn geometry_memory_bytes(&self) -> u64 {
        self.meshes
            .values()
            .map(|mesh| {
                bytemuck::cast_slice::<PackedVertex, u8>(mesh.packed.vertices.as_slice()).len()
                    + mesh.packed.index_bytes.len()
            })
            .sum::<usize>() as u64
    }
}

/// 将 scenekit 纹理格式元数据转换为 wgpu 格式。
pub const fn to_wgpu_texture_format(format: TextureFormat) -> Option<wgpu::TextureFormat> {
    match format {
        TextureFormat::Rgba8Unorm => Some(wgpu::TextureFormat::Rgba8Unorm),
        TextureFormat::Rgba8UnormSrgb => Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        TextureFormat::Rgba16Float => Some(wgpu::TextureFormat::Rgba16Float),
        TextureFormat::Depth32Float => Some(wgpu::TextureFormat::Depth32Float),
        TextureFormat::Bc7RgbaUnorm => Some(wgpu::TextureFormat::Bc7RgbaUnorm),
        TextureFormat::Astc4x4RgbaUnorm => Some(wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::Unorm,
        }),
        TextureFormat::Etc2Rgba8Unorm => Some(wgpu::TextureFormat::Etc2Rgba8Unorm),
    }
}

/// 将采样器过滤模式转换为 wgpu 过滤模式。
pub const fn to_wgpu_filter_mode(filter: FilterMode) -> wgpu::FilterMode {
    match filter {
        FilterMode::Nearest => wgpu::FilterMode::Nearest,
        FilterMode::Linear => wgpu::FilterMode::Linear,
    }
}

/// 将采样器地址模式转换为 wgpu 地址模式。
pub const fn to_wgpu_address_mode(address: AddressMode) -> wgpu::AddressMode {
    match address {
        AddressMode::Repeat => wgpu::AddressMode::Repeat,
        AddressMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
        AddressMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
    }
}

/// 将可选的比较状态转换为 wgpu 比较状态。
pub const fn to_wgpu_compare(compare: Option<CompareFunction>) -> Option<wgpu::CompareFunction> {
    match compare {
        Some(CompareFunction::Less) => Some(wgpu::CompareFunction::Less),
        Some(CompareFunction::LessEqual) => Some(wgpu::CompareFunction::LessEqual),
        Some(CompareFunction::Greater) => Some(wgpu::CompareFunction::Greater),
        Some(CompareFunction::GreaterEqual) => Some(wgpu::CompareFunction::GreaterEqual),
        Some(CompareFunction::Equal) => Some(wgpu::CompareFunction::Equal),
        Some(CompareFunction::NotEqual) => Some(wgpu::CompareFunction::NotEqual),
        Some(CompareFunction::Always) => Some(wgpu::CompareFunction::Always),
        Some(CompareFunction::Never) => Some(wgpu::CompareFunction::Never),
        None => None,
    }
}
