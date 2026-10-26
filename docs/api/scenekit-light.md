# `scenekit-light`

## 角色

CPU 灯光描述、阴影设置和光照探针。

## 依赖权重

轻量 `no_std`；外观的默认功能。

## 安装

```toml
[dependencies]
scenekit-light = "0.2"
```

## 关键公共 API

AmbientLight、DirectionalLight、PointLight、SpotLight、HemisphereLight、LightProbe、ShadowSettings

## 常见用法

```rust
use scenekit_light::AmbientLight;
let light = AmbientLight::default();
# let _ = light;
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

## 新增内容

v1.8.0 新增 `sun.rs`，含 `SunLight::from_direction`/`from_elevation`（低仰角的暖色渐变）、`sun_direction(elevation, azimuth)` 辅助函数，以及用于太阳上色的 `sun_color_from_elevation`；驱动位置参见 [scenekit-sky](scenekit-sky.md)。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
