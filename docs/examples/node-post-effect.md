# 节点后处理效果

## 目的

将每个内置的 `PostNodeEffect` 预设编译为 WGSL，并打印 `scenekit-post::NodeEffectProgram` 所共享的稳定参数槽契约。

## 源码

`examples/node_post_effect.rs`

## 相关功能标志

`nodes`

## 运行或检查

```sh
cargo run -p scenekit --example node_post_effect --features nodes
```

## 查看内容

- 每个预设都依据后处理通道契约进行校验和编译：组 0 绑定 0 为源纹理，绑定 1 为线性采样器，绑定 2 为 `PostParams`（`[f32; 8]`）。
- 打印出的槽位映射展示了主机驱动的滑块（暗角强度、调色饱和度/对比度）落在参数块中的位置。
- 每个预设的字节数展示了所生成模块的大小。

## 相关文档

- [示例索引](README.md)
- [scenekit-nodes crate 参考](../api/scenekit-nodes.md)
- [功能标志](../concepts/feature-flags.md)
