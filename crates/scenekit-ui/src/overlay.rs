use alloc::string::String;
use alloc::vec::Vec;

use scenekit_math::Vec2;

use crate::layout::{Rect, UiScale};
use crate::panel::{DockKind, PanelStack, panel_placement};
use crate::stats::RendererStats;

/// 单个 [`OverlayFrame`] 可保留的矩形上限。
pub const MAX_OVERLAY_RECTS: usize = 256;

/// 单个 [`OverlayFrame`] 可保留的文本命令上限。
pub const MAX_OVERLAY_TEXTS: usize = 64;

/// 面板背景的通用淡化，以 alpha 字节承载，由宿主转换进各自的混合管线，
/// 使 CPU 与 GPU 路径逐字节一致。
pub const PANEL_BACKDROP_ALPHA: u8 = 200;

/// 统计横幅背景的强调 alpha 值。
pub const STATS_BACKDROP_ALPHA: u8 = 120;

/// 一条填充矩形命令。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UiRect {
    pub rect: Rect,
    /// sRGB8 + alpha 填充颜色。
    pub fill: [u8; 4],
}

/// 一条定位文本命令。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UiText {
    /// 字形块的左下角锚点。
    pub at: Vec2,
    pub text: String,
    /// sRGB8 + alpha 字形颜色。
    pub color: [u8; 4],
    /// 请求的文本大小（像素）。
    pub size_px: f32,
}

/// 每帧的叠加层绘制列表。
///
/// 容量有界：超过上限的压入会被丢弃而非增大分配，
/// 从而保证再病态的宿主也不会把一帧的叠加层撑到超过固定且可预测的开销。
/// 除非宿主事先用 [`UiScale`] 缩放，否则所有坐标都是物理像素。
#[derive(Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct OverlayFrame {
    rects: Vec<UiRect>,
    texts: Vec<UiText>,
}

impl OverlayFrame {
    /// 空帧。
    pub fn new() -> Self {
        Self::default()
    }

    /// 压入一个填充矩形；超过上限时该帧会丢弃它。
    pub fn push_rect(&mut self, rect: Rect, fill: [u8; 4]) -> bool {
        if self.rects.len() >= MAX_OVERLAY_RECTS {
            return false;
        }
        self.rects.push(UiRect { rect, fill });
        true
    }

    /// 压入一段定位文本；超过上限时该帧会丢弃它。
    pub fn push_text(&mut self, at: Vec2, text: String, color: [u8; 4], size_px: f32) -> bool {
        if self.texts.len() >= MAX_OVERLAY_TEXTS {
            return false;
        }
        self.texts.push(UiText {
            at,
            text,
            color,
            size_px,
        });
        true
    }

    /// 依据已求解的厚度，压入一个可见面板的背景。
    pub fn push_panel_backdrop(&mut self, panel: Rect) -> bool {
        self.push_rect(panel, [24, 24, 28, PANEL_BACKDROP_ALPHA])
    }

    /// 按记录顺序返回当前的矩形命令。
    pub fn rects(&self) -> &[UiRect] {
        &self.rects
    }

    /// 按记录顺序返回当前的文本命令。
    pub fn texts(&self) -> &[UiText] {
        &self.texts
    }

    /// 消费该帧，得到供一次渲染器绘制使用的过滤后列表。
    pub fn into_parts(self) -> (Vec<UiRect>, Vec<UiText>) {
        (self.rects, self.texts)
    }
}

/// 为一帧合成标准编辑器叠加层。
///
/// 确定性的操作顺序：先可见停靠面板的背景（按 [`PanelStack`] 的注册顺序），
/// 再各停靠条带的轮廓，最后当提供了 `stats` 时输出统计横幅文本。
/// 这就是 egui、winit 或 HTML 宿主所重放的命令列表；纯函数求解让桌面、移动
/// 和 Web 的像素保持同步。
pub fn compose_panel_overlay(
    viewport: Vec2,
    stack: &PanelStack,
    stats: Option<&RendererStats>,
) -> OverlayFrame {
    let mut frame = OverlayFrame::new();
    let layout = panel_placement(stack, viewport);

    for dock in [
        DockKind::Left,
        DockKind::Right,
        DockKind::Top,
        DockKind::Bottom,
    ] {
        if let Some(rect) = layout.edge_rect(viewport, dock) {
            frame.push_panel_backdrop(rect);
        }
    }

    if let Some(stats) = stats {
        let banner_lines = [stats.summary_line(), stats.summary_counts()];
        let scale = UiScale::ONE;
        let line_h = scale.px(14.0);
        let banner_align = Vec2::new(8.0, viewport.y - line_h * 2.0 - 8.0);
        let banner_rect = Rect::new(banner_align, Vec2::new(scale.px(268.0), line_h * 2.0 + 4.0));
        frame.push_rect(banner_rect, [16, 16, 20, STATS_BACKDROP_ALPHA]);
        for (row, text) in banner_lines.into_iter().enumerate() {
            frame.push_text(
                Vec2::new(
                    banner_align.x + 4.0,
                    banner_align.y + line_h * (row as f32 + 0.75),
                ),
                text,
                [232, 232, 240, 255],
                12.0,
            );
        }
    }

    frame
}
