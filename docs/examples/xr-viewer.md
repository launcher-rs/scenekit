# XR 查看器

## 目的

校验一个沉浸式 VR 会话计划，沿运行时生命周期推进到 `Active`，前进两帧滴答，并构建渲染器将要流式输出的立体相机装置。

## 源码

`examples/xr_viewer.rs`

## 相关功能标志

外观 `xr`（以及 `camera`）功能

## 运行或检查

```sh
cargo run -p scenekit --example xr_viewer --features xr,camera
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 无需 WebXR 运行时：该计划是确定性的 CPU 约定。

## 相关文档

- [示例索引](README.md)
- [scenekit-xr crate 参考](../api/scenekit-xr.md)
- [相机立体视图接口](../api/scenekit-camera.md)
