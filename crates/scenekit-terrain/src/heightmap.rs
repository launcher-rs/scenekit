//! 高度网格、双线性采样、坡度法线、高度场碰撞探测，以及示例地形
//! 所使用的带种子生成器辅助函数。

use alloc::vec::Vec;

use scenekit_math::{Ray3, Vec3};

use crate::NoiseConfig;

/// 均匀 XZ 格网上的一块矩形高度网格。
///
/// 高度单位为米，按 `[depth][width]` 行主顺序存储；格网单元 `(ix, iz)`
/// 的世界位置为 `(ix * cell_size, h, iz * cell_size)`。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Heightmap {
    /// 格网宽度，以单元数计。
    pub width: u32,
    /// 格网深度，以单元数计。
    pub depth: u32,
    /// 每个格网单元的米数。
    pub cell_size: f32,
    /// 行主顺序存储的高度。
    pub heights: Vec<f32>,
}

impl Heightmap {
    /// 用 `fill` 返回的逐单元高度构建一块高度网格。
    ///
    /// `fill` 接收 `(ix, iz)`；尺寸为零时得到空高度图。
    #[must_use]
    pub fn from_fn(width: u32, depth: u32, cell_size: f32, fill: impl Fn(u32, u32) -> f32) -> Self {
        let mut heights = Vec::with_capacity((width * depth) as usize);
        for iz in 0..depth {
            for ix in 0..width {
                heights.push(fill(ix, iz));
            }
        }
        Self {
            width,
            depth,
            cell_size: if cell_size > 0.0 { cell_size } else { 1.0 },
            heights,
        }
    }

    /// 构建一块由无状态值噪声填充的高度网格。
    #[must_use]
    pub fn from_noise(width: u32, depth: u32, cell_size: f32, config: &NoiseConfig) -> Self {
        let mut heights = Vec::with_capacity((width * depth) as usize);
        for iz in 0..depth {
            for ix in 0..width {
                heights.push(config.sample(
                    ix as f32 * Self::cell(cell_size),
                    iz as f32 * Self::cell(cell_size),
                ));
            }
        }
        Self {
            width,
            depth,
            cell_size: Self::cell(cell_size),
            heights,
        }
    }

    /// 将非正的单元尺寸钳制到 1 米。
    #[inline]
    const fn cell(cell_size: f32) -> f32 {
        if cell_size > 0.0 { cell_size } else { 1.0 }
    }

    /// 沿 X 轴的世界空间占地。
    #[inline]
    pub const fn world_width(&self) -> f32 {
        self.width.saturating_sub(1) as f32 * self.cell_size
    }

    /// 沿 Z 轴的世界空间占地。
    #[inline]
    pub const fn world_depth(&self) -> f32 {
        self.depth.saturating_sub(1) as f32 * self.cell_size
    }

    /// `(ix, iz)` 处的格网高度，越界时回退为 `0.0`。
    ///
    /// `heights` 与 `width * depth` 不一致（经 pub 字段或 serde 还原）时同样
    /// 回退，避免越界索引。
    #[inline]
    pub fn height(&self, ix: u32, iz: u32) -> f32 {
        if ix >= self.width || iz >= self.depth {
            return 0.0;
        }
        let index = iz as usize * self.width as usize + ix as usize;
        self.heights.get(index).copied().unwrap_or(0.0)
    }

    /// 覆写某个格网高度，索引钳制在格网范围内。
    #[inline]
    pub fn set_height(&mut self, ix: u32, iz: u32, height: f32) {
        if ix >= self.width || iz >= self.depth {
            return;
        }
        let index = iz as usize * self.width as usize + ix as usize;
        if let Some(slot) = self.heights.get_mut(index) {
            *slot = height;
        }
    }

    /// 在格网上做双线性插值；越界坐标会被钳制到
    /// 边界单元上。
    #[must_use]
    pub fn sample_bilinear(&self, world_x: f32, world_z: f32) -> f32 {
        if self.width == 0 || self.depth == 0 {
            return 0.0;
        }
        let cell = self.cell_size.max(1.0e-6);
        let fx = (world_x / cell).clamp(0.0, self.width as f32 - 1.0);
        let fz = (world_z / cell).clamp(0.0, self.depth as f32 - 1.0);
        // fx/fz are non-negative, so truncation equals floor.
        let ix = fx as u32;
        let iz = fz as u32;
        let ix1 = (ix + 1).min(self.width - 1);
        let iz1 = (iz + 1).min(self.depth - 1);
        let tx = fx - ix as f32;
        let tz = fz - iz as f32;
        let top = self.height(ix, iz) + (self.height(ix1, iz) - self.height(ix, iz)) * tx;
        let bottom = self.height(ix, iz1) + (self.height(ix1, iz1) - self.height(ix, iz1)) * tx;
        top + (bottom - top) * tz
    }

    /// 世界位置处的中心差分地形法线。
    #[must_use]
    #[inline]
    pub fn normal_at(&self, world_x: f32, world_z: f32) -> Vec3 {
        let step = self.cell_size.max(1.0e-6);
        let left = self.sample_bilinear(world_x - step, world_z);
        let right = self.sample_bilinear(world_x + step, world_z);
        let front = self.sample_bilinear(world_x, world_z - step);
        let back = self.sample_bilinear(world_x, world_z + step);
        let slope = Vec3::new(-(right - left), 2.0 * step, -(back - front));
        slope.normalize()
    }

    /// 最小与最大高度，`(min, max)`；空高度图返回零。
    #[must_use]
    pub fn height_range(&self) -> (f32, f32) {
        let (mut min, mut max) = (f32::INFINITY, f32::NEG_INFINITY);
        for height in &self.heights {
            min = min.min(*height);
            max = max.max(*height);
        }
        if min > max { (0.0, 0.0) } else { (min, max) }
    }

    /// 采样地形表面的轴对齐世界空间包围盒。
    #[must_use]
    pub fn world_bounds(&self) -> scenekit_math::Aabb {
        let (min, max) = self.height_range();
        scenekit_math::Aabb {
            min: scenekit_math::Vec3::new(0.0, min, 0.0),
            max: scenekit_math::Vec3::new(
                self.world_width().max(0.0),
                max,
                self.world_depth().max(0.0),
            ),
        }
    }

    /// 缩放每个高度，使 `(min, max)` 变为 `(low, high)`。
    ///
    /// 退化的高度图会被钳制到 `mid`。返回 `(old_min, old_max)`。
    pub fn remap_range(&mut self, low: f32, high: f32) -> (f32, f32) {
        if self.heights.is_empty() {
            return (0.0, 0.0);
        }
        let mut low_target = low;
        let mut high_target = high;
        if low_target > high_target {
            core::mem::swap(&mut low_target, &mut high_target);
        }
        let (min, max) = self.height_range();
        let span = max - min;
        if span <= 1.0e-12 {
            self.heights.fill((low_target + high_target) * 0.5);
            return (min, max);
        }
        let target_span = high_target - low_target;
        for height in &mut self.heights {
            *height = low_target + ((*height - min) / span) * target_span;
        }
        (min, max)
    }
}

/// 基于 [`Heightmap`] 的高度场碰撞查询。
///
/// 探测以均匀步长推进射线，并把射线首次落到地形表面之下的
/// 位置视为命中；返回的距离用四分之一步长的回退加以细化，
/// 从而在保持确定性正确的同时，于 CPU 游戏循环里依旧
/// 保持低廉的开销。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TerrainCollider {
    map: Heightmap,
    /// 射线推进的步长，单位为米。
    pub step: f32,
    /// 探测在放弃前最多可推进的步数。
    pub max_steps: u32,
}

impl TerrainCollider {
    /// 包装一个高度图，默认步长 0.5 m、步数上限 512。
    #[inline]
    pub const fn new(map: Heightmap) -> Self {
        Self {
            map,
            step: 0.5,
            max_steps: 512,
        }
    }

    /// 返回带有自定义推进步长的碰撞体。
    #[inline]
    pub const fn with_step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// 返回带有自定义步数预算的碰撞体。
    #[inline]
    pub const fn with_max_steps(mut self, max_steps: u32) -> Self {
        self.max_steps = max_steps;
        self
    }

    /// 被包装的高度网格。
    #[inline]
    pub const fn map(&self) -> &Heightmap {
        &self.map
    }

    /// 取得被包装高度网格的所有权。
    #[inline]
    pub fn into_map(self) -> Heightmap {
        self.map
    }

    /// `(x, z)` 处的地形高度。
    #[inline]
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        self.map.sample_bilinear(x, z)
    }

    /// `(x, z)` 处的地形坡度法线。
    #[inline]
    pub fn normal_at(&self, x: f32, z: f32) -> Vec3 {
        self.map.normal_at(x, z)
    }

    /// 推进 `ray`，并返回它进入地形处的距离；若射线在每一步
    /// 都停留在表面之上，则返回 `None`。
    #[must_use]
    pub fn probe(&self, ray: &Ray3) -> Option<f32> {
        let step = self.step.max(1.0e-3);
        let mut index = 0;
        while index < self.max_steps {
            let t = index as f32 * step;
            let at = ray.at(t);
            if at.y > 65_536.0 && ray.direction.y >= 0.0 {
                return None;
            }
            let surface = self.height_at(at.x, at.z);
            if at.y <= surface {
                let back = (t - step * 0.25).max(0.0);
                return Some(back);
            }
            index += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use scenekit_math::{Ray3, Vec3};

    use super::{Heightmap, TerrainCollider};

    #[test]
    fn ramp_samples_interpolate_between_lattice_corners() {
        // Height ramps linearly with z: cell rows.
        let map = Heightmap::from_fn(4, 4, 1.0, |ix, iz| (ix + iz) as f32);
        assert_eq!(map.height(0, 0), 0.0);
        assert_eq!(map.height(3, 3), 6.0);
        let mid = map.sample_bilinear(0.5, 0.5);
        assert!((mid - 1.0).abs() <= 1.0e-6);
        assert_eq!(map.world_width(), 3.0);
        let (min, max) = map.height_range();
        assert_eq!((min, max), (0.0, 6.0));
    }

    #[test]
    fn flat_maps_point_normals_straight_up() {
        let map = Heightmap::from_fn(8, 8, 1.0, |_, _| 3.0);
        let normal = map.normal_at(3.5, 3.5);
        assert!((normal.y - 1.0).abs() < 1.0e-5);
        assert!(normal.x.abs() < 1.0e-6 && normal.z.abs() < 1.0e-6);
    }

    #[test]
    fn remap_lifts_and_spans_the_requested_range() {
        let mut map = Heightmap::from_fn(4, 4, 1.0, |ix, iz| ((ix + iz) * 2) as f32);
        let (old_min, old_max) = map.remap_range(-1.0, 1.0);
        assert_eq!(old_min, 0.0);
        assert_eq!(old_max, 12.0);
        let (min, max) = map.height_range();
        assert!(min >= -1.0 - 1.0e-5 && max <= 1.0 + 1.0e-5);
        assert!((max - min - 2.0).abs() < 1.0e-4);
    }

    #[test]
    fn collider_probe_hits_a_ramp_surface() {
        let map = Heightmap::from_fn(8, 8, 1.0, |_, iz| iz as f32);
        let collider = TerrainCollider::new(map).with_step(0.25).with_max_steps(64);
        let ray = Ray3 {
            origin: Vec3::new(2.0, 6.0, 0.0),
            direction: Vec3::new(0.0, -1.0, 0.0).normalize(),
        };
        let Some(distance) = collider.probe(&ray) else {
            panic!("ray must enter terrain");
        };
        let hit = ray.at(distance);
        let surface = collider.height_at(hit.x, hit.z);
        assert!(
            (hit.y - surface).abs() <= 1.0,
            "hit {hit:?} surfaced {surface}"
        );
    }

    #[test]
    fn collider_misses_are_none_and_off_grid_height_is_zero() {
        let map = Heightmap::from_fn(4, 4, 1.0, |_, _| 0.0);
        let collider = TerrainCollider::new(map).with_step(0.5).with_max_steps(4);
        let ray = Ray3 {
            origin: Vec3::new(0.0, 2.0, 0.0),
            direction: Vec3::new(1.0, 0.0, 0.0).normalize(),
        };
        assert!(collider.probe(&ray).is_none());
        assert_eq!(collider.height_at(-50.0, 3.0), 0.0);
    }

    #[test]
    fn degenerate_grids_report_zero_span_and_read_safely() {
        // 字段是 pub 且可经 serde 还原：零宽不能得到负占地，heights 与
        // width*depth 不一致时也不能越界索引。
        let empty = Heightmap {
            width: 0,
            depth: 4,
            cell_size: 1.0,
            heights: alloc::vec::Vec::new(),
        };
        assert_eq!(empty.world_width(), 0.0);
        assert_eq!(empty.world_depth(), 3.0);
        assert_eq!(empty.height(0, 0), 0.0);
        assert_eq!(empty.sample_bilinear(0.0, 0.0), 0.0);

        let mut short = Heightmap {
            width: 2,
            depth: 2,
            cell_size: 1.0,
            heights: alloc::vec![1.0],
        };
        assert_eq!(short.height(1, 1), 0.0);
        short.set_height(1, 1, 5.0);
        assert_eq!(short.heights.len(), 1);
    }
}

#[cfg(all(test, feature = "serde"))]
mod serde_tests {
    use super::Heightmap;

    #[test]
    fn serde_round_trips_the_grid() {
        let map = Heightmap::from_fn(2, 2, 1.0, |ix, iz| (ix + iz) as f32);
        let json = serde_json::to_string(&map).expect("serde ok");
        let back: Heightmap = serde_json::from_str(&json).expect("serde back");
        assert_eq!(back.heights, map.heights);
        assert_eq!(back.cell_size, 1.0);
    }
}
