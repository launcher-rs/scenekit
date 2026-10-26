# scenekit 开发者文档

scenekit v0.2.0 是一个模块化的 Rust 原生 3D 场景工作区。本文档为需要选择 crate、创建场景、添加交互/编辑器原语、渲染或加载资源、集成 Animato、构建地形、天空和水环境、桥接 XR、音频和物理运行时系统、构建编辑器工具及与渲染器无关的 UI 叠层、目标 WASM 和调试性能的应用开发者编写。

## 从这里开始

- [快速入门](getting-started.md) - 从安装到场景的最短路径。
- [安装](installation.md) - 外观、选定的 crate、可选功能和 `no_std` 设置。
- [快速开始](quick-start.md) - 可复制的场景、相机、光线投射和渲染器代码片段。
- [项目设置](project-setup.md) - 推荐的应用程序布局和检查命令。

## 概念

- [概念概述](concepts/README.md)
- [架构概述](concepts/architecture-overview.md)
- [场景图](concepts/scene-graph.md)
- [变换](concepts/transforms.md)
- [相机](concepts/cameras.md)
- [网格和几何体](concepts/meshes-and-geometry.md)
- [材质](concepts/materials.md)
- [灯光](concepts/lights.md)
- [纹理](concepts/textures.md)
- [渲染器](concepts/renderer.md)
- [后处理](concepts/post-processing.md)
- [光线投射](concepts/raycasting.md)
- [交互和编辑器原语](concepts/interaction-and-editor.md)
- [辅助工具](concepts/helpers.md)
- [使用 Animato 动画](concepts/animation-with-animato.md)
- [WASM 和浏览器](concepts/wasm-and-browser.md)
- [功能标志](concepts/feature-flags.md)
- [no_std](concepts/no-std.md)
- [错误处理](concepts/error-handling.md)

## 指南

- [创建你的第一个场景](guides/create-your-first-scene.md)
- [渲染一个立方体](guides/render-a-cube.md)
- [使用轨道相机](guides/use-orbit-camera.md)
- [加载 glTF 模型](guides/load-gltf-model.md)
- [创建 PBR 材质](guides/create-pbr-material.md)
- [添加灯光和阴影](guides/add-lights-and-shadows.md)
- [使用后处理](guides/use-post-processing.md)
- [使用光线投射器拾取对象](guides/pick-objects-with-raycaster.md)
- [使用 Animato 动画场景](guides/animate-scene-with-animato.md)
- [为 WASM 构建](guides/build-for-wasm.md)
- [部署到 GitHub Pages](guides/deploy-to-github-pages.md)
- [优化大型场景](guides/optimize-large-scenes.md)
- [仅使用选定的 crate](guides/use-only-selected-crates.md)

## 参考部分

- [按 crate 的 API](api/facade-crate.md)
- [示例](examples/README.md)
- [实践方案](recipes/README.md)
- [性能](performance/README.md)
- [部署](deployment/README.md)
- [参考](reference/feature-matrix.md)

## 功能标志一览

| 功能 | 默认值 | 用途 |
| --- | --- | --- |
| `std` | 是 | CPU crate 的标准库支持。 |
| `scene`、`camera`、`mesh`、`material`、`light`、`texture` | 是 | CPU 场景创作。 |
| `raycaster`、`helpers` | 是 | 拾取和调试辅助几何体。 |
| `interaction` | 否 | 控件、选择、拖动、变换和小工具。 |
| `egui` | 否 | 用于检查器快照的只读 egui 适配器。 |
| `ui` | 否 | 与渲染器无关的 UI 工具：停靠面板栈与空间求解器、滚动渲染器统计、工具控件以及有界叠层合成（`scenekit-ui` crate）。 |
| `editor` | 否 | 拥有式编辑器会话，具备精确的逆命令撤销/重做、合并的 gizmo 拖动、场景树行、节点检查器表面与材质字段编辑（`scenekit-editor` crate；蕴含 `ui`）。 |
| `loader` | 否 | 资产包、资产管理器、glTF 扩展元数据、导入器和导出器。 |
| `renderer` | 否 | `wgpu` 表面和无头渲染。 |
| `post` | 否 | GPU 后处理堆栈；通常与 `renderer` 一起使用。 |
| `nodes` | 否 | 带类型的着色器图、节点材质与后处理节点效果（`scenekit-nodes` crate），支持 WGSL/GLSL 后端。 |
| `particles` | 否 | 确定性 CPU 粒子系统（`scenekit-particles` crate），含公告板 GPU 路径与可选计算模拟。 |
| `terrain` | 否 | CPU 高度场、分块 LOD、权重贴图、碰撞与流式加载（`scenekit-terrain` crate）。 |
| `sky` | 否 | 程序化天空配置、太阳位置、烘焙环境贴图与接地天空盒（`scenekit-sky` crate）。 |
| `water` | 否 | Gerstner 波、泡沫、菲涅尔、水下着色与反射助手（`scenekit-water` crate）。 |
| `environment` | 否 | 启用全部三个环境 crate，并转发到渲染器的 `environment` GPU 管线门控。 |
| `xr` | 否 | 会话计划、控制器阵列、手部帧、锚点、平面、命中测试与光照估计（`scenekit-xr` crate）。 |
| `audio` | 否 | 带多普勒效应的空间混音、流式缓冲健康状态与频谱分析（`scenekit-audio` crate）。 |
| `physics` | 否 | 确定性刚体求解器、传感器、空间查询、休眠与角色控制器（`scenekit-physics` crate）。 |
| `bridges` | 否 | 同时启用 `xr`、`audio` 与 `physics`。 |
| `animato` | 否 | Animato 1.7 桥接和基于剪辑的动画运行时。 |
| `wasm` | 否 | 浏览器画布包装器、DOM 输入映射、WebGPU 路径、WebGL2 完整回退和 WebGL1 精简回退。 |
| `serde` | 否 | 各 crate 支持时的序列化支持。 |


## 验证命令

```sh
cargo fmt --check
cargo test --workspace --all-features
cargo test -p scenekit --test scenekit_v15 --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps
```
