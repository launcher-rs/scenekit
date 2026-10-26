#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 的 CPU 侧地形系统。
//!
//! 本 crate 是 `v1.8.0` 的地形层：带种子的高度图、分块 LOD 网格
//! 生成、挂在顶点/纹理通道上的权重贴片、确定性的分块流式加载，
//! 以及高度场碰撞检测。它**不依赖 GPU**——分块注册与权重贴片的
//! 绘制路径位于 `scenekit-renderer` 的 `environment` 特性之后，
//! 材质状态则存放在 `scenekit-material` 的
//! `TerrainMaterial` 中。
//!
//! # 快速上手
//!
//! ```rust
//! use scenekit_terrain::{Heightmap, LodPolicy, TerrainConfig, TerrainGrid};
//!
//! let map = Heightmap::from_fn(33, 33, 1.0, |ix, iz| ((ix + iz) * 4) as f32);
//! let config = TerrainConfig::new(4, 16, LodPolicy::default_three_band());
//! let grid = TerrainGrid::generate(&map, config);
//! let geometry = grid.chunk_geometry(0, 0).expect("chunk geometry");
//! assert!(geometry.vertex_count() > 0);
//! ```
//!
//! # 特性开关
//!
//! | 特性 | 作用 |
//! |---------|--------|
//! | `std`（默认） | 启用全工作区共用的 std 分配器路径 |
//! | `serde` | 序列化高度图、权重贴图与流式加载状态 |
//!
//! # 与渲染器集成
//!
//! `TerrainGrid::chunk_geometry_with_splat` 把图层权重打包进顶点颜色：
//! `r/g/b = layer 3/2/1`，`a = layer 0`（也可经渲染器槽位使用权重贴片
//! 纹理）。`register_terrain_material`（渲染器）随后通过权重贴片的
//! WGGL 管线绘制分块，混合 `TerrainMaterial` 的各图层。完整指南
//! 见 docs/api/scenekit-terrain.md。

extern crate alloc;

pub mod chunks;
pub mod heightmap;
pub mod lod;
pub mod noise;
pub mod splat;
pub mod streaming;

pub use chunks::{TerrainChunk, TerrainConfig, TerrainGrid};
pub use heightmap::{Heightmap, TerrainCollider};
pub use lod::{LodBand, LodPolicy};
pub use noise::{NoiseConfig, noise_heights};
pub use splat::{SPLAT_LAYER_COUNT, SplatLayer, SplatMap};
pub use streaming::{ChunkCoord, ChunkStreamer, StreamDiff};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_surface_routes_through_a_heightmap_pipeline() {
        let noise = NoiseConfig::new(11, 0.04).with_octaves(2);
        let map = Heightmap::from_fn(17, 17, 2.0, |ix, iz| noise.sample(ix as f32, iz as f32));
        let mut splat = SplatMap::default_flat(8, 8);
        splat.normalize_in_place();
        let grid = TerrainGrid::generate(
            &map,
            TerrainConfig::new(2, 8, LodPolicy::default_three_band()),
        );
        let chunk = &grid.chunks()[0];
        let geometry = grid
            .chunk_geometry(0, chunk.distance_from(1.0, 1.0) as u32 % 3)
            .expect("geometry");
        assert!(!geometry.positions.is_empty());
        assert_eq!(
            (chunk.chunk_x, chunk.chunk_z),
            (0, 0),
            "row-major grid order"
        );
        assert_eq!(SPLAT_LAYER_COUNT, 4);
    }
}
