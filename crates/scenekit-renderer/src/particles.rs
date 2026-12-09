//! GPU 粒子支持：广告牌绘制管线、按系统的实例注册表，以及可选的计算模拟钩子。
//!
//! CPU 模拟（`scenekit-particles`）始终是绘制路径的事实来源：宿主运行
//! `ParticleSystem::update`，然后通过 `Renderer::update_particles` 上传渲染项。
//! 计算路径是一种替代方案，由渲染器持有粒子池：`register_particle_compute`
//! 播种一个 64 字节的池，`simulate_particles_compute` 在 GPU 上推进它
//!（重力 + 阻尼 + 线性生命周期淡入淡出 + 确定性环形重生），
//! 将绘制实例直接写入广告牌缓冲区。
//!
//! 两条路径共用一种 64 字节的实例记录：
//!
//! ```text
//! offset 0:  center.xyz + size (w)        广告牌半扩展，世界空间
//! offset 16: color.rgba                   色调在 CPU 上预乘
//! offset 32: uv_rect (u0, v0, u1, v1)     scenekit UV，v0 = 上边缘
//! offset 48: rotation.x (+ pad)           绕视轴的弧度
//! ```
//!
//! 当实例采样子区域（flipbook）时旋转归零：对缩小的 UV 单元做旋转会采样到
//! 单元之外，因此 v1.7.0 严格一次只渲染旋转或 flipbook 之一。

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use scenekit_core::{ParticleSystemId, ValidationError};
use scenekit_math::Vec3;
use scenekit_particles::{Particle, ParticleRenderItem};

/// 一个粒子绘制实例的字节步长。
pub const PARTICLE_INSTANCE_STRIDE: u64 = 64;

/// 一个 GPU 计算池记录的字节步长（四个 `vec4` 字段）。
pub const PARTICLE_POOL_STRIDE: u64 = 64;

/// 积分派发的工作组长度。
const SIM_WORKGROUP: u32 = 64;

/// 单个系统可容纳实例的上限；对应 `scenekit-particles` 中的 CPU 池上限。
pub const PARTICLE_DRAW_LIMIT: u32 = 1 << 18;

/// 采样整张纹理的单位 UV 矩形。
pub const FULL_UV_RECT: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// CPU 绘制路径与计算输出共用的缓冲区用途。
#[allow(dead_code)]
fn particle_buffer_usage() -> wgpu::BufferUsages {
    wgpu::BufferUsages::VERTEX
        | wgpu::BufferUsages::COPY_DST
        | wgpu::BufferUsages::COPY_SRC
        | wgpu::BufferUsages::STORAGE
}

/// 一个 64 字节的绘制实例。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct ParticleInstanceUniform {
    /// 世界空间中心 + 广告牌半扩展。
    pub center_size: [f32; 4],
    /// 线性 rgba 色调（材质色调 × 实例颜色）。
    pub color: [f32; 4],
    /// flipbook 单元 `[u0, v0, u1, v1]`，无网格时为完整矩形。
    pub uv_rect: [f32; 4],
    /// 绕视轴的旋转 + 填充。
    pub rotation_pad: [f32; 4],
}

impl ParticleInstanceUniform {
    /// 打包一个渲染项，将 `tint` 预乘进颜色。
    #[must_use]
    pub fn pack(item: &ParticleRenderItem, tint: [f32; 4]) -> Self {
        let flipbooked = item.uv_rect != FULL_UV_RECT;
        let rotation = if flipbooked { 0.0 } else { item.rotation };
        Self {
            center_size: [
                item.position[0],
                item.position[1],
                item.position[2],
                item.size,
            ],
            color: [
                item.color[0] * tint[0],
                item.color[1] * tint[1],
                item.color[2] * tint[2],
                item.color[3] * tint[3],
            ],
            uv_rect: item.uv_rect,
            rotation_pad: [rotation, 0.0, 0.0, 0.0],
        }
    }
}

/// 馈入渲染路径的每帧广告牌基向量块。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct ParticleParamsUniform {
    /// 世界空间中的相机右向基向量（xyz，w 未使用）。
    pub camera_right: [f32; 4],
    /// 世界空间中的相机上向基向量（xyz，w 未使用）。
    pub camera_up: [f32; 4],
    /// `(elapsed, aspect, dt, frame_index)`。
    pub misc: [f32; 4],
}

impl ParticleParamsUniform {
    /// 从一个 look-at 相机导出朝向相机的基向量。
    #[must_use]
    pub fn from_camera_basis(
        position: Vec3,
        target: Vec3,
        up: Vec3,
        elapsed: f32,
        aspect: f32,
        frame_index: u64,
    ) -> Self {
        let normalize = |v: Vec3| -> Vec3 {
            let length = v.length();
            if length > 1.0e-8 {
                v * (1.0 / length)
            } else {
                Vec3::ZERO
            }
        };
        let back = normalize(position - target);
        let right = normalize(up.cross(back));
        let camera_up = normalize(back.cross(right));
        let right = right.to_array();
        let up = camera_up.to_array();
        Self {
            camera_right: [right[0], right[1], right[2], 0.0],
            camera_up: [up[0], up[1], up[2], 0.0],
            misc: [elapsed, aspect, 0.0, frame_index as f32],
        }
    }
}

/// 一个 64 字节的 GPU 计算池记录。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct PoolItemUniform {
    /// 世界空间位置 + 年龄。
    pub pos_age: [f32; 4],
    /// 速度 + 生命周期。
    pub vel_life: [f32; 4],
    /// 线性 rgba 颜色。
    pub color: [f32; 4],
    /// 尺寸 + 旋转 + 填充。
    pub misc: [f32; 4],
}

impl PoolItemUniform {
    /// 从一个 CPU 模拟的粒子播种一条池记录。
    #[must_use]
    pub fn from_particle(particle: &Particle) -> Self {
        Self {
            pos_age: [
                particle.position.x,
                particle.position.y,
                particle.position.z,
                particle.age,
            ],
            vel_life: [
                particle.velocity.x,
                particle.velocity.y,
                particle.velocity.z,
                particle.lifetime,
            ],
            color: particle.color,
            misc: [particle.size, particle.rotation, 0.0, 0.0],
        }
    }
}

/// GPU 计算模拟的可调参数，一次一个系统。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct ParticleComputeParams {
    /// 重力，`w` 中放 `dt`（秒）。
    pub gravity_dt: [f32; 4],
    /// 出生颜色。
    pub color_from: [f32; 4],
    /// 死亡颜色。
    pub color_to: [f32; 4],
    /// `(drag, spawn_budget, hash_seed, size_from)`。
    pub knobs: [f32; 4],
    /// `(size_to, lifetime_min, lifetime_max, speed_from)`。
    pub fade: [f32; 4],
    /// 默认实例 UV 矩形。
    pub uv_rect: [f32; 4],
    /// 出生原点，`w` 中放 `speed_to`。
    pub origin: [f32; 4],
    /// 出生方向（归一化），`w` 未使用。
    pub direction: [f32; 4],
}

impl Default for ParticleComputeParams {
    fn default() -> Self {
        Self {
            gravity_dt: [0.0, -9.8, 0.0, 1.0 / 60.0],
            color_from: [1.0, 1.0, 1.0, 1.0],
            color_to: [1.0, 1.0, 1.0, 0.0],
            knobs: [0.0, 0.0, 0.0, 1.0],
            fade: [1.0, 0.5, 1.5, 1.0],
            uv_rect: FULL_UV_RECT,
            origin: [0.0, 0.0, 0.0, 2.0],
            direction: [0.0, 1.0, 0.0, 0.0],
        }
    }
}

impl ParticleComputeParams {
    /// 返回为本次模拟步设置新 `dt` 的参数。
    #[must_use]
    pub const fn with_dt(mut self, dt: f32) -> Self {
        self.gravity_dt[3] = dt;
        self
    }

    /// 设置重生通道本步可领取多少死亡槽位。
    #[must_use]
    pub const fn with_spawn_budget(mut self, budget: u32) -> Self {
        self.knobs[1] = budget as f32;
        self
    }
}

/// 一个槽位的精灵绑定状态；同时携带绑定组对象。
#[derive(Debug)]
pub(crate) enum SpriteGroup {
    /// 1x1 白色回退。
    Fallback(wgpu::BindGroup),
    /// 已注册纹理的视图/采样器配对。
    Texture(wgpu::BindGroup),
}

impl SpriteGroup {
    pub(crate) fn group(&self) -> &wgpu::BindGroup {
        match self {
            Self::Fallback(group) | Self::Texture(group) => group,
        }
    }
}

pub(crate) struct ComputeSlot {
    pool: wgpu::Buffer,
    /// 重生窗口的持久环形游标（u32）。
    ring: wgpu::Buffer,
    params: wgpu::Buffer,
    group: wgpu::BindGroup,
    pool_len: u32,
}

pub(crate) struct DrawSlot {
    material: scenekit_material::ParticleMaterial,
    sprite: SpriteGroup,
    instance_buffer: wgpu::Buffer,
    instance_count: u32,
    compute: Option<ComputeSlot>,
}

/// 渲染器持有的按系统粒子注册表。
#[derive(Default)]
pub struct ParticleRegistry {
    slots: HashMap<ParticleSystemId, DrawSlot>,
}

impl ParticleRegistry {
    /// 创建一个空注册表。
    pub fn new() -> Self {
        Self {
            slots: HashMap::new(),
        }
    }

    /// 已注册系统数量。
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// 是否注册了任何系统。
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// 所有系统的绘制实例总数；计算系统会绘制整个池（死亡槽位尺寸为零，
    /// 在光栅化时消失）。
    pub fn instance_count(&self) -> u32 {
        self.slots
            .values()
            .map(|slot| match &slot.compute {
                Some(compute) => compute.pool_len,
                None => slot.instance_count,
            })
            .sum()
    }

    pub(crate) fn compute(&self, system_id: ParticleSystemId) -> Option<&ComputeSlot> {
        self.slots
            .get(&system_id)
            .and_then(|slot| slot.compute.as_ref())
    }

    pub(crate) fn slot(&self, system_id: ParticleSystemId) -> Option<&DrawSlot> {
        self.slots.get(&system_id)
    }

    pub(crate) fn take(&mut self, system_id: ParticleSystemId) -> Option<DrawSlot> {
        self.slots.remove(&system_id)
    }

    pub(crate) fn insert(&mut self, system_id: ParticleSystemId, slot: DrawSlot) {
        self.slots.insert(system_id, slot);
    }

    /// 编码绘制时使用的确定性注册顺序（按系统 id 升序）。
    pub(crate) fn sorted(&self) -> Vec<(ParticleSystemId, &DrawSlot)> {
        let mut pairs: Vec<(ParticleSystemId, &DrawSlot)> =
            self.slots.iter().map(|(id, slot)| (*id, slot)).collect();
        pairs.sort_by_key(|(id, _)| id.get());
        pairs
    }
}

/// 粒子子系统全部由 GPU 持有的资源。
pub(crate) struct ParticleResources {
    sprite_layout: wgpu::BindGroupLayout,
    registry: ParticleRegistry,
    frame_params_group: wgpu::BindGroup,
    params_buffer: wgpu::Buffer,
    fallback_view: wgpu::TextureView,
    fallback_sampler: wgpu::Sampler,
    alpha_pipeline: wgpu::RenderPipeline,
    additive_pipeline: wgpu::RenderPipeline,
    compute_layout: wgpu::BindGroupLayout,
    compute_pipeline: wgpu::ComputePipeline,
    respawn_pipeline: wgpu::ComputePipeline,
}

impl ParticleResources {
    /// 创建管线、布局以及白色回退精灵。
    ///
    /// `frame_buffer` 是渲染器共享的帧 uniform 缓冲区，绑定在 group 0 的
    /// 槽位 0，使相机状态在各通道间集中于一处。
    pub fn new(
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        frame_buffer: &wgpu::Buffer,
    ) -> Self {
        let frame_params_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("scenekit.particles.group0.layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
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
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let sprite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scenekit.particles.group1.layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.params"),
            size: core::mem::size_of::<ParticleParamsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let fallback = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scenekit.particles.default_sprite"),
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
        let fallback_view = fallback.create_view(&wgpu::TextureViewDescriptor::default());
        let fallback_sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scenekit.particles.billboard.shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("shaders/particles_billboard.wgsl").into(),
            ),
        });
        let alpha_pipeline = particle_pipeline(
            device,
            "scenekit.particles.alpha.pipeline",
            color_format,
            &frame_params_layout,
            &sprite_layout,
            &shader,
            wgpu::BlendState::ALPHA_BLENDING,
        );
        let additive_pipeline = particle_pipeline(
            device,
            "scenekit.particles.additive.pipeline",
            color_format,
            &frame_params_layout,
            &sprite_layout,
            &shader,
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::REPLACE,
            },
        );

        let compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scenekit.particles.compute.shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/particles_compute.wgsl").into()),
        });
        let compute_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scenekit.particles.compute.layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("scenekit.particles.compute.pipeline_layout"),
                bind_group_layouts: &[Some(&compute_layout)],
                immediate_size: 0,
            });
        let compute_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("scenekit.particles.compute.pipeline"),
            layout: Some(&compute_pipeline_layout),
            module: &compute_shader,
            entry_point: Some("cs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let respawn_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("scenekit.particles.respawn.pipeline"),
            layout: Some(&compute_pipeline_layout),
            module: &compute_shader,
            entry_point: Some("cs_respawn"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        // The frame+params group binds the shared frame uniform buffer
        // (group 0 slot 0) plus the particle params block (slot 1).
        let frame_params_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scenekit.particles.group0"),
            layout: &frame_params_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: frame_buffer,
                        offset: 0,
                        size: None,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &params_buffer,
                        offset: 0,
                        size: None,
                    }),
                },
            ],
        });

        Self {
            sprite_layout,
            registry: ParticleRegistry::new(),
            frame_params_group,
            params_buffer,
            fallback_view,
            fallback_sampler,
            alpha_pipeline,
            additive_pipeline,
            compute_layout,
            compute_pipeline,
            respawn_pipeline,
        }
    }

    /// 为已注册纹理资源构建精灵绑定组。
    pub(crate) fn texture_group(
        &self,
        device: &wgpu::Device,
        sampler: &wgpu::Sampler,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scenekit.particles.sprite.group"),
            layout: &self.sprite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// 构建白色回退精灵组。
    pub(crate) fn fallback_group(&self, device: &wgpu::Device) -> wgpu::BindGroup {
        self.texture_group(device, &self.fallback_sampler, &self.fallback_view)
    }

    /// 写入每帧相机基向量块；每帧调用一次。
    pub(crate) fn write_params(&mut self, queue: &wgpu::Queue, params: &ParticleParamsUniform) {
        queue.write_buffer(
            &self.params_buffer,
            0,
            bytemuck::bytes_of::<ParticleParamsUniform>(params),
        );
    }

    /// 绑定并绘制每个活动粒子系统；返回用于统计的实例绘制数量。
    pub(crate) fn encode_frame(&self, pass: &mut wgpu::RenderPass<'_>) -> u32 {
        let mut drawn = 0_u32;
        for (_, slot) in self.registry.sorted() {
            let count = match &slot.compute {
                Some(compute) => compute.pool_len,
                None => slot.instance_count,
            };
            if count == 0 {
                continue;
            }
            let pipeline = match slot.material.blend {
                scenekit_material::ParticleBlend::Additive => &self.additive_pipeline,
                scenekit_material::ParticleBlend::Alpha => &self.alpha_pipeline,
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.frame_params_group, &[]);
            pass.set_bind_group(1, slot.sprite.group(), &[]);
            pass.set_vertex_buffer(0, slot.instance_buffer.slice(..));
            pass.draw(0..6, 0..count);
            drawn += count;
        }
        drawn
    }
}

// Registry service helpers (called from Renderer methods).

/// 设备/队列配对打包，使签名不超过参数数量检查上限。
pub(crate) struct GpuIo<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
}

impl ParticleResources {
    /// 安装（或就地覆盖合并）一个 CPU 驱动的绘制槽位并上传实例字节。
    pub(crate) fn store_draw_slot(
        &mut self,
        gpu: &GpuIo<'_>,
        system_id: ParticleSystemId,
        material: &scenekit_material::ParticleMaterial,
        sprite: SpriteGroup,
        instances: &[ParticleInstanceUniform],
    ) -> Result<(), ValidationError> {
        let count = instances.len() as u32;
        if count > PARTICLE_DRAW_LIMIT {
            return Err(ValidationError::OutOfRange);
        }
        let bytes = core::mem::size_of_val(instances) as u64;
        let reusable = self
            .registry
            .take(system_id)
            .filter(|existing| bytes <= existing.instance_buffer.size());
        if let Some(existing) = reusable {
            gpu.queue.write_buffer(
                &existing.instance_buffer,
                0,
                bytemuck::cast_slice(instances),
            );
            self.registry.insert(
                system_id,
                DrawSlot {
                    material: material.clone(),
                    sprite,
                    instance_buffer: existing.instance_buffer,
                    instance_count: count,
                    compute: None,
                },
            );
            return Ok(());
        }
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.instances"),
            size: bytes.max(PARTICLE_INSTANCE_STRIDE),
            usage: particle_buffer_usage(),
            mapped_at_creation: false,
        });
        gpu.queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(instances));
        self.registry.insert(
            system_id,
            DrawSlot {
                material: material.clone(),
                sprite,
                instance_buffer: buffer,
                instance_count: count,
                compute: None,
            },
        );
        Ok(())
    }

    /// 安装一个由 CPU 池快照播种的计算持有槽位。
    pub(crate) fn store_compute_slot(
        &mut self,
        gpu: &GpuIo<'_>,
        system_id: ParticleSystemId,
        material: &scenekit_material::ParticleMaterial,
        sprite: SpriteGroup,
        source: &scenekit_particles::ParticleSystem,
        params: &ParticleComputeParams,
    ) -> Result<(), ValidationError> {
        let source_pool = source.particles();
        if source_pool.len() as u32 > PARTICLE_DRAW_LIMIT {
            return Err(ValidationError::OutOfRange);
        }
        let pool_len = source_pool.len() as u32;
        let pool_records: Vec<PoolItemUniform> = source_pool
            .iter()
            .map(PoolItemUniform::from_particle)
            .collect();
        let pool = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.compute.pool"),
            size: pool_len as u64 * PARTICLE_POOL_STRIDE,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        gpu.queue
            .write_buffer(&pool, 0, bytemuck::cast_slice(&pool_records));
        let ring = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.compute.ring"),
            size: 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let cursor_zero: [u32; 1] = [0];
        gpu.queue
            .write_buffer(&ring, 0, bytemuck::bytes_of(&cursor_zero));
        let sim_params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.compute.params"),
            size: core::mem::size_of::<ParticleComputeParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(
            &sim_params,
            0,
            bytemuck::bytes_of::<ParticleComputeParams>(params),
        );
        // 先决定实例缓冲区，再建绑组：绑组必须绑住绘制通道实际读取的那一块，
        // 否则复用更宽槽位时计算结果会写进一块无人读取的孤儿缓冲。
        let instance_bytes = pool_len as u64 * PARTICLE_INSTANCE_STRIDE;
        let instance_buffer = match self.registry.take(system_id) {
            Some(existing) if existing.instance_buffer.size() >= instance_bytes => {
                existing.instance_buffer
            }
            _ => gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scenekit.particles.compute.instances"),
                size: instance_bytes.max(PARTICLE_INSTANCE_STRIDE),
                usage: particle_buffer_usage(),
                mapped_at_creation: false,
            }),
        };
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scenekit.particles.compute.group"),
            layout: &self.compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &pool,
                        offset: 0,
                        size: None,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &sim_params,
                        offset: 0,
                        size: None,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &ring,
                        offset: 0,
                        size: None,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &instance_buffer,
                        offset: 0,
                        size: None,
                    }),
                },
            ],
        });

        self.registry.insert(
            system_id,
            DrawSlot {
                material: material.clone(),
                sprite,
                instance_buffer,
                instance_count: 0,
                compute: Some(ComputeSlot {
                    pool,
                    ring,
                    params: sim_params,
                    group,
                    pool_len,
                }),
            },
        );
        Ok(())
    }

    /// 供检查与测试使用的 GPU 计算池字节拷贝。
    pub(crate) fn read_pool(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        system_id: ParticleSystemId,
        output: &mut Vec<PoolItemUniform>,
    ) -> Result<(), ValidationError> {
        output.clear();
        let pool = self
            .registry
            .compute(system_id)
            .ok_or(ValidationError::InvalidId)?;
        let bytes = pool.pool_len as u64 * PARTICLE_POOL_STRIDE;
        if bytes == 0 {
            return Ok(());
        }
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.compute.pool.readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scenekit.particles.compute.pool.readback.encoder"),
        });
        encoder.copy_buffer_to_buffer(&pool.pool, 0, &staging, 0, bytes);
        queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|_| ValidationError::InvalidState)?;
        receiver
            .recv()
            .map_err(|_| ValidationError::InvalidState)?
            .map_err(|_| ValidationError::InvalidState)?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|_| ValidationError::InvalidState)?;
        let records: &[PoolItemUniform] = bytemuck::cast_slice(mapped.as_ref());
        output.extend(records.iter().copied());
        drop(mapped);
        staging.unmap();
        Ok(())
    }

    /// 供检查与测试使用的实例缓冲字节拷贝（feature `particles`）。
    ///
    /// 存在的意义：计算通道写入的必须正是绘制通道读取的那一块缓冲。复用
    /// 更宽的历史槽位时，绑组若仍指向新建的窄缓冲，绘制就会停留在旧数据上。
    pub(crate) fn read_instances(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        system_id: ParticleSystemId,
        output: &mut Vec<ParticleInstanceUniform>,
    ) -> Result<(), ValidationError> {
        output.clear();
        let slot = self
            .registry
            .slot(system_id)
            .filter(|slot| slot.compute.is_some())
            .ok_or(ValidationError::InvalidId)?;
        let bytes = slot.instance_buffer.size();
        if bytes == 0 {
            return Ok(());
        }
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.instances.readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scenekit.particles.instances.readback.encoder"),
        });
        encoder.copy_buffer_to_buffer(&slot.instance_buffer, 0, &staging, 0, bytes);
        queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|_| ValidationError::InvalidState)?;
        receiver
            .recv()
            .map_err(|_| ValidationError::InvalidState)?
            .map_err(|_| ValidationError::InvalidState)?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|_| ValidationError::InvalidState)?;
        let records: &[ParticleInstanceUniform] = bytemuck::cast_slice(mapped.as_ref());
        output.extend(records.iter().copied());
        drop(mapped);
        staging.unmap();
        Ok(())
    }

    /// 读取某个计算所属槽位的环形重生游标（`u32`）。
    ///
    /// 只为校验而存在（测试、编辑器）——模拟本身从不需要
    /// 游标的 CPU 副本。
    pub(crate) fn read_ring(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        system_id: ParticleSystemId,
        cursor: &mut u32,
    ) -> Result<(), ValidationError> {
        let pool = self
            .registry
            .compute(system_id)
            .ok_or(ValidationError::InvalidId)?;
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scenekit.particles.compute.ring.readback"),
            size: 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("scenekit.particles.compute.ring.readback.encoder"),
        });
        encoder.copy_buffer_to_buffer(&pool.ring, 0, &staging, 0, 4);
        queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|_| ValidationError::InvalidState)?;
        receiver
            .recv()
            .map_err(|_| ValidationError::InvalidState)?
            .map_err(|_| ValidationError::InvalidState)?;
        let mapped = slice
            .get_mapped_range()
            .map_err(|_| ValidationError::InvalidState)?;
        let bytes: [u8; 4] = [mapped[0], mapped[1], mapped[2], mapped[3]];
        drop(mapped);
        staging.unmap();
        *cursor = u32::from_le_bytes(bytes);
        Ok(())
    }

    /// 为一个系统派发积分与环形重生两趟计算。
    pub(crate) fn encode_simulation(
        &self,
        queue: &wgpu::Queue,
        system_id: ParticleSystemId,
        params: &ParticleComputeParams,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), ValidationError> {
        let compute = self
            .registry
            .compute(system_id)
            .ok_or(ValidationError::InvalidId)?;
        queue.write_buffer(
            &compute.params,
            0,
            bytemuck::bytes_of::<ParticleComputeParams>(params),
        );
        let workgroups = compute.pool_len.div_ceil(SIM_WORKGROUP);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("scenekit.particles.sim.pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.compute_pipeline);
        pass.set_bind_group(0, &compute.group, &[]);
        pass.dispatch_workgroups(workgroups.max(1), 1, 1);
        pass.set_pipeline(&self.respawn_pipeline);
        pass.dispatch_workgroups(1, 1, 1);
        Ok(())
    }

    /// 注销一个系统；返回它此前是否存在。
    pub(crate) fn remove(&mut self, system_id: ParticleSystemId) -> bool {
        self.registry.take(system_id).is_some()
    }
}

/// 按给定混合模式创建一条公告板渲染管线。
fn particle_pipeline(
    device: &wgpu::Device,
    label: &'static str,
    color_format: wgpu::TextureFormat,
    frame_params_layout: &wgpu::BindGroupLayout,
    sprite_layout: &wgpu::BindGroupLayout,
    shader: &wgpu::ShaderModule,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scenekit.particles.pipeline_layout"),
        bind_group_layouts: &[Some(frame_params_layout), Some(sprite_layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: PARTICLE_INSTANCE_STRIDE,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        format: wgpu::VertexFormat::Float32x4,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        offset: 16,
                        format: wgpu::VertexFormat::Float32x4,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        offset: 32,
                        format: wgpu::VertexFormat::Float32x4,
                        shader_location: 2,
                    },
                    wgpu::VertexAttribute {
                        offset: 48,
                        format: wgpu::VertexFormat::Float32x4,
                        shader_location: 3,
                    },
                ],
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            // Particles layer over the lit scene; they never write depth so
            // billboard order stays irrelevant.
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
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
        FULL_UV_RECT, PARTICLE_DRAW_LIMIT, PARTICLE_INSTANCE_STRIDE, PARTICLE_POOL_STRIDE,
        ParticleComputeParams, ParticleInstanceUniform, PoolItemUniform,
    };
    use scenekit_particles::{
        ColorCurve, ColorOverLifetime, ParticleEmitter, ParticleSystem, SizeOverLifetime,
    };

    #[test]
    fn pack_premultiplies_tint_and_keeps_uv() {
        let item = scenekit_particles::ParticleRenderItem {
            position: [1.0, 2.0, 3.0],
            size: 0.5,
            color: [1.0, 0.5, 0.25, 1.0],
            uv_rect: FULL_UV_RECT,
            rotation: 0.25,
        };
        let packed = ParticleInstanceUniform::pack(&item, [0.5, 1.0, 2.0, 0.5]);
        assert_eq!(packed.center_size, [1.0, 2.0, 3.0, 0.5]);
        assert_eq!(packed.color, [0.5, 0.5, 0.5, 0.5]);
        assert_eq!(packed.uv_rect, FULL_UV_RECT);
        assert_eq!(packed.rotation_pad[0], 0.25);
        assert_eq!(
            core::mem::size_of::<ParticleInstanceUniform>() as u64,
            PARTICLE_INSTANCE_STRIDE
        );
        assert_eq!(
            core::mem::size_of::<PoolItemUniform>() as u64,
            PARTICLE_POOL_STRIDE
        );
    }

    #[test]
    fn flipbook_cells_disable_billboard_rotation() {
        let item = scenekit_particles::ParticleRenderItem {
            position: [0.0, 0.0, 0.0],
            size: 1.0,
            color: [1.0; 4],
            uv_rect: [0.0, 0.0, 0.5, 0.5],
            rotation: 0.6,
        };
        let packed = ParticleInstanceUniform::pack(&item, [1.0; 4]);
        assert_eq!(packed.rotation_pad[0], 0.0, "spin collapses on flipbook");
    }

    #[test]
    fn pool_seeding_round_trips_cpu_state() {
        let emitter = ParticleEmitter::new()
            .with_rate(240.0)
            .with_lifetime(2.0, 2.0)
            .with_modifier(ColorOverLifetime::new(ColorCurve::from_to(
                [1.0, 0.9, 0.7, 1.0],
                [0.9, 0.2, 0.0, 0.0],
            )))
            .with_modifier(SizeOverLifetime::from_to(1.0, 0.2));
        let mut system = ParticleSystem::new(emitter, 8, 11);
        system.update(1.0 / 16.0);
        assert!(!system.particles().is_empty());
        let first = system.particles()[0];
        let pool = PoolItemUniform::from_particle(&first);
        assert_eq!(pool.pos_age[..3], first.position.to_array()[..3]);
        assert_eq!(pool.pos_age[3], first.age);
        assert_eq!(pool.vel_life[3], first.lifetime);
        assert_eq!(pool.misc[0], first.size);
    }

    #[test]
    fn compute_params_bear_budget_and_dt() {
        let params = ParticleComputeParams::default()
            .with_dt(1.0 / 30.0)
            .with_spawn_budget(24);
        assert_eq!(params.gravity_dt[3], 1.0 / 30.0);
        assert_eq!(params.knobs[1], 24.0);
        assert_eq!(PARTICLE_DRAW_LIMIT.checked_mul(0), Some(0));
    }
}
