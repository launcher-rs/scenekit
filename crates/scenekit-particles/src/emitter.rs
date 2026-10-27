//! 发射器配置：粒子出现在哪里，以及以怎样的初始状态出现。

use alloc::boxed::Box;
use alloc::vec::Vec;

use scenekit_core::Color;
use scenekit_math::Vec3;
use scenekit_math::float::{cos, sin, sqrt};

use crate::modules::ParticleModifier;
use crate::particle::Particle;
use crate::rng::DeterministicRng;

/// 生成体积的形状。
///
/// 形状只影响生成*位置*的选择；速度来自发射器方向加上可选的径向散布。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EmissionShape {
    /// 所有粒子都出现在发射器原点。
    Point,
    /// 粒子均匀出现在给定半径的球体内。
    Sphere {
        /// 球体半径（世界单位）。
        radius: f32,
    },
    /// 粒子均匀出现在轴对齐盒子内。
    Box {
        /// 半长（世界单位）。
        half_extents: Vec3,
    },
    /// 粒子出现在沿发射器方向张开的圆锥内。
    Cone {
        /// 发射器原点处的底面半径。
        radius: f32,
        /// 沿发射方向的高。
        height: f32,
    },
}

impl Default for EmissionShape {
    #[inline]
    fn default() -> Self {
        Self::Point
    }
}

/// 单个粒子效果的初始生成配置。
///
/// 不是 `Clone` —— 修改器栈携带装箱的 trait 对象；请从描述符重建，或将
/// 发射器作为 [`crate::ParticleSystem`] 的所有物保留。
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParticleEmitter {
    /// 发射器原点在系统空间中的位置。
    pub origin: Vec3,
    /// 生成体积。
    pub shape: EmissionShape,
    /// 首选发射方向（圆锥轴、速度偏置）。
    pub direction: Vec3,
    /// 初始生成颜色，线性 rgba。
    pub color: Color,
    /// 生成时的初始世界空间半长。
    pub size: f32,
    /// 生成时的初始旋转速度（弧度每秒）。
    pub spin: f32,
    /// 发射速率（粒子每秒）；`0` 表示仅产生爆发。
    pub rate: f32,
    /// 每个粒子采样的闭区间寿命范围（秒）。
    pub lifetime_range: (f32, f32),
    /// 沿发射方向的初始速度范围，每个粒子采样。
    pub speed_range: (f32, f32),
    /// 围绕方向施加的随机速度散布。
    pub spread: f32,
    /// 应用于每个生成粒子的修改器模块。
    #[cfg_attr(feature = "serde", serde(skip))]
    pub modifiers: Vec<Box<dyn ParticleModifier>>,
}

impl ParticleEmitter {
    /// 以合理的默认值创建一个点发射器。
    ///
    /// 发射速率为每秒 64 个粒子，寿命 0.5–1.5 秒，从原点向上生成。
    #[inline]
    pub fn new() -> Self {
        Self {
            origin: Vec3::ZERO,
            shape: EmissionShape::Point,
            direction: Vec3::UP,
            color: Color::WHITE,
            size: 0.1,
            spin: 0.0,
            rate: 64.0,
            lifetime_range: (0.5, 1.5),
            speed_range: (1.0, 2.0),
            spread: 0.0,
            modifiers: Vec::new(),
        }
    }

    /// 返回改变原点的发射器。
    #[inline]
    pub const fn at(mut self, origin: Vec3) -> Self {
        self.origin = origin;
        self
    }

    /// 返回改变生成形状的发射器。
    #[inline]
    pub const fn with_shape(mut self, shape: EmissionShape) -> Self {
        self.shape = shape;
        self
    }

    /// 返回改变方向的发射器。
    #[inline]
    pub const fn toward(mut self, direction: Vec3) -> Self {
        self.direction = direction;
        self
    }

    /// 返回改变初始颜色的发射器。
    #[inline]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// 返回改变初始尺寸的发射器。
    #[inline]
    pub const fn with_size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// 返回改变旋转速度的发射器。
    #[inline]
    pub const fn with_spin(mut self, spin: f32) -> Self {
        self.spin = spin;
        self
    }

    /// 返回改变发射速率的发射器。
    #[inline]
    pub const fn with_rate(mut self, rate: f32) -> Self {
        self.rate = rate;
        self
    }

    /// 返回改变寿命范围的发射器。
    #[inline]
    pub const fn with_lifetime(mut self, min: f32, max: f32) -> Self {
        self.lifetime_range = (min, max);
        self
    }

    /// 返回改变速度范围的发射器。
    #[inline]
    pub const fn with_speed(mut self, min: f32, max: f32) -> Self {
        self.speed_range = (min, max);
        self
    }

    /// 返回改变速度散布（弧度）的发射器。
    #[inline]
    pub const fn with_spread(mut self, spread: f32) -> Self {
        self.spread = spread;
        self
    }

    /// 附加一个修改器模块。
    #[inline]
    pub fn with_modifier(mut self, modifier: impl ParticleModifier + 'static) -> Self {
        self.modifiers.push(Box::new(modifier));
        self
    }

    /// 供配置格式化器使用的未用寿命范围借用。
    #[inline]
    pub fn lifetime_range(&self) -> (f32, f32) {
        self.lifetime_range
    }

    /// 按照发射形状采样一个生成位置。
    pub fn sample_position(&self, rng: &mut DeterministicRng) -> Vec3 {
        let offset = match self.shape {
            EmissionShape::Point => Vec3::ZERO,
            EmissionShape::Sphere { radius } => rng.inside_unit_sphere() * radius.max(0.0),
            EmissionShape::Box { half_extents } => {
                rng.inside_unit_sphere().mul_elements(half_extents)
            }
            EmissionShape::Cone { radius, height } => {
                // Area-proportional radial sampling on a disc that widens
                // along the direction; height is biased by squared radius
                // to keep density uniform.
                let t = sqrt(rng.next_f32());
                let angle = core::f32::consts::TAU * rng.next_f32();
                Vec3::new(
                    radius * t * cos(angle),
                    height * (1.0 - t * t),
                    radius * t * sin(angle),
                )
            }
        };
        self.origin + offset
    }

    /// 根据发射器状态构建一个粒子。
    #[must_use]
    pub fn spawn(&self, rng: &mut DeterministicRng) -> Particle {
        let position = self.sample_position(rng);
        let speed = rng.range(self.speed_range.0, self.speed_range.1);
        let direction = if self.spread > 0.0 {
            let unit = rng.unit_vector();
            let axis = self.direction.normalize();
            let blended = axis + unit * self.spread;
            blended.normalize()
        } else {
            self.direction.normalize()
        };
        let lifetime_min = self.lifetime_range.0.min(self.lifetime_range.1);
        let lifetime_max = self.lifetime_range.1.max(self.lifetime_range.0);
        let mut particle = Particle {
            position,
            velocity: direction * speed,
            color: self.color.to_array(),
            base_color: self.color.to_array(),
            size: self.size,
            base_size: self.size,
            rotation: 0.0,
            age: 0.0,
            lifetime: rng.range(lifetime_min, lifetime_max).max(0.0),
        };
        for modifier in &self.modifiers {
            modifier.on_spawn(&mut particle, rng);
        }
        // 基值在 on_spawn 之后快照，因此出生抖动会被寿命曲线当作参照。
        particle.base_color = particle.color;
        particle.base_size = particle.size;
        particle
    }
}

impl Default for ParticleEmitter {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for ParticleEmitter {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ParticleEmitter")
            .field("origin", &self.origin)
            .field("shape", &self.shape)
            .field("direction", &self.direction)
            .field("color", &self.color)
            .field("size", &self.size)
            .field("rate", &self.rate)
            .field("modifiers", &self.modifiers.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::{ColorCurve, ScalarCurve};
    use crate::modules::{ColorOverLifetime, Drag, Gravity, SizeOverLifetime};

    #[test]
    fn point_emitter_spawns_at_origin() {
        let mut rng = DeterministicRng::new(3);
        let emitter = ParticleEmitter::new();
        for _ in 0..32 {
            let particle = emitter.spawn(&mut rng);
            assert_eq!(particle.position, Vec3::ZERO);
            assert!(particle.velocity.y.is_finite());
            assert!(particle.lifetime >= 0.5 && particle.lifetime <= 1.5);
        }
    }

    #[test]
    fn sphere_shape_respects_radius() {
        let mut rng = DeterministicRng::new(11);
        let emitter = ParticleEmitter::new().with_shape(EmissionShape::Sphere { radius: 2.0 });
        for _ in 0..128 {
            let particle = emitter.spawn(&mut rng);
            let offset = particle.position.distance(Vec3::ZERO);
            assert!(offset <= 2.0 + 1e-4);
        }
    }

    #[test]
    fn box_shape_respects_half_extents() {
        let mut rng = DeterministicRng::new(5);
        let emitter = ParticleEmitter::new().with_shape(EmissionShape::Box {
            half_extents: Vec3::new(1.0, 5.0, 1.0),
        });
        for _ in 0..64 {
            let particle = emitter.spawn(&mut rng);
            assert!(particle.position.x.abs() <= 1.0 + 1e-4);
            assert!(particle.position.y.abs() <= 5.0 + 1e-4);
        }
    }

    #[test]
    fn modifiers_chain_in_builder_order() {
        let emitter = ParticleEmitter::new()
            .with_modifier(Gravity::new(Vec3::new(0.0, -9.0, 0.0)))
            .with_modifier(Drag::new(2.0))
            .with_modifier(ColorOverLifetime::new(ColorCurve::default()))
            .with_modifier(SizeOverLifetime::new(ScalarCurve::default()));
        assert_eq!(emitter.modifiers.len(), 4);
    }

    #[test]
    fn spawned_particles_inherit_base_color_and_size() {
        let mut rng = DeterministicRng::new(2);
        let emitter = ParticleEmitter::new()
            .with_color(Color::from_rgba(0.1, 0.2, 0.3, 0.4))
            .with_size(0.5);
        let particle = emitter.spawn(&mut rng);
        assert_eq!(particle.color, [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(particle.size, 0.5);
    }
}
