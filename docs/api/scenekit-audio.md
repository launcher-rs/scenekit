# `scenekit-audio`

## 角色

空间音频混合决策的确定性 CPU 权威来源：监听器/声源状态、衰减与声道平移、多普勒、流式缓冲健康状态，以及频谱计量（v1.9.0）。

## 依赖权重

基于 `scenekit-core` 和 `scenekit-math` 的轻量 `no_std`。

## 安装

```toml
[dependencies]
scenekit-audio = "0.2"
```

## 关键公共 API

`AudioListener`、`AudioSource`、`AudioChannel`、`AudioLoop`、`PlaybackState`、`SpeakerLayout`、`DirectionalCone`、`AttenuationModel`、`DistanceGain`、`DopplerModel`、`DopplerShift`、`compute_spatial_decision`、`compute_spatial_gain`、`blend_pan`、`SpatialDecision`、`SpatialMix`、`AudioStreamPlan`、`StreamState`、`AudioAnalyser`、`AnalyserBand`、`AnalyserFrame`、`SPEED_OF_SOUND`、`STREAM_MAX_CHUNKS`、`AUDIO_LISTENER_MAX_SOURCES`、`ANALYSER_MIN_FFT_SIZE`、`ANALYSER_MAX_FFT_SIZE`

## 常见用法

```rust
use scenekit_audio::AudioListener;
use scenekit_math::Vec3;

let listener = AudioListener::axes(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
let _ = listener;
```

## 注意事项

v1.9.0 添加此 crate。该 crate 决定混合结果与缓冲；主机把这些应用到它所持有的任何 DSP 后端。一个 `SpatialDecision` 涵盖了每帧单个声源的声道平移、距离增益、指向锥滤波和多普勒乘数，因此测试能够重放出完全相同的混合。多普勒的 `direction` 是波的传播方向（声源 → 监听器），乘数被钳制在 `0.25..=4`，从而保证重采样结果有限。

## 相关文档

- [Crate 依赖关系图](../reference/crate-dependency-map.md)
