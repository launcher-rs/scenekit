# 角色控制器

## 目的

将一个运动学胶囊放到地面，以固定的期望速度移动它，让其跳跃并落回地面，同时报告每帧的步进数据。

## 源码

`examples/character_controller.rs`

## 相关功能标志

外观 `physics` 功能

## 运行或检查

```sh
cargo run -p scenekit --example character_controller --features physics
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 跳跃会回到精确的起始高度：地面探测会忽略胶囊自身，且重新贴地受速度门控。

## 相关文档

- [示例索引](README.md)
- [scenekit-physics crate 参考](../api/scenekit-physics.md)
