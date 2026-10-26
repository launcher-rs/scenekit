# 常见问题

## scenekit 是游戏引擎吗？

不是。scenekit 是一个模块化的场景、渲染、加载、动画桥接和浏览器集成工作区。它不提供 ECS、物理、音频或游戏循环所有权。

## 我需要渲染器吗？

不需要。CPU 创作、几何体生成、光线投射、辅助工具、材质、灯光、纹理和相机在没有 GPU 渲染的情况下很有用。

## 加载器将纹理上传到 GPU 吗？

不。加载器输出保持为 CPU 数据。显式向 `Renderer` 注册资产。

## Animato 默认包含吗？

不。当你需要桥接或剪辑运行时时启用 `animato`。scenekit v0.2.0 目标为 Animato 1.7.3。

## 浏览器示例可以部署到静态托管吗？

可以。仓库不附带站点，但 `examples/wasm_viewer` 会为 `wasm32-unknown-unknown` 编出 cdylib；配上你自己的 `index.html` 就能托管到 GitHub Pages 或其他静态主机。参见 [GitHub Pages 部署](../deployment/github-pages.md)。
