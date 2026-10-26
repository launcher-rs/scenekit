use core::ops::Add;

use scenekit_math::Vec2;

/// 矩形四边上的像素距离。
///
/// 用于安全区内缩、面板边距与锚点偏移。构造时把负值钳到零，
/// 因此布局求解绝不会让各自的区域发生反转。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Edges {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Edges {
    /// 四边皆零——中性的内缩量。
    pub const ZERO: Self = Self {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 0.0,
    };

    /// 四边相同的统一边距。
    pub fn uniform(value: f32) -> Self {
        Self::new(value, value, value, value)
    }

    /// 各边独立的距离，负值钳到零。
    pub const fn new(left: f32, right: f32, top: f32, bottom: f32) -> Self {
        Self {
            left: if left < 0.0 { 0.0 } else { left },
            right: if right < 0.0 { 0.0 } else { right },
            top: if top < 0.0 { 0.0 } else { top },
            bottom: if bottom < 0.0 { 0.0 } else { bottom },
        }
    }

    /// 左右轴上被占用的距离。
    pub const fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    /// 上下轴上被占用的距离。
    pub const fn vertical(&self) -> f32 {
        self.top + self.bottom
    }

    /// 逐边取最大值——合并多个安全区来源的辅助方法。
    pub fn union(self, other: Edges) -> Edges {
        Self {
            left: self.left.max(other.left),
            right: self.right.max(other.right),
            top: self.top.max(other.top),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

impl Add for Edges {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self {
            left: self.left + rhs.left,
            right: self.right + rhs.right,
            top: self.top + rhs.top,
            bottom: self.bottom + rhs.bottom,
        }
    }
}

/// 逐元素取最大值——scenekit-math 的 `Vec2` 没有逐元素辅助函数，
/// 因此自备此方法，让每次布局求解都无分配、分支也便宜。
fn elementwise_max(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x.max(b.x), a.y.max(b.y))
}

/// 逐元素取最小值。
fn elementwise_min(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x.min(b.x), a.y.min(b.y))
}

/// 像素对齐的屏幕矩形：左上角最小点加上尺寸。
///
/// 构造时把尺寸钳为非负；每个方法都保持无分配，
/// 以便在帧预算内求解叠加层。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rect {
    pub min: Vec2,
    pub size: Vec2,
}

impl Rect {
    pub const EMPTY: Self = Self {
        min: Vec2::ZERO,
        size: Vec2::ZERO,
    };

    pub fn new(min: Vec2, size: Vec2) -> Self {
        Self {
            min,
            size: Vec2::new(size.x.max(0.0), size.y.max(0.0)),
        }
    }

    /// 右下角（`min + size`）。
    pub fn max(&self) -> Vec2 {
        self.min + self.size
    }

    /// 矩形的中心点。
    pub fn center(&self) -> Vec2 {
        self.min + self.size * 0.5
    }

    /// `point` 是否落在矩形内（含左/上、不含右/下，
    /// 这样相邻矩形不会重叠）。
    pub fn contains(&self, point: Vec2) -> bool {
        let max = self.max();
        point.x >= self.min.x && point.x < max.x && point.y >= self.min.y && point.y < max.y
    }

    /// 两个矩形共同覆盖的最大矩形。
    pub fn intersect(self, other: Rect) -> Rect {
        let min = elementwise_max(self.min, other.min);
        let max = elementwise_min(self.max(), other.max());
        let size = Vec2::new((max.x - min.x).max(0.0), (max.y - min.y).max(0.0));
        Self::new(min, size)
    }
}

/// 视口内固定尺寸元素的九向锚定摆放。
///
/// 求解是纯函数且无分配：[`Anchor::place`] 把元素贴齐所锚定的边或居中放置，
/// 再把结果钳回由内缩边距围成的区域，因此过大的元素绝不会溢出到安全区之外。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl Anchor {
    /// 返回把 `size` 锚定在 `viewport` 内（按 `inset` 内缩）时的矩形，
    /// 并向所锚定的边偏移 `offset` 像素。
    pub fn place(self, viewport: Vec2, inset: Edges, size: Vec2, offset: Vec2) -> Rect {
        let inner_min = Vec2::new(inset.left, inset.top);
        let inner_size = Vec2::new(
            (viewport.x - inset.horizontal()).max(0.0),
            (viewport.y - inset.vertical()).max(0.0),
        );
        let inner_max = inner_min + inner_size;
        let size = Vec2::new(size.x.max(0.0), size.y.max(0.0));

        let min = match self {
            Anchor::TopLeft | Anchor::CenterLeft | Anchor::BottomLeft => {
                inner_min + Vec2::new(offset.x, 0.0)
            }
            Anchor::TopCenter | Anchor::Center | Anchor::BottomCenter => {
                inner_min + Vec2::new((inner_size.x - size.x) * 0.5 + offset.x, 0.0)
            }
            Anchor::TopRight | Anchor::CenterRight | Anchor::BottomRight => {
                inner_max - Vec2::new(size.x + offset.x, 0.0)
            }
        };
        let min = match self {
            Anchor::TopLeft | Anchor::TopCenter | Anchor::TopRight => {
                Vec2::new(min.x, inner_min.y + offset.y)
            }
            Anchor::CenterLeft | Anchor::Center | Anchor::CenterRight => Vec2::new(
                min.x,
                inner_min.y + (inner_size.y - size.y) * 0.5 + offset.y,
            ),
            Anchor::BottomLeft | Anchor::BottomCenter | Anchor::BottomRight => {
                Vec2::new(min.x, inner_max.y - size.y - offset.y)
            }
        };

        // 钳回内缩区域，使舍入误差绝不会泄漏到安全区之外，
        // 再按剩余范围钳制尺寸。
        let min = elementwise_max(elementwise_min(min, inner_max), inner_min);
        let remain = inner_max - min;
        let size = elementwise_min(size, Vec2::new(remain.x.max(0.0), remain.y.max(0.0)));
        Rect::new(min, size)
    }
}

/// 在 `viewport` 内每边去掉 `insets` 后剩下的最大矩形。
pub fn safe_rect(viewport: Vec2, insets: Edges) -> Rect {
    let min = Vec2::new(insets.left, insets.top);
    let size = Vec2::new(
        (viewport.x - insets.horizontal()).max(0.0),
        (viewport.y - insets.vertical()).max(0.0),
    );
    Rect::new(min, size)
}

/// 逻辑点与物理像素之间的 UI 密度缩放。
///
/// 因子 `1.0` 表示一个逻辑点对应一个像素；感知 DPR 的宿主使用物理设备像素比，
/// 从而让窗口在桌面、移动和 Web 画布上都同样清晰可读。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UiScale {
    pub factor: f32,
}

impl UiScale {
    /// 每个像素对应一个逻辑点。
    pub const ONE: Self = Self { factor: 1.0 };

    /// 由设备像素比构造缩放，钳制以免为零。
    pub fn from_dpr(dpr: f32) -> Self {
        Self {
            factor: if dpr.is_finite() && dpr > 0.0 {
                dpr
            } else {
                1.0
            },
        }
    }

    /// 把逻辑值换算为物理像素。
    pub fn px(&self, logical: f32) -> f32 {
        logical * self.factor
    }

    /// 把逻辑尺寸换算为物理尺寸。
    pub fn size_px(&self, size: Vec2) -> Vec2 {
        size * self.factor
    }
}
