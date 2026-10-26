# 功能标志

## 目的

为每个应用或库选择最小的依赖表面。

## 何时使用

当子系统影响你的应用架构或依赖项选择时阅读此页面。有关实现步骤，请将其与 `../guides/` 中的相应指南配对。

## 相关功能标志

所有外观功能都在此处记录。

## 关键规则

- 默认是 CPU 创作加光线投射器/辅助工具。
- 重系统是可选的。
- 仅在需要序列化时转发 `serde`。


## 示例

| 功能 | 默认值 | 用途 |
| --- | --- | --- |
| `std` | 是 | CPU crate 的标准库支持。 |
| `scene`、`camera`、`mesh`、`material`、`light`、`texture` | 是 | CPU 场景创作。 |
| `raycaster`、`helpers` | 是 | 拾取和调试辅助几何体。 |
| `interaction` | 否 | 控件、选择、拖动、变换和小工具。 |
| `editor` | 否 | 拥有式编辑器会话，具备精确的逆命令撤销/重做、合并的 gizmo 拖动、场景树行、节点检查器表面与材质字段编辑（`scenekit-editor` crate；蕴含 `ui`）。资产浏览器行需要 `loader`，时间线预览需要 `animato`，JSON 项目交换需要 `serde`。 |
| `egui` | 否 | 用于检查器快照的只读 egui 适配器。 |
| `ui` | 否 | 与渲染器无关的 UI 工具：带空间求解器的停靠面板栈、含预算策略的滚动渲染器统计、带命中测试的工具控件以及有界叠层合成（`scenekit-ui` crate）。 |
| `loader` | 否 | glTF/GLB、OBJ/MTL、STL、图像、KTX2、HDR/EXR 加载。 |
| `renderer` | 否 | `wgpu` 表面和无头渲染。 |
| `post` | 否 | GPU 后处理堆栈；通常与 `renderer` 一起使用。 |
| `nodes` | 否 | 带类型的着色器图、节点材质与后处理节点效果（`scenekit-nodes` crate），支持 WGSL/GLSL 后端；启用时转发到 `renderer`、`post` 与 `wasm` 变体。 |
| `particles` | 否 | 确定性 CPU 粒子系统（`scenekit-particles` crate），含发射器/曲线模块、翻转图与公告板；启用时转发到 `renderer` 的粒子绘制/计算路径。 |
| `terrain` | 否 | CPU 高度场、分块 LOD、权重贴图、碰撞与流式加载（`scenekit-terrain` crate）。 |
| `sky` | 否 | 程序化天空配置、太阳位置、烘焙环境贴图与接地天空盒（`scenekit-sky` crate）。 |
| `water` | 否 | Gerstner 波、泡沫、菲涅尔、水下着色与反射助手（`scenekit-water` crate）。 |
| `environment` | 否 | 启用全部三个环境 crate，并转发到渲染器的 `environment` GPU 管线门控。 |
| `xr` | 否 | 会话计划、控制器阵列、手部帧、锚点、平面、命中测试与光照估计（`scenekit-xr` crate）。 |
| `audio` | 否 | 带多普勒效应的空间混音、流式缓冲健康状态与频谱分析（`scenekit-audio` crate）。 |
| `physics` | 否 | 确定性刚体求解器、传感器、空间查询、休眠与角色控制器（`scenekit-physics` crate）。 |
| `bridges` | 否 | 同时启用 `xr`、`audio` 与 `physics`。 |
| `animato` | 否 | Animato 1.7 桥接和基于剪辑的动画运行时。 |
| `wasm` | 否 | 浏览器画布包装器、DPR 感知输入映射、WebGPU 路径、WebGL2 完整回退和 WebGL1 精简回退。 |
| `serde` | 否 | 各 crate 支持时的序列化支持。 |


## 相关文档

- [功能标志](feature-flags.md)
- [架构概述](architecture-overview.md)
- [API 参考](../api/facade-crate.md)
