# GitHub Pages 部署

## 使用场景

把浏览器查看器发布成静态页面，公共 URL 前缀取仓库名（本仓库为 `/scenekit/`）。

## 命令或配置

```sh
rustup target add wasm32-unknown-unknown
cargo build --manifest-path examples/wasm_viewer/Cargo.toml --target wasm32-unknown-unknown --release
```

`examples/wasm_viewer` 是独立工作区，只导出一个 `wasm_bindgen` 入口 `start(canvas)`。托管它需要你自己的 `index.html` 与产物目录——仓库不附带站点，也没有 Pages 工作流。

## 注意事项

- 保持资产小，避免将大模型打包到发布的 crate 中。
- 将渲染器初始化错误呈现给用户。
- 对你宣传的每个目标使用 CI 检查。
- 用 Trunk 构建你自己的页面时，`--public-url` 必须与 Pages 的路径前缀一致，否则 wasm 与资源会 404。
- WebGPU 需要安全上下文；HTTPS 之外只有 `localhost` 能拿到 WebGPU 设备，否则 `BrowserRenderer` 会落到 WebGL2。
