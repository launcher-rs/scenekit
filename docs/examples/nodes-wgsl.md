# 节点 WGSL 后端

## 目的

将同一张图通过两个后端进行降级编译：符合渲染器契约的 WGSL 模块和 GLSL ES 3.00 模块，包含一个顶点位移端口。

## 源码

`examples/nodes_wgsl.rs`

## 相关功能标志

`nodes`（以及用于管线键的默认 `material` 功能）

## 运行或检查

```sh
cargo run -p scenekit --example nodes_wgsl --features nodes
```

## 查看内容

- WGSL 模块按照渲染器契约绑定组 0..=3，并声明 `struct MaterialUniform`。
- 位移文本通过顶点输出的局部位置字段到达两个后端。
- GLSL 片元阶段是带有扁平化 uniform 的 GLSL ES 3.00。
- 会打印完整的 WGSL 源码，因此你可以将其与内置材质契约进行对比。

## 相关文档

- [示例索引](README.md)
- [scenekit-nodes crate 参考](../api/scenekit-nodes.md)
- [功能标志](../concepts/feature-flags.md)
