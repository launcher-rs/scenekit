#![cfg_attr(not(feature = "std"), no_std)]

//! 面向 scenekit 的、与渲染器无关的 UI 工具集。
//!
//! 本 crate 是面向编辑器与面向调试界面的 CPU 侧权威来源：锚点/边距布局计算、
//! 停靠式面板堆栈、带预算策略的滑动渲染统计，以及供编辑器面板构建所用的可复用
//! 工具控件。它本身不做任何绘制——宿主（winit 桌面端、egui 叠加层、
//! Web 上的 HTML/CSS、WASM 查看器）消费其发出的矩形与文本命令，
//! 因此每个运行时都从同一个确定性的布局求解中得到同样的数值。
//!
//! 布局决策是基于 `scenekit-math` 几何的纯函数，环形缓冲区容量固定，
//! 控件状态机只为文本缓冲区和叠加层命令分配内存，
//! 从而使本 crate 可用于嵌入式与浏览器目标。
//!
//! - `layout`：锚点、边距、安全区与密度缩放。
//! - `panel`：停靠的左/右/上/下/浮动面板及空间求解器。
//! - `stats`：带预算警告的帧/绘制调用/三角形滑动窗口。
//! - `widget`：开关、滑块、按钮、文本缓冲区与焦点链。
//! - `overlay`：有界的每帧绘制命令组合。

extern crate alloc;

mod layout;
mod overlay;
mod panel;
mod stats;
mod widget;

/// 供 UI 工具与 wasm 检查器叠加层报告的 crate 版本。
pub const UI_VERSION: &str = "1.10.0";

pub use layout::{Anchor, Edges, Rect, UiScale, safe_rect};
pub use overlay::{
    MAX_OVERLAY_RECTS, MAX_OVERLAY_TEXTS, OverlayFrame, PANEL_BACKDROP_ALPHA, STATS_BACKDROP_ALPHA,
    UiRect, UiText, compose_panel_overlay,
};
pub use panel::{
    DOCK_MAX_FRACTION, DockKind, DockedLayout, PANEL_MAX_THICKNESS, PANEL_MIN_THICKNESS,
    PanelEvent, PanelId, PanelSpec, PanelStack, panel_placement,
};
pub use stats::{BudgetPolicy, BudgetWarning, FrameSample, RendererStats, STATS_HISTORY_FRAMES};
pub use widget::{
    Button, ColorSwatch, FOCUS_CHAIN_MAX, FocusChain, SLIDER_DEFAULT_STEP, Slider, SmallTextBuffer,
    TEXT_BUFFER_CAP, Toggle, WidgetEvent, WidgetId, widget_hit,
};
