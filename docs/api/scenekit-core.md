# `scenekit-core`

## 角色

跨 crate 共享的 ID、颜色、错误和 trait。

## 依赖权重

轻量 `no_std`。

## 安装

```toml
[dependencies]
scenekit-core = "0.2"
```

## 关键公共 API

NodeId、MeshId、MaterialId、TextureId、LightId、CameraId、XrSessionId、XrAnchorId、AudioSourceId、AudioListenerId、PhysicsWorldId、PhysicsBodyId、ColliderId、Color、ScenixError、ValidationError

## 常见用法

```rust
use scenekit_core::{Color, MeshId};
let mesh = MeshId::new(1);
let color = Color::rgb(1.0, 0.8, 0.2);
# let _ = (mesh, color);
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

## 新增内容

v1.7.0 在其他资源 id 旁边新增了 `ParticleSystemId` newtype。

v1.8.0 在其他资源 id 旁边新增了 `TerrainId`、`SkyId` 和 `WaterId` newtype。

v1.9.0 新增运行时桥接 newtype——`XrSessionId`、`XrAnchorId`、`AudioSourceId`、`AudioListenerId`、`PhysicsWorldId`、`PhysicsBodyId` 和 `ColliderId`——使会话、锚点、音频和模拟载荷通过同样的不透明 id 规则索引场景节点和辅助载荷（物理 body 的 id 从 1 开始；`.0` 保持私有，通过 `.get()` 读取）。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
