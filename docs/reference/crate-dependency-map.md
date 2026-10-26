# Crate 依赖关系图

scenekit 保持依赖方向分层和显式。

```text
scenekit facade
  -> CPU authoring crates: math, core, input, scene, camera, mesh, material, light, texture, raycaster, helpers
  -> optional environment crates: terrain (heightmaps, chunks, splats, collision, streaming),
     sky (procedural atmosphere, sun positions, bakes), water (waves, foam, fresnel, underwater)
  -> optional runtime bridges: xr (session plans, controllers, hands, anchors, planes, hit tests),
     audio (spatial mixing, Doppler, streams, analysis), physics (rigid bodies, colliders,
     character controller, transform sync)
  -> optional tooling crates: ui (renderer-agnostic panels, stats, widgets, overlays),
     editor (owning sessions, exact undo/redo, gizmo math, inspector surface)
  -> optional nodes (shader graphs, node materials, post node effects)
  -> optional particles (CPU particle systems, GPU billboard/compute path)
  -> optional loader
  -> optional renderer
  -> optional post
  -> optional animato
  -> optional wasm
```

## 实际规则

- CPU crate 不应依赖 GPU crate。
- `scenekit-nodes` 是 CPU crate：它生成着色器文本，从不接触 `wgpu`。渲染器、后处理栈和 wasm 预检各自单独接入节点功能。
- `scenekit-nodes` 为管线键依赖 `scenekit-material`，而渲染器仅通过其可选的 `nodes` 功能依赖 `scenekit-nodes`。
- `scenekit-particles` 是 CPU crate：它在主机上确定性地模拟，从不直接接触 `wgpu`。渲染器通过其可选的 `particles` 功能接入，该功能负责缓冲区/实例转换（64 字节的绘制实例与池记录）。
- `scenekit-particles` 仅依赖 `scenekit-math` 与 `scenekit-core`；场景、材质、纹理和网格支持来自集中共享的类型（`NodeKind::Particles`、`ParticleMaterial`、`FlipbookGrid`、`quad_geometry`），而非直接依赖。
- `scenekit-terrain`、`scenekit-sky` 与 `scenekit-water` 是 CPU crate：环境 crate 不依赖 GPU（terrain 基于 core/math/mesh，sky 基于 core/light/math，water 基于 camera/core/math/mesh），从不接触 `wgpu`。渲染器通过其可选的 `environment` 功能接入，该功能负责槽位注册表、WGSL 管线与 uniform 带；材质描述符与 schema id 留在集中共享的类型中（`TerrainMaterial`、`SkyId`）。
- `scenekit-xr`、`scenekit-audio` 与 `scenekit-physics` 是 CPU crate：运行时桥接不依赖 GPU（xr 基于 core/input/math/camera，audio 基于 core/math，physics 基于 core/math/mesh），从不接触 `wgpu`。外观通过 `xr`/`audio`/`physics` 功能暴露它们；schema id 与 `NodeKind::{XrAnchor, AudioSource, PhysicsBody}` 留在集中共享的类型中，`XrCameraRig`/`XrEyeProjection` 留在 `scenekit-camera`，而渲染器的剔除遍将桥接负载视为不提交任何绘制的 CPU 端数据。
- `scenekit-ui` 与 `scenekit-editor` 是工具 crate，而非运行时 crate：`scenekit-ui` 保持 `no_std` 可用（仅依赖 math 加可选 serde），具有固定统计窗口与有界叠层上限；`scenekit-editor` 是唯一仅 std 的 crate（它包装场景图加 UI 面板栈，并通过弱功能转发驱动可选的 loader/material/animato）。两者都不渲染；两者都不接触 `wgpu`；两者都位于引擎 crate 之上，使主机能在共享的精确语义之上构建界面（egui、HTML 工具、原生窗口）。
- `scenekit-post` 保持独立于 `scenekit-renderer`；渲染器可选地集成后处理支持。
- `scenekit-loader` 输出 CPU 数据，不上传到 GPU。
- `scenekit-wasm` 面向浏览器且可选。
