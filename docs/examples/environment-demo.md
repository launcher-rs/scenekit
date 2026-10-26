# 环境演示

## 目的

向无头渲染器注册地形、天空和水的槽位，通过场景节点绘制它们，并报告每帧的环境统计。

## 源码

`examples/environment_demo.rs`

## 相关功能标志

外观 `environment`、`renderer`、`scene`、`camera`、`material` 功能

## 运行或检查

```sh
cargo run -p scenekit --example environment_demo --features environment,renderer,scene,camera,material
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 渲染器示例可能需要工作的原生图形后端或无头支持。

## 相关文档

- [示例索引](README.md)
