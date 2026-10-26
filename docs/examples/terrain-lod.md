# 地形 LOD

## 目的

构建一个带种子的地形高度场，将其拆分为 LOD 区块，围绕移动的相机流式加载区块，并用向下的射线探测地形碰撞体。

## 源码

`examples/terrain_lod.rs`

## 相关功能标志

外观 `terrain` 功能

## 运行或检查

```sh
cargo run -p scenekit --example terrain_lod --features terrain
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 渲染器示例可能需要工作的原生图形后端或无头支持。

## 相关文档

- [示例索引](README.md)
