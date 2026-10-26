# `scenekit-nodes`

## 角色

可选的类型化着色器图、节点材质和后处理节点效果，带有 WGSL 与 GLSL ES 3.00 代码生成。在 scenekit v1.6.0 中添加。

## 依赖权重

轻量 `no_std` crate（按需添加 `std` 和/或 `serde` 功能）；仅依赖 `scenekit-math`、`scenekit-core` 和 `scenekit-material`。它不是默认的外观 crate；通过 `nodes` 功能启用它。

## 安装

```toml
[dependencies]
scenekit = { version = "0.2", features = ["nodes"] }
# 或者专注的 crate：
scenekit-nodes = "0.2"
```

## 关键公共 API

- 图：`ShaderGraph`、`ShaderNodeId`、`Stage`、`NODE_GRAPH_LIMIT`。
- 节点：`ShaderNodeKind`、`NodeInput`、`NodeValue`、`NodeValueKind`、`UniformInput`、`VertexAttribute`、`ComponentIndex`。
- 材质：`NodeMaterial`、`LightingStyle`、`ToneMapKind`、`FogStyle`。
- 后处理：`PostNodeEffect` 及其原子预设，以及 `slots` 下的稳定参数槽位。
- 后端：`generate_material_wgsl` / `generate_post_wgsl`（`NodeWgslProgram`、`WgslOptions`）和 `generate_material_glsl` / `generate_post_glsl`（`NodeGlslProgram`、`GlslOptions`）。
- 诊断：`NodeDiagnostic`、`NodeDiagnosticKind`——每个失败都是一个带类型的值，绝不 panic。

## 常见用法

```rust
use scenekit_nodes::{
    generate_material_wgsl, LightingStyle, Material, NodeInput, NodeMaterial, ShaderGraph,
    ShaderNodeKind, UniformInput, WgslOptions,
};

let mut graph = ShaderGraph::new();
let base = graph.push(ShaderNodeKind::Uniform(UniformInput::BaseColor));
let time = graph.push(ShaderNodeKind::Uniform(UniformInput::Time));
let pulse = graph.add(
    ShaderNodeKind::Multiply,
    vec![NodeInput::Node(base), NodeInput::Node(time)],
);
let lit = graph.chain(ShaderNodeKind::Lighting(LightingStyle::Lambert), pulse);
graph.add_fragment_output(lit, None);

let material = NodeMaterial::new("pulse", graph);
assert!(material.validate().is_empty());

let wgsl = generate_material_wgsl(&material, &WgslOptions::default()).unwrap();
assert!(wgsl.source().contains("@group(2)"));
let _ = Material; // NodeMaterial 报告着色器材质的管线键
```

使用外观时，同样的表面可通过 `scenekit::Material` 获得——`NodeMaterial`、`ShaderGraph`、`generate_material_wgsl` 等按名称再导出（参见 [ARCHITECTURE.md](../../ARCHITECTURE.md) 中精选的外观再导出列表）。唯一需要显式限定的名称是 `scenekit_nodes::VertexAttribute`，因为 `scenekit` 还再导出了 mesh crate 的 `VertexAttribute` glob。

## 验证与诊断

- `NodeMaterial::validate` 覆盖片元阶段。
- `ShaderGraph::validate(Stage::Vertex)` 额外覆盖位移端口；`ShaderGraph::validate(Stage::Post)` 对仅限后处理的节点加以把关。
- 校验失败的图会产生 `NodeDiagnostic { kind, node }` 值，例如 `StageUnsupported`、端口形状不匹配、环路，以及 `UnknownNode`。
- 注册进渲染器时会再次校验：损坏的图和空 id 会以 `ScenixError` 被拒绝，而不是被编译。

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序并希望得到一个稳定的导入表面时使用 `scenekit` 外观。当这些可选功能与 `nodes` 处于同一次构建时，渲染器、后处理堆栈和浏览器预检集成会自动开启。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
- [材质指南](../materials-guide.md)
