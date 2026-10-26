# `scenekit-material`

## 角色

不依赖 GPU 的材质描述和管线键。

## 依赖权重

轻量 `no_std`；外观的默认功能。

## 安装

```toml
[dependencies]
scenekit-material = "0.2"
```

## 关键公共 API

PbrMaterial、PhysicalMaterial、UnlitMaterial、LambertMaterial、ToonMaterial、WireframeMaterial、NormalMaterial、PipelineKey

## 常见用法

```rust
use scenekit_material::PbrMaterial;
let material = PbrMaterial::new();
# let _ = material;
```

## 注意事项

当你需要自己的公共 API 中的边界时直接使用此 crate。构建应用程序时使用 `scenekit` 外观，当你想要一个稳定的导入表面时。

## 新增内容

v1.7.0 新增 `ParticleMaterial`（色调、精灵、翻页动画、柔边、`ParticleBlend`）、`FEATURE_SOFT_PARTICLES`/`FEATURE_FLIPBOOK` 位，以及 `ShaderKind::Particles`。

v1.8.0 新增环境描述符：`TerrainMaterial`（四层 splat，可选 splat/细节贴图）、`SkyMaterial`（三色渐变、太阳耀斑、淡出色带、大气标志）、`WaterMaterial`（深水/浅水色调、泡沫阈值、反射/折射贴图）、`ShaderKind::{Terrain, Sky, Water}` 变体，以及 `FEATURE_SPLAT_MAP`/`FEATURE_ATMOSPHERE`/`FEATURE_FRESNEL`/`FEATURE_FOAM`/`FEATURE_REFRACTION` 位（第 22-26 位）。

## 相关文档

- [功能标志](../concepts/feature-flags.md)
- [Crate 依赖关系图](../reference/crate-dependency-map.md)
