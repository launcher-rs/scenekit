//! 粒子与精灵系统共享的网格翻页图表布局。
//!
//! 翻页图表把动画帧打包进均匀的 `columns × rows` 网格；帧 *n* 占据列
//! `n % columns`、行 `n / columns`。帧按从左到右、从上到下索引（第 0 行是
//! 图像顶部），与美术工具中通常编辑翻页图表的方式一致。

use alloc::vec::Vec;

use crate::atlas::UvRect;

/// 单个纹理上的均匀网格翻页布局。
///
/// `FlipbookGrid` 不存储像素 —— 它是纯帧索引 → UV 的数学，同时用于 CPU
/// 图集生成和 GPU 粒子翻页动画。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FlipbookGrid {
    /// 图表横跨的列数。
    pub columns: u32,
    /// 图表纵跨的行数。
    pub rows: u32,
}

impl FlipbookGrid {
    /// 创建一个网格布局。任一计数为零时返回 `None`。
    #[inline]
    pub const fn new(columns: u32, rows: u32) -> Option<Self> {
        if columns == 0 || rows == 0 {
            None
        } else {
            Some(Self { columns, rows })
        }
    }

    /// 总帧数（`columns * rows`，饱和以避免溢出）。
    #[inline]
    pub const fn frame_count(&self) -> u32 {
        self.columns.saturating_mul(self.rows)
    }

    /// `frame` 的列/行，钳入图表内。
    ///
    /// 任一计数为零（经 pub 字段或 serde 绕过 [`FlipbookGrid::new`]）时
    /// 返回 `(0, 0)`，避免借位与除零。
    #[inline]
    pub const fn frame_position(&self, frame: u32) -> (u32, u32) {
        if self.columns == 0 || self.rows == 0 {
            return (0, 0);
        }
        let last = self.frame_count() - 1;
        let frame = if frame > last { last } else { frame };
        (frame % self.columns, frame / self.columns)
    }

    /// `frame` 的归一化 UV 矩形，钳入图表内。
    ///
    /// 第 0 行是图表的*顶部*：`v0 < v1`，因为 scenekit 内部的 UV 空间中
    /// `v0` 位于图像的上边缘。零尺寸网格返回全零矩形。
    #[must_use]
    #[inline]
    pub fn uv(&self, frame: u32) -> UvRect {
        let (column, row) = self.frame_position(frame);
        if self.columns == 0 || self.rows == 0 {
            return UvRect {
                u0: 0.0,
                v0: 0.0,
                u1: 0.0,
                v1: 0.0,
            };
        }
        let cell_u = 1.0 / self.columns as f32;
        let cell_v = 1.0 / self.rows as f32;
        UvRect {
            u0: column as f32 * cell_u,
            v0: row as f32 * cell_v,
            u1: (column + 1) as f32 * cell_u,
            v1: (row + 1) as f32 * cell_v,
        }
    }

    /// 按播放顺序排列的每帧 UV 矩形。
    #[must_use]
    pub fn uv_frames(&self) -> Vec<UvRect> {
        (0..self.frame_count())
            .map(|frame| self.uv(frame))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::FlipbookGrid;

    #[test]
    fn grid_maps_frames_in_reading_order() {
        let Some(grid) = FlipbookGrid::new(4, 2) else {
            panic!("valid grid");
        };
        assert_eq!(grid.frame_count(), 8);

        let first = grid.uv(0);
        assert!((first.u0 - 0.0).abs() < 1.0e-6);
        assert!((first.v0 - 0.0).abs() < 1.0e-6, "row 0 is top");

        let right_after = grid.uv(3);
        assert!(
            (right_after.v0 - 0.0).abs() < 1.0e-6,
            "frame 3 still top row"
        );

        let second_row = grid.uv(4);
        assert!((second_row.v0 - 0.5).abs() < 1.0e-6, "frame 4 starts row 1");

        let last = grid.uv(7);
        assert!((last.u1 - 1.0).abs() < 1.0e-6);
        assert!((last.v1 - 1.0).abs() < 1.0e-6);
    }

    #[test]
    fn out_of_range_frames_clamp_to_the_last_cell() {
        let Some(grid) = FlipbookGrid::new(2, 2) else {
            panic!("valid grid");
        };
        let clamped = grid.uv(99);
        let last = grid.uv(3);
        assert_eq!(clamped, last);
    }

    #[test]
    fn zero_counts_are_rejected() {
        assert!(FlipbookGrid::new(0, 4).is_none());
        assert!(FlipbookGrid::new(4, 0).is_none());
    }

    #[test]
    fn zero_sized_grids_stay_finite() {
        // pub 字段 + serde 可绕过 new() 的零守卫；此时下标运算不能借位或除零。
        for grid in [
            FlipbookGrid {
                columns: 0,
                rows: 4,
            },
            FlipbookGrid {
                columns: 4,
                rows: 0,
            },
        ] {
            assert_eq!(grid.frame_position(7), (0, 0));
            let rect = grid.uv(7);
            assert_eq!((rect.u0, rect.v0, rect.u1, rect.v1), (0.0, 0.0, 0.0, 0.0));
        }
    }
}
