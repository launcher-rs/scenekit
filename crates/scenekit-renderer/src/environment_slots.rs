//! 环境槽位（scenekit v1.8.0 "Terrain, Sky, And Water"），位于
//! `environment` feature 之后。
//!
//! 环境材质（`scenekit-material` 的 terrain/sky/water 描述符）通过
//! [`crate::Renderer::register_environment`] 注册到每个 `MaterialId` 的槽位中。
//! 每个槽位携带 WGSL 着色器消费的预打包 128 字节 uniform、两个可绑定纹理，
//! 以及渲染器端几何体（用户打包的地形区块几何体，或内部生成的天穹/水面片块）。
//!
//! 槽位 uniform 使用各自的绑定组布局元组
//! `[frame @0, object @1, environment @2 (uniform-dynamic + 两个纹理
//! 视图 + 采样器), light @3]`；group 2 比共享的 64 字节材质 uniform 更宽，
//! 因此环境绘制绝不会与共享材质带混用。

use scenekit_core::TextureId;
use scenekit_math::{Aabb, Vec3};

use wgpu::util::DeviceExt;

use crate::gpu_scene::GpuMesh;

/// 一个打包环境绘制 uniform 的字节大小。
pub(crate) const ENV_UNIFORM_SIZE: usize = 128;
/// 默认环境绘制带容量。
pub(crate) const ENV_DRAW_CAPACITY: usize = 64;

/// 槽位尺寸占位类型：环境 uniform 打包进 128 字节的槽位。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct EnvUniformRaw {
    /// 128 字节的载荷。
    pub payload: [[f32; 4]; 8],
}

/// 环境绘制的 WGSL 管线族选择器。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum EnvironmentShaderKind {
    /// 高度渐变的天空背景（`sky_dome`）。
    Sky,
    /// splat 混合的地形表面（`terrain_splat`）。
    Terrain,
    /// 菲涅尔/泡沫水面（`water_surface`）。
    Water,
}

/// 一个已注册的环境绘制来源。
///
/// uniform 在注册时打包一次，因此每帧发出的字节完全相同；
/// 由动态带偏移量选取每次绘制的槽位。
#[derive(Debug)]
pub(crate) struct EnvironmentSlot {
    kind: EnvironmentShaderKind,
    uniform: [u8; ENV_UNIFORM_SIZE],
    textures: [Option<TextureId>; 2],
    mesh: GpuMesh,
    aabb: Aabb,
    transparent: bool,
}

impl EnvironmentSlot {
    /// 水面绘制是否使用 alpha 混合（仅用于诊断）。
    #[allow(dead_code)]
    pub(crate) const fn transparent_kind(&self) -> bool {
        self.transparent
    }
}

impl EnvironmentSlot {
    /// WGSL 管线族。
    #[inline]
    pub(crate) const fn kind(&self) -> EnvironmentShaderKind {
        self.kind
    }

    /// 打包后的 uniform 字节。
    #[inline]
    pub(crate) fn uniform(&self) -> &[u8] {
        &self.uniform
    }

    /// 可绑定纹理 `(primary, secondary)`；由布局决定其含义：地形用 splat/detail，
    /// 水用 reflection/refraction，天空两者都不用。
    #[inline]
    pub(crate) const fn textures(&self) -> [Option<TextureId>; 2] {
        self.textures
    }

    /// 该绘制所用的已打包渲染器网格。
    #[inline]
    pub(crate) fn mesh(&self) -> &GpuMesh {
        &self.mesh
    }

    /// 世界无关的包围盒，由剔除按节点进行变换。
    #[inline]
    pub(crate) const fn aabb(&self) -> Aabb {
        self.aabb
    }
}

/// 传给 [`crate::Renderer::register_environment`] 的环境载荷。
#[derive(Debug)]
pub enum EnvironmentMaterial<'a> {
    /// splat 地形：区块 + 材质状态及其打包的区块几何体
    ///（由 `scenekit-terrain` 构建）。
    Terrain(
        &'a scenekit_material::TerrainMaterial,
        &'a scenekit_mesh::Geometry,
    ),
    /// 天空背景天穹。
    Sky(&'a scenekit_material::SkyMaterial),
    /// 水面：材质状态加上 CPU 的 `scenekit-water` 波场，
    /// 其参数由 GPU 顶点阶段镜像复现。
    Water(
        &'a scenekit_material::WaterMaterial,
        &'a scenekit_water::WaveField,
    ),
}

/// 原始地形 uniform：打包的层颜色 + 每层 `(roughness, tiling,
/// has_detail, has_splat)`。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct TerrainUniformRaw {
    layer_colors: [[f32; 4]; 4],
    layer_params: [[f32; 4]; 4],
}

/// 原始天空 uniform：渐变端色 + 太阳 + 淡出带，补齐到 128
/// 字节。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct SkyUniformRaw {
    top_color: [f32; 4],
    horizon_color: [f32; 4],
    ground_color: [f32; 4],
    sun_params: [f32; 4],
    sun_color: [f32; 4],
    fade_params: [f32; 4],
    tail: [[f32; 4]; 2],
}

/// 原始水面 uniform：色调 + Gerstner 波行 + 泡沫/菲涅尔可调参数。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct WaterUniformRaw {
    deep_color: [f32; 4],
    shallow_color: [f32; 4],
    waves: [[f32; 4]; 4],
    params0: [f32; 4],
    params1: [f32; 4],
}

/// 打包地形 splat uniform。
fn pack_terrain_uniform(material: &scenekit_material::TerrainMaterial) -> [u8; ENV_UNIFORM_SIZE] {
    let mut raw = TerrainUniformRaw::default();
    for (index, layer) in material.layers.iter().enumerate() {
        raw.layer_colors[index] = layer.albedo.to_array();
        raw.layer_params[index] = [layer.roughness, layer.tiling, 0.0, 0.0];
    }
    raw.layer_params[0][2] = u8::from(material.detail_texture.is_some()) as f32;
    raw.layer_params[0][3] = u8::from(material.splat_texture.is_some()) as f32;
    pack_raw(&raw)
}

/// 打包天空 uniform。
fn pack_sky_uniform(material: &scenekit_material::SkyMaterial) -> [u8; ENV_UNIFORM_SIZE] {
    let direction = material.sun_direction.normalize();
    let raw = SkyUniformRaw {
        top_color: material.top_color.to_array(),
        horizon_color: material.horizon_color.to_array(),
        ground_color: material.ground_color.to_array(),
        sun_params: [
            direction.x,
            direction.y,
            direction.z,
            material.glare_strength,
        ],
        sun_color: material.sun_color.to_array(),
        fade_params: [
            material.fade_start,
            material.fade_range,
            u8::from(material.atmosphere) as f32,
            0.0,
        ],
        tail: [[0.0; 4]; 2],
    };
    pack_raw(&raw)
}

/// 从材质状态和 CPU 波场打包水面 uniform。
fn pack_water_uniform(
    material: &scenekit_material::WaterMaterial,
    waves: &scenekit_water::WaveField,
) -> [u8; ENV_UNIFORM_SIZE] {
    let mut raw = WaterUniformRaw {
        deep_color: material.deep_color.to_array(),
        shallow_color: material.shallow_color.to_array(),
        waves: [[0.0; 4]; 4],
        params0: [0.0; 4],
        params1: [0.0; 4],
    };
    for (index, wave) in waves.waves().iter().take(4).enumerate() {
        let direction = wave.direction.normalize();
        raw.waves[index] = [direction.x, direction.y, wave.steepness, wave.wavelength];
    }
    let wave_count = waves
        .waves()
        .iter()
        .take(4)
        .filter(|wave| wave.wavelength > 1.0e-4)
        .count() as f32;
    let (foam_threshold, foam_sharpness) = match material.foam_threshold {
        Some(threshold) => (threshold.clamp(0.0, 1.0), material.foam_sharpness.max(0.0)),
        None => (1.5, 0.0),
    };
    let reflection_strength = if material.reflection_texture.is_some() {
        material.reflection_strength
    } else {
        0.0
    };
    let refraction_strength = if material.refraction_texture.is_some() {
        material.refraction_strength
    } else {
        0.0
    };
    raw.params0 = [
        foam_threshold,
        foam_sharpness,
        material.base_reflectance,
        wave_count,
    ];
    raw.params1 = [reflection_strength, refraction_strength, 0.0, 0.0];
    pack_raw(&raw)
}

#[inline]
fn pack_raw<T>(raw: &T) -> [u8; ENV_UNIFORM_SIZE]
where
    T: bytemuck::Pod,
{
    let bytes: &[u8] = bytemuck::bytes_of(raw);
    assert!(
        bytes.len() <= ENV_UNIFORM_SIZE,
        "environment uniform overflowed the belt slot"
    );
    let mut slot = [0_u8; ENV_UNIFORM_SIZE];
    slot[..bytes.len()].copy_from_slice(bytes);
    slot
}

/// 为给定几何体打包并上传槽位网格。
fn build_slot(
    device: &wgpu::Device,
    kind: EnvironmentShaderKind,
    uniform: [u8; ENV_UNIFORM_SIZE],
    textures: [Option<TextureId>; 2],
    geometry: scenekit_mesh::Geometry,
    transparent: bool,
) -> Result<EnvironmentSlot, scenekit_core::ValidationError> {
    let packed = crate::gpu_scene::GpuScene::pack_geometry(&geometry)?;
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("scenekit.environment.vertices"),
        contents: bytemuck::cast_slice(packed.vertices.as_slice()),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("scenekit.environment.indices"),
        contents: packed.index_bytes.as_slice(),
        usage: wgpu::BufferUsages::INDEX,
    });
    let aabb = packed.aabb;
    let mesh = GpuMesh::from_buffers(vertex_buffer, index_buffer, packed);
    Ok(EnvironmentSlot {
        kind,
        uniform,
        textures,
        mesh,
        aabb,
        transparent,
    })
}

/// 从 splat 材质及其区块几何体构建一个地形槽位。
///
/// # 错误
/// 打包失败时返回几何体校验错误。
pub(crate) fn build_terrain_slot(
    device: &wgpu::Device,
    material: &scenekit_material::TerrainMaterial,
    geometry: &scenekit_mesh::Geometry,
) -> Result<EnvironmentSlot, scenekit_core::ValidationError> {
    let textures = [material.splat_texture, material.detail_texture];
    build_slot(
        device,
        EnvironmentShaderKind::Terrain,
        pack_terrain_uniform(material),
        textures,
        geometry.clone(),
        false,
    )
}

/// 基于内部生成的天穹几何体构建一个天空槽位。
///
/// # 错误
/// 打包失败时返回几何体校验错误。
pub(crate) fn build_sky_slot(
    device: &wgpu::Device,
    material: &scenekit_material::SkyMaterial,
) -> Result<EnvironmentSlot, scenekit_core::ValidationError> {
    build_slot(
        device,
        EnvironmentShaderKind::Sky,
        pack_sky_uniform(material),
        [None, None],
        sky_dome_geometry(32, 16),
        false,
    )
}

/// 基于内部生成的平面片块构建一个水面槽位；GPU 顶点阶段用 CPU 波场参数
/// 对其施加位移。
///
/// # 错误
/// 打包失败时返回几何体校验错误。
pub(crate) fn build_water_slot(
    device: &wgpu::Device,
    material: &scenekit_material::WaterMaterial,
    waves: &scenekit_water::WaveField,
) -> Result<EnvironmentSlot, scenekit_core::ValidationError> {
    let textures = [material.reflection_texture, material.refraction_texture];
    build_slot(
        device,
        EnvironmentShaderKind::Water,
        pack_water_uniform(material, waves),
        textures,
        water_patch_geometry(32),
        true,
    )
}

/// 生成一个半径为 1 的等距柱状投影天穹（第 0 行在 zenith 极点，
/// 经度从 `+x` 朝 `+z`）；通过节点变换进行缩放。
pub(crate) fn sky_dome_geometry(columns: u32, rows: u32) -> scenekit_mesh::Geometry {
    use scenekit_core::Color;
    use scenekit_math::float::{cos, sin};
    use scenekit_mesh::Geometry;

    let columns = columns.max(4);
    let rows = rows.max(3);
    let mut positions = Vec::with_capacity(((columns + 1) * (rows + 1)) as usize);
    let mut normals = Vec::with_capacity(positions.capacity());
    let mut uvs = Vec::with_capacity(positions.capacity());
    for row in 0..=rows {
        let v = row as f32 / rows as f32;
        let latitude = core::f32::consts::FRAC_PI_2 - v * core::f32::consts::PI;
        let horizontal = cos(latitude).max(0.0);
        for column in 0..=columns {
            let u = column as f32 / columns as f32;
            let longitude = u * core::f32::consts::TAU;
            let direction = Vec3::new(
                horizontal * cos(longitude),
                sin(latitude),
                horizontal * sin(longitude),
            );
            positions.push(direction);
            normals.push(direction);
            uvs.push(scenekit_math::Vec2::new(u, v));
        }
    }
    let mut indices = Vec::with_capacity((columns * rows * 6) as usize);
    let stride = (columns + 1) as i32;
    for row in 0..rows as i32 {
        for column in 0..columns as i32 {
            let top_left = row * stride + column;
            let top_right = top_left + 1;
            let bottom_left = top_left + stride;
            let bottom_right = bottom_left + 1;
            indices.extend([
                top_left as u32,
                bottom_left as u32,
                top_right as u32,
                top_right as u32,
                bottom_left as u32,
                bottom_right as u32,
            ]);
        }
    }
    let count = positions.len();
    Geometry {
        positions,
        normals,
        uvs,
        uvs2: Vec::new(),
        colors: vec![Color::WHITE; count],
        indices,
        tangents: Vec::new(),
    }
}

/// 生成顶点着色器对其施加位移的平面 `[−0.5, 0.5]²` 水面片块；
/// 节点变换提供位置、缩放（世界范围）和波幅缩放。
pub(crate) fn water_patch_geometry(segments: u32) -> scenekit_mesh::Geometry {
    use scenekit_core::Color;
    use scenekit_mesh::Geometry;
    let segments = segments.max(2);
    let mut positions = Vec::with_capacity((segments * segments) as usize);
    let mut normals = Vec::with_capacity(positions.capacity());
    let mut uvs = Vec::with_capacity(positions.capacity());
    for row in 0..segments {
        for column in 0..segments {
            let u = column as f32 / (segments - 1) as f32;
            let v = row as f32 / (segments - 1) as f32;
            positions.push(Vec3::new(u - 0.5, 0.0, v - 0.5));
            normals.push(Vec3::Y);
            uvs.push(scenekit_math::Vec2::new(u, v));
        }
    }
    let mut indices = Vec::with_capacity(((segments - 1) * (segments - 1) * 6) as usize);
    let stride = segments;
    for row in 0..segments - 1 {
        for column in 0..segments - 1 {
            let top_left = row * stride + column;
            let top_right = top_left + 1;
            let bottom_left = top_left + stride;
            let bottom_right = bottom_left + 1;
            indices.extend([
                top_left,
                bottom_left,
                top_right,
                top_right,
                bottom_left,
                bottom_right,
            ]);
        }
    }
    let count = positions.len();
    Geometry {
        positions,
        normals,
        uvs,
        uvs2: Vec::new(),
        colors: vec![Color::WHITE; count],
        indices,
        tangents: Vec::new(),
    }
}

/// 环境绑定组布局：`[uniform-dynamic, texture, texture, sampler]`，
/// 位于每个环境绘制的 group 2。
pub(crate) fn create_env_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scenekit.environment.layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// 为一个环境槽位构建绑定组：带缓冲区 + 两个纹理视图（缺失的视图绑定
/// 中性纹理）以及共享的环境采样器。
pub(crate) fn create_env_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
    sampler: &wgpu::Sampler,
    view_a: &wgpu::TextureView,
    view_b: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("scenekit.environment.bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(ENV_UNIFORM_SIZE as u64),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(view_a),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(view_b),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// 为一种环境类型构建带绑定组的渲染管线。
///
/// 地形和水面使用 `LessEqual` 深度；天穹使用 `Always` 并禁用深度写入，
/// 使网格落在其前方。
pub(crate) fn create_env_pipeline(
    device: &wgpu::Device,
    uniforms: &crate::renderer::UniformResources,
    kind: EnvironmentShaderKind,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let (source, label, depth_write, depth_compare) = match kind {
        EnvironmentShaderKind::Sky => (
            include_str!("shaders/sky_dome.wgsl"),
            "scenekit.environment.sky",
            false,
            wgpu::CompareFunction::Always,
        ),
        EnvironmentShaderKind::Terrain => (
            include_str!("shaders/terrain_splat.wgsl"),
            "scenekit.environment.terrain",
            true,
            wgpu::CompareFunction::LessEqual,
        ),
        EnvironmentShaderKind::Water => (
            include_str!("shaders/water_surface.wgsl"),
            "scenekit.environment.water",
            true,
            wgpu::CompareFunction::LessEqual,
        ),
    };
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[
            Some(&uniforms.frame_layout),
            Some(&uniforms.object_layout),
            Some(uniforms.environment_layout()),
            Some(&uniforms.light_layout),
        ],
        immediate_size: 0,
    });
    let blend = match kind {
        EnvironmentShaderKind::Water => wgpu::BlendState::ALPHA_BLENDING,
        _ => wgpu::BlendState::REPLACE,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::gpu_scene::PackedVertex::layout())],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(depth_write),
            depth_compare: Some(depth_compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        EnvironmentShaderKind, pack_raw, pack_sky_uniform, pack_terrain_uniform, pack_water_uniform,
    };
    use scenekit_core::{Color, TextureId};
    use scenekit_material::{SkyMaterial, SplatLayerDesc, TerrainMaterial, WaterMaterial};
    use scenekit_math::Vec3;
    use scenekit_water::WaveField;

    /// 从打包的 uniform 中读出一个小端序 f32。
    fn f32_at(bytes: &[u8], byte_offset: usize) -> f32 {
        f32::from_le_bytes([
            bytes[byte_offset],
            bytes[byte_offset + 1],
            bytes[byte_offset + 2],
            bytes[byte_offset + 3],
        ])
    }

    /// 断言打包的 RGBA 颜色逐位匹配。
    fn assert_color(bytes: &[u8], byte_offset: usize, color: Color) {
        let [r, g, b, a] = color.to_array();
        assert_eq!(f32_at(bytes, byte_offset), r);
        assert_eq!(f32_at(bytes, byte_offset + 4), g);
        assert_eq!(f32_at(bytes, byte_offset + 8), b);
        assert_eq!(f32_at(bytes, byte_offset + 12), a);
    }

    // TerrainUniformRaw: layer_colors 0..64, layer_params 64..128
    // (layer 0 = roughness@64, tiling@68, has_detail@72, has_splat@76).
    #[test]
    fn terrain_uniform_packs_layers_and_flags() {
        let material = TerrainMaterial::default_palette();
        let terrain = pack_terrain_uniform(&material);
        assert_eq!(terrain.len(), super::ENV_UNIFORM_SIZE);
        assert_color(&terrain, 0, material.layers[0].albedo);
        assert_eq!(f32_at(&terrain, 64), material.layers[0].roughness);
        assert_eq!(f32_at(&terrain, 68), material.layers[0].tiling);
        assert_eq!(f32_at(&terrain, 72), 0.0, "no detail texture");
        assert_eq!(f32_at(&terrain, 76), 0.0, "no splat texture");

        let textured = material
            .with_splat_texture(TextureId::new(4))
            .with_detail_texture(TextureId::new(9));
        let packed = pack_terrain_uniform(&textured);
        assert_eq!(f32_at(&packed, 72), 1.0, "detail flag set");
        assert_eq!(f32_at(&packed, 76), 1.0, "splat flag set");
    }

    // SkyUniformRaw: top@0, horizon@16, ground@32, sun_params@48 (glare@60),
    // sun_color@64, fade_params@80 (atmosphere@88), tail 96..128.
    #[test]
    fn sky_uniform_packs_gradient_and_sun() {
        let material = SkyMaterial::clear_day();
        let sky = pack_sky_uniform(&material);
        assert_eq!(sky.len(), super::ENV_UNIFORM_SIZE);
        assert_color(&sky, 0, material.top_color);
        assert_color(&sky, 16, material.horizon_color);
        assert_color(&sky, 64, material.sun_color);
        assert_eq!(f32_at(&sky, 60), material.glare_strength);
        assert_eq!(
            f32_at(&sky, 88),
            f32::from(material.atmosphere),
            "atmosphere flag rides fade_params.z"
        );
        assert_eq!(
            f32_at(&sky, 80),
            material.fade_start,
            "fade band start packs verbatim"
        );
    }

    // WaterUniformRaw: deep@0, shallow@16, waves 32..96 (row i: dirx@0,
    // dirz@4, steepness@8, wavelength@12), params0@96 (threshold@96,
    // sharpness@100, base_reflectance@104, wave_count@108), params1@112.
    #[test]
    fn water_uniform_packs_waves_and_foam() {
        let material = WaterMaterial::clear();
        let waves = WaveField::ocean_shore();
        let water = pack_water_uniform(&material, &waves);
        assert_eq!(water.len(), super::ENV_UNIFORM_SIZE);
        assert_color(&water, 0, material.deep_color);
        assert_eq!(
            f32_at(&water, 108),
            3.0,
            "ocean-shore preset packs three waves"
        );
        assert_eq!(
            f32_at(&water, 32 + 12),
            waves.waves()[0].wavelength,
            "first wave wavelength round-trips"
        );
        assert_eq!(
            f32_at(&water, 96),
            1.5,
            "foam disabled parks the threshold above one"
        );

        let foamy = pack_water_uniform(
            &WaterMaterial::clear().with_foam(0.45, 6.0),
            &WaveField::calm(),
        );
        assert_eq!(f32_at(&foamy, 96), 0.45);
        assert_eq!(f32_at(&foamy, 100), 6.0);
    }

    #[test]
    fn pack_raw_tolerates_smaller_payloads() {
        #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
        #[repr(C)]
        struct Tiny {
            value: f32,
        }
        let packed = pack_raw(&Tiny { value: 7.0 });
        assert_eq!(packed.len(), 128);
        let mut kinds = [false; 3];
        for kind in [
            EnvironmentShaderKind::Sky,
            EnvironmentShaderKind::Terrain,
            EnvironmentShaderKind::Water,
        ] {
            kinds[match kind {
                EnvironmentShaderKind::Sky => 0,
                EnvironmentShaderKind::Terrain => 1,
                EnvironmentShaderKind::Water => 2,
            }] = true;
        }
        assert!(kinds.iter().all(|present| *present));
        // Splat layer defaults keep distinct palette entries.
        let palette = [
            SplatLayerDesc::default_grass(),
            SplatLayerDesc::default_rock(),
        ];
        assert_ne!(palette[0].albedo, palette[1].albedo);
        let _ = (Color::WHITE, Vec3::ZERO);
    }
}
