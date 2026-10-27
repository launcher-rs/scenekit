//! CPU 粒子模拟器及其渲染批次输出。
//!
//! [`ParticleSystem`] 持有一块紧凑的 [`Particle`] 池，应用发射器的速率和
//! 爆发，按半隐式欧拉积分修改器与位置，并将存活者折叠成可复用的
//! [`ParticleRenderBatch`]。对给定的种子和步进序列，模拟完全确定。

use alloc::vec::Vec;

use scenekit_math::Vec3;

use crate::emitter::ParticleEmitter;
use crate::flipbook::FlipbookConfig;
use crate::particle::Particle;
use crate::rng::DeterministicRng;

/// 单个粒子系统池的硬性上限。
///
/// 模拟在渲染循环内的 CPU 上运行；超过此阈值时，作者应将负载拆分到
/// 多个系统。
pub const PARTICLE_POOL_LIMIT: usize = 262_144;

/// 从模拟器折叠出的一个可渲染粒子。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParticleRenderItem {
    /// 世界空间位置。
    pub position: [f32; 3],
    /// 公告板的世界空间半长。
    pub size: f32,
    /// 当前色调颜色，线性 rgba。
    pub color: [f32; 4],
    /// 翻页动画 uv 矩形 `[u0, v0, u1, v1]`；无网格时为 `[0, 0, 1, 1]`。
    pub uv_rect: [f32; 4],
    /// 公告板旋转（弧度）。
    pub rotation: f32,
}

/// 单个粒子系统的可复用渲染输出。
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParticleRenderBatch {
    /// 按池顺序排列的渲染项（无粒子消亡时跨帧稳定）。
    pub items: Vec<ParticleRenderItem>,
}

impl ParticleRenderBatch {
    /// 返回此批次中的粒子数量。
    #[inline]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// 返回批次是否为空。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// 清空批次但保留分配。
    #[inline]
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// 确定性 CPU 粒子系统。
///
/// 该系统将一个发射器与固定的池容量耦合。`update` 推进模拟并返回本帧
/// 可复用的渲染批次；爆发在速率计数器之上立即添加粒子。
#[derive(Debug)]
pub struct ParticleSystem {
    emitter: ParticleEmitter,
    capacity: usize,
    particles: Vec<Particle>,
    rate_accumulator: f32,
    elapsed: f32,
    total_spawned: u64,
    rng: DeterministicRng,
    flipbook: Option<FlipbookConfig>,
    batch: ParticleRenderBatch,
    max_alive: usize,
}

impl ParticleSystem {
    /// 以给定的池容量和种子创建一个系统。
    ///
    /// 超过 [`PARTICLE_POOL_LIMIT`] 的容量会被钳位到上限。
    pub fn new(emitter: ParticleEmitter, capacity: usize, seed: u64) -> Self {
        let capacity = capacity.min(PARTICLE_POOL_LIMIT);
        Self {
            emitter,
            capacity,
            particles: Vec::with_capacity(capacity.min(1024)),
            rate_accumulator: 0.0,
            elapsed: 0.0,
            total_spawned: 0,
            rng: DeterministicRng::new(seed),
            flipbook: None,
            batch: ParticleRenderBatch::default(),
            max_alive: 0,
        }
    }

    /// 返回系统的发射器。
    #[inline]
    pub fn emitter(&self) -> &ParticleEmitter {
        &self.emitter
    }

    /// 返回发射器的可变引用。
    #[inline]
    pub fn emitter_mut(&mut self) -> &mut ParticleEmitter {
        &mut self.emitter
    }

    /// 完全替换发射器。
    #[inline]
    pub fn set_emitter(&mut self, emitter: ParticleEmitter) {
        self.emitter = emitter;
    }

    /// 设置发出 uv 矩形时使用的翻页网格。
    #[inline]
    pub fn set_flipbook(&mut self, config: Option<FlipbookConfig>) {
        self.flipbook = config;
    }

    /// 返回已配置的翻页动画（若有）。
    #[inline]
    pub fn flipbook(&self) -> Option<&FlipbookConfig> {
        self.flipbook.as_ref()
    }

    /// 返回池容量。
    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 返回存活粒子的数量。
    #[inline]
    pub fn alive(&self) -> usize {
        self.particles.len()
    }

    /// 返回自创建以来的存活峰值数量。
    #[inline]
    pub fn max_alive(&self) -> usize {
        self.max_alive
    }

    /// 返回自创建以来生成的粒子总数。
    #[inline]
    pub fn total_spawned(&self) -> u64 {
        self.total_spawned
    }

    /// 返回自创建以来模拟的秒数。
    #[inline]
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// 立即生成 `count` 个粒子（仅受容量限流）。
    pub fn spawn_burst(&mut self, count: u32) -> u32 {
        let mut spawned = 0_u32;
        for _ in 0..count {
            if self.particles.len() >= self.capacity {
                break;
            }
            self.push_particle();
            spawned += 1;
        }
        spawned
    }

    /// 清除所有存活粒子和批次（保留分配）。
    pub fn clear(&mut self) {
        self.particles.clear();
        self.batch.clear();
    }

    /// 将模拟推进 `dt` 秒并返回渲染批次。
    ///
    /// 对暂停的帧（`dt <= 0`）会退回，并原样返回上一批次，使暂停的
    /// 系统继续保持其最后状态进行渲染。
    pub fn update(&mut self, dt: f32) -> &ParticleRenderBatch {
        if dt > 0.0 {
            self.elapsed += dt;
            self.spawn_from_rate(dt);
            self.integrate(dt);
            self.fold_batch();
        }
        &self.batch
    }

    /// 返回上一个渲染批次而不推进模拟。
    #[inline]
    pub fn render_batch(&self) -> &ParticleRenderBatch {
        &self.batch
    }

    /// 对存活模拟池的只读视图。
    ///
    /// 存在的意义：渲染器的 GPU 计算路径（scenekit v1.7.0）可以直接从
    /// CPU 模拟状态播种其 48 字节的池布局，而无需暴露池用于修改。
    #[inline]
    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }

    /// 移动系统的池进入发射器的世界空间，使发射器原点位于 `origin`
    /// （为随场景移动的系统提供的便捷方法，本帧发生了位移）。
    #[inline]
    pub fn set_origin(&mut self, origin: Vec3) {
        self.emitter.origin = origin;
    }

    fn push_particle(&mut self) {
        let particle = self.emitter.spawn(&mut self.rng);
        self.particles.push(particle);
        self.total_spawned += 1;
        if self.particles.len() > self.max_alive {
            self.max_alive = self.particles.len();
        }
    }

    fn spawn_from_rate(&mut self, dt: f32) {
        let rate = self.emitter.rate;
        if rate <= 0.0 {
            return;
        }
        self.rate_accumulator += rate * dt;
        let spawn_count = self.rate_accumulator as usize;
        self.rate_accumulator -= spawn_count as f32;
        for _ in 0..spawn_count {
            if self.particles.len() >= self.capacity {
                self.rate_accumulator = 0.0;
                break;
            }
            self.push_particle();
        }
    }

    fn integrate(&mut self, dt: f32) {
        let modifiers = &*self.emitter.modifiers;
        let spin = self.emitter.spin;
        let mut write_index = 0_usize;
        for read_index in 0..self.particles.len() {
            let mut particle = self.particles[read_index];
            particle.age += dt;
            if particle.is_dead() {
                continue; // compacted away
            }
            let t = particle.life_fraction();
            for modifier in modifiers {
                modifier.update(&mut particle, dt, t);
            }
            // 发射器的自转速度是基线速率，叠加在 SpinOverLife 之上。
            particle.rotation += spin * dt;
            // 半隐式欧拉，与 particles_compute.wgsl 的 `cs_main` 同序：
            // 先让修改器改速度，再用新速度推进位置。
            particle.position += particle.velocity * dt;
            self.particles[write_index] = particle;
            write_index += 1;
        }
        self.particles.truncate(write_index);
    }

    fn fold_batch(&mut self) {
        self.batch.items.clear();
        if self.particles.is_empty() {
            return;
        }
        self.batch.items.reserve(self.particles.len());
        for particle in &self.particles {
            let uv_rect = match &self.flipbook {
                Some(grid) => grid.uv_rect(grid.frame_at(particle.age)),
                None => [0.0, 0.0, 1.0, 1.0],
            };
            self.batch.items.push(ParticleRenderItem {
                position: particle.position.to_array(),
                size: particle.size,
                color: particle.color,
                uv_rect,
                rotation: particle.rotation,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::ColorCurve;
    use crate::modules::{ColorOverLifetime, Drag, Gravity, SizeOverLifetime};
    use scenekit_core::Color;

    fn fountain() -> ParticleEmitter {
        ParticleEmitter::new()
            .with_color(Color::from_rgb(0.2, 0.7, 1.0))
            .with_size(0.1)
            .with_rate(10.0)
            .with_lifetime(1.0, 1.0)
            .with_speed(1.0, 2.0)
    }

    fn geyser() -> ParticleEmitter {
        // High rate so short ticks still emit.
        ParticleEmitter::new()
            .with_color(Color::from_rgb(0.2, 0.7, 1.0))
            .with_size(0.1)
            .with_rate(240.0)
            .with_lifetime(1.0, 1.0)
            .with_speed(1.0, 2.0)
    }

    #[test]
    fn spawn_rate_accumulates_deterministically() {
        let mut system = ParticleSystem::new(geyser(), 256, 42);
        let mut reference = ParticleSystem::new(geyser(), 256, 42);
        let batches = system.update(0.05).clone(); // 240/s * 0.05 = 12 spawns
        let reference_batches = reference.update(0.05).clone();
        assert_eq!(batches.items, reference_batches.items);
        assert_eq!(batches.items.len(), 12);
    }

    #[test]
    fn particles_die_at_their_lifetime() {
        let mut system = ParticleSystem::new(fountain(), 256, 42);
        system.update(0.25);
        for _ in 0..40 {
            system.update(0.25);
        }
        // 10/s with 1s lifetime → the alive population must stabilize.
        assert!(system.alive() <= 12);
        assert!(system.total_spawned() > 50);
    }

    #[test]
    fn capacity_is_respected_and_bursts_fill_pool() {
        let mut system = ParticleSystem::new(fountain(), 64, 7);
        let spawned = system.spawn_burst(1_000);
        assert_eq!(spawned, 64);
        assert_eq!(system.alive(), 64);
        assert_eq!(system.max_alive(), 64);
        // further rate spawns are refused while full
        system.update(1.0);
        assert!(system.alive() <= 64);
    }

    #[test]
    fn update_returns_batch_with_valid_render_items() {
        let mut system = ParticleSystem::new(fountain(), 256, 42);
        let batch = system.update(0.1);
        for item in &batch.items {
            assert!(item.size > 0.0);
            assert!(item.color.iter().all(|c| c.is_finite()));
            assert_eq!(item.uv_rect, [0.0, 0.0, 1.0, 1.0], "no flipbook yet");
            assert!(item.position.iter().all(|p| p.is_finite()));
        }
    }

    #[test]
    fn flipbook_emits_uv_rects_per_age() {
        let mut system = ParticleSystem::new(fountain(), 256, 42);
        system.set_flipbook(Some(FlipbookConfig::full(2, 2, 4.0)));
        let batch = system.update(0.25);
        for item in &batch.items {
            assert!(item.uv_rect[0] >= 0.0 && item.uv_rect[2] <= 1.0);
        }
    }

    #[test]
    fn modifiers_act_on_alive_pool_only() {
        let emitter = fountain()
            .with_rate(0.0)
            .with_modifier(SizeOverLifetime::from_to(1.0, 0.0))
            .with_modifier(ColorOverLifetime::new(ColorCurve::default()))
            .with_modifier(Drag::new(4.0));
        let mut system = ParticleSystem::new(emitter, 256, 42);
        system.spawn_burst(8);
        let batch = system.update(0.99).clone();
        assert_eq!(batch.len(), 8, "lifetime 1.0 not reached yet");
        for item in &batch.items {
            assert!(item.size < 0.2, "shrunk toward zero");
        }
    }

    #[test]
    fn paused_frames_keep_the_batch() {
        let mut system = ParticleSystem::new(fountain(), 256, 42);
        let before = system.update(0.1).len();
        let after = system.update(0.0);
        assert_eq!(after.len(), before);
        assert_eq!(system.elapsed(), 0.1);
    }

    #[test]
    fn same_seed_same_frames() {
        let mut a = ParticleSystem::new(fountain(), 512, 123);
        let mut b = ParticleSystem::new(fountain(), 512, 123);
        for _ in 0..120 {
            assert_eq!(a.update(1.0 / 60.0).items, b.update(1.0 / 60.0).items);
        }
        assert_eq!(a.alive(), b.alive());
        assert_eq!(a.total_spawned(), b.total_spawned());
    }

    #[test]
    fn pool_particles_advance_by_velocity() {
        let emitter = fountain().with_rate(0.0).with_speed(3.0, 3.0);
        let mut system = ParticleSystem::new(emitter, 32, 42);
        system.spawn_burst(1);
        let born = system.particles()[0];
        let batch = system.update(1.0 / 60.0).clone();
        let moved = Vec3::new(
            batch.items[0].position[0],
            batch.items[0].position[1],
            batch.items[0].position[2],
        );
        assert!(
            moved.distance(born.position) > 1.0e-3,
            "a particle with velocity must travel, not merely age in place"
        );
    }

    #[test]
    fn emitter_spin_advances_the_baseline_rotation() {
        let emitter = fountain().with_rate(0.0).with_spin(2.0);
        let mut system = ParticleSystem::new(emitter, 8, 42);
        system.spawn_burst(1);
        system.update(0.5);
        assert!(
            (system.particles()[0].rotation - 1.0).abs() < 1.0e-5,
            "rad/s must integrate against elapsed time"
        );
    }

    #[test]
    fn cpu_step_matches_the_wgsl_integrator() {
        // cs_main 的逐步翻译：drag → gravity → 位置 → 寿命。
        let dt = 1.0 / 60.0;
        let drag = 0.5;
        let gravity = Vec3::new(0.0, -9.81, 0.0);
        let emitter = ParticleEmitter::new()
            .with_rate(0.0)
            .with_lifetime(4.0, 4.0)
            .with_speed(3.0, 3.0)
            .toward(Vec3::new(0.0, 1.0, 0.0))
            .with_modifier(Drag::new(drag))
            .with_modifier(Gravity::new(gravity));
        let mut system = ParticleSystem::new(emitter, 8, 5);
        assert_eq!(system.spawn_burst(1), 1);
        let born = system.particles()[0];
        system.update(dt);

        let mut velocity = born.velocity;
        velocity *= (1.0 - drag * dt).max(0.0);
        velocity += gravity * dt;
        let expected = born.position + velocity * dt;

        let stepped = system.particles()[0];
        for axis in 0..3 {
            let (got, want) = (stepped.position.to_array()[axis], expected.to_array()[axis]);
            assert!(
                (got - want).abs() < 1.0e-5,
                "axis {axis}: cpu {got} drifts from wgsl {want}"
            );
            let v_got = stepped.velocity.to_array()[axis];
            let v_want = velocity.to_array()[axis];
            assert!(
                (v_got - v_want).abs() < 1.0e-5,
                "axis {axis}: velocity {v_got} vs wgsl {v_want}"
            );
        }
        assert_eq!(stepped.lifetime, born.lifetime);
        assert!((stepped.age - born.age - dt).abs() < 1.0e-6);
    }
}
