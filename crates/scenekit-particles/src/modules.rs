//! 修改器模块：可复用的每粒子效果。
//!
//! 一个模块是无状态、可共享的效果 —— 重力、阻力、尺寸渐变 ——
//! 它挂接模拟的两个点：`on_spawn`（调整刚采样的生成状态）和
//! `update`（每步积分）。模块通过 trait 对象共享，因此一个系统可以
//! 依次运行多个。

use scenekit_math::Vec3;

use crate::curve::{ColorCurve, ScalarCurve};
use crate::particle::Particle;
use crate::rng::DeterministicRng;

/// 每粒子效果模块的共享 trait。
///
/// 实现必须开销很低（`Send + Sync`，无内部状态），以便单个模块每步
/// 驱动数千个粒子。
pub trait ParticleModifier: Send + Sync {
    /// 挂接刚生成的粒子。
    #[inline]
    fn on_spawn(&self, _particle: &mut Particle, _rng: &mut DeterministicRng) {}

    /// 将某个粒子按 `dt` 秒积分一步。
    ///
    /// `t` 是粒子的归一化寿命进度，位于 `[0, 1]`
    /// （没有寿命的粒子取 `0.0`）。
    #[inline]
    fn update(&self, _particle: &mut Particle, _dt: f32, _t: f32) {}
}

/// 恒定的世界空间加速度，通常是重力。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Gravity {
    /// 加速度（世界单位每二次方秒）。
    pub acceleration: Vec3,
}

impl Gravity {
    /// 创建一个重力模块。
    #[inline]
    pub const fn new(acceleration: Vec3) -> Self {
        Self { acceleration }
    }
}

impl ParticleModifier for Gravity {
    #[inline]
    fn update(&self, particle: &mut Particle, dt: f32, _t: f32) {
        particle.velocity += self.acceleration * dt;
    }
}

/// 经验性的速度衰减（每步 `velocity *= (1 - k * dt)`）。
///
/// 半隐式且开销低；适用于每步较小的 `k * dt`。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Drag {
    /// 阻尼系数；值越大速度衰减越快。
    pub coefficient: f32,
}

impl Drag {
    /// 创建一个阻力模块。
    #[inline]
    pub const fn new(coefficient: f32) -> Self {
        Self { coefficient }
    }
}

impl ParticleModifier for Drag {
    #[inline]
    fn update(&self, particle: &mut Particle, dt: f32, _t: f32) {
        let factor = (1.0 - self.coefficient * dt).max(0.0);
        particle.velocity *= factor;
    }
}

/// 在粒子 lifetime 内把出生颜色（[`Particle::base_color`]）乘以一条 rgba 渐变。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorOverLifetime {
    /// rgba 乘数渐变；每步对出生颜色逐分量求值，因此不随帧数复合。
    pub curve: ColorCurve,
}

impl ColorOverLifetime {
    /// 创建一个 lifetime 颜色模块。
    #[inline]
    pub const fn new(curve: ColorCurve) -> Self {
        Self { curve }
    }

    /// 创建一个在 rgb 和 alpha 上都淡出某颜色的模块。
    #[inline]
    pub fn fade_to(to: [f32; 4]) -> Self {
        Self::new(ColorCurve::from_to([1.0, 1.0, 1.0, 1.0], to))
    }
}

impl ParticleModifier for ColorOverLifetime {
    #[inline]
    fn update(&self, particle: &mut Particle, _dt: f32, t: f32) {
        // 从出生基值重新求值，而不是在当前颜色上继续相乘：逐步复合会让
        // 淡出在几帧内塌到 0，也与 particles_compute.wgsl 的
        // `mix(color_from, color_to, life)` 对不上。
        let multipliers = self.curve.eval(t);
        for (channel, multiplier) in multipliers.iter().enumerate() {
            particle.color[channel] = particle.base_color[channel] * multiplier;
        }
    }
}

/// 在粒子 lifetime 内把出生尺寸（[`Particle::base_size`]）乘以一条渐变。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SizeOverLifetime {
    /// 在寿命比例处求值的尺寸乘数渐变；每步对出生尺寸求值，不随帧数复合。
    pub curve: ScalarCurve,
}

impl SizeOverLifetime {
    /// 创建一个 lifetime 尺寸模块。
    #[inline]
    pub const fn new(curve: ScalarCurve) -> Self {
        Self { curve }
    }

    /// 创建一个出生时求值为 `from`、消亡时为 `to` 的模块。
    #[inline]
    pub fn from_to(from: f32, to: f32) -> Self {
        Self::new(ScalarCurve::new(alloc::vec![(0.0, from), (1.0, to)]))
    }
}

impl ParticleModifier for SizeOverLifetime {
    #[inline]
    fn update(&self, particle: &mut Particle, _dt: f32, t: f32) {
        // 同 ColorOverLifetime：对出生尺寸求值，避免逐帧复合塌缩。
        particle.size = particle.base_size * self.curve.eval(t);
    }
}

/// 添加与寿命渐变成正比的、绕视轴的旋转。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpinOverLife {
    /// 弧度每秒的乘数渐变。
    pub curve: ScalarCurve,
}

impl SpinOverLife {
    /// 创建一个旋转模块。
    #[inline]
    pub const fn new(curve: ScalarCurve) -> Self {
        Self { curve }
    }

    /// 创建一个以恒定速度旋转的模块。
    #[inline]
    pub fn constant_rate(radians_per_second: f32) -> Self {
        Self::new(ScalarCurve::constant(radians_per_second))
    }
}

impl ParticleModifier for SpinOverLife {
    #[inline]
    fn update(&self, particle: &mut Particle, dt: f32, t: f32) {
        particle.rotation += self.curve.eval(t) * dt;
    }
}

/// 让受限粒子在轴对齐体积上反射。
///
/// 适用于封闭效果 —— 气流、盒中火花 —— 粒子会反弹而非逃逸。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ConfineBox {
    /// 轴对齐体积的半长。
    pub half_extents: Vec3,
    /// 反弹后保留的速度比例（`0..=1`）。
    pub restitution: f32,
}

impl ConfineBox {
    /// 创建一个带弹性反弹的约束模块。
    #[inline]
    pub const fn elastic(half_extents: Vec3) -> Self {
        Self {
            half_extents,
            restitution: 0.9,
        }
    }
}

impl ParticleModifier for ConfineBox {
    fn update(&self, particle: &mut Particle, _dt: f32, _t: f32) {
        let restitution = self.restitution.clamp(0.0, 1.0);
        for axis in 0..3 {
            let half = self.half_extents.to_array()[axis].abs();
            if half <= 0.0 {
                continue;
            }
            let position = particle.position.to_array()[axis];
            let velocity = particle.velocity.to_array()[axis];
            if position > half && velocity > 0.0 {
                particle.velocity = negate_axis(particle.velocity, axis, -velocity * restitution);
                particle.position = clip_axis(particle.position, axis, half - position + half);
            } else if position < -half && velocity < 0.0 {
                particle.velocity = negate_axis(particle.velocity, axis, -velocity * restitution);
                particle.position = clip_axis(particle.position, axis, -half - position - half);
            }
        }
    }
}

#[inline]
fn negate_axis(v: Vec3, axis: usize, new_value: f32) -> Vec3 {
    let mut out = v.to_array();
    out[axis] = new_value;
    Vec3::new(out[0], out[1], out[2])
}

#[inline]
fn clip_axis(v: Vec3, axis: usize, new_value: f32) -> Vec3 {
    let mut out = v.to_array();
    out[axis] = new_value;
    Vec3::new(out[0], out[1], out[2])
}

// `negate_axis` and `clip_axis` implement axis tweaks mirrored from the
// velocity sign flip; both are pure element-wise writers.

#[cfg(test)]
mod tests {
    use super::*;

    fn particle() -> Particle {
        Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            color: [1.0; 4],
            base_color: [1.0; 4],
            size: 1.0,
            base_size: 1.0,
            rotation: 0.0,
            age: 0.0,
            lifetime: 1.0,
        }
    }

    #[test]
    fn gravity_integrates_velocity() {
        let mut p = particle();
        Gravity::new(Vec3::new(0.0, -9.81, 0.0)).update(&mut p, 0.1, 0.0);
        assert!((p.velocity.y + 0.981).abs() < 1e-5);
    }

    #[test]
    fn drag_never_inverts() {
        let mut p = particle();
        p.velocity = Vec3::new(10.0, 0.0, 0.0);
        let drag = Drag::new(12.0);
        for _ in 0..8 {
            drag.update(&mut p, 0.1, 0.0);
        }
        assert!(p.velocity.x >= 0.0 && p.velocity.x < 10.0);
    }

    #[test]
    fn color_and_size_curves_track_the_lifetime() {
        let mut p = particle();
        p.color = [1.0, 1.0, 1.0, 1.0];
        ColorOverLifetime::fade_to([0.0, 0.0, 0.0, 0.0]).update(&mut p, 0.016, 1.0);
        assert_eq!(p.color[3], 0.0, "alpha fully faded at end of life");
        let mut p2 = particle();
        SizeOverLifetime::from_to(1.0, 0.0).update(&mut p2, 0.016, 0.5);
        assert!((p2.size - 0.5).abs() < 1e-6);
    }

    #[test]
    fn over_lifetime_curves_do_not_compound_across_frames() {
        let mut p = particle();
        p.base_color = [0.8, 0.5, 0.25, 1.0];
        p.color = p.base_color;
        p.base_size = 0.4;
        p.size = 0.4;
        let color = ColorOverLifetime::fade_to([0.0, 0.0, 0.0, 0.0]);
        let size = SizeOverLifetime::from_to(1.0, 0.5);
        for _ in 0..4 {
            color.update(&mut p, 1.0 / 60.0, 0.25);
            size.update(&mut p, 1.0 / 60.0, 0.25);
        }
        let expected = [0.6, 0.375, 0.1875, 0.75];
        for (channel, want) in expected.iter().enumerate() {
            let got = p.color[channel];
            assert!(
                (got - want).abs() < 1.0e-6,
                "channel {channel}: {got} vs {want}"
            );
        }
        assert!(
            (p.size - 0.35).abs() < 1.0e-6,
            "size stays on the curve instead of its fourth power"
        );
    }

    #[test]
    fn over_lifetime_matches_the_wgsl_life_mix() {
        // particles_compute.wgsl 直接按寿命重设颜色与尺寸：
        //   color = mix(color_from, color_to, life); misc.x = mix(size_from, size_to, life)
        // 出生色为 `base`、乘数曲线为 from_to(1 → to) 时，CPU 必须落在同一值上。
        let base = [0.8, 0.5, 0.25, 1.0];
        let mut p = particle();
        p.base_color = base;
        p.color = base;
        p.base_size = 0.4;
        p.size = 0.4;
        let life = 0.25;
        ColorOverLifetime::new(ColorCurve::from_to([1.0; 4], [0.4, 0.2, 0.0, 0.0])).update(
            &mut p,
            1.0 / 60.0,
            life,
        );
        SizeOverLifetime::from_to(1.0, 0.5).update(&mut p, 1.0 / 60.0, life);

        for channel in 0..4 {
            let death = base[channel] * [0.4, 0.2, 0.0, 0.0][channel];
            let wgsl = base[channel] + (death - base[channel]) * life;
            assert!(
                (p.color[channel] - wgsl).abs() < 1.0e-6,
                "channel {channel}: {} vs wgsl {wgsl}",
                p.color[channel]
            );
        }
        let wgsl_size = 0.4 + (0.4 * 0.5 - 0.4) * life;
        assert!((p.size - wgsl_size).abs() < 1.0e-6);
    }

    #[test]
    fn spin_integrates_rotations() {
        let mut p = particle();
        SpinOverLife::constant_rate(2.0).update(&mut p, 0.5, 0.0);
        assert!((p.rotation - 1.0).abs() < 1e-6);
    }

    #[test]
    fn confine_box_bounces_escaping_particles() {
        let mut p = particle();
        p.position = Vec3::new(1.5, 0.0, 0.0);
        p.velocity = Vec3::new(1.0, 0.0, 0.0);
        ConfineBox::elastic(Vec3::ONE).update(&mut p, 0.016, 0.0);
        assert!(p.position.x <= 1.0 + 1e-5);
        assert!(p.velocity.x < 0.0, "bounced back");
    }
}
