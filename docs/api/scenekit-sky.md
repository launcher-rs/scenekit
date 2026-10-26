# `scenekit-sky`

## 角色

程序化天空剖面、太阳位置、确定性的环境烘焙，以及带接地的天空盒（v1.8.0）。

## 依赖权重

基于 `scenekit-core`、`scenekit-light` 和 `scenekit-math` 的轻量 `no_std`。

## 安装

```toml
[dependencies]
scenekit-sky = "0.2"
```

## 关键公共 API

`SkyModel`、`SunPosition`、`GroundedSkybox`、`SkyAmbient`、`bake_equirectangular`、`bake_light_probe`、`bake_ambient`

## 常见用法

```rust
use scenekit_sky::{SkyModel, SunPosition, bake_equirectangular};
use scenekit_math::Vec3;
let model = SkyModel::clear_day();
let sun = SunPosition::degrees(35.0, 40.0);
let zenith = model.rgb_at(Vec3::Y, sun.direction());
# let _ = zenith;
```

## 注意事项

v1.8.0 添加此 crate。天空颜色是方向的纯函数，因此同一次采样总能完全一致地重放；`bake_equirectangular` 保留了渲染器与 `scenekit-texture` 的 `EquirectSampler` 共用的“第 0 行 = 天顶”约定。`SunPosition::sun_light` 会为低高度角构造一个暖色的 `SunLight`；驱动 WGSL 穹顶的材质状态位于 `scenekit-material` 的 `SkyMaterial` 中。

## 相关文档

- [`scenekit-light` crate 参考](scenekit-light.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
