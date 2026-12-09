use std::collections::HashMap;
use std::time::Instant;

use scenekit_camera::PerspectiveCamera;
#[cfg(feature = "particles")]
use scenekit_core::ParticleSystemId;
use scenekit_core::{
    GpuError, LightId, MaterialId, MeshId, ScenixError, TextureId, ValidationError,
};
use scenekit_light::{
    AmbientLight, AreaLight, DirectionalLight, HemisphereLight, LightProbe, PointLight, SpotLight,
};
use scenekit_material::{
    LambertMaterial, Material, NormalMaterial, PbrMaterial, PhysicalMaterial, ToonMaterial,
    UnlitMaterial, WireframeMaterial,
};
use scenekit_math::{Mat4, Vec2, Vec3};
use scenekit_mesh::Geometry;
#[cfg(feature = "particles")]
use scenekit_particles::ParticleSystem;
use scenekit_scene::SceneGraph;
use scenekit_texture::{Sampler, Texture2D, Texture3D, TextureCube, TextureFormat};

use crate::editor_picking::EditorRenderRequest;
#[cfg(feature = "environment")]
use crate::environment_slots::{EnvironmentMaterial, EnvironmentShaderKind};
use crate::gbuffer::TextureTarget;
use crate::pass::culling::{EnvironmentDrawSubmission, collect_visible_draws};
use crate::pass::sort::{sort_opaque_front_to_back, sort_transparent_back_to_front};
use crate::{EditorBufferStats, EditorBuffers, EditorPickRequest, EditorPickResult};
use crate::{
    EnvironmentMap, FrameContext, FrameStats, GBuffer, GpuScene, MaterialUniform, PackedVertex,
    PipelineCache, PipelineCacheStats, RenderTargetDescriptor, RenderTargetKind, RenderTargetMode,
    RendererConfig, RendererDiagnostics, RendererLight, RendererMaterial, ResourceStats,
    ShadowMapAtlas,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniform {
    view_projection: [[f32; 4]; 4],
    camera_position_frame: [f32; 4],
    resolution: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct SkinBlock {
    joint_base: u32,
    morph_base: u32,
    weight_base: u32,
    flags: u32,
    vertex_count: u32,
    morph_count: u32,
    reserved0: u32,
    reserved1: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectUniform {
    world: [[f32; 4]; 4],
    skin: SkinBlock,
}

impl SkinBlock {
    /// 由注册表槽位构建逐绘制的皮肤寻址块。
    const fn from_slot(slot: crate::skinning::SkinSlot) -> Self {
        Self {
            joint_base: slot.joint_base,
            morph_base: slot.morph_base,
            weight_base: slot.weight_base,
            flags: slot.flags(),
            vertex_count: slot.vertex_count,
            morph_count: slot.morph_count,
            reserved0: 0,
            reserved1: 0,
        }
    }
}

/// 网格顶点/片元着色器源码，含 `vs_main` 与 `vs_main_skinned` 两个入口点。
///
/// 公开出来是为了让无 GPU 的测试能直接把同一份源码喂给 naga 做编译断言。
pub const MESH_COLOR_WGSL: &str = include_str!("shaders/mesh_color.wgsl");

/// 网格绘制使用的顶点管线变体。
///
/// naga 没有预处理器，蒙皮变体是 `mesh_color.wgsl` 里的第二个入口点
///（`vs_main_skinned`），所以按变体缓存管线，而不是拼接源码或扩展
/// `RendererPipelineKey`（它的 5 参构造函数是公开 API）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SkinMode {
    /// 静态顶点管线（`vs_main`）。
    Plain,
    /// 蒙皮/形变顶点管线（`vs_main_skinned`）。
    Skinned,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct LightUniform {
    ambient: [f32; 4],
    directional_direction: [f32; 4],
    directional_color: [f32; 4],
    point_position_range: [f32; 4],
    point_color: [f32; 4],
    spot_direction_angle: [f32; 4],
    spot_color: [f32; 4],
    environment: [f32; 4],
    counts: [f32; 4],
}

impl Default for LightUniform {
    fn default() -> Self {
        Self {
            ambient: [0.08, 0.08, 0.08, 1.0],
            directional_direction: [-0.35, -0.8, -0.45, 0.0],
            directional_color: [1.0, 1.0, 1.0, 0.0],
            point_position_range: [0.0, 0.0, 0.0, 0.0],
            point_color: [0.0, 0.0, 0.0, 0.0],
            spot_direction_angle: [0.0, -1.0, 0.0, 0.0],
            spot_color: [0.0, 0.0, 0.0, 0.0],
            environment: [0.0, 0.0, 0.0, 0.0],
            counts: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

#[derive(Debug)]
#[allow(dead_code)]
struct TextureGpuResource {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    material_bind_group: Option<wgpu::BindGroup>,
    material_bindable: bool,
    byte_len: u64,
}

/// 剔除后的网格分段加上环境绘制，等待编码。
type PreparedDraws = (
    Vec<crate::DrawSubmission>,
    Vec<crate::DrawSubmission>,
    Vec<EnvironmentDrawSubmission>,
    FrameStats,
);

/// 一帧编码所用的已排序绘制分段。
struct RenderZones<'a> {
    opaque: &'a [crate::DrawSubmission],
    transparent: &'a [crate::DrawSubmission],
    env: &'a [EnvironmentDrawSubmission],
}

#[derive(Debug)]
pub(crate) struct UniformResources {
    pub(crate) frame_layout: wgpu::BindGroupLayout,
    pub(crate) object_layout: wgpu::BindGroupLayout,
    pub(crate) material_layout: wgpu::BindGroupLayout,
    pub(crate) light_layout: wgpu::BindGroupLayout,
    frame_buffer: wgpu::Buffer,
    object_buffer: wgpu::Buffer,
    material_buffer: wgpu::Buffer,
    light_buffer: wgpu::Buffer,
    frame_bind_group: wgpu::BindGroup,
    object_bind_group: wgpu::BindGroup,
    material_bind_group: wgpu::BindGroup,
    light_bind_group: wgpu::BindGroup,
    pub(crate) skin: crate::skinning::SkinStorage,
    object_stride: u64,
    material_stride: u64,
    draw_capacity: usize,
    #[cfg(feature = "environment")]
    environment_layout: wgpu::BindGroupLayout,
    #[cfg(feature = "environment")]
    environment_buffer: wgpu::Buffer,
    #[cfg(feature = "environment")]
    environment_sampler: wgpu::Sampler,
    #[cfg(feature = "environment")]
    environment_stride: u64,
    #[cfg(feature = "environment")]
    environment_capacity: usize,
}

impl UniformResources {
    /// 与次级绑定组共用 frame uniform 缓冲（粒子 group 0 把参数块绑在
    /// 紧邻的 0 号槽位）。
    #[cfg(feature = "particles")]
    pub(crate) fn frame_buffer(&self) -> &wgpu::Buffer {
        &self.frame_buffer
    }

    fn new(device: &wgpu::Device) -> Self {
        let object_stride = aligned_uniform_size::<ObjectUniform>();
        let material_stride = aligned_uniform_size::<MaterialUniform>();
        let draw_capacity = 256;
        let frame_layout = frame_layout(device);
        let skin = crate::skinning::SkinStorage::new(device);
        let object_layout = uniform_layout(
            device,
            "scenekit.object.layout",
            wgpu::ShaderStages::VERTEX,
            true,
        );
        let material_layout = material_layout(device);
        let light_layout = uniform_layout(
            device,
            "scenekit.light.layout",
            wgpu::ShaderStages::FRAGMENT,
            false,
        );
        let frame_buffer = uniform_buffer(
            device,
            "scenekit.frame.uniform",
            core::mem::size_of::<FrameUniform>(),
        );
        let object_buffer = uniform_buffer(
            device,
            "scenekit.object.uniform",
            object_stride as usize * draw_capacity,
        );
        let material_buffer = uniform_buffer(
            device,
            "scenekit.material.preview.uniform",
            material_stride as usize * draw_capacity,
        );
        let light_buffer = uniform_buffer(
            device,
            "scenekit.light.uniform",
            core::mem::size_of::<LightUniform>(),
        );
        let frame_bind_group = skin.frame_bind_group(
            device,
            &frame_layout,
            &frame_buffer,
            core::mem::size_of::<FrameUniform>(),
        );
        let object_bind_group = uniform_bind_group(
            device,
            "scenekit.object.bind_group",
            &object_layout,
            &object_buffer,
            core::mem::size_of::<ObjectUniform>(),
        );
        let material_bind_group = default_material_bind_group(
            device,
            "scenekit.material.preview.bind_group",
            &material_layout,
            &material_buffer,
            core::mem::size_of::<MaterialUniform>(),
        );
        let light_bind_group = uniform_bind_group(
            device,
            "scenekit.light.bind_group",
            &light_layout,
            &light_buffer,
            core::mem::size_of::<LightUniform>(),
        );
        #[cfg(feature = "environment")]
        let environment_stride =
            crate::renderer::aligned_uniform_size::<crate::environment_slots::EnvUniformRaw>();
        #[cfg(feature = "environment")]
        let environment_buffer = uniform_buffer(
            device,
            "scenekit.environment.uniform",
            environment_stride as usize * crate::environment_slots::ENV_DRAW_CAPACITY,
        );
        #[cfg(feature = "environment")]
        let environment_layout = crate::environment_slots::create_env_layout(device);
        #[cfg(feature = "environment")]
        let environment_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scenekit.environment.sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        Self {
            frame_layout,
            object_layout,
            material_layout,
            light_layout,
            frame_buffer,
            object_buffer,
            material_buffer,
            light_buffer,
            frame_bind_group,
            object_bind_group,
            material_bind_group,
            light_bind_group,
            skin,
            object_stride,
            material_stride,
            draw_capacity,
            #[cfg(feature = "environment")]
            environment_stride,
            #[cfg(feature = "environment")]
            environment_layout,
            #[cfg(feature = "environment")]
            environment_buffer,
            #[cfg(feature = "environment")]
            environment_sampler,
            #[cfg(feature = "environment")]
            environment_capacity: crate::environment_slots::ENV_DRAW_CAPACITY,
        }
    }

    /// 扩容皮肤存储并在真的重建缓冲时刷新 group 0 绑定组。
    ///
    /// 绑定组直接引用三只存储缓冲，所以扩容后必须重建，否则绘制仍绑定旧缓冲；
    /// 返回是否重建，调用方据此决定是否重新上传 morph 增量。
    fn ensure_skin_capacity(
        &mut self,
        device: &wgpu::Device,
        demand: crate::skinning::SkinDemand,
    ) -> bool {
        if self.skin.grow(device, demand) {
            self.frame_bind_group = self.skin.frame_bind_group(
                device,
                &self.frame_layout,
                &self.frame_buffer,
                core::mem::size_of::<FrameUniform>(),
            );
            return true;
        }
        false
    }

    /// 环境带（belt）容量扩容（scenekit v1.8 `environment` 特性），
    /// 返回是否必须重建绑定组。
    #[cfg(feature = "environment")]
    fn ensure_environment_capacity(&mut self, device: &wgpu::Device, needed: usize) -> bool {
        if needed <= self.environment_capacity {
            return false;
        }
        self.environment_capacity = needed.next_power_of_two();
        self.environment_buffer = uniform_buffer(
            device,
            "scenekit.environment.uniform",
            self.environment_stride as usize * self.environment_capacity,
        );
        true
    }

    /// 环境 uniform 带缓冲。
    #[cfg(feature = "environment")]
    pub(crate) fn environment_buffer(&self) -> &wgpu::Buffer {
        &self.environment_buffer
    }

    /// 环境绑定组布局。
    #[cfg(feature = "environment")]
    pub(crate) fn environment_layout(&self) -> &wgpu::BindGroupLayout {
        &self.environment_layout
    }

    /// 共用的线性/clamp 环境采样器。
    #[cfg(feature = "environment")]
    pub(crate) fn environment_sampler(&self) -> &wgpu::Sampler {
        &self.environment_sampler
    }

    /// 环境 uniform 带单个槽位的对齐步幅。
    #[cfg(feature = "environment")]
    pub(crate) fn environment_stride(&self) -> u64 {
        self.environment_stride
    }

    fn ensure_draw_capacity(&mut self, device: &wgpu::Device, needed: usize) -> bool {
        if needed <= self.draw_capacity {
            return false;
        }
        self.draw_capacity = needed.next_power_of_two();
        self.object_buffer = uniform_buffer(
            device,
            "scenekit.object.uniform",
            self.object_stride as usize * self.draw_capacity,
        );
        self.material_buffer = uniform_buffer(
            device,
            "scenekit.material.preview.uniform",
            self.material_stride as usize * self.draw_capacity,
        );
        self.object_bind_group = uniform_bind_group(
            device,
            "scenekit.object.bind_group",
            &self.object_layout,
            &self.object_buffer,
            core::mem::size_of::<ObjectUniform>(),
        );
        self.material_bind_group = default_material_bind_group(
            device,
            "scenekit.material.preview.bind_group",
            &self.material_layout,
            &self.material_buffer,
            core::mem::size_of::<MaterialUniform>(),
        );
        true
    }
}

/// wgpu 渲染器和 GPU 资源所有者。
pub struct Renderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    offscreen: Option<TextureTarget>,
    config: RendererConfig,
    target_mode: RenderTargetMode,
    pipeline_cache: PipelineCache,
    /// 按 `SkinMode` 缓存的网格管线：静态与蒙皮/形变两个入口点变体。
    draw_pipelines: HashMap<SkinMode, wgpu::RenderPipeline>,
    /// 每网格的第二顶点缓冲（`SkinVertex`），仅在注册了皮肤属性时存在。
    skin_vertex_buffers: HashMap<MeshId, wgpu::Buffer>,
    uniforms: UniformResources,
    gpu_scene: GpuScene,
    texture_resources: HashMap<TextureId, TextureGpuResource>,
    render_targets: HashMap<TextureId, TextureTarget>,
    environment: Option<EnvironmentMap>,
    gbuffer: GBuffer,
    shadow_maps: ShadowMapAtlas,
    /// v1.4.0 GPU 蒙皮 + 变形上传注册表。
    skinning: crate::skinning::GpuSkinningRegistry,
    /// 最近一次上传 morph 增量时的注册表版本号。
    skin_delta_revision: u64,
    #[cfg(feature = "post")]
    post_stack: Option<scenekit_post::PostStack>,
    #[cfg(feature = "post")]
    post_source: Option<TextureTarget>,
    frame_index: u64,
    editor_buffers: Option<EditorBuffers>,
    editor_pick_requests: u64,
    /// 自渲染器创建以来的秒数；节点着色器通过 `frame.resolution.z` 读取。
    started_at: Instant,
    /// 按图哈希缓存的节点材质管线，键随当前渲染目标而变。
    #[cfg(feature = "nodes")]
    node_pipelines: HashMap<u64, wgpu::RenderPipeline>,
    /// 节点管线缓存所对应的颜色格式。
    #[cfg(feature = "nodes")]
    node_pipeline_format: wgpu::TextureFormat,
    /// GPU 粒子子系统（绘制 + 可选计算）。
    #[cfg(feature = "particles")]
    particles: crate::particles::ParticleResources,
    /// 按着色器类型缓存的环境管线。
    #[cfg(feature = "environment")]
    environment_pipelines: HashMap<EnvironmentShaderKind, wgpu::RenderPipeline>,
    /// 环境管线缓存所对应的颜色格式。
    #[cfg(feature = "environment")]
    environment_pipeline_format: wgpu::TextureFormat,
    /// 每个已注册环境材质 id 对应的绑定组。
    #[cfg(feature = "environment")]
    environment_bind_groups: HashMap<scenekit_core::MaterialId, wgpu::BindGroup>,
    /// 纹理/带变更是否要求重跑一次绑定组重建。
    #[cfg(feature = "environment")]
    environment_bind_groups_dirty: bool,
}

impl Renderer {
    /// 创建一个表面支持的渲染器。
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        config: RendererConfig,
    ) -> Result<Self, ScenixError> {
        config.validate()?;
        let instance = instance_from_config(&config);
        let surface = instance
            .create_surface(target)
            .map_err(|_| ScenixError::Gpu(GpuError::Init))?;
        Self::from_surface(instance, surface, config).await
    }

    /// 创建一个无头离屏渲染器。
    pub async fn headless(config: RendererConfig) -> Result<Self, ScenixError> {
        config.validate()?;
        let instance = instance_from_config(&config);
        let (adapter, device, queue) = request_device(&instance, None).await?;
        let color_format = config.preferred_color_format();
        let uniforms = UniformResources::new(&device);
        let draw_pipelines = create_draw_pipelines(&device, color_format, &uniforms);
        #[cfg(feature = "particles")]
        let particles = crate::particles::ParticleResources::new(
            &device,
            color_format,
            uniforms.frame_buffer(),
        );
        let offscreen = TextureTarget::new(
            &device,
            "scenekit.headless.color",
            config.width,
            config.height,
            color_format,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let gbuffer = GBuffer::new(&device, config.width, config.height);
        let shadow_maps = ShadowMapAtlas::new(&device, 1024, 16);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            surface: None,
            surface_config: None,
            offscreen: Some(offscreen),
            config,
            target_mode: RenderTargetMode::Headless,
            pipeline_cache: PipelineCache::new(),
            draw_pipelines,
            skin_vertex_buffers: HashMap::new(),
            uniforms,
            gpu_scene: GpuScene::new(),
            texture_resources: HashMap::new(),
            render_targets: HashMap::new(),
            environment: None,
            gbuffer,
            shadow_maps,
            skinning: crate::skinning::GpuSkinningRegistry::new(),
            skin_delta_revision: 0,
            #[cfg(feature = "post")]
            post_stack: None,
            #[cfg(feature = "post")]
            post_source: None,
            frame_index: 0,
            editor_buffers: None,
            editor_pick_requests: 0,
            started_at: Instant::now(),
            #[cfg(feature = "nodes")]
            node_pipelines: HashMap::new(),
            #[cfg(feature = "nodes")]
            node_pipeline_format: color_format,
            #[cfg(feature = "particles")]
            particles,
            #[cfg(feature = "environment")]
            environment_pipelines: HashMap::new(),
            #[cfg(feature = "environment")]
            environment_pipeline_format: color_format,
            #[cfg(feature = "environment")]
            environment_bind_groups: HashMap::new(),
            #[cfg(feature = "environment")]
            environment_bind_groups_dirty: true,
        })
    }

    async fn from_surface(
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        config: RendererConfig,
    ) -> Result<Self, ScenixError> {
        let (adapter, device, queue) = request_device(&instance, Some(&surface)).await?;
        let surface_config = configure_surface(&surface, &adapter, &device, &config);
        let uniforms = UniformResources::new(&device);
        let draw_pipelines = create_draw_pipelines(&device, surface_config.format, &uniforms);
        #[cfg(feature = "particles")]
        let particles = crate::particles::ParticleResources::new(
            &device,
            surface_config.format,
            uniforms.frame_buffer(),
        );
        #[cfg(feature = "nodes")]
        let node_pipeline_format = surface_config.format;
        #[cfg(feature = "environment")]
        let environment_pipeline_format = surface_config.format;
        let gbuffer = GBuffer::new(&device, config.width, config.height);
        let shadow_maps = ShadowMapAtlas::new(&device, 1024, 16);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            surface: Some(surface),
            surface_config: Some(surface_config),
            offscreen: None,
            config,
            target_mode: RenderTargetMode::Surface,
            pipeline_cache: PipelineCache::new(),
            draw_pipelines,
            skin_vertex_buffers: HashMap::new(),
            uniforms,
            gpu_scene: GpuScene::new(),
            texture_resources: HashMap::new(),
            render_targets: HashMap::new(),
            environment: None,
            gbuffer,
            shadow_maps,
            skinning: crate::skinning::GpuSkinningRegistry::new(),
            skin_delta_revision: 0,
            #[cfg(feature = "post")]
            post_stack: None,
            #[cfg(feature = "post")]
            post_source: None,
            frame_index: 0,
            editor_buffers: None,
            editor_pick_requests: 0,
            started_at: Instant::now(),
            #[cfg(feature = "nodes")]
            node_pipelines: HashMap::new(),
            #[cfg(feature = "nodes")]
            node_pipeline_format,
            #[cfg(feature = "particles")]
            particles,
            #[cfg(feature = "environment")]
            environment_pipelines: HashMap::new(),
            #[cfg(feature = "environment")]
            environment_pipeline_format,
            #[cfg(feature = "environment")]
            environment_bind_groups: HashMap::new(),
            #[cfg(feature = "environment")]
            environment_bind_groups_dirty: true,
        })
    }

    /// 调整渲染器拥有的目标大小。
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), ScenixError> {
        self.config = self.config.clone().resized(width, height);
        self.config.validate()?;
        self.gbuffer.resize(&self.device, width, height);
        if let Some(editor) = &mut self.editor_buffers {
            editor.resize(&self.device, width, height);
        }
        #[cfg(feature = "post")]
        {
            self.post_source = None;
        }

        if let Some(surface) = &self.surface {
            let surface_config =
                configure_surface(surface, &self.adapter, &self.device, &self.config);
            self.draw_pipelines =
                create_draw_pipelines(&self.device, surface_config.format, &self.uniforms);
            #[cfg(feature = "nodes")]
            {
                self.node_pipelines.clear();
                self.node_pipeline_format = surface_config.format;
            }
            self.surface_config = Some(surface_config);
        } else {
            self.offscreen = Some(TextureTarget::new(
                &self.device,
                "scenekit.headless.color",
                width,
                height,
                self.config.preferred_color_format(),
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            ));
        }
        Ok(())
    }

    /// 使用透视相机渲染场景。
    pub fn render(
        &mut self,
        scene: &SceneGraph,
        camera: &PerspectiveCamera,
    ) -> Result<FrameStats, ScenixError> {
        let frame_context = self.frame_context(camera);
        #[cfg(feature = "particles")]
        self.write_particle_params(&frame_context, camera);
        let (opaque, transparent, env_draws, mut stats) = self.prepare_draws(scene, camera)?;

        let zones = RenderZones {
            opaque: &opaque,
            transparent: &transparent,
            env: &env_draws,
        };
        let particle_instances = match self.target_mode {
            RenderTargetMode::Headless => {
                self.render_headless(frame_context, stats.visible_meshes, zones)?
            }
            RenderTargetMode::Surface => {
                self.render_surface(frame_context, stats.visible_meshes, zones)?
            }
        };
        stats.particle_instances = particle_instances;

        self.frame_index = self.frame_index.saturating_add(1);
        Ok(stats)
    }

    /// 每帧上传一次公告板相机基底。
    #[cfg(feature = "particles")]
    fn write_particle_params(&mut self, frame_context: &FrameContext, camera: &PerspectiveCamera) {
        let params = crate::particles::ParticleParamsUniform::from_camera_basis(
            camera.position,
            camera.target,
            camera.up,
            frame_context.elapsed,
            camera.aspect,
            self.frame_index,
        );
        self.particles.write_params(&self.queue, &params);
    }

    /// 向渲染器注册网格。
    #[inline]
    pub fn register_mesh(
        &mut self,
        mesh_id: MeshId,
        geometry: &Geometry,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_mesh(&self.device, mesh_id, geometry)
            .map_err(ScenixError::from)
    }

    /// 注册 PBR 材质。
    #[inline]
    pub fn register_pbr_material(
        &mut self,
        material_id: MaterialId,
        material: &PbrMaterial,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_pbr_material(material_id, material)
            .map_err(ScenixError::from)
    }

    /// 注册物理材质。
    #[inline]
    pub fn register_physical_material(
        &mut self,
        material_id: MaterialId,
        material: &PhysicalMaterial,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_physical_material(material_id, material)
            .map_err(ScenixError::from)
    }

    /// 注册无光照材质。
    #[inline]
    pub fn register_unlit_material(
        &mut self,
        material_id: MaterialId,
        material: &UnlitMaterial,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_unlit_material(material_id, material)
            .map_err(ScenixError::from)
    }

    /// 注册 Lambert 材质。
    #[inline]
    pub fn register_lambert_material(
        &mut self,
        material_id: MaterialId,
        material: &LambertMaterial,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_lambert_material(material_id, material)
            .map_err(ScenixError::from)
    }

    /// 注册卡通材质。
    #[inline]
    pub fn register_toon_material(
        &mut self,
        material_id: MaterialId,
        material: &ToonMaterial,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_toon_material(material_id, material)
            .map_err(ScenixError::from)
    }

    /// 注册线框预览材质。
    #[inline]
    pub fn register_wireframe_material(
        &mut self,
        material_id: MaterialId,
        material: &WireframeMaterial,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_wireframe_material(material_id, material)
            .map_err(ScenixError::from)
    }

    /// 注册法线可视化材质。
    #[inline]
    pub fn register_normal_material(
        &mut self,
        material_id: MaterialId,
        material: &NormalMaterial,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_normal_material(material_id, material)
            .map_err(ScenixError::from)
    }

    /// 注册 CPU 纹理元数据和采样器状态。
    #[inline]
    pub fn register_texture2d(
        &mut self,
        texture_id: TextureId,
        texture: &Texture2D,
        sampler: Sampler,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_texture2d(texture_id, texture, sampler)
            .map_err(ScenixError::from)?;
        let resource = upload_texture2d(
            &self.device,
            &self.queue,
            &self.uniforms.material_layout,
            &self.uniforms.material_buffer,
            texture,
            sampler,
        )?;
        self.texture_resources.insert(texture_id, resource);
        Ok(())
    }

    /// 更新现有 2D 纹理，如果 ID 是新的则注册它。
    #[inline]
    pub fn update_texture2d(
        &mut self,
        texture_id: TextureId,
        texture: &Texture2D,
        sampler: Sampler,
    ) -> Result<(), ScenixError> {
        self.register_texture2d(texture_id, texture, sampler)
    }

    /// 注册立方体纹理。
    #[inline]
    pub fn register_texture_cube(
        &mut self,
        texture_id: TextureId,
        texture: &TextureCube,
        sampler: Sampler,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_texture_cube(texture_id, texture, sampler)
            .map_err(ScenixError::from)?;
        let resource = upload_texture_cube(&self.device, &self.queue, texture, sampler)?;
        self.texture_resources.insert(texture_id, resource);
        Ok(())
    }

    /// 注册 3D 纹理。
    #[inline]
    pub fn register_texture3d(
        &mut self,
        texture_id: TextureId,
        texture: &Texture3D,
        sampler: Sampler,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_texture3d(texture_id, texture, sampler)
            .map_err(ScenixError::from)?;
        let resource = upload_texture3d(&self.device, &self.queue, texture, sampler)?;
        self.texture_resources.insert(texture_id, resource);
        Ok(())
    }

    /// 注册渲染器光源。
    #[inline]
    pub fn register_light(
        &mut self,
        light_id: LightId,
        light: RendererLight,
    ) -> Result<(), ScenixError> {
        self.gpu_scene
            .register_light(light_id, light)
            .map_err(ScenixError::from)
    }

    /// 注册环境光。
    #[inline]
    pub fn register_ambient_light(
        &mut self,
        light_id: LightId,
        light: AmbientLight,
    ) -> Result<(), ScenixError> {
        self.register_light(light_id, RendererLight::Ambient(light))
    }

    /// 注册方向光。
    #[inline]
    pub fn register_directional_light(
        &mut self,
        light_id: LightId,
        light: DirectionalLight,
    ) -> Result<(), ScenixError> {
        self.register_light(light_id, RendererLight::Directional(light))
    }

    /// 注册点光源。
    #[inline]
    pub fn register_point_light(
        &mut self,
        light_id: LightId,
        light: PointLight,
    ) -> Result<(), ScenixError> {
        self.register_light(light_id, RendererLight::Point(light))
    }

    /// 注册聚光灯。
    #[inline]
    pub fn register_spot_light(
        &mut self,
        light_id: LightId,
        light: SpotLight,
    ) -> Result<(), ScenixError> {
        self.register_light(light_id, RendererLight::Spot(light))
    }

    /// 注册半球光。
    #[inline]
    pub fn register_hemisphere_light(
        &mut self,
        light_id: LightId,
        light: HemisphereLight,
    ) -> Result<(), ScenixError> {
        self.register_light(light_id, RendererLight::Hemisphere(light))
    }

    /// 注册区域光。
    #[inline]
    pub fn register_area_light(
        &mut self,
        light_id: LightId,
        light: AreaLight,
    ) -> Result<(), ScenixError> {
        self.register_light(light_id, RendererLight::Area(light))
    }

    /// 注册光照探针。
    #[inline]
    pub fn register_light_probe(
        &mut self,
        light_id: LightId,
        light: LightProbe,
    ) -> Result<(), ScenixError> {
        self.register_light(light_id, RendererLight::Probe(light))
    }

    /// 从渲染器拥有的资源中移除网格。
    #[inline]
    pub fn unregister_mesh(&mut self, mesh_id: MeshId) -> bool {
        let removed = self.gpu_scene.unregister_mesh(mesh_id);
        if removed {
            self.skin_vertex_buffers.remove(&mesh_id);
            self.skinning.unregister_mesh(mesh_id);
        }
        removed
    }

    /// 从渲染器拥有的资源中移除材质。
    #[inline]
    pub fn unregister_material(&mut self, material_id: MaterialId) -> bool {
        self.gpu_scene.unregister_material(material_id)
    }

    /// 移除纹理及其关联的 GPU 资源。
    #[inline]
    pub fn unregister_texture(&mut self, texture_id: TextureId) -> bool {
        let metadata = self.gpu_scene.unregister_texture(texture_id);
        let resource = self.texture_resources.remove(&texture_id).is_some();
        metadata || resource
    }

    /// 从渲染器拥有的资源中移除光源。
    #[inline]
    pub fn unregister_light(&mut self, light_id: LightId) -> bool {
        self.gpu_scene.unregister_light(light_id)
    }

    /// 注册（或替换）`mesh_id` 的 GPU 骨骼矩阵缓冲区（v1.4.0）。
    #[inline]
    pub fn register_skin(&mut self, mesh_id: MeshId, bones: Vec<Mat4>) {
        self.skinning.register_skin(mesh_id, bones);
    }

    /// 更新 `mesh_id` 的 GPU 骨骼矩阵缓冲区（v1.4.0）。
    #[inline]
    pub fn update_bone_matrices(&mut self, mesh_id: MeshId, bones: &[Mat4]) -> bool {
        self.skinning.update_bone_matrices(mesh_id, bones)
    }

    /// 注销 `mesh_id` 的 GPU 蒙皮（v1.4.0）。
    #[inline]
    pub fn unregister_skin(&mut self, mesh_id: MeshId) -> bool {
        self.skinning.unregister_skin(mesh_id)
    }

    /// 注册（或替换）`mesh_id` 的 GPU 变形权重缓冲区（v1.4.0）。
    #[inline]
    pub fn register_morph_targets(&mut self, mesh_id: MeshId, weights: Vec<f32>) {
        self.skinning.register_morph_targets(mesh_id, weights);
    }

    /// 更新 `mesh_id` 的 GPU 变形权重缓冲区（v1.4.0）。
    #[inline]
    pub fn update_morph_weights(&mut self, mesh_id: MeshId, weights: &[f32]) -> bool {
        self.skinning.update_morph_weights(mesh_id, weights)
    }

    /// 注销 `mesh_id` 的变形权重（v1.4.0）。
    #[inline]
    pub fn unregister_morph(&mut self, mesh_id: MeshId) -> bool {
        self.skinning.unregister_morph(mesh_id)
    }

    /// 注册（或替换）`mesh_id` 的每顶点蒙皮属性。
    ///
    /// 顶点数取自已注册的 GPU 网格，属性长度不匹配时返回 `false` 且不改动产
    /// 线选择。成功后蒙皮顶点管线会多绑一个 `SkinVertex` 缓冲槽。
    pub fn register_mesh_skinning(
        &mut self,
        mesh_id: MeshId,
        attributes: &scenekit_mesh::SkinningAttributes,
    ) -> bool {
        let Some(vertex_count) = self.mesh_vertex_count(mesh_id) else {
            return false;
        };
        if !self
            .skinning
            .register_skin_attributes(mesh_id, vertex_count, attributes.clone())
        {
            return false;
        }
        let vertices = crate::gpu_scene::SkinVertex::from_attributes(attributes);
        self.upload_skin_vertices(mesh_id, &vertices);
        true
    }

    /// 返回 `mesh_id` 是否已注册蒙皮属性。
    #[inline]
    pub fn has_mesh_skinning(&self, mesh_id: MeshId) -> bool {
        self.skinning.skin_attributes(mesh_id).is_some()
    }

    /// 注册（或替换）`mesh_id` 的 morph 目标增量。
    ///
    /// 只上传增量，权重仍由 [`Renderer::register_morph_targets`] 与
    /// [`Renderer::update_morph_weights`] 逐帧驱动。没有蒙皮属性的网格也会得
    /// 到一份置零的第二顶点缓冲，因为蒙皮入口点声明了关节属性。
    pub fn register_morph_geometry(
        &mut self,
        mesh_id: MeshId,
        targets: &[scenekit_mesh::MorphTarget],
    ) -> bool {
        let Some(vertex_count) = self.mesh_vertex_count(mesh_id) else {
            return false;
        };
        let uploaded = self
            .skinning
            .register_morph_geometry(mesh_id, vertex_count, targets);
        self.ensure_skin_vertices(mesh_id, vertex_count);
        uploaded
    }

    /// 注销 `mesh_id` 的 morph 增量。
    ///
    /// 第二顶点缓冲只在网格不再蒙皮时才随之释放：绘制路径用它的存在与否
    /// 挑选 `vs_main_skinned`，无条件删除会让仍在驱动的骨骼悄悄退回静态管线。
    pub fn unregister_morph_geometry(&mut self, mesh_id: MeshId) -> bool {
        let removed = self.skinning.unregister_morph_geometry(mesh_id);
        if !self.skinning.has_skin_attributes(mesh_id) {
            self.skin_vertex_buffers.remove(&mesh_id);
        }
        removed
    }

    /// 返回 `mesh_id` 是否已注册 morph 增量。
    #[inline]
    pub fn has_morph_geometry(&self, mesh_id: MeshId) -> bool {
        self.skinning.has_morph_geometry(mesh_id)
    }

    fn mesh_vertex_count(&self, mesh_id: MeshId) -> Option<u32> {
        self.gpu_scene
            .mesh(mesh_id)
            .map(|mesh| mesh.packed().vertices.len() as u32)
    }

    /// 保证 `mesh_id` 有可用的第二顶点缓冲；已有缓冲时不重复上传。
    ///
    /// morph-only 网格（VRM 表情）没有蒙皮属性，但蒙皮入口点声明了
    /// `@location(5/6)`，所以这里补一份全零缓冲：关节混合被 `flags` 关掉，
    /// 零权重不会参与计算。
    fn ensure_skin_vertices(&mut self, mesh_id: MeshId, vertex_count: u32) {
        if vertex_count == 0 {
            return;
        }
        let expected = vertex_count as usize * core::mem::size_of::<crate::gpu_scene::SkinVertex>();
        if self
            .skin_vertex_buffers
            .get(&mesh_id)
            .is_some_and(|buffer| buffer.size() as usize == expected)
        {
            return;
        }
        let zeros = vec![
            <crate::gpu_scene::SkinVertex as bytemuck::Zeroable>::zeroed();
            vertex_count as usize
        ];
        self.upload_skin_vertices(mesh_id, &zeros);
    }

    fn upload_skin_vertices(&mut self, mesh_id: MeshId, vertices: &[crate::gpu_scene::SkinVertex]) {
        if vertices.is_empty() {
            self.skin_vertex_buffers.remove(&mesh_id);
            return;
        }
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.skin.vertices"),
            size: core::mem::size_of_val(vertices) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(vertices));
        self.skin_vertex_buffers.insert(mesh_id, buffer);
    }

    /// 把注册表里的皮肤数据铺进全局存储缓冲，并刷新绑定组。
    ///
    /// 关节矩阵与 morph 权重每帧重写（蒙皮与表情本来就是逐帧变化的），增量
    /// 只在注册表版本号推进或存储缓冲重建时重写。
    fn upload_skin_storage(&mut self) {
        let demand = self.skinning.demand();
        if demand.is_empty() {
            return;
        }
        let rebuilt = self.uniforms.ensure_skin_capacity(&self.device, demand);
        let joints = self.skinning.pack_joints();
        self.uniforms.skin.write_joints(&self.queue, &joints);
        let weights = self.skinning.pack_morph_weights();
        self.uniforms.skin.write_weights(&self.queue, &weights);
        let revision = self.skinning.revision();
        if rebuilt || self.skin_delta_revision != revision {
            let deltas = self.skinning.pack_morph_deltas();
            self.uniforms.skin.write_deltas(&self.queue, &deltas);
            self.skin_delta_revision = revision;
        }
    }

    /// 返回 `mesh_id` 的逐绘制皮肤寻址块（未注册时是全零块）。
    fn skin_block(&self, mesh_id: MeshId) -> SkinBlock {
        self.skinning
            .slot(mesh_id)
            .map(SkinBlock::from_slot)
            .unwrap_or_default()
    }

    /// 注册（或替换）一个粒子系统槽位（scenekit v1.7.0，feature `particles`）。
    ///
    /// 仅创建槽位不会绘制任何内容：每帧通过 [`Renderer::update_particles`]
    /// 从 [`scenekit_particles::ParticleSystem`] 喂入渲染项，或用
    /// [`Renderer::register_particle_compute`] 将系统交给 GPU 计算路径。
    ///
    /// # 错误
    /// 系统 id 为空时返回 `InvalidId`。
    #[cfg(feature = "particles")]
    pub fn register_particles(
        &mut self,
        system_id: ParticleSystemId,
        material: &scenekit_material::ParticleMaterial,
    ) -> Result<(), ScenixError> {
        if system_id.is_null() {
            return Err(ScenixError::from(ValidationError::InvalidId));
        }
        let sprite = self.resolve_particle_sprite(material.texture);
        let gpu = crate::particles::GpuIo {
            device: &self.device,
            queue: &self.queue,
        };
        self.particles
            .store_draw_slot(&gpu, system_id, material, sprite, &[])?;
        Ok(())
    }

    /// 上传一帧粒子渲染项（feature `particles`）。
    ///
    /// [`scenekit_particles::ParticleSystem::update`] 产出的渲染批次与本调用
    /// 1:1 对应；材质色调在上传时预乘进实例颜色。
    ///
    /// # 错误
    /// 系统 id 为空时返回 `InvalidId`；批次超过
    /// [`crate::particles::PARTICLE_DRAW_LIMIT`] 时返回 `OutOfRange`。
    #[cfg(feature = "particles")]
    pub fn update_particles(
        &mut self,
        system_id: ParticleSystemId,
        batch: &scenekit_particles::ParticleRenderBatch,
        material: &scenekit_material::ParticleMaterial,
    ) -> Result<(), ScenixError> {
        if system_id.is_null() {
            return Err(ScenixError::from(ValidationError::InvalidId));
        }
        let tint = material.color.to_array();
        let instances: Vec<crate::particles::ParticleInstanceUniform> = batch
            .items
            .iter()
            .map(|item| crate::particles::ParticleInstanceUniform::pack(item, tint))
            .collect();
        let sprite = self.resolve_particle_sprite(material.texture);
        let gpu = crate::particles::GpuIo {
            device: &self.device,
            queue: &self.queue,
        };
        self.particles
            .store_draw_slot(&gpu, system_id, material, sprite, &instances)?;
        Ok(())
    }

    /// 将 CPU 模拟的粒子池交给 GPU 计算路径（feature `particles`）。
    ///
    /// 系统的活动粒子一次性播种 64 字节的 GPU 池；此后每次
    /// `simulate_particles_compute` 调用推进重力/阻尼、应用线性生命周期淡入淡出，
    /// 并通过环形窗口重生死亡槽位。用 [`Renderer::update_particles`] 做 CPU 更新
    /// 会将系统切回 CPU 数据源。
    ///
    /// # 错误
    /// 系统 id 为空时返回 `InvalidId`；池为空时返回 `InvalidState`。
    #[cfg(feature = "particles")]
    pub fn register_particle_compute(
        &mut self,
        system_id: ParticleSystemId,
        material: &scenekit_material::ParticleMaterial,
        source: &ParticleSystem,
        params: &crate::particles::ParticleComputeParams,
    ) -> Result<(), ScenixError> {
        if system_id.is_null() {
            return Err(ScenixError::from(ValidationError::InvalidId));
        }
        let sprite = self.resolve_particle_sprite(material.texture);
        let gpu = crate::particles::GpuIo {
            device: &self.device,
            queue: &self.queue,
        };
        self.particles
            .store_compute_slot(&gpu, system_id, material, sprite, source, params)?;
        Ok(())
    }

    /// 将一个 GPU 计算粒子系统推进一步（feature `particles`）。
    ///
    /// 派发积分 + 环形重生两个通道；下一次 [`Renderer::render`] 会自动绘制
    /// 双重写入的实例缓冲。
    ///
    /// # 错误
    /// 系统未知时返回 `InvalidId`；未注册为计算模式时返回 `InvalidState`。
    #[cfg(feature = "particles")]
    pub fn simulate_particles_compute(
        &mut self,
        system_id: ParticleSystemId,
        params: &crate::particles::ParticleComputeParams,
        spawn_budget: u32,
    ) -> Result<(), ScenixError> {
        if spawn_budget > crate::particles::PARTICLE_DRAW_LIMIT {
            return Err(ScenixError::from(ValidationError::OutOfRange));
        }
        // 模拟参数（重力、阻尼、淡入淡出）完全由调用方提供；
        // 仅将每步重生预算作为参数传入。
        let stepped = params.with_spawn_budget(spawn_budget);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scenekit.particles.sim.encoder"),
            });
        self.particles
            .encode_simulation(&self.queue, system_id, &stepped, &mut encoder)
            .map_err(ScenixError::from)?;
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// 将 GPU 计算粒子池拷回宿主（feature `particles`）。
    ///
    /// 用于测试与编辑器叠层的校验钩子：在拷贝落地前阻塞设备，
    /// 并为每个槽位填入一个 [`crate::particles::PoolItemUniform`] 到 `output`。
    ///
    /// # 错误
    /// 系统未知或非计算所有时返回 `InvalidId`。
    #[cfg(feature = "particles")]
    pub fn read_particle_pool(
        &self,
        system_id: ParticleSystemId,
        output: &mut Vec<crate::particles::PoolItemUniform>,
    ) -> Result<(), ScenixError> {
        self.particles
            .read_pool(&self.device, &self.queue, system_id, output)
            .map_err(ScenixError::from)
    }

    /// 读取计算某个粒子系统的实例缓冲（feature `particles`）。
    ///
    /// 与 [`Renderer::read_particle_pool`] 同样是仅供校验的钩子：绘制通道
    /// 读的就是这块缓冲，因此测试可以用它确认计算结果真的落到了屏幕上。
    ///
    /// # 错误
    /// 系统未知或非计算所有时返回 `InvalidId`。
    #[cfg(feature = "particles")]
    pub fn read_particle_instances(
        &self,
        system_id: ParticleSystemId,
        output: &mut Vec<crate::particles::ParticleInstanceUniform>,
    ) -> Result<(), ScenixError> {
        self.particles
            .read_instances(&self.device, &self.queue, system_id, output)
            .map_err(ScenixError::from)
    }

    /// 读取计算所有粒子系统的重生环形游标（feature `particles`）。
    ///
    /// 游标指明下一份重生预算从何处开始扫描；诊断与测试用它验证环形行为。
    ///
    /// # 错误
    /// 系统未知或非计算所有时返回 `InvalidId`。
    #[cfg(feature = "particles")]
    pub fn read_particle_ring(&self, system_id: ParticleSystemId) -> Result<u32, ScenixError> {
        let mut cursor = 0_u32;
        self.particles
            .read_ring(&self.device, &self.queue, system_id, &mut cursor)
            .map_err(ScenixError::from)?;
        Ok(cursor)
    }

    /// 注销一个粒子槽位（feature `particles`）。
    #[inline]
    #[cfg(feature = "particles")]
    pub fn unregister_particles(&mut self, system_id: ParticleSystemId) -> bool {
        self.particles.remove(system_id)
    }

    /// 为粒子材质解析精灵绑定组状态。
    #[cfg(feature = "particles")]
    fn resolve_particle_sprite(
        &self,
        texture_id: Option<TextureId>,
    ) -> crate::particles::SpriteGroup {
        use crate::particles::SpriteGroup;

        let resource = texture_id.and_then(|id| self.texture_resources.get(&id));
        match (texture_id, resource) {
            (Some(_), Some(resource)) => SpriteGroup::Texture(self.particles.texture_group(
                &self.device,
                &resource.sampler,
                &resource.view,
            )),
            _ => SpriteGroup::Fallback(self.particles.fallback_group(&self.device)),
        }
    }

    /// 返回 GPU 蒙皮注册表（v1.4.0）。
    #[inline]
    pub fn skinning(&self) -> &crate::skinning::GpuSkinningRegistry {
        &self.skinning
    }

    /// 清除所有已注册的纹理。
    #[inline]
    pub fn clear_textures(&mut self) {
        self.gpu_scene.clear_textures();
        self.texture_resources.clear();
    }

    /// 清除所有已注册的渲染目标。
    #[inline]
    pub fn clear_render_targets(&mut self) {
        self.render_targets.clear();
    }

    /// 设置当前的基于图像的光照环境。
    pub fn set_environment_map(&mut self, environment: EnvironmentMap) -> Result<(), ScenixError> {
        if environment.texture_id.is_null()
            || self.gpu_scene.texture(environment.texture_id).is_none()
        {
            return Err(ScenixError::Validation(
                scenekit_core::ValidationError::InvalidId,
            ));
        }
        self.environment = Some(environment);
        Ok(())
    }

    /// 清除当前的基于图像的光照环境。
    #[inline]
    pub fn clear_environment_map(&mut self) {
        self.environment = None;
    }

    /// 创建或替换以 `TextureId` 为键的渲染器拥有渲染目标。
    pub fn create_render_target(
        &mut self,
        texture_id: TextureId,
        descriptor: RenderTargetDescriptor,
    ) -> Result<(), ScenixError> {
        if texture_id.is_null() || descriptor.width == 0 || descriptor.height == 0 {
            return Err(ScenixError::Validation(
                scenekit_core::ValidationError::OutOfRange,
            ));
        }
        if descriptor.sample_count != 1 {
            return Err(ScenixError::Gpu(GpuError::Unsupported));
        }
        let usage = match descriptor.kind {
            RenderTargetKind::Depth => {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
            }
            RenderTargetKind::Color2D | RenderTargetKind::Hdr2D | RenderTargetKind::Cube => {
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
            }
        };
        let target = TextureTarget::new(
            &self.device,
            "scenekit.render_target",
            descriptor.width,
            descriptor.height,
            descriptor.format,
            usage,
        );
        self.render_targets.insert(texture_id, target);
        Ok(())
    }

    /// 将场景渲染到已注册的渲染目标中。
    pub fn render_to_texture(
        &mut self,
        texture_id: TextureId,
        scene: &SceneGraph,
        camera: &PerspectiveCamera,
    ) -> Result<FrameStats, ScenixError> {
        let (view, format) = {
            let target = self
                .render_targets
                .get(&texture_id)
                .ok_or(ScenixError::Validation(
                    scenekit_core::ValidationError::InvalidId,
                ))?;
            (
                target
                    .texture()
                    .create_view(&wgpu::TextureViewDescriptor::default()),
                target.format(),
            )
        };
        let frame_context = self.frame_context(camera);
        #[cfg(feature = "particles")]
        self.write_particle_params(&frame_context, camera);
        let (opaque, transparent, env_draws, mut stats) = self.prepare_draws(scene, camera)?;
        let particle_instances = self.render_to_final_view(
            &view,
            format,
            frame_context,
            stats.visible_meshes,
            RenderZones {
                opaque: &opaque,
                transparent: &transparent,
                env: &env_draws,
            },
        )?;
        stats.particle_instances = particle_instances;
        self.frame_index = self.frame_index.saturating_add(1);
        Ok(stats)
    }

    /// 从已注册的颜色渲染目标读取一个 RGBA8 像素。
    pub fn read_texture_pixel(
        &self,
        texture_id: TextureId,
        x: u32,
        y: u32,
    ) -> Result<[u8; 4], ScenixError> {
        let target = self
            .render_targets
            .get(&texture_id)
            .ok_or(ScenixError::Validation(
                scenekit_core::ValidationError::InvalidId,
            ))?;
        read_target_pixel(&self.device, &self.queue, target, x, y)
    }

    /// 返回渲染器诊断信息。
    pub fn diagnostics(&self) -> RendererDiagnostics {
        RendererDiagnostics {
            frame_index: self.frame_index,
            meshes: self.gpu_scene.mesh_count() as u32,
            materials: self.gpu_scene.material_count() as u32,
            textures: self.gpu_scene.textures().len() as u32,
            lights: self.gpu_scene.light_count() as u32,
            render_targets: self.render_targets.len() as u32,
            texture_memory_bytes: self.texture_memory_bytes(),
            geometry_memory_bytes: self.geometry_memory_bytes(),
            uniform_memory_bytes: self.uniform_memory_bytes(),
            pipeline_cache_entries: self.pipeline_cache.len() as u32,
            shadow_slots: self.shadow_maps.layers(),
        }
    }

    /// 返回渲染器资源内存计数器。
    #[inline]
    pub fn resource_stats(&self) -> ResourceStats {
        ResourceStats {
            geometry_bytes: self.geometry_memory_bytes(),
            texture_bytes: self.texture_memory_bytes(),
            uniform_bytes: self.uniform_memory_bytes(),
        }
    }

    /// 返回管线缓存计数器。
    #[inline]
    pub fn pipeline_cache_stats(&self) -> PipelineCacheStats {
        PipelineCacheStats {
            entries: self.pipeline_cache.len() as u32,
        }
    }

    /// 返回 wgpu 设备。
    #[inline]
    pub const fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// 返回 wgpu 实例。
    #[inline]
    pub const fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    /// 返回选择的 wgpu 适配器。
    #[inline]
    pub const fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    /// 返回 wgpu 队列。
    #[inline]
    pub const fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// 返回渲染器配置。
    #[inline]
    pub const fn config(&self) -> &RendererConfig {
        &self.config
    }

    /// 返回 GPU 场景资源。
    #[inline]
    pub const fn gpu_scene(&self) -> &GpuScene {
        &self.gpu_scene
    }

    /// 返回管线缓存。
    #[inline]
    pub const fn pipeline_cache(&self) -> &PipelineCache {
        &self.pipeline_cache
    }

    /// 返回可变的管线缓存。
    #[inline]
    pub const fn pipeline_cache_mut(&mut self) -> &mut PipelineCache {
        &mut self.pipeline_cache
    }

    /// 返回 G缓冲区。
    #[inline]
    pub const fn gbuffer(&self) -> &GBuffer {
        &self.gbuffer
    }

    /// 返回已分配的编辑器缓冲区（如果已请求编辑器通道）。
    #[inline]
    pub const fn editor_buffers(&self) -> Option<&EditorBuffers> {
        self.editor_buffers.as_ref()
    }

    /// 渲染可复用的全尺寸编辑器 ID、法线和深度缓冲区。
    pub fn render_editor_buffers(
        &mut self,
        scene: &SceneGraph,
        camera: &PerspectiveCamera,
        layers: u32,
        selectable_only: bool,
    ) -> Result<u32, ScenixError> {
        let editor = self.editor_buffers.get_or_insert_with(|| {
            EditorBuffers::new(&self.device, self.config.width, self.config.height)
        });
        let draws = editor.render(
            &self.device,
            &self.queue,
            &self.gpu_scene,
            EditorRenderRequest {
                scene,
                camera,
                layers,
                selectable_only,
                scissor: None,
            },
        )?;
        self.editor_pick_requests = self.editor_pick_requests.saturating_add(1);
        Ok(draws)
    }

    /// 读取已渲染的编辑器像素。这是一个阻塞的工具路径。
    pub fn read_editor_pixel(
        &self,
        camera: &PerspectiveCamera,
        x: u32,
        y: u32,
    ) -> Result<EditorPickResult, ScenixError> {
        self.editor_buffers
            .as_ref()
            .ok_or(ScenixError::Validation(ValidationError::InvalidState))?
            .read_pixel(&self.device, &self.queue, camera, x, y)
    }

    /// 渲染单像素裁剪的编辑器通道并返回其解码结果。
    pub fn pick(
        &mut self,
        scene: &SceneGraph,
        camera: &PerspectiveCamera,
        request: EditorPickRequest,
    ) -> Result<EditorPickResult, ScenixError> {
        if request.x >= self.config.width || request.y >= self.config.height {
            return Err(ScenixError::Validation(ValidationError::OutOfRange));
        }
        let editor = self.editor_buffers.get_or_insert_with(|| {
            EditorBuffers::new(&self.device, self.config.width, self.config.height)
        });
        editor.render(
            &self.device,
            &self.queue,
            &self.gpu_scene,
            EditorRenderRequest {
                scene,
                camera,
                layers: request.layers,
                selectable_only: request.selectable_only,
                scissor: Some((request.x, request.y)),
            },
        )?;
        self.editor_pick_requests = self.editor_pick_requests.saturating_add(1);
        editor.read_pixel(&self.device, &self.queue, camera, request.x, request.y)
    }

    /// 返回可选的编辑器缓冲区分配和请求计数器。
    pub fn editor_buffer_stats(&self) -> EditorBufferStats {
        self.editor_buffers.as_ref().map_or(
            EditorBufferStats {
                pick_requests: self.editor_pick_requests,
                ..EditorBufferStats::default()
            },
            |editor| EditorBufferStats {
                allocated: true,
                width: editor.width(),
                height: editor.height(),
                memory_bytes: editor.memory_bytes(),
                pick_requests: self.editor_pick_requests,
            },
        )
    }

    /// 返回阴影贴图。
    #[inline]
    pub const fn shadow_maps(&self) -> &ShadowMapAtlas {
        &self.shadow_maps
    }

    /// 返回渲染目标模式。
    #[inline]
    pub const fn target_mode(&self) -> RenderTargetMode {
        self.target_mode
    }

    /// 设置可选的后处理堆栈。
    #[cfg(feature = "post")]
    #[inline]
    pub fn set_post_stack(&mut self, post_stack: Option<scenekit_post::PostStack>) {
        self.post_stack = post_stack;
    }

    /// 返回当前的后处理堆栈。
    #[cfg(feature = "post")]
    #[inline]
    pub const fn post_stack(&self) -> Option<&scenekit_post::PostStack> {
        self.post_stack.as_ref()
    }

    /// 返回可变的当前后处理堆栈。
    #[cfg(feature = "post")]
    #[inline]
    pub fn post_stack_mut(&mut self) -> Option<&mut scenekit_post::PostStack> {
        self.post_stack.as_mut()
    }

    /// 从无头渲染目标读取第一个像素。
    ///
    /// 这用于冒烟测试和工具，不适用于每帧游戏逻辑回读。
    pub fn read_headless_pixel(&self) -> Result<[u8; 4], ScenixError> {
        self.read_headless_pixel_at(0, 0)
    }

    /// 从无头渲染目标读取 `(x, y)` 处的像素。
    ///
    /// 蒙皮/形变的 GPU 断言要比较同一个物体在位移前后的两个采样点，因此回读
    /// 必须能指定坐标。越界时返回 `InvalidState`。
    pub fn read_headless_pixel_at(&self, x: u32, y: u32) -> Result<[u8; 4], ScenixError> {
        let offscreen = self
            .offscreen
            .as_ref()
            .ok_or(ScenixError::Gpu(GpuError::Unsupported))?;
        if x >= self.config.width || y >= self.config.height {
            return Err(ScenixError::Validation(ValidationError::InvalidState));
        }
        read_target_pixel(&self.device, &self.queue, offscreen, x, y)
    }

    fn prepare_draws(
        &self,
        scene: &SceneGraph,
        camera: &PerspectiveCamera,
    ) -> Result<PreparedDraws, ScenixError> {
        let (mut draws, env_draws, culling_stats) =
            collect_visible_draws(scene, &self.gpu_scene, camera).map_err(ScenixError::from)?;
        let mut opaque = Vec::new();
        let mut transparent = Vec::new();
        for draw in draws.drain(..) {
            if draw.transparent {
                transparent.push(draw);
            } else {
                opaque.push(draw);
            }
        }
        sort_opaque_front_to_back(&mut opaque);
        sort_transparent_back_to_front(&mut transparent);

        let stats = FrameStats {
            frame_index: self.frame_index,
            scene_meshes: culling_stats.scene_meshes,
            visible_meshes: culling_stats.visible_meshes,
            culled_meshes: culling_stats.culled_meshes,
            opaque_draws: opaque.len() as u32,
            transparent_draws: transparent.len() as u32,
            lights: self.gpu_scene.light_count() as u32,
            particle_instances: 0,
            target_mode: Some(self.target_mode),
            scene_environments: culling_stats.scene_environments,
            visible_environments: culling_stats.visible_environments,
        };

        Ok((opaque, transparent, env_draws, stats))
    }

    fn render_headless(
        &mut self,
        frame_context: FrameContext,
        visible_meshes: u32,
        zones: RenderZones<'_>,
    ) -> Result<u32, ScenixError> {
        #[cfg(feature = "post")]
        let color_format = self.config.preferred_color_format();
        #[cfg(feature = "post")]
        {
            if self
                .post_stack
                .as_ref()
                .is_some_and(|stack| !stack.is_empty())
            {
                self.ensure_post_source(color_format)?;
                let source_view = self
                    .post_source
                    .as_ref()
                    .unwrap()
                    .texture()
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let particle_instances = self.render_scene_to_view(
                    &source_view,
                    frame_context,
                    visible_meshes,
                    zones.opaque,
                    zones.transparent,
                    zones.env,
                );
                let final_view = self
                    .offscreen
                    .as_ref()
                    .ok_or(ScenixError::Gpu(GpuError::Init))?
                    .texture()
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let context = scenekit_post::PostContext {
                    frame_index: self.frame_index,
                    resolution: Vec2::new(self.config.width as f32, self.config.height as f32),
                    color_format,
                };
                self.post_stack.as_mut().unwrap().apply_to_view(
                    &self.device,
                    &self.queue,
                    &source_view,
                    &final_view,
                    context,
                )?;
                return Ok(particle_instances);
            }
        }

        let view = self
            .offscreen
            .as_ref()
            .ok_or(ScenixError::Gpu(GpuError::Init))?
            .texture()
            .create_view(&wgpu::TextureViewDescriptor::default());
        let particle_instances = self.render_scene_to_view(
            &view,
            frame_context,
            visible_meshes,
            zones.opaque,
            zones.transparent,
            zones.env,
        );
        Ok(particle_instances)
    }

    fn render_surface(
        &mut self,
        frame_context: FrameContext,
        visible_meshes: u32,
        zones: RenderZones<'_>,
    ) -> Result<u32, ScenixError> {
        let surface = self
            .surface
            .as_ref()
            .ok_or(ScenixError::Gpu(GpuError::Init))?;
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(0);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                let config = configure_surface(surface, &self.adapter, &self.device, &self.config);
                self.surface_config = Some(config);
                return Ok(0);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(ScenixError::Gpu(GpuError::Unsupported));
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let format = self.surface_config.as_ref().map_or_else(
            || self.config.preferred_color_format(),
            |config| config.format,
        );
        let particle_instances =
            self.render_to_final_view(&view, format, frame_context, visible_meshes, zones)?;
        self.queue.present(frame);
        Ok(particle_instances)
    }

    fn render_to_final_view(
        &mut self,
        view: &wgpu::TextureView,
        #[cfg_attr(not(feature = "post"), allow(unused_variables))] format: wgpu::TextureFormat,
        frame_context: FrameContext,
        visible_meshes: u32,
        zones: RenderZones<'_>,
    ) -> Result<u32, ScenixError> {
        #[cfg(feature = "post")]
        {
            if self
                .post_stack
                .as_ref()
                .is_some_and(|stack| !stack.is_empty())
            {
                self.ensure_post_source(format)?;
                let source_view = self
                    .post_source
                    .as_ref()
                    .unwrap()
                    .texture()
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let particle_instances = self.render_scene_to_view(
                    &source_view,
                    frame_context,
                    visible_meshes,
                    zones.opaque,
                    zones.transparent,
                    zones.env,
                );
                let context = scenekit_post::PostContext {
                    frame_index: self.frame_index,
                    resolution: Vec2::new(self.config.width as f32, self.config.height as f32),
                    color_format: format,
                };
                self.post_stack.as_mut().unwrap().apply_to_view(
                    &self.device,
                    &self.queue,
                    &source_view,
                    view,
                    context,
                )?;
                return Ok(particle_instances);
            }
        }

        let particle_instances = self.render_scene_to_view(
            view,
            frame_context,
            visible_meshes,
            zones.opaque,
            zones.transparent,
            zones.env,
        );
        Ok(particle_instances)
    }

    #[cfg(feature = "post")]
    fn ensure_post_source(&mut self, format: wgpu::TextureFormat) -> Result<(), ScenixError> {
        let replace = self.post_source.as_ref().is_none_or(|target| {
            target.width() != self.config.width
                || target.height() != self.config.height
                || target.format() != format
        });
        if replace {
            self.post_source = Some(TextureTarget::new(
                &self.device,
                "scenekit.post.source",
                self.config.width,
                self.config.height,
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
            ));
        }
        Ok(())
    }

    fn render_scene_to_view(
        &mut self,
        view: &wgpu::TextureView,
        frame_context: FrameContext,
        visible_meshes: u32,
        opaque: &[crate::DrawSubmission],
        transparent: &[crate::DrawSubmission],
        env_draws: &[EnvironmentDrawSubmission],
    ) -> u32 {
        let frame_uniform = FrameUniform {
            view_projection: mat4_uniform(frame_context.view_projection),
            camera_position_frame: [
                frame_context.camera_position.x,
                frame_context.camera_position.y,
                frame_context.camera_position.z,
                frame_context.frame_index as f32,
            ],
            resolution: [
                frame_context.resolution.x,
                frame_context.resolution.y,
                frame_context.elapsed,
                1.0 / frame_context.resolution.y.max(1.0),
            ],
        };
        self.queue.write_buffer(
            &self.uniforms.frame_buffer,
            0,
            bytemuck::bytes_of(&frame_uniform),
        );
        let light_uniform = self.light_uniform();
        self.queue.write_buffer(
            &self.uniforms.light_buffer,
            0,
            bytemuck::bytes_of(&light_uniform),
        );
        let draw_count = opaque.len() + transparent.len();
        // Environment object uniforms append after the mesh slots.
        #[cfg(feature = "environment")]
        let env_count = env_draws.len();
        #[cfg(not(feature = "environment"))]
        let env_count = 0_usize;
        if self
            .uniforms
            .ensure_draw_capacity(&self.device, draw_count + env_count)
        {
            self.rebuild_material_texture_bind_groups();
        }
        // Environment belt growth + stale bind groups are settled before
        // uniforms are packed so draws never reference a dead buffer.
        #[cfg(feature = "environment")]
        if self
            .uniforms
            .ensure_environment_capacity(&self.device, env_draws.len())
        {
            self.environment_bind_groups_dirty = true;
        }
        #[cfg(feature = "environment")]
        if self.environment_bind_groups_dirty {
            self.rebuild_environment_bind_groups();
        }
        self.upload_skin_storage();
        let mut object_bytes =
            vec![0_u8; self.uniforms.object_stride as usize * (draw_count + env_count).max(1)];
        let mut material_bytes =
            vec![0_u8; self.uniforms.material_stride as usize * draw_count.max(1)];
        for (draw_index, draw) in opaque.iter().chain(transparent.iter()).enumerate() {
            let material_uniform = match self.gpu_scene.material(draw.material_id) {
                Some(material) => material_uniform(material),
                #[cfg(feature = "nodes")]
                None => match self.gpu_scene.node_material(draw.material_id) {
                    Some(slot) => crate::node_material::node_material_uniform(slot),
                    None => continue,
                },
                #[cfg(not(feature = "nodes"))]
                None => continue,
            };
            let object_uniform = ObjectUniform {
                world: mat4_uniform(draw.world_matrix),
                skin: self.skin_block(draw.mesh_id),
            };
            let object_offset = self.uniforms.object_stride as usize * draw_index;
            let material_offset = self.uniforms.material_stride as usize * draw_index;
            object_bytes[object_offset..object_offset + core::mem::size_of::<ObjectUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&object_uniform));
            material_bytes
                [material_offset..material_offset + core::mem::size_of::<MaterialUniform>()]
                .copy_from_slice(bytemuck::bytes_of(&material_uniform));
        }
        // Environment object uniforms land in slots `[draw_count,
        // draw_count + env_count)` of the shared object belt.
        #[cfg(feature = "environment")]
        if !env_draws.is_empty() {
            let stride = self.uniforms.object_stride as usize;
            for (belt_index, env) in env_draws.iter().enumerate() {
                let env_uniform = ObjectUniform {
                    world: mat4_uniform(env.world_matrix),
                    skin: SkinBlock::default(),
                };
                let offset = stride * (draw_count + belt_index);
                object_bytes[offset..offset + core::mem::size_of::<ObjectUniform>()]
                    .copy_from_slice(bytemuck::bytes_of(&env_uniform));
            }
        }
        if draw_count + env_count > 0 {
            self.queue
                .write_buffer(&self.uniforms.object_buffer, 0, &object_bytes);
        }
        if draw_count > 0 {
            self.queue
                .write_buffer(&self.uniforms.material_buffer, 0, &material_bytes);
        }
        // Node pipelines must exist before the first node draw is submitted.
        #[cfg(feature = "nodes")]
        {
            self.ensure_node_pipelines(opaque);
            self.ensure_node_pipelines(transparent);
        }
        // Environment pipelines + uniform belt packing.
        #[cfg(feature = "environment")]
        {
            self.ensure_environment_pipelines(env_draws);
        }
        #[cfg(feature = "environment")]
        if !env_draws.is_empty() {
            let stride = self.uniforms.environment_stride() as usize;
            let mut env_bytes = vec![0_u8; stride * env_draws.len()];
            for (belt_index, env) in env_draws.iter().enumerate() {
                let Some(slot) = self.gpu_scene.environment(env.material_id) else {
                    continue;
                };
                let payload = slot.uniform();
                let offset = stride * belt_index;
                env_bytes[offset..offset + payload.len()].copy_from_slice(payload);
            }
            self.queue
                .write_buffer(self.uniforms.environment_buffer(), 0, &env_bytes);
        }

        let clear = if visible_meshes > 0 {
            wgpu::Color {
                r: 0.12,
                g: 0.22,
                b: 0.34,
                a: 1.0,
            }
        } else {
            self.config.clear_color
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scenekit.frame.encoder"),
            });
        let particle_instances;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scenekit.frame.clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.gbuffer.depth().view(),
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if visible_meshes > 0 || !env_draws.is_empty() {
                pass.set_bind_group(0, &self.uniforms.frame_bind_group, &[]);
                pass.set_bind_group(3, &self.uniforms.light_bind_group, &[]);
            }
            // Node draws rotate pipelines; built-ins share one pipeline. A
            // fresh render pass binds no pipeline, so the first draw must
            // always bind one: start pessimistic, not optimistic.
            let mut node_pipeline_hash: Option<u64> = None;
            let mut pipeline_is_builtin = false;

            // Sky backgrounds paint behind opaque geometry.
            #[cfg(feature = "environment")]
            self.encode_environment_section(
                &mut pass,
                env_draws,
                EnvironmentShaderKind::Sky,
                draw_count,
                &mut pipeline_is_builtin,
            );
            if visible_meshes > 0 {
                self.encode_mesh_range(
                    &mut pass,
                    opaque,
                    0,
                    &mut node_pipeline_hash,
                    &mut pipeline_is_builtin,
                );
            }
            // Terrain splats land with opaque geometry.
            #[cfg(feature = "environment")]
            self.encode_environment_section(
                &mut pass,
                env_draws,
                EnvironmentShaderKind::Terrain,
                draw_count,
                &mut pipeline_is_builtin,
            );
            if visible_meshes > 0 {
                self.encode_mesh_range(
                    &mut pass,
                    transparent,
                    opaque.len(),
                    &mut node_pipeline_hash,
                    &mut pipeline_is_builtin,
                );
            }
            // Water alpha-blends over everything mesh-side.
            #[cfg(feature = "environment")]
            self.encode_environment_section(
                &mut pass,
                env_draws,
                EnvironmentShaderKind::Water,
                draw_count,
                &mut pipeline_is_builtin,
            );
            let _ = pipeline_is_builtin;

            // Particle billboards encode after meshes so they blend over the
            // lit scene while depth-testing against it.
            #[cfg(feature = "particles")]
            {
                particle_instances = self.particles.encode_frame(&mut pass);
            }
            #[cfg(not(feature = "particles"))]
            {
                particle_instances = 0_u32;
            }
        }
        self.queue.submit(Some(encoder.finish()));
        particle_instances
    }

    /// 编码一段连续的网格绘制（沿用旧的管线轮换逻辑）。
    fn encode_mesh_range(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        draws: &[crate::DrawSubmission],
        first_draw_index: usize,
        #[cfg_attr(not(feature = "nodes"), allow(unused_variables))]
        node_pipeline_hash: &mut Option<u64>,
        pipeline_is_builtin: &mut bool,
    ) {
        // 每次调用都从一个未绑定的内置管线开始追踪：新 render pass 不绑定任何
        // 管线，而环境段可能已经把内置标记打回 false。
        let mut bound_skin_mode: Option<SkinMode> = None;
        for (offset, draw) in draws.iter().enumerate() {
            let draw_index = first_draw_index + offset;
            let Some(mesh) = self.gpu_scene.mesh(draw.mesh_id) else {
                continue;
            };
            let material = self.gpu_scene.material(draw.material_id);
            #[cfg(feature = "nodes")]
            if material.is_none() && !self.node_pipelines.is_empty() {
                let Some(slot) = self.gpu_scene.node_material(draw.material_id) else {
                    continue;
                };
                let Some(pipeline) = self.node_pipelines.get(&slot.shader_hash) else {
                    continue;
                };
                if !*pipeline_is_builtin || *node_pipeline_hash != Some(slot.shader_hash) {
                    pass.set_pipeline(pipeline);
                    *pipeline_is_builtin = false;
                }
                *node_pipeline_hash = Some(slot.shader_hash);
                pass.set_bind_group(
                    1,
                    &self.uniforms.object_bind_group,
                    &[(draw_index as u64 * self.uniforms.object_stride) as u32],
                );
                pass.set_bind_group(
                    2,
                    self.node_material_bind_group(slot),
                    &[(draw_index as u64 * self.uniforms.material_stride) as u32],
                );
                pass.set_vertex_buffer(0, mesh.vertex_buffer().slice(..));
                pass.set_index_buffer(
                    mesh.index_buffer().slice(..),
                    mesh.packed().index_format.to_wgpu(),
                );
                pass.draw_indexed(0..mesh.packed().index_count, 0, 0..1);
                continue;
            }
            let Some(material) = material else {
                continue;
            };
            let skin_mode = if self.skin_vertex_buffers.contains_key(&draw.mesh_id) {
                SkinMode::Skinned
            } else {
                SkinMode::Plain
            };
            let Some(pipeline) = self.draw_pipelines.get(&skin_mode) else {
                continue;
            };
            if !*pipeline_is_builtin || bound_skin_mode != Some(skin_mode) {
                pass.set_pipeline(pipeline);
                *pipeline_is_builtin = true;
                bound_skin_mode = Some(skin_mode);
            }
            #[cfg(feature = "nodes")]
            if node_pipeline_hash.is_some() {
                *node_pipeline_hash = None;
            }
            pass.set_bind_group(
                1,
                &self.uniforms.object_bind_group,
                &[(draw_index as u64 * self.uniforms.object_stride) as u32],
            );
            pass.set_bind_group(
                2,
                self.material_bind_group(material),
                &[(draw_index as u64 * self.uniforms.material_stride) as u32],
            );
            pass.set_vertex_buffer(0, mesh.vertex_buffer().slice(..));
            if let Some(skin_vertex_buffer) = self.skin_vertex_buffers.get(&draw.mesh_id) {
                pass.set_vertex_buffer(1, skin_vertex_buffer.slice(..));
            }
            pass.set_index_buffer(
                mesh.index_buffer().slice(..),
                mesh.packed().index_format.to_wgpu(),
            );
            pass.draw_indexed(0..mesh.packed().index_count, 0, 0..1);
        }
    }

    /// 按带顺序编码某一着色器类型的全部环境绘制。
    #[cfg(feature = "environment")]
    fn encode_environment_section(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        env_draws: &[EnvironmentDrawSubmission],
        wanted: EnvironmentShaderKind,
        object_slot_base: usize,
        pipeline_is_builtin: &mut bool,
    ) {
        for (belt_index, env) in env_draws.iter().enumerate() {
            let Some(slot) = self.gpu_scene.environment(env.material_id) else {
                continue;
            };
            if slot.kind() != wanted {
                continue;
            }
            let Some(group) = self.environment_bind_groups.get(&env.material_id) else {
                continue;
            };
            let Some(pipeline) = self.environment_pipelines.get(&wanted) else {
                continue;
            };
            pass.set_pipeline(pipeline);
            *pipeline_is_builtin = false;
            pass.set_bind_group(
                1,
                &self.uniforms.object_bind_group,
                &[((object_slot_base + belt_index) as u64 * self.uniforms.object_stride) as u32],
            );
            pass.set_bind_group(
                2,
                group,
                &[(belt_index as u64 * self.uniforms.environment_stride()) as u32],
            );
            let mesh = slot.mesh();
            pass.set_vertex_buffer(0, mesh.vertex_buffer().slice(..));
            pass.set_index_buffer(
                mesh.index_buffer().slice(..),
                mesh.packed().index_format.to_wgpu(),
            );
            pass.draw_indexed(0..mesh.packed().index_count, 0, 0..1);
        }
    }

    /// 注册（或替换）一个由已校验的 `scenekit-nodes` 图生成的节点材质。
    ///
    /// 节点材质存放在独立的节点槽位注册表里：绘制从共用的材质布局取像素状态，
    /// 管线则在内置着色器与生成的 WGSL 模块之间轮换。纹理必须另外通过
    /// [`Renderer::register_texture2d`] 注册。
    ///
    /// # 错误
    /// 材质 id 为空时返回 `InvalidId`；图产生节点诊断信息时返回
    /// `InvalidState`。
    #[cfg(feature = "nodes")]
    pub fn register_node_material(
        &mut self,
        material_id: MaterialId,
        material: &scenekit_nodes::NodeMaterial,
    ) -> Result<(), ScenixError> {
        if material_id.is_null() {
            return Err(ScenixError::from(ValidationError::InvalidId));
        }
        if !material.validate().is_empty() {
            return Err(ScenixError::from(ValidationError::InvalidState));
        }
        let program = scenekit_nodes::generate_material_wgsl(
            material,
            &scenekit_nodes::WgslOptions::default(),
        )
        .map_err(|_| ScenixError::from(ValidationError::InvalidState))?;
        let shader_hash = match material.pipeline_key().shader {
            scenekit_material::ShaderKind::Custom(hash) => hash,
            _ => return Err(ScenixError::from(ValidationError::InvalidState)),
        };
        let slot = crate::NodeMaterialSlot {
            shader_hash,
            wgsl_source: program.into_source(),
            texture: material.texture(),
            base_color: material.base_color(),
            emissive: material.emissive(),
            metallic: material.metallic(),
            roughness: material.roughness(),
            alpha_cutoff: material.alpha_cutoff().unwrap_or(-1.0),
            alpha_mode: material.alpha_mode(),
            double_sided: material.double_sided(),
            feature_bits: material.feature_bits(),
        };
        self.gpu_scene
            .register_node_material(material_id, slot)
            .map_err(ScenixError::from)
    }

    /// 注销一个节点材质槽位。
    #[cfg(feature = "nodes")]
    pub fn unregister_node_material(&mut self, material_id: MaterialId) -> bool {
        self.gpu_scene.unregister_node_material(material_id)
    }

    /// 注册（或替换）一个环境材质（`environment` 特性）。
    ///
    /// 环境绘制有各自的 uniform 带与管线族：地形槽携带打包好的区块几何，天空槽
    /// 用内部生成的半球，水面槽用内部生成的平面片，再由 CPU 波场参数驱动位移。
    ///
    /// # 错误
    /// 材质 id 为空时返回 `InvalidId`；CPU 场景数据在打包或校验阶段暴露的几何
    /// 错误原样返回。
    #[cfg(feature = "environment")]
    pub fn register_environment(
        &mut self,
        material_id: MaterialId,
        environment: EnvironmentMaterial<'_>,
    ) -> Result<(), ScenixError> {
        if material_id.is_null() {
            return Err(ScenixError::from(scenekit_core::ValidationError::InvalidId));
        }
        let slot = match environment {
            EnvironmentMaterial::Terrain(material, geometry) => {
                crate::environment_slots::build_terrain_slot(&self.device, material, geometry)
            }
            EnvironmentMaterial::Sky(material) => {
                crate::environment_slots::build_sky_slot(&self.device, material)
            }
            EnvironmentMaterial::Water(material, waves) => {
                crate::environment_slots::build_water_slot(&self.device, material, waves)
            }
        }
        .map_err(ScenixError::from)?;
        self.gpu_scene
            .register_environment(material_id, slot)
            .map_err(ScenixError::from)?;
        self.environment_bind_groups.remove(&material_id);
        self.environment_bind_groups_dirty = true;
        Ok(())
    }

    /// 注销一个环境槽位。
    #[cfg(feature = "environment")]
    pub fn unregister_environment(&mut self, material_id: MaterialId) -> bool {
        self.environment_bind_groups.remove(&material_id);
        self.gpu_scene.unregister_environment(material_id)
    }

    /// 已注册的环境槽位数量。
    #[cfg(feature = "environment")]
    #[inline]
    pub fn environment_count(&self) -> usize {
        self.gpu_scene.environment_count()
    }

    /// 在帧绘制循环前补齐缺失的环境管线。
    #[cfg(feature = "environment")]
    fn ensure_environment_pipelines(&mut self, env_draws: &[EnvironmentDrawSubmission]) {
        for env in env_draws {
            let Some(slot) = self.gpu_scene.environment(env.material_id) else {
                continue;
            };
            let kind = slot.kind();
            self.environment_pipelines.entry(kind).or_insert_with(|| {
                crate::environment_slots::create_env_pipeline(
                    &self.device,
                    &self.uniforms,
                    kind,
                    self.environment_pipeline_format,
                )
            });
        }
    }

    /// 纹理/带变更后重建环境绑定组。
    #[cfg(feature = "environment")]
    fn rebuild_environment_bind_groups(&mut self) {
        self.environment_bind_groups.clear();
        for (material_id, slot) in self.gpu_scene.environments() {
            let textures = slot.textures();
            let group = crate::environment_slots::create_env_bind_group(
                &self.device,
                self.uniforms.environment_layout(),
                self.uniforms.environment_buffer(),
                self.uniforms.environment_sampler(),
                &self.environment_view(textures[0]),
                &self.environment_view(textures[1]),
            );
            self.environment_bind_groups.insert(*material_id, group);
        }
        self.environment_bind_groups_dirty = false;
    }

    /// 把槽位纹理解析成可采样视图；缺纹理时退回共用的中性 1x1 视图。
    #[cfg(feature = "environment")]
    fn environment_view(&self, texture_id: Option<TextureId>) -> wgpu::TextureView {
        let source = texture_id
            .and_then(|texture_id| self.render_targets.get(&texture_id))
            .map(|target| {
                target
                    .texture()
                    .create_view(&wgpu::TextureViewDescriptor::default())
            })
            .or_else(|| {
                texture_id
                    .and_then(|texture_id| self.texture_resources.get(&texture_id))
                    .map(|resource| resource.view.clone())
            });
        source.unwrap_or_else(|| wgpu_device_texture_neutral_view(&self.device))
    }

    /// 在帧绘制循环前补齐缺失的节点管线。每个不同的图哈希只建一次，管线跨帧
    /// 保留。
    #[cfg(feature = "nodes")]
    fn ensure_node_pipelines(&mut self, draws: &[crate::DrawSubmission]) {
        if self.gpu_scene.node_material_count() == 0 {
            return;
        }
        for draw in draws {
            if self.gpu_scene.material(draw.material_id).is_some() {
                continue;
            }
            let Some(slot) = self.gpu_scene.node_material(draw.material_id) else {
                continue;
            };
            let hash = slot.shader_hash;
            self.node_pipelines.entry(hash).or_insert_with(|| {
                crate::node_material::create_node_pipeline(
                    &self.device,
                    &self.uniforms,
                    &slot.wgsl_source,
                    self.node_pipeline_format,
                )
            });
        }
    }

    /// 解析节点绘制的材质绑定组：槽位纹理，或缺省时经共用材质布局取用的白纹理。
    #[cfg(feature = "nodes")]
    fn node_material_bind_group(&self, slot: &crate::NodeMaterialSlot) -> &wgpu::BindGroup {
        slot.texture
            .and_then(|texture_id| self.texture_resources.get(&texture_id))
            .and_then(|resource| resource.material_bind_group.as_ref())
            .unwrap_or(&self.uniforms.material_bind_group)
    }

    fn frame_context(&self, camera: &PerspectiveCamera) -> FrameContext {
        FrameContext {
            frame_index: self.frame_index,
            resolution: Vec2::new(self.config.width as f32, self.config.height as f32),
            view: camera.view_matrix(),
            projection: camera.projection_matrix(),
            view_projection: camera.view_projection(),
            camera_position: camera.position,
            elapsed: self.started_at.elapsed().as_secs_f32(),
        }
    }

    pub(crate) fn material_bind_group(&self, material: &RendererMaterial) -> &wgpu::BindGroup {
        material_albedo_texture(material)
            .and_then(|texture_id| self.texture_resources.get(&texture_id))
            .and_then(|resource| resource.material_bind_group.as_ref())
            .unwrap_or(&self.uniforms.material_bind_group)
    }

    fn rebuild_material_texture_bind_groups(&mut self) {
        for resource in self.texture_resources.values_mut() {
            if !resource.material_bindable {
                resource.material_bind_group = None;
                continue;
            }
            resource.material_bind_group = Some(material_bind_group(
                &self.device,
                "scenekit.material.texture.bind_group",
                &self.uniforms.material_layout,
                &self.uniforms.material_buffer,
                core::mem::size_of::<MaterialUniform>(),
                &resource.sampler,
                &resource.view,
            ));
        }
    }

    fn light_uniform(&self) -> LightUniform {
        let mut uniform = LightUniform::default();
        let mut directional_count = 0.0_f32;
        let mut point_count = 0.0_f32;
        let mut spot_count = 0.0_f32;
        let mut extra_count = 0.0_f32;

        for (_, light) in self.gpu_scene.lights().take(32) {
            match light {
                RendererLight::Ambient(light) => {
                    uniform.ambient[0] += light.color.r * light.intensity;
                    uniform.ambient[1] += light.color.g * light.intensity;
                    uniform.ambient[2] += light.color.b * light.intensity;
                }
                RendererLight::Hemisphere(light) => {
                    uniform.ambient[0] +=
                        (light.sky_color.r + light.ground_color.r) * 0.5 * light.intensity;
                    uniform.ambient[1] +=
                        (light.sky_color.g + light.ground_color.g) * 0.5 * light.intensity;
                    uniform.ambient[2] +=
                        (light.sky_color.b + light.ground_color.b) * 0.5 * light.intensity;
                    extra_count += 1.0;
                }
                RendererLight::Directional(light) => {
                    if directional_count == 0.0 {
                        uniform.directional_direction = [
                            light.direction.x,
                            light.direction.y,
                            light.direction.z,
                            light.shadow.map_or(0.0, |_| 1.0),
                        ];
                        uniform.directional_color =
                            [light.color.r, light.color.g, light.color.b, light.intensity];
                    }
                    directional_count += 1.0;
                }
                RendererLight::Point(light) => {
                    if point_count == 0.0 {
                        uniform.point_position_range = [0.0, 2.0, 2.5, light.range];
                        uniform.point_color =
                            [light.color.r, light.color.g, light.color.b, light.intensity];
                    }
                    point_count += 1.0;
                }
                RendererLight::Spot(light) => {
                    if spot_count == 0.0 {
                        uniform.spot_direction_angle = [0.0, -1.0, 0.0, light.angle];
                        uniform.spot_color =
                            [light.color.r, light.color.g, light.color.b, light.intensity];
                    }
                    spot_count += 1.0;
                }
                RendererLight::Area(light) => {
                    uniform.ambient[0] += light.color.r * light.intensity * 0.08;
                    uniform.ambient[1] += light.color.g * light.intensity * 0.08;
                    uniform.ambient[2] += light.color.b * light.intensity * 0.08;
                    extra_count += 1.0;
                }
                RendererLight::Probe(light) => {
                    uniform.environment[0] += light.sh_coefficients[0].x * light.intensity;
                    uniform.environment[1] += light.sh_coefficients[0].y * light.intensity;
                    uniform.environment[2] += light.sh_coefficients[0].z * light.intensity;
                    extra_count += 1.0;
                }
            }
        }

        if let Some(environment) = self.environment {
            uniform.environment[0] += 0.08 * environment.intensity;
            uniform.environment[1] += 0.1 * environment.intensity;
            uniform.environment[2] += 0.14 * environment.intensity;
            uniform.environment[3] = environment.intensity;
            if let Some(RendererLight::Probe(probe)) = environment
                .light_probe
                .and_then(|light_id| self.gpu_scene.lights().find(|(id, _)| **id == light_id))
                .map(|(_, light)| light)
            {
                uniform.environment[0] += probe.sh_coefficients[0].x * probe.intensity;
                uniform.environment[1] += probe.sh_coefficients[0].y * probe.intensity;
                uniform.environment[2] += probe.sh_coefficients[0].z * probe.intensity;
            }
        }

        uniform.counts = [directional_count, point_count, spot_count, extra_count];
        uniform
    }

    fn geometry_memory_bytes(&self) -> u64 {
        self.gpu_scene.geometry_memory_bytes()
    }

    fn texture_memory_bytes(&self) -> u64 {
        let texture_bytes = self
            .texture_resources
            .values()
            .map(|resource| resource.byte_len)
            .sum::<u64>();
        let target_bytes = self
            .render_targets
            .values()
            .map(|target| texture_target_byte_len(target.width(), target.height(), target.format()))
            .sum::<u64>();
        texture_bytes + target_bytes
    }

    fn uniform_memory_bytes(&self) -> u64 {
        self.uniforms.object_stride * self.uniforms.draw_capacity as u64
            + self.uniforms.material_stride * self.uniforms.draw_capacity as u64
            + core::mem::size_of::<FrameUniform>() as u64
            + core::mem::size_of::<LightUniform>() as u64
    }
}

/// 环境槽位未绑纹理时共用的中性（白色）纹理视图。
#[cfg(feature = "environment")]
fn wgpu_device_texture_neutral_view(device: &wgpu::Device) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scenekit.environment.neutral"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

pub(crate) fn material_uniform(material: &RendererMaterial) -> MaterialUniform {
    // 族编码只有一张权威表：`RendererMaterial::preview_shader_code`。
    let shader_code = material.preview_shader_code();
    match material {
        RendererMaterial::Pbr(material) => MaterialUniform::new(
            material.albedo,
            material.emissive,
            material.metallic,
            material.roughness,
            material.alpha_cutoff(),
            shader_code,
            material.pipeline_key().feature_bits,
        ),
        RendererMaterial::Physical(material) => MaterialUniform::new(
            material.base.albedo,
            material.base.emissive,
            material.base.metallic,
            material.base.roughness,
            material.alpha_cutoff(),
            shader_code,
            material.pipeline_key().feature_bits,
        ),
        RendererMaterial::Unlit(material) => MaterialUniform::new(
            material.color,
            Vec3::ZERO,
            0.0,
            1.0,
            material.alpha_cutoff(),
            shader_code,
            material.pipeline_key().feature_bits,
        ),
        RendererMaterial::Lambert(material) => MaterialUniform::new(
            material.color,
            material.emissive,
            0.0,
            1.0,
            material.alpha_cutoff(),
            shader_code,
            material.pipeline_key().feature_bits,
        ),
        RendererMaterial::Toon(material) => MaterialUniform::new(
            material.color,
            Vec3::ZERO,
            0.0,
            1.0,
            material.alpha_cutoff(),
            shader_code,
            material.pipeline_key().feature_bits,
        ),
        RendererMaterial::Wireframe(material) => MaterialUniform::new(
            scenekit_core::Color {
                a: material.opacity,
                ..material.color
            },
            Vec3::ZERO,
            0.0,
            1.0,
            material.alpha_cutoff(),
            shader_code,
            material.pipeline_key().feature_bits,
        ),
        RendererMaterial::Normal(material) => MaterialUniform::new(
            scenekit_core::Color::WHITE,
            Vec3::ZERO,
            0.0,
            1.0,
            material.alpha_cutoff(),
            shader_code,
            material.pipeline_key().feature_bits,
        ),
    }
}

fn material_albedo_texture(material: &RendererMaterial) -> Option<TextureId> {
    match material {
        RendererMaterial::Pbr(material) => material.albedo_texture,
        RendererMaterial::Physical(material) => material.base.albedo_texture,
        RendererMaterial::Unlit(material) => material.color_texture,
        RendererMaterial::Toon(material) => material.color_texture.or(material.gradient_map),
        _ => None,
    }
}

fn upload_texture2d(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    material_buffer: &wgpu::Buffer,
    texture: &Texture2D,
    sampler: Sampler,
) -> Result<TextureGpuResource, ScenixError> {
    let format = to_supported_wgpu_format(device, texture.format)?;
    let gpu_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: texture.label.as_deref().or(Some("scenekit.texture2d")),
        size: wgpu::Extent3d {
            width: texture.width,
            height: texture.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: texture.mip_levels.max(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for level in 0..texture.mip_levels.max(1) {
        let range = texture.mip_level_range(level).map_err(ScenixError::from)?;
        let (width, height) = TextureFormat::mip_dimensions(texture.width, texture.height, level);
        write_texture_level(
            queue,
            &gpu_texture,
            TextureLevelUpload {
                format: texture.format,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                width,
                height,
                depth: 1,
                data: &texture.data[range],
            },
        )?;
    }
    let view = gpu_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let gpu_sampler = create_sampler(device, sampler);
    let material_bindable = texture.format != TextureFormat::Depth32Float;
    let material_bind_group = material_bindable.then(|| {
        material_bind_group(
            device,
            "scenekit.material.texture.bind_group",
            layout,
            material_buffer,
            core::mem::size_of::<MaterialUniform>(),
            &gpu_sampler,
            &view,
        )
    });
    Ok(TextureGpuResource {
        texture: gpu_texture,
        view,
        sampler: gpu_sampler,
        material_bind_group,
        material_bindable,
        byte_len: texture.data.len() as u64,
    })
}

fn upload_texture_cube(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &TextureCube,
    sampler: Sampler,
) -> Result<TextureGpuResource, ScenixError> {
    let format = to_supported_wgpu_format(device, texture.format)?;
    let gpu_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: texture.label.as_deref().or(Some("scenekit.texture_cube")),
        size: wgpu::Extent3d {
            width: texture.size,
            height: texture.size,
            depth_or_array_layers: 6,
        },
        mip_level_count: texture.mip_levels.max(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (face_index, face) in texture.faces.iter().enumerate() {
        for level in 0..texture.mip_levels.max(1) {
            let range = texture.mip_level_range(level).map_err(ScenixError::from)?;
            let (width, height) = TextureFormat::mip_dimensions(texture.size, texture.size, level);
            write_texture_level(
                queue,
                &gpu_texture,
                TextureLevelUpload {
                    format: texture.format,
                    mip_level: level,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: face_index as u32,
                    },
                    width,
                    height,
                    depth: 1,
                    data: &face[range],
                },
            )?;
        }
    }
    let view = gpu_texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("scenekit.texture_cube.view"),
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    });
    let gpu_sampler = create_sampler(device, sampler);
    Ok(TextureGpuResource {
        texture: gpu_texture,
        view,
        sampler: gpu_sampler,
        material_bind_group: None,
        material_bindable: false,
        byte_len: texture.faces.iter().map(Vec::len).sum::<usize>() as u64,
    })
}

fn upload_texture3d(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &Texture3D,
    sampler: Sampler,
) -> Result<TextureGpuResource, ScenixError> {
    let format = to_supported_wgpu_format(device, texture.format)?;
    let gpu_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: texture.label.as_deref().or(Some("scenekit.texture3d")),
        size: wgpu::Extent3d {
            width: texture.width,
            height: texture.height,
            depth_or_array_layers: texture.depth,
        },
        mip_level_count: texture.mip_levels.max(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for level in 0..texture.mip_levels.max(1) {
        let range = texture.mip_level_range(level).map_err(ScenixError::from)?;
        let (width, height) = TextureFormat::mip_dimensions(texture.width, texture.height, level);
        let depth = (texture.depth >> level).max(1);
        write_texture_level(
            queue,
            &gpu_texture,
            TextureLevelUpload {
                format: texture.format,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                width,
                height,
                depth,
                data: &texture.data[range],
            },
        )?;
    }
    let view = gpu_texture.create_view(&wgpu::TextureViewDescriptor::default());
    let gpu_sampler = create_sampler(device, sampler);
    Ok(TextureGpuResource {
        texture: gpu_texture,
        view,
        sampler: gpu_sampler,
        material_bind_group: None,
        material_bindable: false,
        byte_len: texture.data.len() as u64,
    })
}

struct TextureLevelUpload<'a> {
    format: TextureFormat,
    mip_level: u32,
    origin: wgpu::Origin3d,
    width: u32,
    height: u32,
    depth: u32,
    data: &'a [u8],
}

fn write_texture_level(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    upload: TextureLevelUpload<'_>,
) -> Result<(), ScenixError> {
    let bytes_per_row = texture_bytes_per_row(upload.format, upload.width)?;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: upload.mip_level,
            origin: upload.origin,
            aspect: wgpu::TextureAspect::All,
        },
        upload.data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: Some(upload.height),
        },
        wgpu::Extent3d {
            width: upload.width,
            height: upload.height,
            depth_or_array_layers: upload.depth,
        },
    );
    Ok(())
}

fn to_supported_wgpu_format(
    device: &wgpu::Device,
    format: TextureFormat,
) -> Result<wgpu::TextureFormat, ScenixError> {
    let Some(wgpu_format) = crate::to_wgpu_texture_format(format) else {
        return Err(ScenixError::Gpu(GpuError::Unsupported));
    };
    let required = required_texture_features(format);
    if !device.features().contains(required) {
        return Err(ScenixError::Gpu(GpuError::Unsupported));
    }
    Ok(wgpu_format)
}

fn required_texture_features(format: TextureFormat) -> wgpu::Features {
    match format {
        TextureFormat::Bc7RgbaUnorm => wgpu::Features::TEXTURE_COMPRESSION_BC,
        TextureFormat::Astc4x4RgbaUnorm => wgpu::Features::TEXTURE_COMPRESSION_ASTC,
        TextureFormat::Etc2Rgba8Unorm => wgpu::Features::TEXTURE_COMPRESSION_ETC2,
        _ => wgpu::Features::empty(),
    }
}

fn texture_bytes_per_row(format: TextureFormat, width: u32) -> Result<u32, ScenixError> {
    if let Some(bytes_per_pixel) = format.bytes_per_pixel() {
        Ok(width.saturating_mul(bytes_per_pixel as u32))
    } else {
        let (block_width, _) = format
            .block_dimensions()
            .ok_or(ScenixError::Gpu(GpuError::Unsupported))?;
        let bytes_per_block = format
            .bytes_per_block()
            .ok_or(ScenixError::Gpu(GpuError::Unsupported))?;
        Ok(width.div_ceil(block_width) * bytes_per_block as u32)
    }
}

fn texture_target_byte_len(width: u32, height: u32, format: wgpu::TextureFormat) -> u64 {
    let bytes_per_pixel = match format {
        wgpu::TextureFormat::Rgba16Float => 8,
        wgpu::TextureFormat::Depth32Float
        | wgpu::TextureFormat::Rgba8Unorm
        | wgpu::TextureFormat::Rgba8UnormSrgb
        | wgpu::TextureFormat::Bgra8Unorm
        | wgpu::TextureFormat::Bgra8UnormSrgb => 4,
        _ => 4,
    };
    width as u64 * height as u64 * bytes_per_pixel
}

fn create_sampler(device: &wgpu::Device, sampler: Sampler) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("scenekit.texture.sampler"),
        address_mode_u: crate::to_wgpu_address_mode(sampler.address_u),
        address_mode_v: crate::to_wgpu_address_mode(sampler.address_v),
        address_mode_w: crate::to_wgpu_address_mode(sampler.address_w),
        mag_filter: crate::to_wgpu_filter_mode(sampler.mag_filter),
        min_filter: crate::to_wgpu_filter_mode(sampler.min_filter),
        mipmap_filter: to_wgpu_mipmap_filter_mode(sampler.mip_filter),
        compare: crate::to_wgpu_compare(sampler.compare),
        anisotropy_clamp: sampler.anisotropy as u16,
        ..Default::default()
    })
}

fn to_wgpu_mipmap_filter_mode(filter: scenekit_texture::FilterMode) -> wgpu::MipmapFilterMode {
    match filter {
        scenekit_texture::FilterMode::Nearest => wgpu::MipmapFilterMode::Nearest,
        scenekit_texture::FilterMode::Linear => wgpu::MipmapFilterMode::Linear,
    }
}

pub(crate) fn material_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scenekit.material.preview.layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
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
        ],
    })
}

fn material_bind_group(
    device: &wgpu::Device,
    label: &'static str,
    layout: &wgpu::BindGroupLayout,
    material_buffer: &wgpu::Buffer,
    binding_size: usize,
    sampler: &wgpu::Sampler,
    view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: material_buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(binding_size as u64),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(view),
            },
        ],
    })
}

fn default_material_bind_group(
    device: &wgpu::Device,
    label: &'static str,
    layout: &wgpu::BindGroupLayout,
    material_buffer: &wgpu::Buffer,
    binding_size: usize,
) -> wgpu::BindGroup {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scenekit.material.default_white_texture"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
    material_bind_group(
        device,
        label,
        layout,
        material_buffer,
        binding_size,
        &sampler,
        &view,
    )
}

fn read_target_pixel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &TextureTarget,
    x: u32,
    y: u32,
) -> Result<[u8; 4], ScenixError> {
    if x >= target.width() || y >= target.height() {
        return Err(ScenixError::Validation(
            scenekit_core::ValidationError::OutOfRange,
        ));
    }
    let padded_bytes_per_row = 256_u32;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scenekit.target.readback"),
        size: padded_bytes_per_row as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("scenekit.target.readback.encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: target.texture(),
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(1),
            },
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|_| ScenixError::Gpu(GpuError::Upload))?;
    receiver
        .recv()
        .map_err(|_| ScenixError::Gpu(GpuError::Upload))?
        .map_err(|_| ScenixError::Gpu(GpuError::Upload))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|_| ScenixError::Gpu(GpuError::Upload))?;
    let pixel = [mapped[0], mapped[1], mapped[2], mapped[3]];
    drop(mapped);
    buffer.unmap();
    Ok(pixel)
}

fn instance_from_config(config: &RendererConfig) -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = config.backends;
    wgpu::Instance::new(descriptor)
}

fn create_draw_pipelines(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    uniforms: &UniformResources,
) -> HashMap<SkinMode, wgpu::RenderPipeline> {
    [SkinMode::Plain, SkinMode::Skinned]
        .into_iter()
        .map(|mode| {
            (
                mode,
                create_draw_pipeline(device, color_format, uniforms, mode),
            )
        })
        .collect()
}

fn create_draw_pipeline(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    uniforms: &UniformResources,
    mode: SkinMode,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("scenekit.mesh_color.shader"),
        source: wgpu::ShaderSource::Wgsl(MESH_COLOR_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scenekit.mesh_color.layout"),
        bind_group_layouts: &[
            Some(&uniforms.frame_layout),
            Some(&uniforms.object_layout),
            Some(&uniforms.material_layout),
            Some(&uniforms.light_layout),
        ],
        immediate_size: 0,
    });
    let (entry_point, buffers) = match mode {
        SkinMode::Plain => ("vs_main", vec![Some(PackedVertex::layout())]),
        SkinMode::Skinned => (
            "vs_main_skinned",
            vec![
                Some(PackedVertex::layout()),
                Some(crate::gpu_scene::SkinVertex::layout()),
            ],
        ),
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(match mode {
            SkinMode::Plain => "scenekit.mesh_color.pipeline",
            SkinMode::Skinned => "scenekit.mesh_color.skinned.pipeline",
        }),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(entry_point),
            buffers: &buffers,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn uniform_layout(
    device: &wgpu::Device,
    label: &'static str,
    visibility: wgpu::ShaderStages,
    dynamic: bool,
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: dynamic,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// 帧绑定组：binding 0 是相机 uniform，binding 1..3 是全局皮肤存储。
/// 把皮肤数据挂在 group 0 是为了不把 `max_bind_groups` 抬到 5——那会让
/// WebGL 与低特性层的设备拿不到。
fn frame_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("scenekit.frame.layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                // 片元阶段要读相机位置（天空/水面视线，v1.8 环境着色器）。
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

pub(crate) fn uniform_buffer(
    device: &wgpu::Device,
    label: &'static str,
    size: usize,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(1) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(crate) fn uniform_bind_group(
    device: &wgpu::Device,
    label: &'static str,
    layout: &wgpu::BindGroupLayout,
    buffer: &wgpu::Buffer,
    binding_size: usize,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer,
                offset: 0,
                size: wgpu::BufferSize::new(binding_size as u64),
            }),
        }],
    })
}

pub(crate) fn aligned_uniform_size<T>() -> u64 {
    let size = core::mem::size_of::<T>() as u64;
    (size + 255) & !255
}

fn mat4_uniform(matrix: Mat4) -> [[f32; 4]; 4] {
    [
        [
            matrix.cols[0].x,
            matrix.cols[0].y,
            matrix.cols[0].z,
            matrix.cols[0].w,
        ],
        [
            matrix.cols[1].x,
            matrix.cols[1].y,
            matrix.cols[1].z,
            matrix.cols[1].w,
        ],
        [
            matrix.cols[2].x,
            matrix.cols[2].y,
            matrix.cols[2].z,
            matrix.cols[2].w,
        ],
        [
            matrix.cols[3].x,
            matrix.cols[3].y,
            matrix.cols[3].z,
            matrix.cols[3].w,
        ],
    ]
}

async fn request_device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), ScenixError> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|_| ScenixError::Gpu(GpuError::Init))?;
    let optional_features = wgpu::Features::TEXTURE_COMPRESSION_BC
        | wgpu::Features::TEXTURE_COMPRESSION_ETC2
        | wgpu::Features::TEXTURE_COMPRESSION_ASTC;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("scenekit.renderer.device"),
            required_features: adapter.features() & optional_features,
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        })
        .await
        .map_err(|_| ScenixError::Gpu(GpuError::Init))?;
    Ok((adapter, device, queue))
}

fn configure_surface(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    device: &wgpu::Device,
    config: &RendererConfig,
) -> wgpu::SurfaceConfiguration {
    let caps = surface.get_capabilities(adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|format| *format == config.preferred_color_format())
        .or_else(|| caps.formats.first().copied())
        .unwrap_or_else(|| config.preferred_color_format());
    let present_mode = if caps.present_modes.contains(&config.present_mode) {
        config.present_mode
    } else {
        wgpu::PresentMode::Fifo
    };
    let alpha_mode = caps
        .alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Auto);
    let surface_config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: config.width,
        height: config.height,
        present_mode,
        desired_maximum_frame_latency: 2,
        alpha_mode,
        view_formats: vec![],
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    surface.configure(device, &surface_config);
    surface_config
}
