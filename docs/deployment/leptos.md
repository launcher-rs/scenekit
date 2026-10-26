# Leptos 部署

## 使用场景

用 CSR 做静态托管，并把站点 crate 与主工作区依赖图分离。仓库自身不带站点；`examples/wasm_viewer` 就是这个分离的现成例子——它有独立工作区，因此站点依赖不会进入库用户的解析图。

## 命令或配置

```toml
leptos = { version = "0.8", default-features = false, features = ["csr"] }
```

## 注意事项

- 保持资产小，避免将大模型打包到发布的 crate 中。
- 将渲染器初始化错误呈现给用户。
- 对你宣传的每个目标使用 CI 检查。
