//! Particle GPU tests (scenekit v1.7.0).
//!
//! Everything is gated behind `SCENEKIT_RUN_GPU_TESTS=1` so CI lap-shared
//! machines and developer laptops skip wgpu work unless it is explicitly
//! requested (lavapipe and SwiftShader both provide compute support).

use scenekit_camera::PerspectiveCamera;
use scenekit_core::{Color, ParticleSystemId, ScenixError};
use scenekit_material::ParticleMaterial;
use scenekit_math::Vec3;
use scenekit_particles::{ParticleEmitter, ParticleSystem};
use scenekit_renderer::{ParticleComputeParams, Renderer, RendererConfig};
use scenekit_scene::SceneGraph;

fn run_gpu_tests() -> bool {
    std::env::var("SCENEKIT_RUN_GPU_TESTS").as_deref() == Ok("1")
}

fn marker_material() -> ParticleMaterial {
    ParticleMaterial::new().with_color(Color::from_rgb(0.9, 0.5, 0.1))
}

/// Seeds a pool where 16 slots are alive and 16 latent (zero lifetime),
/// giving the respawn pass room to claim dead lanes.
fn burst_system() -> ParticleSystem {
    let emitter = ParticleEmitter::new()
        .with_rate(0.0)
        .with_lifetime(1.0, 1.5)
        .with_size(0.3)
        .with_speed(1.0, 2.0);
    let mut system = ParticleSystem::new(emitter, 32, 99);
    system.spawn_burst(16);
    system
}

fn camera() -> PerspectiveCamera {
    PerspectiveCamera::new(60.0, 1.0, 0.1, 100.0)
        .position(Vec3::new(0.0, 2.0, 8.0))
        .target(Vec3::ZERO)
}

#[test]
fn billboard_pipeline_draws_the_cpu_batch() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }
    pollster::block_on(async {
        let mut renderer = Renderer::headless(RendererConfig::new(64, 64)).await?;
        let system_id = ParticleSystemId::new(1);
        let material = marker_material();

        renderer.register_particles(system_id, &material)?;
        let mut system = burst_system();
        let batch = system.update(1.0 / 60.0);
        renderer.update_particles(system_id, batch, &material)?;

        let stats = renderer.render(&SceneGraph::new(), &camera())?;
        assert_eq!(stats.particle_instances, batch.len() as u32);

        assert!(renderer.unregister_particles(system_id));
        Ok(())
    })
}

#[test]
fn compute_simulation_integrates_gravity_and_respawns() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }
    pollster::block_on(async {
        let mut renderer = Renderer::headless(RendererConfig::new(64, 64)).await?;
        let system_id = ParticleSystemId::new(2);
        let material = marker_material();

        // Ten slots born with a 0.1 s lifetime so the first GPU step kills
        // the whole pool; the second step lets the ring respawn a budget.
        let emitter = ParticleEmitter::new()
            .with_rate(0.0)
            .with_lifetime(0.1, 0.1)
            .with_size(0.3)
            .with_speed(1.0, 2.0);
        let mut source = ParticleSystem::new(emitter, 10, 99);
        source.spawn_burst(10);

        // dt = 0.1 matches the lifetime exactly: integration must age them
        // to death without rounding ambiguity in the shader comparison.
        let params = ParticleComputeParams {
            gravity_dt: [0.0, -9.8, 0.0, 0.1],
            ..ParticleComputeParams::default()
        };
        renderer.register_particle_compute(system_id, &material, &source, &params)?;

        let mut pool = Vec::new();
        renderer.read_particle_pool(system_id, &mut pool)?;
        assert_eq!(pool.len(), 10, "pool mirrors the CPU pool");
        assert!(pool.iter().all(|item| item.vel_life[3] > 0.0));

        // Step 1: no respawn budget — everything must integrate to death.
        renderer.simulate_particles_compute(system_id, &params, 0)?;
        renderer.read_particle_pool(system_id, &mut pool)?;
        let dead = pool
            .iter()
            .filter(|item| item.pos_age[3] >= item.vel_life[3])
            .count();
        assert_eq!(dead, 10, "dt 0.1 must age every 0.1 s lifetime to death");
        for item in &pool {
            assert!(
                (item.pos_age[3] - 0.1).abs() < 1e-4,
                "age must grow by dt, saw {}",
                item.pos_age[3]
            );
        }

        // Step 2: a budget of 6 respawns exactly six dead slots from the
        // ring window.
        renderer.simulate_particles_compute(system_id, &params, 6)?;
        renderer.read_particle_pool(system_id, &mut pool)?;
        let alive = pool
            .iter()
            .filter(|item| item.pos_age[3] < item.vel_life[3])
            .count();
        assert_eq!(alive, 6, "the respawn budget must claim six slots");
        for item in &pool {
            if item.pos_age[3] < item.vel_life[3] {
                assert_eq!(item.pos_age[3], 0.0, "respawned slots restart at 0");
                assert!(item.vel_life[3] >= 0.5 && item.vel_life[3] <= 1.5);
                assert!(item.vel_life[1] > 0.0, "respawns move along direction");
            }
        }
        let cursor = renderer.read_particle_ring(system_id)?;
        assert_eq!(cursor, 6, "the ring cursor lands on the claim boundary");

        // A CPU update converts the slot back to the draw path.
        renderer.update_particles(system_id, source.update(1.0 / 60.0), &material)?;
        assert!(renderer.unregister_particles(system_id));
        Ok(())
    })
}

#[test]
fn zero_lifetime_particles_are_eternal_on_both_tracks() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }
    pollster::block_on(async {
        let mut renderer = Renderer::headless(RendererConfig::new(64, 64)).await?;
        let system_id = ParticleSystemId::new(4);
        let material = marker_material();

        // CPU 端 `is_dead` 要求 lifetime > 0，所以零寿命粒子永生。GPU 侧必须
        // 同义：否则积分通道把它们当死槽，重生通道还会每步反复改写它们。
        let emitter = ParticleEmitter::new()
            .with_rate(0.0)
            .with_lifetime(0.0, 0.0)
            .with_size(0.3)
            .with_speed(0.0, 0.0);
        let mut source = ParticleSystem::new(emitter, 4, 7);
        assert_eq!(source.spawn_burst(4), 4);

        let params = ParticleComputeParams {
            gravity_dt: [0.0, 0.0, 0.0, 0.25],
            ..ParticleComputeParams::default()
        };
        renderer.register_particle_compute(system_id, &material, &source, &params)?;

        // 预算拉满：永生槽位不该占用任何重生名额。
        for _ in 0..3 {
            renderer.simulate_particles_compute(system_id, &params, 2)?;
            source.update(0.25);
        }

        let mut pool = Vec::new();
        renderer.read_particle_pool(system_id, &mut pool)?;
        let cpu = source.particles();
        assert_eq!(pool.len(), cpu.len(), "CPU 端四颗零寿命粒子都还活着");
        for (index, (gpu, cpu)) in pool.iter().zip(cpu).enumerate() {
            assert!(
                (gpu.pos_age[3] - cpu.age).abs() < 1e-5,
                "slot {index}: GPU age {} must match the CPU reference {}",
                gpu.pos_age[3],
                cpu.age
            );
            assert_eq!(cpu.life_fraction(), 0.0, "CPU 寿命比为 0");
            assert!(
                (gpu.misc[0] - 1.0).abs() < 1e-6,
                "slot {index}: life 为 0 时尺寸必须停在 size_from"
            );
            assert_eq!(gpu.color, [1.0, 1.0, 1.0, 1.0], "life 为 0 时颜色取出生色");
            assert_eq!(
                gpu.pos_age[..3],
                cpu.position.to_array(),
                "速度为零时位置不能动"
            );
        }
        assert_eq!(
            renderer.read_particle_ring(system_id)?,
            0,
            "没有死槽可重生，环形游标必须原地不动"
        );

        assert!(renderer.unregister_particles(system_id));
        Ok(())
    })
}

#[test]
fn compute_reuse_writes_the_drawn_instance_buffer() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }
    pollster::block_on(async {
        let mut renderer = Renderer::headless(RendererConfig::new(64, 64)).await?;
        let system_id = ParticleSystemId::new(3);
        let material = marker_material();
        let params = ParticleComputeParams {
            gravity_dt: [0.0, -9.8, 0.0, 0.1],
            ..ParticleComputeParams::default()
        };

        // 第一次安装留下 16 槽宽（1024 字节）的实例缓冲。
        let wide = burst_system();
        renderer.register_particle_compute(system_id, &material, &wide, &params)?;
        renderer.simulate_particles_compute(system_id, &params, 0)?;

        // 第二次安装只有 8 槽，会复用那块更宽的缓冲：计算必须写进复用的
        // 缓冲，而不是写进随后被丢弃的窄缓冲。
        let emitter = ParticleEmitter::new()
            .with_rate(0.0)
            .with_lifetime(2.0, 2.0)
            .with_size(0.3)
            .with_speed(5.0, 6.0)
            .toward(Vec3::new(1.0, 0.0, 0.0));
        let mut narrow = ParticleSystem::new(emitter, 8, 1234);
        assert_eq!(narrow.spawn_burst(8), 8);
        renderer.register_particle_compute(system_id, &material, &narrow, &params)?;
        renderer.simulate_particles_compute(system_id, &params, 0)?;

        let mut pool = Vec::new();
        renderer.read_particle_pool(system_id, &mut pool)?;
        assert_eq!(pool.len(), 8);
        assert!(
            pool.iter().all(|item| item.pos_age[0] > 0.4),
            "the narrow pool travels along +X"
        );

        let mut instances = Vec::new();
        renderer.read_particle_instances(system_id, &mut instances)?;
        assert!(
            instances.len() >= 8,
            "the reused buffer keeps its older width"
        );
        for index in 0..8 {
            assert_eq!(
                instances[index].center_size[..3],
                pool[index].pos_age[..3],
                "instance {index} must mirror the buffer the compute pass wrote"
            );
        }

        assert!(renderer.unregister_particles(system_id));
        Ok(())
    })
}
