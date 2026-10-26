# `scenekit-terrain`

## 角色

CPU 高度场、分块 LOD 网格、splat 权重贴图、碰撞探针，以及分块流式加载（v1.8.0）。

## 依赖权重

基于 `scenekit-core`、`scenekit-math` 和 `scenekit-mesh` 的轻量 `no_std`。

## 安装

```toml
[dependencies]
scenekit-terrain = "0.2"
```

## 关键公共 API

`Heightmap`、`TerrainCollider`、`TerrainGrid`、`TerrainConfig`、`TerrainChunk`、`LodPolicy`、`LodBand`、`NoiseConfig`、`noise_heights`、`SplatLayer`、`SplatMap`、`ChunkStreamer`、`ChunkCoord`、`StreamDiff`

## 常见用法

```rust
use scenekit_terrain::{Heightmap, LodBand, LodPolicy, TerrainConfig, TerrainGrid};
let map = Heightmap::from_fn(17, 17, 1.0, |ix, iz| ((ix + iz) as f32) * 0.5);
let policy = LodPolicy::new(&[LodBand::new(40.0, 0)])?;
let grid = TerrainGrid::generate(&map, TerrainConfig::new(2, 8, policy));
let geometry = grid.chunk_geometry(0, 0)?;
# fn main() -> Result<(), Box<dyn std::error::Error>> { let map = Heightmap::from_fn(17, 17, 1.0, |ix, iz| ((ix + iz) as f32) * 0.5); let policy = LodPolicy::new(&[LodBand::new(40.0, 0)])?; let grid = TerrainGrid::generate(&map, TerrainConfig::new(2, 8, policy)); let _ = grid.chunk_geometry(0, 0)?; Ok(()) }
```

## 注意事项

v1.8.0 添加此 crate。GPU 分块注册放在 `scenekit-renderer` 的 `environment` 功能之后，材质状态则位于 `scenekit-material` 的 `TerrainMaterial` 中。带种子的确定性噪声可以完全一致地重放；原始噪声保持在 `[-1, 1]` 之内，直到 `remap_range` 将其重新映射。

## 相关文档

- [Crate 依赖关系图](../reference/crate-dependency-map.md)
