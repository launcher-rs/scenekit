//! 带逐区块 LOD 几何的分块地形网格生成。
//!
//! 世界被划分为 `chunks × chunks` 网格；每个区块映射到一个
//! [`scenekit_mesh::Geometry`]，其分辨率遵循某个 [`LodPolicy`] 层级。
//! 权重贴片沿顶点颜色通道承载，`r/g/b = 图层 1/2/3`、`a = 图层 0`，
//! 使用 `TerrainGrid::generate_with_splat` 时如此，与 scenekit 地形
//! 的 WGSL 约定一致。

use alloc::vec::Vec;

use scenekit_math::{Aabb, Vec2, Vec3};
use scenekit_mesh::Geometry;

use scenekit_math::float::sqrt;

use crate::heightmap::Heightmap;
use crate::lod::LodPolicy;

/// 单个已生成地形世界的几何设置。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TerrainConfig {
    /// 每个轴上的区块数（总数呈正方形）。
    pub chunk_count: u32,
    /// LOD 0 时每个区块每轴的基准顶点分辨率；钳制到 `2..=256`。
    pub base_resolution: u32,
    /// 调用方解析逐区块层级时所使用的细节层次策略。
    pub lod: LodPolicy,
}

impl TerrainConfig {
    /// 创建分块配置；非法参数会被钳制到安全值。
    #[inline]
    pub fn new(chunk_count: u32, base_resolution: u32, lod: LodPolicy) -> Self {
        Self {
            chunk_count: chunk_count.max(1),
            base_resolution: base_resolution.clamp(2, 256),
            lod,
        }
    }
}

/// 一个已注册的地形单元。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TerrainChunk {
    /// 该区块的网格列（从 0 开始）。
    pub chunk_x: u32,
    /// 该区块的网格行（从 0 开始）。
    pub chunk_z: u32,
    /// 区块世界空间最小角点，单位为米。
    pub min_x: f32,
    /// 区块世界空间最小深度边，单位为米。
    pub min_z: f32,
    /// 沿 X 的区块占地，单位为米。
    pub chunk_size_x: f32,
    /// 沿 Z（深度）的区块占地，单位为米。非正方形高度图上与 X 不同。
    pub chunk_size_z: f32,
}

impl TerrainChunk {
    /// 世界点到区块 AABB 的距离（在内部时为 0）。
    #[must_use]
    pub fn distance_from(&self, world_x: f32, world_z: f32) -> f32 {
        let max_x = self.min_x + self.chunk_size_x;
        let max_z = self.min_z + self.chunk_size_z;
        let dx = (self.min_x - world_x).max(world_x - max_x).max(0.0);
        let dz = (self.min_z - world_z).max(world_z - max_z).max(0.0);
        sqrt(dx * dx + dz * dz)
    }
}

/// 某个高度图所生成的区块列表。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TerrainGrid {
    map: Heightmap,
    config: TerrainConfig,
    chunks: Vec<TerrainChunk>,
}

impl TerrainGrid {
    /// 将 `map` 划分为 `config.chunk_count²` 个区块。
    ///
    /// 高度图的世界占地必须覆盖区块格网：区块尺寸沿 X 等于
    /// `world_width / chunk_count`，深度方向同理。
    #[must_use]
    pub fn generate(map: &Heightmap, config: TerrainConfig) -> Self {
        // `TerrainConfig` 的字段可经 serde 还原并绕过 `new()` 的钳制：先归一化，
        // 否则零分块会把浮点除零得到的 inf 灌进区块占地。
        let config = TerrainConfig {
            chunk_count: config.chunk_count.max(1),
            base_resolution: config.base_resolution.clamp(2, 256),
            lod: config.lod,
        };
        // 两轴各自取自己的占地：合并成一个平均值会让非正方形高度图（例如
        // 64x256）沿短轴铺到地图之外、沿长轴又漏掉一大片永远不被网格化。
        let chunk_size_x = map.world_width() / config.chunk_count as f32;
        let chunk_size_z = map.world_depth() / config.chunk_count as f32;
        let chunk_slots = (config.chunk_count as usize).saturating_mul(config.chunk_count as usize);
        let mut chunks = Vec::with_capacity(chunk_slots);
        for cz in 0..config.chunk_count {
            for cx in 0..config.chunk_count {
                chunks.push(TerrainChunk {
                    chunk_x: cx,
                    chunk_z: cz,
                    min_x: cx as f32 * chunk_size_x,
                    min_z: cz as f32 * chunk_size_z,
                    chunk_size_x,
                    chunk_size_z,
                });
            }
        }
        Self {
            map: map.clone(),
            config,
            chunks,
        }
    }

    /// 源高度图的快照。
    #[inline]
    pub const fn map(&self) -> &Heightmap {
        &self.map
    }

    /// 生成所使用的配置。
    #[inline]
    pub const fn config(&self) -> &TerrainConfig {
        &self.config
    }

    /// 按行主顺序排列的区块描述符。
    #[inline]
    pub fn chunks(&self) -> &[TerrainChunk] {
        &self.chunks
    }

    /// 单个轴上的区块数。
    #[inline]
    pub const fn chunk_count(&self) -> u32 {
        self.config.chunk_count
    }

    /// 跨越所有区块的完整世界 AABB。
    #[must_use]
    pub fn world_aabb(&self) -> Aabb {
        let raw = self.map.world_bounds();
        let (chunk_size_x, chunk_size_z) =
            self.chunks.first().map_or((raw.max.x, raw.max.z), |chunk| {
                (chunk.chunk_size_x, chunk.chunk_size_z)
            });
        let count = self.check_count();
        Aabb {
            min: scenekit_math::Vec3::new(0.0, raw.min.y, 0.0),
            max: scenekit_math::Vec3::new(
                (chunk_size_x * count as f32).max(raw.max.x),
                raw.max.y,
                (chunk_size_z * count as f32).max(raw.max.z),
            ),
        }
    }

    /// 用于包围范围计算的区块数（`>= 1`）。
    #[inline]
    const fn check_count(&self) -> u32 {
        if self.config.chunk_count == 0 {
            1
        } else {
            self.config.chunk_count
        }
    }

    /// 给定区块距离，由网格策略选定的 LOD 层级。
    #[must_use]
    pub fn level_for_distance(&self, chunk_index: usize, world_x: f32, world_z: f32) -> u32 {
        match self.chunks.get(chunk_index) {
            Some(chunk) => {
                let distance = chunk.distance_from(world_x, world_z);
                self.config.lod.select(distance)
            }
            None => 0,
        }
    }

    /// 以某个 LOD 层级生成一个区块；相同的参数总是
    /// 产生相同的几何。
    ///
    /// 顶点遵循世界格网；高度用双线性方式对高度图采样，因此各 LOD
    /// 层级在接缝处的开裂不会超过高度图自身采样误差的一小部分。
    /// UV 覆盖完整的世界占地，所以权重贴片纹理能在区块之间
    /// 无缝地衔接起来。
    #[must_use]
    pub fn chunk_geometry(&self, chunk_index: usize, level: u32) -> Option<Geometry> {
        let chunk = self.chunks.get(chunk_index)?;
        Some(self.build_chunk_geometry(chunk, level, &|_, _, _| None))
    }

    /// 与 [`TerrainGrid::chunk_geometry`] 相同，只是带有权重贴片回调。
    ///
    /// `splat` 针对世界 `(x, z, height)` 返回一个可选的归一化
    /// `[w0, w1, w2, w3]`；返回 `None` 则回退为平坦的图层 0。权重沿
    /// 顶点颜色通道承载，按 WGSL 顺序 `(w3, w2, w1, w0)`
    /// 重映射为 `(r, g, b, a)`。
    #[must_use]
    pub fn chunk_geometry_with_splat(
        &self,
        chunk_index: usize,
        level: u32,
        splat: &impl Fn(f32, f32, f32) -> Option<[f32; 4]>,
    ) -> Option<Geometry> {
        let chunk = self.chunks.get(chunk_index)?;
        Some(self.build_chunk_geometry(chunk, level, splat))
    }

    fn build_chunk_geometry(
        &self,
        chunk: &TerrainChunk,
        level: u32,
        splat: &impl Fn(f32, f32, f32) -> Option<[f32; 4]>,
    ) -> Geometry {
        let resolution = LodPolicy::level_resolution(self.config.base_resolution, level);
        let vertex_count = (resolution + 1) as usize;
        let step_x = chunk.chunk_size_x / resolution as f32;
        let step_z = chunk.chunk_size_z / resolution as f32;
        let world_width = self.map.world_width();
        let world_depth = self.map.world_depth();

        let mut positions = Vec::with_capacity(vertex_count * vertex_count);
        let mut normals = Vec::with_capacity(vertex_count * vertex_count);
        let mut uvs = Vec::with_capacity(vertex_count * vertex_count);
        let mut colors = Vec::with_capacity(vertex_count * vertex_count);

        for row in 0..=resolution {
            for column in 0..=resolution {
                let world_x = chunk.min_x + column as f32 * step_x;
                let world_z = chunk.min_z + row as f32 * step_z;
                let height = self.map.sample_bilinear(world_x, world_z);
                positions.push(Vec3::new(world_x, height, world_z));
                normals.push(self.map.normal_at(world_x, world_z));
                let u = world_x / world_width.max(1.0e-6);
                let v = world_z / world_depth.max(1.0e-6);
                uvs.push(Vec2::new(u, v));
                match splat(world_x, world_z, height) {
                    Some(weights) => colors.push(splat_color(&weights)),
                    None => colors.push(scenekit_core::Color::rgba(0.0, 0.0, 0.0, 1.0)),
                }
            }
        }

        let mut indices = Vec::with_capacity((resolution * resolution * 6) as usize);
        for row in 0..resolution {
            for column in 0..resolution {
                let top_left = row * (resolution + 1) + column;
                let top_right = top_left + 1;
                let bottom_left = top_left + resolution + 1;
                let bottom_right = bottom_left + 1;
                indices.extend_from_slice(&[
                    top_left,
                    bottom_left,
                    top_right,
                    top_right,
                    bottom_left,
                    bottom_right,
                ]);
            }
        }

        Geometry {
            positions,
            normals,
            uvs,
            uvs2: Vec::new(),
            colors,
            indices,
            tangents: Vec::new(),
        }
    }
}

/// 为 GPU 打包的权重贴片 `{ (w3, w2, w1, w0) -> (r, g, b, a) }`。
#[inline]
fn splat_color(weights: &[f32; 4]) -> scenekit_core::Color {
    scenekit_core::Color::rgba(weights[3], weights[2], weights[1], weights[0])
}

#[cfg(test)]
mod tests {
    use scenekit_mesh::Geometry;

    use crate::lod::{LodBand, LodPolicy};

    use super::{Heightmap, TerrainChunk, TerrainConfig, TerrainGrid};

    fn ramp_map() -> Heightmap {
        Heightmap::from_fn(17, 17, 1.0, |_, iz| iz as f32)
    }

    #[test]
    fn grid_populates_every_chunk_in_row_major_order() {
        let grid = TerrainGrid::generate(
            &ramp_map(),
            TerrainConfig::new(4, 8, LodPolicy::default_three_band()),
        );
        assert_eq!(grid.chunks().len(), 16);
        assert_eq!(grid.chunk_count(), 4);
        let first = &grid.chunks()[0];
        assert_eq!((first.chunk_x, first.chunk_z), (0, 0));
        let last = &grid.chunks()[15];
        assert_eq!((last.chunk_x, last.chunk_z), (3, 3));
        assert!(last.min_x > 0.0 && last.min_z > 0.0);

        let far = TerrainChunk {
            chunk_x: 0,
            chunk_z: 0,
            min_x: 0.0,
            min_z: 0.0,
            chunk_size_x: 4.0,
            chunk_size_z: 2.0,
        };
        assert!(far.distance_from(100.0, 100.0) > 0.0);
        assert_eq!(far.distance_from(1.0, 1.0), 0.0);
        // 两轴占地各自独立：Z 方向越界 2 米，X 方向越界 4 米。
        assert!((far.distance_from(0.0, 4.0) - 2.0).abs() < 1.0e-5);
        assert!((far.distance_from(6.0, 0.0) - 2.0).abs() < 1.0e-5);
    }

    #[test]
    fn rectangular_maps_split_each_axis_on_its_own_span() {
        // 非正方形高度图曾被 (width + depth)/2 的共用占地切坏：短轴铺到地图
        // 之外（顶点被钳到边缘，生成整片重复的平坦区块），长轴又有一大块永远
        // 不被网格化。
        let map = Heightmap::from_fn(8, 32, 1.0, |ix, iz| (ix + iz) as f32);
        let grid = TerrainGrid::generate(
            &map,
            TerrainConfig::new(2, 8, LodPolicy::default_three_band()),
        );
        let first = grid.chunks()[0];
        assert!(
            (first.chunk_size_x - map.world_width() / 2.0).abs() < 1.0e-5,
            "X 占地应为 world_width / chunk_count"
        );
        assert!(
            (first.chunk_size_z - map.world_depth() / 2.0).abs() < 1.0e-5,
            "Z 占地应为 world_depth / chunk_count"
        );
        assert!(
            (first.chunk_size_x - first.chunk_size_z).abs() > 1.0,
            "两轴占地必须各自独立"
        );

        let aabb = grid.world_aabb();
        assert!((aabb.max.x - map.world_width()).abs() < 1.0e-4);
        assert!((aabb.max.z - map.world_depth()).abs() < 1.0e-4);

        // 每个区块的几何必须落在自己的轴占地内，且最远区块覆盖到世界边界。
        let last = *grid.chunks().last().expect("chunks");
        assert!(
            (last.min_x + last.chunk_size_x - map.world_width()).abs() < 1.0e-4,
            "最后一列必须正好收到世界边界"
        );
        assert!(
            (last.min_z + last.chunk_size_z - map.world_depth()).abs() < 1.0e-4,
            "最后一行必须正好收到世界边界"
        );
        for (index, chunk) in grid.chunks().iter().enumerate() {
            let geometry = grid.chunk_geometry(index, 0).expect("chunk exists");
            let far_x = chunk.min_x + chunk.chunk_size_x;
            let far_z = chunk.min_z + chunk.chunk_size_z;
            for position in geometry.positions.iter() {
                assert!(
                    position.x <= far_x + 1.0e-4 && position.z <= far_z + 1.0e-4,
                    "区块 {index} 的顶点越出了自己的占地"
                );
            }
        }
    }

    #[test]
    fn chunk_geometry_tracks_lod_and_world_positions() {
        let grid = TerrainGrid::generate(
            &ramp_map(),
            TerrainConfig::new(2, 16, LodPolicy::default_three_band()),
        );
        let coarse = grid.chunk_geometry(0, 2).expect("chunk exists");
        let fine = grid.chunk_geometry(0, 0).expect("chunk exists");
        let coarse_count = coarse.vertex_count();
        let fine_count = fine.vertex_count();
        assert_eq!(coarse_count, 25, "lod 2 halves 16 twice => 4 + border");
        assert_eq!(fine_count, 289);
        assert!(coarse_count < fine_count);

        let first = fine.positions.first().expect("positions");
        assert!((first.y - grid.map().sample_bilinear(first.x, first.z)).abs() < 1.0e-4);

        let triangles = fine.triangle_count();
        assert!(triangles > 0);
        let extremes = fine
            .positions
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), p| {
                (min.min(p.y), max.max(p.y))
            });
        let height = grid.map().height_range();
        assert!(extremes.0 >= height.0 - 0.5 && extremes.1 <= height.1 + 0.5);
    }

    #[test]
    fn level_for_distance_follows_the_policy() {
        let grid = TerrainGrid::generate(
            &ramp_map(),
            TerrainConfig::new(4, 8, LodPolicy::default_three_band()),
        );
        assert_eq!(grid.level_for_distance(0, 0.0, 0.0), 0);
        assert_eq!(grid.level_for_distance(0, 200.0, 200.0), 2);
    }

    #[test]
    fn splat_weights_pack_into_vertex_colors_normalized() {
        let grid = TerrainGrid::generate(
            &ramp_map(),
            TerrainConfig::new(
                1,
                8,
                LodPolicy::new(&[LodBand::new(10.0, 0)]).expect("policy"),
            ),
        );
        let geometry: Geometry = grid
            .chunk_geometry_with_splat(0, 0, &|x, z, _| {
                if x > z {
                    Some([0.2, 0.3, 0.25, 0.25])
                } else {
                    None
                }
            })
            .expect("geometry");
        let covered = geometry
            .colors
            .iter()
            .filter(|color| (color.r + color.g + color.b + color.a - 1.0).abs() < 1.0e-5)
            .count();
        assert!(covered > 0, "some vertices carry a normalized weight set");
    }

    #[test]
    fn zero_chunk_count_still_generates_one_safe_chunk() {
        // TerrainConfig 的字段可由 serde 还原并绕过 new() 的钳制；零分块曾把
        // 浮点除零得到的 inf 灌进区块占地。
        let map = Heightmap::from_fn(4, 4, 1.0, |_, _| 0.0);
        let grid = TerrainGrid::generate(
            &map,
            TerrainConfig {
                chunk_count: 0,
                base_resolution: 2,
                lod: LodPolicy::default_three_band(),
            },
        );
        assert_eq!(grid.chunks().len(), 1);
        assert_eq!(grid.config().chunk_count, 1);
        let geometry = grid.chunk_geometry(0, 0).expect("chunk exists");
        assert!(
            geometry
                .positions
                .iter()
                .all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()),
            "degenerate config must not leak non-finite vertices"
        );
    }
}
