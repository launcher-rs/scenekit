# `scenekit-ui`

## 角色

用于 UI 工具的、与渲染器无关的模型层（v1.10.0）：锚点、边距、安全区与密度缩放；通过空间分配器求解的停靠面板栈；带预算策略的滚动渲染统计窗口；带命中测试的工具控件（开关、滑块、按钮、文本缓冲、焦点链）；以及有界的逐帧叠加层合成，始终控制在固定的绘制预算之内。它自身不渲染任何东西——主机用自己拥有的任意表面（egui、HTML 画布、原生）来绘制求解出的矩形和文本命令。

## 依赖权重

仅依赖 `scenekit-math` 即可 `no_std`；所有类型都可选 `serde`。固定大小的历史窗口（120 个样本）与叠加层上限（256 个矩形 / 64 条文本）意味着没有隐藏的分配增长。

## 安装

```toml
[dependencies]
scenekit-ui = "0.2"
```

或者通过外观 crate：

```toml
[dependencies]
scenekit = { version = "0.2", features = ["ui"] }
```

## 关键公共 API

`Rect`、`Edges`、`Anchor`、`UiScale`、`safe_rect`、`PanelId`、`PanelSpec`、`PanelStack`、`PanelEvent`、`DockKind`、`DockedLayout`、`panel_placement`、`DOCK_MAX_FRACTION`、`PANEL_MIN_THICKNESS`、`PANEL_MAX_THICKNESS`、`FrameSample`、`BudgetPolicy`、`BudgetWarning`、`RendererStats`、`STATS_HISTORY_FRAMES`、`Button`、`Toggle`、`Slider`、`ColorSwatch`、`SmallTextBuffer`、`FocusChain`、`WidgetId`、`WidgetEvent`、`widget_hit`、`FOCUS_CHAIN_MAX`、`TEXT_BUFFER_CAP`、`SLIDER_DEFAULT_STEP`、`UiRect`、`UiText`、`OverlayFrame`、`compose_panel_overlay`、`MAX_OVERLAY_RECTS`、`MAX_OVERLAY_TEXTS`、`PANEL_BACKDROP_ALPHA`、`STATS_BACKDROP_ALPHA`、`UI_VERSION`

## 常见用法

```rust
use scenekit_ui::{
    BudgetPolicy, compose_panel_overlay, panel_placement, PanelId, PanelSpec,
    PanelStack, RendererStats, DockKind,
};

let mut panels = PanelStack::new();
panels.upsert(PanelSpec::docked(
    PanelId(0),
    "Scene Tree".into(),
    DockKind::Left,
    300.0,
));

let layout = panel_placement(&panels, (1280.0, 800.0).into());
let mut stats = RendererStats::new();
stats.record_frame(FrameSample::sanitized(16.7, 820, 460_000, 48 * 1024));
let frame = compose_panel_overlay((1280.0, 800.0).into(), &panels, Some(&stats));
for rect in frame.rects() { /* 主机用 rect.fill 在 rect.rect 上绘制 */ }
```

## 注意事项

- 停靠按标签顺序采用 first-fit，并带有硬性的 `PANEL_MIN_THICKNESS` 下限：面板绝不会悄无声息地缩小以致消失。
- `RendererStats`（在 `serde` 之下）按从旧到新的顺序序列化，因此主机可以重放出完全相同的窗口。
- `compose_panel_overlay` 是确定性的：相同的面板栈、统计数据和视口总是产生相同的绘制列表，这让叠加层测试成为精确匹配而不是近似匹配。
