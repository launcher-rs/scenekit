# 部署到 GitHub Pages

## 目标

把浏览器查看器构建为静态产物，并放到仓库的 Pages 前缀（`/scenekit/`）下。

## 相关功能标志

`wasm` 给出浏览器画布包装器、DPR 感知的输入映射与 WebGPU/WebGL 后端选择；`renderer` 是其下的 `wgpu` 路径，`post` 与 `environment`/`particles` 按你实际用到的管线追加。

## 步骤

1. 添加所需的 Cargo 功能。
2. 在调用者拥有的存储中保存 CPU 场景数据。
3. 变换或层次结构编辑后调用 `update_world_transforms()`。
4. 仅在启用这些系统时向可选系统注册资源。
5. 在你的 `index.html` 里准备画布元素，把 `examples/wasm_viewer` 导出的 `start(canvas)` 挂到加载完成回调上。

## 示例

```sh
rustup target add wasm32-unknown-unknown
cargo build --manifest-path examples/wasm_viewer/Cargo.toml --target wasm32-unknown-unknown --release
```

## 验证

- `cargo check -p scenekit-wasm --target wasm32-unknown-unknown --all-features` 通过，且上面这条示例构建也通过。
- 页面加载后确认 `BrowserRenderer::backend_label()` 报出预期后端；Pages 前缀配错通常先表现为 wasm 取不到，而不是渲染出错。

## 相关文档

- [快速开始](../quick-start.md)
- [功能标志](../concepts/feature-flags.md)
- [WASM 和浏览器](../concepts/wasm-and-browser.md)
