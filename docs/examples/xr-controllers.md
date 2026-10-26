# XR 控制器

## 目的

用跟踪到的姿态更新两个控制器，经由控制器 bay 读取指针射线与速度预测姿态，并确认外观重新导出的左右手性检查。

## 源码

`examples/xr_controllers.rs`

## 相关功能标志

外观 `xr` 功能

## 运行或检查

```sh
cargo run -p scenekit --example xr_controllers --features xr
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 控制器快照共享 `scenekit-input` 的 XR 词汇表。

## 相关文档

- [示例索引](README.md)
- [scenekit-xr crate 参考](../api/scenekit-xr.md)
- [scenekit-input crate 参考](../api/scenekit-input.md)
