#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 的类型化着色器节点图与节点材质。
//!
//! `scenekit-nodes` 是 v1.6.0（Shader Nodes And Node Materials）引入的可选着色器
//! 图层。[`ShaderGraph`] 是由类型化的 [`ShaderNodeKind`] 构成、并通过校验的有向无环
//! 图。图由确定性后端生成 WGSL（主目标，与渲染器的绑定组约定一致）或 WebGL 宿主
//! 使用的受限 GLSL ES 3.00 子集。[`NodeMaterial`] 把图与实时 CPU 状态包装在一起，并
//! 实现稳定的 v1 [`scenekit_material::Material`] trait，因此节点材质与内置材质走完全
//! 相同的管线键、排序与剔除路径。[`PostNodeEffect`] 为后处理栈生成全屏图。
//!
//! **特性开关**
//!
//! | 特性 | 默认 | 说明 |
//! | --- | --- | --- |
//! | `std` | 是 | 标准库支持。 |
//! | `serde` | 否 | 图、节点材质与后处理效果的序列化。 |
//! | `inspector` | 否 | 供 egui/WASM 检视器模型使用的 `Inspectable` 快照支持。 |
//!
//! 本 crate 以 `no_std` 编译；图与两个后端只依赖 `alloc`。
//!
//! # 示例
//! ```
//! use scenekit_material::Material as _;
//! use scenekit_nodes::{LightingStyle, NodeMaterial, ShaderGraph, ShaderNodeKind, UniformInput};
//!
//! let mut graph = ShaderGraph::new();
//! let base_color = graph.push(ShaderNodeKind::Uniform(UniformInput::BaseColor));
//! let shaded = graph.chain(ShaderNodeKind::Lighting(LightingStyle::Toon(3)), base_color);
//! graph.add_fragment_output(shaded, None);
//!
//! let material = NodeMaterial::new("racing_toon", graph);
//! assert!(material.validate().is_empty());
//! let _ = material.pipeline_key();
//! ```
//!
//! 后端位于 [`wgsl`] 与 [`glsl`]；渲染器注册由 `scenekit` facade crate（feature
//! `nodes`）暴露，[`post`] 则接入 `scenekit-post` 的 `NodeEffectProgram`。

extern crate alloc;

pub mod glsl;
pub mod graph;
#[cfg(feature = "inspector")]
mod inspector;
pub mod material;
pub mod node;
pub mod post;
pub mod value;
pub mod wgsl;

pub use glsl::{GlslOptions, NodeGlslProgram, generate_material_glsl, generate_post_glsl};
pub use graph::{NODE_GRAPH_LIMIT, NodeDiagnostic, NodeDiagnosticKind, ShaderGraph, ShaderNodeId};
pub use material::NodeMaterial;
pub use node::{
    ComponentIndex, FogStyle, LightingStyle, NodeInput, ShaderNodeData, ShaderNodeKind, Stage,
    StageKind, ToneMapKind, UniformInput, VertexAttribute,
};
pub use post::{PostNodeEffect, slots};
pub use value::{NodeValue, NodeValueKind};
pub use wgsl::{NodeWgslProgram, WgslOptions, generate_material_wgsl, generate_post_wgsl};
