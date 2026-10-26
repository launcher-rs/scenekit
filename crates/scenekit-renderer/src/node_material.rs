//! 节点材质的管线与 uniform 支持（scenekit v1.6.0），位于 `nodes` feature 之后。
//!
//! 节点材质由 `scenekit-nodes` 生成的 WGSL 编译而来，并复用内置的绑定组布局元组
//!（frame、object、material、lights）以及共享的 [`crate::gpu_scene::PackedVertex`]
//! 缓冲区布局。每次绘制的 CPU 状态写入内置着色器所用的同一个材质 uniform 缓冲区，
//! 并打上着色器类型 `7.0` 标记，以便预览回退能够识别节点产物。

use crate::MaterialUniform;
use crate::gpu_scene::NodeMaterialSlot;

/// 打包一次节点绘制的材质 uniform。
pub(crate) fn node_material_uniform(slot: &NodeMaterialSlot) -> MaterialUniform {
    let alpha_cutoff = if slot.alpha_cutoff >= 0.0 {
        Some(slot.alpha_cutoff)
    } else {
        None
    };
    MaterialUniform::new(
        slot.base_color,
        slot.emissive,
        slot.metallic,
        slot.roughness,
        alpha_cutoff,
        7.0,
        slot.feature_bits,
    )
}

/// 为一个生成的 WGSL 节点模块构建渲染管线。
///
/// 仿照内置绘制管线：depth32/less-equal 深度、alpha 混合、共享顶点布局，
/// 以及 frame/object/material/light 绑定组布局。绘制时的双面状态通过
/// WGSL 模块行为内编码的 feature 位来选择剔除。
pub(crate) fn create_node_pipeline(
    device: &wgpu::Device,
    uniforms: &crate::renderer::UniformResources,
    wgsl_source: &str,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("scenekit.node_material.shader"),
        source: wgpu::ShaderSource::Wgsl(wgsl_source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("scenekit.node_material.layout"),
        bind_group_layouts: &[
            Some(&uniforms.frame_layout),
            Some(&uniforms.object_layout),
            Some(&uniforms.material_layout),
            Some(&uniforms.light_layout),
        ],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("scenekit.node_material.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(crate::PackedVertex::layout())],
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
