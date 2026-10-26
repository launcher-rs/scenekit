# Cargo 功能

外观将功能标志转发到专注的 crate。在应用程序 Cargo.toml 文件中保持功能显式。

| 功能 | 默认值 | 用途 |
| --- | --- | --- |
| `std` | 是 | CPU crate 的标准库支持。 |
| `scene`、`camera`、`mesh`、`material`、`light`、`texture` | 是 | CPU 场景创作。 |
| `raycaster`、`helpers` | 是 | 拾取和调试辅助几何体。 |
| `interaction` | 否 | 控件、选择、拖动、变换和小工具。 |
| `editor` | 否 | 用于编辑器面向系统的类型化检查器快照。 |
| `egui` | 否 | 用于检查器快照的只读 egui 适配器。 |
| `loader` | 否 | 资产包、资产管理器、glTF 扩展元数据、OBJ/MTL、STL、图像、KTX2、HDR/EXR 加载和导出器。 |
| `renderer` | 否 | `wgpu` 表面和无头渲染。 |
| `post` | 否 | GPU 后处理堆栈；通常与 `renderer` 一起使用。 |
| `animato` | 否 | Animato 1.7 桥接和基于剪辑的动画运行时。 |
| `wasm` | 否 | 浏览器画布包装器、DPR 感知输入映射、WebGPU 路径、WebGL2 完整回退和 WebGL1 精简回退。 |
| `terrain` | 否 | CPU 高度场、分块 LOD、权重贴图、碰撞与流式加载（`scenekit-terrain` crate）。 |
| `sky` | 否 | 程序化天空配置、太阳位置、烘焙环境贴图与接地天空盒（`scenekit-sky` crate）。 |
| `water` | 否 | Gerstner 波、泡沫、菲涅尔、水下着色与反射助手（`scenekit-water` crate）。 |
| `environment` | 否 | 启用全部三个环境 crate，并转发到渲染器的 `environment` GPU 管线门控。 |
| `xr` | 否 | 会话计划、控制器阵列、手部帧、锚点、平面、命中测试与光照估计（`scenekit-xr` crate）。 |
| `audio` | 否 | 带多普勒效应的空间混音、流式缓冲健康状态与频谱分析（`scenekit-audio` crate）。 |
| `physics` | 否 | 确定性刚体求解器、传感器、空间查询、休眠与角色控制器（`scenekit-physics` crate）。 |
| `bridges` | 否 | 同时启用 `xr`、`audio` 与 `physics`。 |
| `serde` | 否 | 各 crate 支持时的序列化支持。 |


## 示例

```toml
scenekit = { version = "1.5", features = ["editor", "egui", "renderer"] }
```
