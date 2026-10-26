# 节点材质

## 目的

将类型化的着色器图构建为 `NodeMaterial`，检查其 CPU 状态和管线键，并生成不依赖文本的校验（不需要 GPU）。

## 源码

`examples/nodes_material.rs`

## 相关功能标志

`nodes`（以及用于管线键的默认 `material` 功能）

## 运行或检查

```sh
cargo run -p scenekit --example nodes_material --features nodes
```

## 查看内容

- 带光照的图校验通过，诊断列表为空。
- 节点材质管线键报告一个设置了 `FEATURE_NODE_GRAPH` 的 `Custom` 着色器类型，而带贴图的变体则会开启 `FEATURE_ALBEDO_TEXTURE`。
- 重新着色会保留管线键，因此实时的 CPU 状态永远不会重建管线。

## 相关文档

- [示例索引](README.md)
- [scenekit-nodes crate 参考](../api/scenekit-nodes.md)
- [功能标志](../concepts/feature-flags.md)
