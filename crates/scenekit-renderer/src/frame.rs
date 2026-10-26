use scenekit_math::{Mat4, Vec2, Vec3};

use crate::RenderTargetMode;

/// 在渲染通道之前上传的每帧相机与目标数据。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FrameContext {
    /// 单调递增的帧索引。
    pub frame_index: u64,
    /// 以像素为单位的渲染目标分辨率。
    pub resolution: Vec2,
    /// 相机视图矩阵。
    pub view: Mat4,
    /// 相机投影矩阵。
    pub projection: Mat4,
    /// 投影矩阵乘以视图矩阵。
    pub view_projection: Mat4,
    /// 世界空间中的相机位置。
    pub camera_position: Vec3,
    /// 自渲染器创建以来经过的秒数。
    pub elapsed: f32,
}

/// 渲染一帧后上报的 CPU 端计数器。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FrameStats {
    /// 单调递增的帧索引。
    pub frame_index: u64,
    /// 遍历时遇到的网格节点数量。
    pub scene_meshes: u32,
    /// 剔除后提交的网格节点数量。
    pub visible_meshes: u32,
    /// 被视锥剔除拒绝的网格节点数量。
    pub culled_meshes: u32,
    /// 不透明绘制提交。
    pub opaque_draws: u32,
    /// 透明绘制提交。
    pub transparent_draws: u32,
    /// 本帧可用的已注册光源。
    pub lights: u32,
    /// 本帧编码的粒子实例数（feature `particles`）。
    pub particle_instances: u32,
    /// 本帧使用的渲染目标后备资源。
    pub target_mode: Option<RenderTargetMode>,
    /// 遍历时遇到的环境节点（terrain/sky/water）
    ///（scenekit v1.8.0）。
    pub scene_environments: u32,
    /// 剔除后提交的环境节点（scenekit v1.8.0）。
    pub visible_environments: u32,
}

/// 渲染器整体的资源与帧诊断信息。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RendererDiagnostics {
    /// 下一次渲染调用将使用的单调帧索引。
    pub frame_index: u64,
    /// 已注册网格数量。
    pub meshes: u32,
    /// 已注册材质数量。
    pub materials: u32,
    /// 已注册纹理数量。
    pub textures: u32,
    /// 已注册光源数量。
    pub lights: u32,
    /// 已注册渲染目标数量。
    pub render_targets: u32,
    /// 渲染器上传所占的大致 GPU 纹理字节数。
    pub texture_memory_bytes: u64,
    /// 大致 GPU 顶点与索引缓冲区字节数。
    pub geometry_memory_bytes: u64,
    /// 为绘制资源分配的大致 uniform 缓冲区字节数。
    pub uniform_memory_bytes: u64,
    /// 已缓存渲染管线数量。
    pub pipeline_cache_entries: u32,
    /// 渲染器可用的阴影图集层数。
    pub shadow_slots: u32,
}

/// 渲染器所占资源内存的快照。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ResourceStats {
    /// 大致网格缓冲区字节数。
    pub geometry_bytes: u64,
    /// 大致纹理与渲染目标字节数。
    pub texture_bytes: u64,
    /// 大致 uniform 缓冲区字节数。
    pub uniform_bytes: u64,
}

/// 管线缓存计数器。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PipelineCacheStats {
    /// 已缓存渲染管线数量。
    pub entries: u32,
}
