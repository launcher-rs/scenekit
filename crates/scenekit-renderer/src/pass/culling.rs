use scenekit_camera::PerspectiveCamera;
use scenekit_core::{MaterialId, ValidationError};
use scenekit_math::Mat4;
use scenekit_scene::{NodeKind, SceneGraph};

use crate::{DrawSubmission, GpuScene, NodeMaterialSlot};

/// 收集绘制提交时产生的剔除计数器。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CullingStats {
    /// 场景中遇到的网格节点。
    pub scene_meshes: u32,
    /// 通过剔除的网格。
    pub visible_meshes: u32,
    /// 被剔除拒绝的网格。
    pub culled_meshes: u32,
    /// 场景中遇到的环境节点（terrain/sky/water）。
    pub scene_environments: u32,
    /// 通过剔除的环境节点。
    pub visible_environments: u32,
}

/// 由 terrain/sky/water 节点生成的环境绘制提交。
///
/// 几何体存放于环境槽位本身，因此剔除只携带材质 id（槽位键）、
/// 节点变换和深度排序数据。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvironmentDrawSubmission {
    /// 环境材质 id（槽位键）。
    pub material_id: MaterialId,
    /// 节点世界变换。
    pub world_matrix: Mat4,
    /// 相机位置到包围盒中心的距离。
    pub distance_to_camera: f32,
}

/// 从场景图收集可见的网格与环境绘制提交。
///
/// 网格绘制与环境绘制分别返回；渲染器将它们交错排布
///（天空置于不透明网格之后，地形也置于不透明网格之后，
/// 水置于粒子阶段之前）。
pub fn collect_visible_draws(
    scene: &SceneGraph,
    gpu_scene: &GpuScene,
    camera: &PerspectiveCamera,
) -> Result<
    (
        Vec<DrawSubmission>,
        Vec<EnvironmentDrawSubmission>,
        CullingStats,
    ),
    ValidationError,
> {
    let frustum = camera.frustum();
    let mut stats = CullingStats::default();
    let mut draws = Vec::new();
    #[cfg(feature = "environment")]
    let mut env_draws = Vec::new();
    #[cfg(not(feature = "environment"))]
    let env_draws = Vec::new();

    for node_id in scene.iter_depth_first() {
        let Some(node) = scene.get(node_id) else {
            continue;
        };
        if !node.visible {
            continue;
        }
        let world_matrix = scene
            .world_matrix(node_id)
            .unwrap_or_else(|| node.transform.to_mat4());
        match &node.kind {
            NodeKind::Mesh {
                mesh_id,
                material_id,
            } => {
                stats.scene_meshes += 1;
                let mesh = gpu_scene.mesh(*mesh_id).ok_or(ValidationError::InvalidId)?;
                let material = gpu_scene.material(*material_id);
                let node_material = gpu_scene.node_material(*material_id);
                if material.is_none() && node_material.is_none() {
                    return Err(ValidationError::InvalidId);
                }
                let transparent = material
                    .map(|material| material.is_transparent())
                    .unwrap_or_else(|| node_material.is_some_and(NodeMaterialSlot::is_transparent));
                let world_aabb = mesh.packed().aabb.transform(world_matrix);
                if !frustum.intersects_aabb(&world_aabb) {
                    stats.culled_meshes += 1;
                    continue;
                }

                stats.visible_meshes += 1;
                draws.push(DrawSubmission {
                    mesh_id: *mesh_id,
                    material_id: *material_id,
                    world_matrix,
                    world_aabb,
                    distance_to_camera: world_aabb.center().distance(camera.position),
                    transparent,
                    render_order: 0,
                });
            }
            NodeKind::Terrain { material_id, .. }
            | NodeKind::Sky { material_id, .. }
            | NodeKind::Water { material_id, .. } => {
                stats.scene_environments += 1;
                #[cfg(feature = "environment")]
                {
                    let slot = gpu_scene
                        .environment(*material_id)
                        .ok_or(ValidationError::InvalidId)?;
                    let world_aabb = slot.aabb().transform(world_matrix);
                    if !frustum.intersects_aabb(&world_aabb) {
                        continue;
                    }
                    stats.visible_environments += 1;
                    env_draws.push(EnvironmentDrawSubmission {
                        material_id: *material_id,
                        world_matrix,
                        distance_to_camera: world_aabb.center().distance(camera.position),
                    });
                }
                #[cfg(not(feature = "environment"))]
                {
                    let _ = (material_id, world_matrix);
                    // Environment draws need the `environment` feature;
                    // unsupported payloads skip silently.
                }
            }
            NodeKind::Empty
            | NodeKind::Group
            | NodeKind::Light { .. }
            | NodeKind::Camera { .. }
            | NodeKind::Sprite(_)
            // v1.9.0 CPU-bridge nodes ride along with the scene sync; the
            // renderer draws nothing for them (helpers/facade own the GFX).
            | NodeKind::XrAnchor { .. }
            | NodeKind::AudioSource { .. }
            | NodeKind::PhysicsBody { .. }
            | NodeKind::Particles { .. } => {}
        }
    }

    Ok((draws, env_draws, stats))
}
