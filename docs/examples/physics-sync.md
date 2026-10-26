# 物理同步

## 目的

让一个球落到静态地面上，逐步模拟直至静止，为场景将要消费的变换同步队列打快照，并为渲染器的调试通道生成碰撞体的调试线框。

## 源码

`examples/physics_sync.rs`

## 相关功能标志

外观 `physics`（以及 `helpers`）功能

## 运行或检查

```sh
cargo run -p scenekit --example physics_sync --features physics,helpers
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 模拟相对于刚体顺序是确定性的。

## 相关文档

- [示例索引](README.md)
- [scenekit-physics crate 参考](../api/scenekit-physics.md)
