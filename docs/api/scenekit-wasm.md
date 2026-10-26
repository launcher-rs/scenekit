# `scenekit-wasm`

## 角色

可选的浏览器画布封装、感知 DPR 的 DOM 输入映射、触摸、指针锁定与游戏手柄转发、生成的场景设置、WebGPU/WebGL 后端选择、变换模式、场景选择、检查器 JSON 和演示 getter。

## 依赖权重

面向浏览器的可选路径；在外观上启用 `wasm`。这会引入浏览器绑定、用于 WebGPU 的 `scenekit-renderer`，以及为无法使用 WebGPU 的浏览器提供的首选 WebGL2 回退渲染器。

## 安装

```toml
[dependencies]
scenekit-wasm = "0.2"
```

## 关键公共 API

`BrowserRenderer`、`BrowserBackendPreference`、`BrowserBackendKind`、`WebRenderer`、`WebGlRenderer`、`WebGlCapabilityLevel`、`CanvasMetrics`、`set_panic_hook`、`key_code_from_dom`、`pointer_button_from_dom`、`touch_phase_from_dom`、标准游戏手柄映射、`canvas_metrics`、触摸与指针锁定方法、`set_transform_mode`、`inspector_snapshot_json`，以及 `xr` 功能后面的 v1.9.0 XR 回退：`webxr_fallback_plan`、`WebXrFallbackPlan`、`emulated_headset_rig` 和 `emulated_controller_pose`。

## 后端选择

对于需要跨浏览器工作的应用和演示，请使用 `BrowserRenderer`：

```rust
use scenekit_wasm::BrowserRenderer;
use wasm_bindgen::JsCast;

# async fn run() -> Result<(), wasm_bindgen::JsValue> {
let canvas = web_sys::window()
    .unwrap()
    .document()
    .unwrap()
    .get_element_by_id("canvas")
    .unwrap()
    .dyn_into::<web_sys::HtmlCanvasElement>()?;

let mut renderer = BrowserRenderer::new(canvas).await?;
renderer.tick(0.0)?;
let active_backend = renderer.backend_label();
# let _ = active_backend;
# Ok(())
# }
```

仅当你特别需要 WebGPU 时才使用 `WebRenderer`。使用 `WebGlRenderer` 在浏览器测试或产品演示中强制走 WebGL 路径；它会优先请求 WebGL2，并在 WebGL2 生效时报告 `parity=full-fallback`。

## 常见用法

```sh
cargo check -p scenekit-wasm --target wasm32-unknown-unknown --all-features
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

## 新增内容

v1.7.0 新增 `particle_fallback_plan(WebGlCapabilityLevel)`——按浏览器能力级别记录的粒子策略。

v1.8.0 新增 `environment_fallback_plan(WebGlCapabilityLevel)`——按浏览器能力级别记录的环境策略（WebGPU 上的 `Full` WGSL 对齐、WebGL 2 上的 `StaticUniforms`、WebGL 1 上的 `VertexColorTint`）。

v1.9.0 新增 `xr` 功能，含 `webxr_fallback_plan(granted)` → `WebXrFallbackPlan::{RuntimeGranted, EmulatedDesktop}`（带人类可读标签的常量配置 `immersive`/`emulated_controller`）、`emulated_headset_rig`（位于 (0, 1.6, 2.4) 的站立桌面头显，64 mm 瞳距，`XrEyeProjection` 立体）和 `emulated_controller_pose`（沿头部轴向先 0.7 m、下 0.35 m）——当 `navigator.xr` 缺失时演示不会走进死胡同。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [交互和编辑器原语](../concepts/interaction-and-editor.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
