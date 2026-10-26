# `scenekit-input`

## 角色

平台中立的键盘、指针、触摸、手势、游戏手柄、指针锁定、XR 控制器词汇和视口状态。

## 依赖权重

轻量 `no_std`；适合与相机控制器、WASM 输入映射和 XR 桥接搭配使用。

## 安装

```toml
[dependencies]
scenekit-input = "0.2"
```

## 关键公共 API

`InputState`、`KeyboardState`、`PointerState`、`TouchState`、`GestureState`、`GamepadStates`、`PointerLockState`、`ViewportMetrics`、`KeyCode`、`PointerButton`，以及 v1.9.0 的 XR 词汇：`XrHand`、`XrControllerInput`、`XrTrackingStatus`、`XR_PRESS_THRESHOLD`。

## 常见用法

```rust
use scenekit_input::{InputState, PointerButton};
use scenekit_math::Vec2;

let mut input = InputState::default();
input.on_pointer_down(PointerButton::Left);
input.on_pointer_move(Vec2::new(20.0, 8.0));
assert!(input.was_pointer_pressed(PointerButton::Left));
input.end_frame();
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

v1.9.0 新增每个面向 XR 的 crate 共用的 XR 词汇：`XrHand`（左/右）、带 `XR_PRESS_THRESHOLD` 按压阈值的触发/挤压/按钮状态 `XrControllerInput`，以及姿态质量 `XrTrackingStatus`（`Untracked`/`Approximate`/`Tracked`）。`scenekit-xr` 和外观复用这些类型而非各自定义，使控制器状态在输入与 XR crate 之间保持可比。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [交互和编辑器原语](../concepts/interaction-and-editor.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
