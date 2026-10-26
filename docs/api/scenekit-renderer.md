# `scenekit-renderer`

## 角色

可选的 `wgpu` 渲染器、GPU 资源存储、材质贴图上传、灯光 uniform、渲染目标、管线缓存、帧统计、阴影、无头渲染，以及按需的对象 ID/法线/深度编辑器拾取。

## 依赖权重

重量级 `std` 路径；在外观上启用 `renderer`。

## 安装

```toml
[dependencies]
scenekit-renderer = "0.2"
```

## 关键公共 API

`Renderer`、`RendererConfig`、`FrameStats`、`RendererDiagnostics`、`ResourceStats`、`EditorPickRequest`、`EditorPickResult`、`EditorBufferStats`、`EnvironmentMap`、`RenderTargetDescriptor`、`GpuScene`、`GpuMaterial`、`PipelineCache`、`GBuffer` 和 `ShadowMapAtlas`；皮肤侧为 `GpuSkinningRegistry`、`SkinStorage`、`SkinDemand`、`SkinSlot`、`SkinVertex`、`MESH_COLOR_WGSL` 与 `SKINNING_WGSL`。

## 常见用法

```rust
use scenekit::{PerspectiveCamera, Renderer, RendererConfig, Vec3};

# async fn run(scene: &scenekit::SceneGraph) -> Result<(), scenekit::ScenixError> {
let mut renderer = Renderer::headless(RendererConfig::new(512, 512)).await?;
let camera = PerspectiveCamera::new(60.0, 1.0, 0.1, 100.0)
    .position(Vec3::new(0.0, 0.0, 4.0))
    .target(Vec3::ZERO);
renderer.render(scene, &camera)?;
let picked = renderer.pick(scene, &camera, scenekit::EditorPickRequest::new(256, 256))?;
# let _ = picked;
# Ok(())
# }
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

## 新增内容

v1.7.0 新增粒子表面（在 `particles` 后面）：`register_particles`、`update_particles`（实例化的 64 字节广告牌）、`register_particle_compute` + `simulate_particles_compute`（确定性 GPU 模拟），以及 `read_particle_pool`/`read_particle_ring` 回读；参见 [scenekit-particles](scenekit-particles.md)。

v1.8.0 新增环境表面（在 `environment` 后面）：带 `EnvironmentMaterial::{Terrain, Sky, Water}` 的 `register_environment`/`unregister_environment`、`terrain_splat`/`sky_dome`/`water_surface` WGSL 管线、天空早于不透明且水晚于透明的绘制顺序，以及 `CullingStats` 和 `FrameStats` 中的 `scene_environments`/`visible_environments`；参见 [scenekit-terrain](scenekit-terrain.md)、[scenekit-sky](scenekit-sky.md) 和 [scenekit-water](scenekit-water.md)。

v1.9.0 对 GPU 路径不作任何改动：WGSL 管线保持不变，剔除遍历为 `NodeKind::{XrAnchor, AudioSource, PhysicsBody}` 增加了一个空操作分支，使桥接搭载节点能被遍历而不提交绘制。

## 蒙皮与变形（本 fork 新增）

上游只把骨骼矩阵收进注册表而不渲染；本 fork 接通了 GPU 顶点路径：

- 表面：`register_mesh_skinning`（逐顶点 `joints`/`weights`）、`register_skin`/`update_bone_matrices`（骨骼最终矩阵）、`register_morph_geometry` + `register_morph_targets`/`update_morph_weights`（变形目标增量与逐帧权重）、`unregister_mesh`（一并注销皮肤），以及 `read_headless_pixel_at`（任意像素回读，供位移断言使用）。
- 绑定约定：关节矩阵、morph 增量与 morph 权重打包成 `@group(0) @binding(1/2/3)` 的三只只读存储缓冲，逐绘制的基址与标志位随 `ObjectUniform` 的 `SkinBlock` 下发。默认 `Limits::max_bind_groups` 是 4，而 group 0..3 已被 `mesh_color.wgsl` 占满，因此不新增第 5 个绑定组；`ObjectUniform` 从 64 B 扩到 96 B 仍落在 256 B 对齐步幅内，object 环形缓冲的 dynamic-offset 批处理得以保留。
- 每顶点关节/权重占用第二个顶点缓冲槽（`SkinVertex`，属性槽 5 与 6），因为 `PackedVertex` 的字节布局是拾取路径依赖的契约且已用到 @location(4)。
- 蒙皮变体是 `mesh_color.wgsl` 里的第二个入口点 `vs_main_skinned`，由 `VertexState::entry_point` 选择并按 `SkinMode` 缓存管线——naga 没有预处理器，`SKINNING` 这类 define 无法展开。
- morph-only 网格（VRM 表情）会拿到一份全零第二顶点缓冲并关闭 `SKIN_FLAG_JOINTS`：全零权重若参与混合会把几何压到原点。
- 验证：`tests/skinning.rs` 用 naga 前端编译 WGSL 并断言绑定组/入口点/只读访问，再以 `apply_morph` 与 `cpu_skin` 为 oracle 对拍索引公式；`tests/skin_gpu.rs` 在 `SCENEKIT_RUN_GPU_TESTS=1` 下读回像素，断言几何随骨骼平移与权重位移。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [渲染器拾取示例](../examples/renderer-picking.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
