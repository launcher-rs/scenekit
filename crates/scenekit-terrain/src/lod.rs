//! 分块地形基于距离的 LOD 距离带选择。

use alloc::vec;
use alloc::vec::Vec;

/// [`LodPolicy`] 的一个距离带：比 `max_distance` 更近的网格以 `level`
/// 渲染（0 表示最高细节）。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LodBand {
    /// 超过此距离（米）的区块使用下一个距离带。
    pub max_distance: f32,
    /// 此距离带内应用的 LOD 级别；`0` 保持满分辨率。
    pub level: u32,
}

impl LodBand {
    /// 创建一个距离带；距离由 `LodPolicy::new` 进行清洗。
    #[inline]
    pub const fn new(max_distance: f32, level: u32) -> Self {
        Self {
            max_distance,
            level,
        }
    }
}

/// 为流式加载区块 LOD 决策排序的距离→级别表。
///
/// 距离带在构造时校验：严格递增的距离、钳制的距离、非负的级别。
/// `select(distance)` 选取 `max_distance` 覆盖区块距离的第一个
/// 距离带；未到无穷即结束的距离带列表会永久沿用最后一个
/// 级别。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LodPolicy {
    bands: Vec<LodBand>,
}

impl LodPolicy {
    /// 构造经过校验的策略；当 `bands` 为空或未按 `max_distance`
    /// 严格递增排序时返回 `None`。
    #[must_use]
    pub fn new(bands: &[LodBand]) -> Option<Self> {
        if bands.is_empty() {
            return None;
        }
        let mut sanitized = Vec::with_capacity(bands.len());
        for band in bands {
            let distance = if band.max_distance.is_finite() && band.max_distance > 0.0 {
                band.max_distance
            } else {
                return None;
            };
            let previous_ok = sanitized
                .last()
                .is_none_or(|last: &LodBand| last.max_distance < distance);
            if !previous_ok {
                return None;
            }
            sanitized.push(LodBand {
                max_distance: distance,
                level: band.level,
            });
        }
        Some(Self { bands: sanitized })
    }

    /// 常见的 3 带默认值：40 m 内满细节，向外一级到 120 m，
    /// 更远为粗糙。
    #[must_use]
    pub fn default_three_band() -> Self {
        Self {
            bands: vec![
                LodBand::new(40.0, 0),
                LodBand::new(120.0, 1),
                LodBand::new(320.0, 2),
            ],
        }
    }

    /// 返回不可变的距离带列表。
    #[inline]
    pub fn bands(&self) -> &[LodBand] {
        &self.bands
    }

    /// 根据以米为单位的区块距离返回 LOD 级别。
    #[must_use]
    pub fn select(&self, distance: f32) -> u32 {
        let distance = distance.max(0.0);
        for band in &self.bands {
            if distance <= band.max_distance {
                return band.level;
            }
        }
        self.bands.last().map_or(0, |band| band.level.max(1))
    }

    /// 具有 `base` 个顶点的区块在 `level` 下产生的网格分辨率。
    #[must_use]
    #[inline]
    pub fn level_resolution(base: u32, level: u32) -> u32 {
        if base < 2 {
            return 2;
        }
        let halvings = level.min(30);
        if base < 1_u32 << halvings {
            2
        } else {
            base >> halvings
        }
        .max(2)
    }

    /// 具有 `base` 个顶点的区块在 `level` 下每个轴放置的顶点数。
    #[must_use]
    pub fn level_vertex_count(base: u32, level: u32) -> u32 {
        Self::level_resolution(base, level) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::{LodBand, LodPolicy};

    #[test]
    fn bands_select_in_distance_order() {
        let policy = LodPolicy::new(&[
            LodBand::new(40.0, 0),
            LodBand::new(120.0, 1),
            LodBand::new(320.0, 2),
        ])
        .expect("valid bands");
        assert_eq!(policy.select(0.0), 0);
        assert_eq!(policy.select(40.0), 0);
        assert_eq!(policy.select(40.5), 1);
        assert_eq!(policy.select(250.0), 2);
        assert_eq!(
            policy.select(4_000.0),
            2,
            "beyond ranges keep the last level"
        );
        assert!(policy.bands().len() == 3);
    }

    #[test]
    fn unsorted_or_empty_bands_are_rejected() {
        assert!(LodPolicy::new(&[]).is_none());
        assert!(LodPolicy::new(&[LodBand::new(50.0, 0), LodBand::new(50.0, 0)]).is_none());
        assert!(LodPolicy::new(&[LodBand::new(60.0, 0), LodBand::new(50.0, 0)]).is_none());
        assert!(LodPolicy::new(&[LodBand::new(0.0, 0)]).is_none());
    }

    #[test]
    fn level_resolution_halves_and_clamps() {
        assert_eq!(LodPolicy::level_resolution(32, 0), 32);
        assert_eq!(LodPolicy::level_resolution(32, 1), 16);
        assert_eq!(LodPolicy::level_resolution(32, 5), 2);
        assert_eq!(LodPolicy::level_resolution(32, 6), 2);
        assert_eq!(LodPolicy::level_vertex_count(32, 0), 33);
        assert_eq!(LodPolicy::level_vertex_count(32, 2), 9);
    }
}
