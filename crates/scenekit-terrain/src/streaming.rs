//! 围绕移动的相机位置进行环形缓冲区块的流式加载。
//!
//! 无突兀地加载和卸载地形区块，对载具和编辑器最为重要；
//! 流式窗口是当前位置的确定性函数，因此位置不变时
//! 重复帧推进产生空差异，而任何 DIRECTION 改变都
//! 产生相同的加载顺序。

use alloc::collections::BTreeSet;

/// 流式加载计算使用的区块索引对。
pub type ChunkCoord = (u32, u32);

/// 某个世界位置周围应当存在哪些区块，以单次帧推进时的
/// 加载与卸载来表示。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StreamDiff {
    /// 本帧推进进入半径范围的区块坐标，已排序。
    pub load: Vec<ChunkCoord>,
    /// 本帧推进离开半径范围的区块坐标，已排序。
    pub unload: Vec<ChunkCoord>,
}

impl StreamDiff {
    /// 本帧推进是否需要任何流式加载工作。
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.load.is_empty() && self.unload.is_empty()
    }
}

use alloc::vec::Vec;

/// 确定性的环形区块流式加载窗口。
///
/// 窗口持有每个 AABB 与所追踪世界位置半径相交的区块。对
/// [`ChunkStreamer::poll`] 的调用返回请求集合与已加载集合之间的
/// 确切差异，因此实现可以在请求背后对真实几何生成进行
/// 多路复用。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChunkStreamer {
    /// 每个轴上已加载区块的数量（最多为 `2 * half + 1^2`）。
    pub half_extent: u32,
    loaded: BTreeSet<ChunkCoord>,
}

impl ChunkStreamer {
    /// 在所追踪位置两侧打开 `half_extent` 个区块宽的流式加载窗口
    /// （`half_extent == 4` 会加载 9x9 的窗口）。
    #[inline]
    pub const fn new(half_extent: u32) -> Self {
        Self {
            half_extent,
            loaded: BTreeSet::new(),
        }
    }

    /// 当前持有的坐标。
    #[inline]
    pub fn loaded_count(&self) -> usize {
        self.loaded.len()
    }

    /// 某个区块是否位于已加载集合内。
    #[inline]
    pub fn contains(&self, coord: ChunkCoord) -> bool {
        self.loaded.contains(&coord)
    }

    /// 丢弃所有已加载区块记录（用于场景卸载和测试）。
    pub fn clear(&mut self) {
        self.loaded.clear();
    }

    /// 围绕某个区块坐标重新计算窗口，并报告本次的
    /// 加载与卸载。
    ///
    /// 超出格线的区块坐标通过模运算回绕，因此流式加载是
    /// 无接缝的循环世界。
    #[must_use]
    pub fn poll(&mut self, chunk_x: u32, chunk_z: u32, lattice: (u32, u32)) -> StreamDiff {
        let half = self.half_extent;
        let want = Self::window(chunk_x, chunk_z, half, lattice);
        let mut diff = StreamDiff::default();
        for coord in want.iter().copied() {
            if self.loaded.insert(coord) {
                diff.load.push(coord);
            }
        }
        diff.unload.extend(self.loaded.difference(&want).copied());
        if !diff.unload.is_empty() {
            self.loaded.retain(|coord| want.contains(coord));
        }
        diff
    }

    /// 展平的区块窗口，已排序（确定性的迭代顺序）。
    fn window(chunk_x: u32, chunk_z: u32, half: u32, lattice: (u32, u32)) -> BTreeSet<ChunkCoord> {
        let mut window = BTreeSet::new();
        let radius = (chunk_x as i64, chunk_z as i64);
        let lattice_x = lattice.0.max(1);
        let lattice_z = lattice.1.max(1);
        for dz in -(half as i64)..=(half as i64) {
            for dx in -(half as i64)..=(half as i64) {
                let wrapped_x = Self::wrap(radius.0 + dx, lattice_x);
                let wrapped_z = Self::wrap(radius.1 + dz, lattice_z);
                window.insert((wrapped_x, wrapped_z));
            }
        }
        window
    }

    /// 对正负输入进行模运算回绕到 `[0, lattice)` 区间。
    #[inline]
    const fn wrap(value: i64, lattice: u32) -> u32 {
        let span = lattice as i64;
        let rem = value % span;
        if rem < 0 {
            (rem + span) as u32
        } else {
            rem as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{ChunkCoord, ChunkStreamer, StreamDiff};

    #[test]
    fn first_poll_loads_and_second_is_a_no_op() {
        let mut streamer = ChunkStreamer::new(1);
        let diff: StreamDiff = streamer.poll(2, 2, (8, 8));
        assert!(diff.unload.is_empty());
        assert_eq!(diff.load.len(), 9, "3x3 window");
        let held: Vec<ChunkCoord> = diff.load.clone();
        assert!(held.contains(&(2, 2)));

        let repoll = streamer.poll(2, 2, (8, 8));
        assert!(repoll.is_empty());
        assert_eq!(streamer.loaded_count(), 9);
    }

    #[test]
    fn moving_center_unloads_behind_coords() {
        let mut streamer = ChunkStreamer::new(1);
        let _ = streamer.poll(2, 2, (8, 8));
        let diff = streamer.poll(3, 2, (8, 8));
        assert_eq!(diff.load.len(), 3, "3 new chunks on the leading edge");
        assert_eq!(diff.unload.len(), 3, "3 chunks fall out behind");
        assert!(!streamer.contains((1, 2)));
        assert!(streamer.contains((4, 2)));
        assert_eq!(streamer.loaded_count(), 9);
    }

    #[test]
    fn lattices_wrap_modularly() {
        let mut streamer = ChunkStreamer::new(1);
        let diff = streamer.poll(0, 0, (4, 4));
        // Half the window wraps to lattice - 1; spans both edges.
        assert!(streamer.contains((3, 0)));
        assert!(streamer.contains((0, 3)));
        assert_eq!(streamer.loaded_count(), 9);
        let load_count = diff.load.len();
        assert_eq!(load_count, 9);

        // Both wraps target the same clamped coordinate.
        let trailer = streamer.poll(3, 3, (4, 4));
        assert!(trailer.load.iter().any(|(x, z)| *x == 2 && *z == 2));
    }
}
