# `scenekit-water`

## 角色

Gerstner 波场、位移后的表面网格、泡沫与菲涅尔形状、水下着色，以及平面反射辅助工具（v1.8.0）。

## 依赖权重

基于 `scenekit-camera`、`scenekit-core`、`scenekit-math` 和 `scenekit-mesh` 的轻量 `no_std`。

## 安装

```toml
[dependencies]
scenekit-water = "0.2"
```

## 关键公共 API

`WaveField`、`GerstnerWave`、`WaveSample`、`MAX_WAVES`、`WaterSurface`、`WaterConfig`、`FoamParams`、`FresnelParams`、`UnderwaterView`、`ReflectionSetup`、`mirror_transform`、`reflected_camera`

## 常见用法

```rust
use scenekit_water::{WaterConfig, WaterSurface, WaveField};
let surface = WaterSurface::new(WaveField::ocean_shore())
    .with_config(WaterConfig::new(24.0, 24.0, 6, 1.5));
let geometry = surface.geometry(0.6);
# let _ = geometry;
```

## 注意事项

v1.8.0 添加此 crate。`WaterSurface::geometry(t)` 是 CPU 权威来源：每个顶点的高度都等于同一时间戳下的 `height_at`，而渲染器里负责在 GPU 上铺设水面的那一侧会重放同样的波浪数学。`ocean_shore` 叠加了三道波；`FoamParams` 在其阈值处对浪峰能量做硬性门控；`FresnelParams::water` 在掠射角下完全镜像；`UnderwaterView` 最先吸收红光，并随深度逐渐变得浑浊。

## 相关文档

- [Crate 依赖关系图](../reference/crate-dependency-map.md)
