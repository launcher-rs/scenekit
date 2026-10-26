# `scenekit-renderer`

## 角色

可选的 `wgpu` 渲染器、GPU 资源存储、材质贴图上传、灯光 uniform、渲染目标、管线缓存、帧统计、阴影、无头渲染，以及按需的对象 ID/法线/深度编辑器拾取。

## 依赖权重

重量级 `std` 路径；在外观上启用 `renderer`。

## 安装

```toml
[dependencies]
scenekit-renderer = "1"
```

## 关键公共 API

`Renderer`、`RendererConfig`、`FrameStats`、`RendererDiagnostics`、`ResourceStats`、`EditorPickRequest`、`EditorPickResult`、`EditorBufferStats`、`EnvironmentMap`、`RenderTargetDescriptor`、`GpuScene`、`GpuMaterial`、`PipelineCache`、`GBuffer` 和 `ShadowMapAtlas`。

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

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [渲染器拾取示例](../examples/renderer-picking.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
