# 水菲涅尔

## 目的

位移海岸波浪表面，根据波峰采样高度，并打印菲涅尔反射率渐变、泡沫阈值、水下浑浊漂移以及镜面相机计算。

## 源码

`examples/water_fresnel.rs`

## 相关功能标志

外观 `water`（以及默认 `camera`）功能

## 运行或检查

```sh
cargo run -p scenekit --example water_fresnel --features water,camera
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 渲染器示例可能需要工作的原生图形后端或无头支持。

## 相关文档

- [示例索引](README.md)
