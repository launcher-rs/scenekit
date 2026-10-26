# 音频定位

## 目的

让听者朝房间角落的远端朝向，为一个正在播放的音源决定空间混音，检查流缓冲的健康状态，并通过分析器测量 1 kHz 正弦信号。

## 源码

`examples/audio_positions.rs`

## 相关功能标志

外观 `audio` 功能

## 运行或检查

```sh
cargo run -p scenekit --example audio_positions --features audio
```

## 查看内容

- 示例应使用列出的功能编译。
- CPU 示例不应需要 GPU 设置。
- 混音是每帧每个音源一个确定性的 `SpatialDecision`。

## 相关文档

- [示例索引](README.md)
- [scenekit-audio crate 参考](../api/scenekit-audio.md)
