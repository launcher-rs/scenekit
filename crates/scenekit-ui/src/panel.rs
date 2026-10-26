use alloc::string::String;
use alloc::vec::Vec;
use scenekit_math::Vec2;

use crate::layout::Rect;

/// 可见侧边/边缘面板的最小厚度（像素）。
pub const PANEL_MIN_THICKNESS: f32 = 180.0;

/// 可见侧边/边缘面板的最大厚度（像素）。
pub const PANEL_MAX_THICKNESS: f32 = 480.0;

/// 单个停靠区可占用的视口宽/高最大比例。
///
/// 求解器绝不让停靠的列/行超出此比例，从而即使所有面板都打开，
/// 中央视口仍可交互。
pub const DOCK_MAX_FRACTION: f32 = 0.4;

/// 编辑器面板的标识。
///
/// 面板种类采用枚举而非字符串，因此求解结果确定，且在布局日志和测试中比较廉价。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PanelId(pub u16);

impl PanelId {
    /// 编辑器可分配的第一个面板 id；scenekit 默认不保留任何 id。
    pub const FIRST: Self = Self(0);
}

/// 面板的停靠位置。
///
/// `Floating` 自带像素位置；停靠的面板共享由 [`panel_placement`] 求解的某条边。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DockKind {
    Left,
    Right,
    Bottom,
    Top,
    /// 面板浮动在视口之上，拥有自己的像素矩形。
    Floating(Vec2),
}

impl DockKind {
    /// 对四个被空间求解器占用的边缘停靠区返回 `true`。
    pub fn is_docked(self) -> bool {
        !matches!(self, DockKind::Floating(_))
    }
}

/// 编辑器外壳中的一个面板。
#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PanelSpec {
    pub id: PanelId,
    pub title: String,
    pub dock: DockKind,
    pub min_size: f32,
    pub thickness: f32,
    pub visible: bool,
}

impl PanelSpec {
    /// 停靠在 `dock` 上的面板，其当前厚度被钳制到全局的最小/最大值区间内。
    pub fn docked(id: PanelId, title: String, dock: DockKind, thickness: f32) -> Self {
        Self {
            id,
            title,
            dock,
            min_size: PANEL_MIN_THICKNESS,
            thickness: thickness.clamp(PANEL_MIN_THICKNESS, PANEL_MAX_THICKNESS),
            visible: true,
        }
    }

    /// 固定在 `position` 的浮动面板，`size` 在两个轴向上都被钳到该区间内。
    pub fn floating(id: PanelId, title: String, position: Vec2, size: f32) -> Self {
        Self {
            id,
            title,
            dock: DockKind::Floating(position),
            min_size: PANEL_MIN_THICKNESS,
            thickness: size.clamp(PANEL_MIN_THICKNESS, PANEL_MAX_THICKNESS),
            visible: true,
        }
    }

    /// 给定计算出的厚度与视口尺寸，返回停靠面板的结果矩形。纯函数——调用方把
    /// 求解结果保存在自身帧状态中，因此命中判定用的数值与布局所用完全一致。
    pub fn panel_rect(&self, viewport: Vec2, thickness: f32) -> Rect {
        match self.dock {
            DockKind::Left => Rect::new(Vec2::ZERO, Vec2::new(thickness, viewport.y)),
            DockKind::Right => Rect::new(
                Vec2::new(viewport.x - thickness, 0.0),
                Vec2::new(thickness, viewport.y),
            ),
            DockKind::Top => Rect::new(Vec2::ZERO, Vec2::new(viewport.x, thickness)),
            DockKind::Bottom => Rect::new(
                Vec2::new(0.0, viewport.y - thickness),
                Vec2::new(viewport.x, thickness),
            ),
            DockKind::Floating(p) => Rect::new(p, Vec2::new(self.thickness, self.thickness)),
        }
    }
}

/// 由第一趟求解分配给四个边缘停靠区的几何。
///
/// 每个字段都是停靠在该边上的可见面板被钳制后的总厚度；`viewport_remaining`
/// 派生出可交互的中央窗口。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DockedLayout {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl DockedLayout {
    /// 未被停靠面板占用的中央视口矩形。
    pub fn viewport_remaining(&self, viewport: Vec2) -> Rect {
        let min = Vec2::new(self.left, self.top);
        let size = Vec2::new(
            (viewport.x - self.left - self.right).max(0.0),
            (viewport.y - self.top - self.bottom).max(0.0),
        );
        Rect::new(min, size)
    }

    /// 给定已求解的停靠厚度，返回某条停靠边的面板矩形。
    pub fn edge_rect(&self, viewport: Vec2, dock: DockKind) -> Option<Rect> {
        match dock {
            DockKind::Left if self.left > 0.0 => {
                Some(Rect::new(Vec2::ZERO, Vec2::new(self.left, viewport.y)))
            }
            DockKind::Right if self.right > 0.0 => Some(Rect::new(
                Vec2::new(viewport.x - self.right, 0.0),
                Vec2::new(self.right, viewport.y),
            )),
            DockKind::Top if self.top > 0.0 => {
                Some(Rect::new(Vec2::ZERO, Vec2::new(viewport.x, self.top)))
            }
            DockKind::Bottom if self.bottom > 0.0 => Some(Rect::new(
                Vec2::new(0.0, viewport.y - self.bottom),
                Vec2::new(viewport.x, self.bottom),
            )),
            _ => None,
        }
    }
}

/// 可见性/停靠变更的结果，使外壳能记录确定性的面板状态转换，而无需自行比对 spec。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelEvent {
    Opened,
    Closed,
    NoChange,
}

/// 有序的面板登记表，带有可直接用于求解的可见性状态。
///
/// 插入顺序即堆叠停靠区的标签顺序；求解器每帧遍历一次，因此面板数量由宿主
/// 应用而非 `Vec` 之外的任何内部动态分配来界定上限。
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PanelStack {
    panels: Vec<PanelSpec>,
}

impl PanelStack {
    /// 空堆栈。
    pub fn new() -> Self {
        Self {
            panels: alloc::vec::Vec::new(),
        }
    }

    /// 已注册的面板数量。
    pub fn len(&self) -> usize {
        self.panels.len()
    }

    /// 是否尚未注册任何面板。
    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }

    /// 插入（或替换）一个面板 spec；首次插入会在停靠标签顺序中占得一个槽位。
    pub fn upsert(&mut self, spec: PanelSpec) -> PanelEvent {
        for slot in self.panels.iter_mut() {
            if slot.id == spec.id {
                *slot = spec;
                return PanelEvent::NoChange;
            }
        }
        self.panels.push(spec);
        PanelEvent::Opened
    }

    /// 显示一个面板，若不存在则创建一个默认的停靠 spec。
    pub fn open(&mut self, id: PanelId, title: String, dock: DockKind) -> PanelEvent {
        if let Some(slot) = self.panels.iter_mut().find(|slot| slot.id == id) {
            if slot.visible {
                slot.dock = dock;
                return PanelEvent::NoChange;
            }
            slot.dock = dock;
            slot.visible = true;
            return PanelEvent::Opened;
        }
        self.panels
            .push(PanelSpec::docked(id, title, dock, PANEL_MIN_THICKNESS));
        PanelEvent::Opened
    }

    /// 隐藏一个面板。
    pub fn close(&mut self, id: PanelId) -> PanelEvent {
        match self.panels.iter_mut().find(|slot| slot.id == id) {
            Some(slot) if slot.visible => {
                slot.visible = false;
                PanelEvent::Closed
            }
            _ => PanelEvent::NoChange,
        }
    }

    /// 切换面板的可见性，返回其最终是否可见。
    pub fn toggle(&mut self, id: PanelId) -> bool {
        if let Some(slot) = self.panels.iter_mut().find(|slot| slot.id == id) {
            slot.visible = !slot.visible;
            return slot.visible;
        }
        false
    }

    /// 将面板改挂到另一个停靠区。
    pub fn set_dock(&mut self, id: PanelId, dock: DockKind) -> bool {
        self.panels
            .iter_mut()
            .find(|slot| slot.id == id)
            .map(|slot| slot.dock = dock)
            .is_some()
    }

    /// 调整面板厚度，钳制到全局区间。
    pub fn set_thickness(&mut self, id: PanelId, thickness: f32) -> bool {
        self.panels
            .iter_mut()
            .find(|slot| slot.id == id)
            .map(|slot| slot.thickness = thickness.clamp(PANEL_MIN_THICKNESS, PANEL_MAX_THICKNESS))
            .is_some()
    }

    /// 面板是否已注册且可见。
    pub fn is_visible(&self, id: PanelId) -> bool {
        self.panels.iter().any(|slot| slot.id == id && slot.visible)
    }

    /// 登记查找：返回匹配的 `PanelSpec`。
    pub fn spec(&self, id: PanelId) -> Option<&PanelSpec> {
        self.panels.iter().find(|slot| slot.id == id)
    }

    /// 按注册（标签）顺序返回可见面板。
    pub fn visible_in_order(&self) -> impl Iterator<Item = &PanelSpec> {
        self.panels.iter().filter(|slot| slot.visible)
    }
}

/// 从面板堆栈求解每条边的停靠厚度。
///
/// 确定性的首次适应分配器：可见的停靠面板按注册（标签）顺序遍历，只要剩余预算
/// 仍不小于 [`PANEL_MIN_THICKNESS`]，每个面板就认领 `min(configured thickness,
/// remaining budget)`，
/// 因此绝不会派发无用的细条，且每个停靠区的预算（相应视口轴的
/// `DOCK_MAX_FRACTION`，但至少容纳一个最小面板）也不会被超出。因此在轻量停靠
/// 负载下，每个可见面板都能拿到其配置的尺寸；当某个停靠区占满时，宿主会关闭
/// 或浮动面板。纯函数、无分配，且对相同的输入堆栈结果相同，使两个宿主每帧都
/// 就同一像素布局达成一致。
pub fn panel_placement(stack: &PanelStack, viewport: Vec2) -> DockedLayout {
    let mut solved = DockedLayout::default();

    // 每条边的停靠预算：相应轴的一个比例，但至少容纳一个最小面板，
    // 从而第一个面板总能停靠。
    let budget_x = (viewport.x * DOCK_MAX_FRACTION).max(PANEL_MIN_THICKNESS);
    let budget_y = (viewport.y * DOCK_MAX_FRACTION).max(PANEL_MIN_THICKNESS);

    for spec in stack.panels.iter().filter(|spec| spec.visible) {
        match spec.dock {
            DockKind::Left if budget_x - solved.left >= spec.min_size => {
                solved.left += spec.thickness.min(budget_x - solved.left);
            }
            DockKind::Right if budget_x - solved.right >= spec.min_size => {
                solved.right += spec.thickness.min(budget_x - solved.right);
            }
            DockKind::Top if budget_y - solved.top >= spec.min_size => {
                solved.top += spec.thickness.min(budget_y - solved.top);
            }
            DockKind::Bottom if budget_y - solved.bottom >= spec.min_size => {
                solved.bottom += spec.thickness.min(budget_y - solved.bottom);
            }
            _ => {}
        }
    }
    solved
}
