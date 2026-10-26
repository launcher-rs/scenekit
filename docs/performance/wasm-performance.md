# WASM 性能

## 目标

保持浏览器资产小，仅编译所需的功能，并在 WebGPU 不可用时提供干净的回退 UI。

## 先测量

使用专注的命令，一次比较一个更改。当只有一个二进制文件或示例需要重型功能时，避免全局启用它们。

## 命令或模式

```sh
rustup target add wasm32-unknown-unknown
cargo build --manifest-path examples/wasm_viewer/Cargo.toml --target wasm32-unknown-unknown --release
```

产物是 `examples/wasm_viewer/target/wasm32-unknown-unknown/release/scenekit_wasm_viewer.wasm`；比较改动前后它的大小。该示例只启用 `["std", "wasm"]`，这就是包体下限——每多开一个门面功能都会体现在这个 `.wasm` 上。

## 实际检查

- 保持仅 CPU crate 轻量级。
- 除非输入发生变化，否则避免每帧重建数据结构。
- 分析时分离加载、注册、更新和渲染成本。
