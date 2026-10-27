//! 阶段 9 的二级验证：蒙皮与 morph 的 GPU 端位移断言。
//!
//! 需要真实 GPU 设备，因此默认跳过；用 `SCENEKIT_RUN_GPU_TESTS=1` 打开。CI 里
//! 由 lavapipe 提供 Vulkan 软件后端。
//!
//! 断言不读具体通道值：无头回读的字节顺序随纹理格式而变，所以这里只比较
//! 「相对背景众数不同的采样列」，即几何体覆盖到哪几列。它能区分「几何被 GPU
//! 推离原位」与「几何塌缩或蒙皮路径没被走到」，后者都会立刻失配。

use scenekit_camera::PerspectiveCamera;
use scenekit_core::{Color, MaterialId, MeshId, ScenixError};
use scenekit_material::UnlitMaterial;
use scenekit_math::{Mat4, Vec3};
use scenekit_mesh::SkinningAttributes;
use scenekit_mesh::{MorphTarget, box_geometry};
use scenekit_renderer::{Renderer, RendererConfig};
use scenekit_scene::{SceneGraph, SceneNode};

fn run_gpu_tests() -> bool {
    std::env::var("SCENEKIT_RUN_GPU_TESTS").as_deref() == Ok("1")
}

/// 沿水平方向采样中线一排像素，作为整帧的轻量指纹。
fn fingerprint(renderer: &Renderer) -> Result<Vec<[u8; 4]>, ScenixError> {
    (8..56)
        .step_by(2)
        .map(|x| renderer.read_headless_pixel_at(x, 32))
        .collect()
}

/// 返回指纹里与背景众数不同的采样下标，即几何体覆盖到的列。
fn geometry_columns(samples: &[[u8; 4]]) -> Vec<usize> {
    let mut counts = std::collections::BTreeMap::<[u8; 4], u32>::new();
    for sample in samples {
        *counts.entry(*sample).or_insert(0) += 1;
    }
    let background = counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(color, _)| color)
        .unwrap_or([0, 0, 0, 0]);
    samples
        .iter()
        .enumerate()
        .filter(|(_, sample)| **sample != background)
        .map(|(index, _)| index)
        .collect()
}

/// 建立 64×64 无头渲染器与单个居中立方体，返回渲染器、场景、相机与顶点数。
async fn cube_scene() -> Result<(Renderer, SceneGraph, PerspectiveCamera, usize), ScenixError> {
    let mut renderer = Renderer::headless(RendererConfig::new(64, 64)).await?;
    let mesh_id = MeshId::new(1);
    let material_id = MaterialId::new(1);
    let geometry = box_geometry(1.0, 1.0, 1.0, 1, 1, 1);
    let vertex_count = geometry.positions.len();

    renderer.register_mesh(mesh_id, &geometry)?;
    renderer.register_unlit_material(
        material_id,
        &UnlitMaterial::new().color(Color::from_rgb(1.0, 0.25, 0.1)),
    )?;

    let mut scene = SceneGraph::new();
    scene.add(SceneNode::mesh("cube", mesh_id, material_id));
    scene.update_world_transforms();

    let camera = PerspectiveCamera::new(60.0, 1.0, 0.1, 100.0)
        .position(Vec3::new(0.0, 0.0, 6.0))
        .target(Vec3::ZERO);

    Ok((renderer, scene, camera, vertex_count))
}

/// 渲染一帧并返回立方体覆盖的列；顺带守住「确实画了一次」这个前提。
fn visible_columns(
    renderer: &mut Renderer,
    scene: &SceneGraph,
    camera: &PerspectiveCamera,
) -> Result<Vec<usize>, ScenixError> {
    let stats = renderer.render(scene, camera)?;
    assert_eq!(stats.opaque_draws, 1, "立方体必须作为一次不透明绘制提交");
    let columns = geometry_columns(&fingerprint(renderer)?);
    assert!(
        !columns.is_empty(),
        "基线里立方体必须覆盖指纹中的若干列，否则回读或场景没接上"
    );
    Ok(columns)
}

/// 断言 `moved` 相对 `rest` 整体右移，且宽度没塌掉。
fn assert_shifted_right(rest: &[usize], moved: &[usize]) {
    let span = |columns: &[usize]| -> i64 { i64::try_from(columns.len()).expect("列数非负") };
    assert!(
        moved[0] > rest[0],
        "+X 位移必须把立方体推到更右的列：{rest:?} -> {moved:?}"
    );
    assert!(
        (span(moved) - span(rest)).abs() <= 1,
        "纯平移不允许把几何压没：{rest:?} -> {moved:?}"
    );
}

#[test]
fn gpu_skinning_shifts_geometry_with_bone_translation() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }

    pollster::block_on(async {
        let (mut renderer, scene, camera, vertex_count) = cube_scene().await?;
        let rest = visible_columns(&mut renderer, &scene, &camera)?;

        // 骨骼 1 沿 +X 平移一个单位；全部顶点权重落在骨骼 1 上。
        let mesh_id = MeshId::new(1);
        let attributes = SkinningAttributes {
            joints: vec![[1_u16, 0, 0, 0]; vertex_count],
            weights: vec![[1.0_f32, 0.0, 0.0, 0.0]; vertex_count],
        };
        assert!(renderer.register_mesh_skinning(mesh_id, &attributes));
        renderer.register_skin(
            mesh_id,
            vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::X)],
        );
        let skinned = visible_columns(&mut renderer, &scene, &camera)?;

        assert_shifted_right(&rest, &skinned);
        Ok(())
    })
}

#[test]
fn gpu_morph_targets_displace_geometry() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }

    pollster::block_on(async {
        let (mut renderer, scene, camera, vertex_count) = cube_scene().await?;
        let mesh_id = MeshId::new(1);

        let mut target = MorphTarget::new("shiftX".to_owned());
        target.positions_delta = vec![Vec3::X; vertex_count];
        assert!(renderer.register_morph_geometry(mesh_id, &[target]));

        // 权重 0 时变形目标不改变任何顶点。
        renderer.register_morph_targets(mesh_id, vec![0.0]);
        let weight_zero = visible_columns(&mut renderer, &scene, &camera)?;

        assert!(renderer.update_morph_weights(mesh_id, &[1.0]));
        let weight_one = visible_columns(&mut renderer, &scene, &camera)?;

        assert_shifted_right(&weight_zero, &weight_one);
        Ok(())
    })
}

#[test]
fn gpu_morph_targets_keep_their_weight_indices() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }

    pollster::block_on(async {
        let (mut renderer, scene, camera, vertex_count) = cube_scene().await?;
        let mesh_id = MeshId::new(1);

        // 目标 0 没有任何增量（glTF 允许），目标 1 沿 +X 推移：权重与目标
        // 必须按同一索引配对，跳过空目标会让后面的目标集体错位一格。
        let mut shift = MorphTarget::new("shiftX".to_owned());
        shift.positions_delta = vec![Vec3::X; vertex_count];
        assert!(
            renderer
                .register_morph_geometry(mesh_id, &[MorphTarget::new("silent".to_owned()), shift],)
        );

        let rest = visible_columns(&mut renderer, &scene, &camera)?;
        renderer.register_morph_targets(mesh_id, vec![1.0, 0.0]);
        let empty_selected = visible_columns(&mut renderer, &scene, &camera)?;
        assert_eq!(empty_selected, rest, "把权重给到没有增量的目标必须保持静止");

        renderer.register_morph_targets(mesh_id, vec![0.0, 1.0]);
        let shifted = visible_columns(&mut renderer, &scene, &camera)?;
        assert_shifted_right(&rest, &shifted);
        Ok(())
    })
}

#[test]
fn unregistering_morph_geometry_keeps_the_skin_pipeline() -> Result<(), ScenixError> {
    if !run_gpu_tests() {
        return Ok(());
    }

    pollster::block_on(async {
        let (mut renderer, scene, camera, vertex_count) = cube_scene().await?;
        let mesh_id = MeshId::new(1);
        let attributes = SkinningAttributes {
            joints: vec![[1_u16, 0, 0, 0]; vertex_count],
            weights: vec![[1.0_f32, 0.0, 0.0, 0.0]; vertex_count],
        };
        assert!(renderer.register_mesh_skinning(mesh_id, &attributes));
        renderer.register_skin(
            mesh_id,
            vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::X)],
        );

        let mut target = MorphTarget::new("shiftX".to_owned());
        target.positions_delta = vec![Vec3::X; vertex_count];
        assert!(renderer.register_morph_geometry(mesh_id, &[target]));
        renderer.register_morph_targets(mesh_id, vec![0.0]);

        let skinned = visible_columns(&mut renderer, &scene, &camera)?;
        assert!(renderer.unregister_morph_geometry(mesh_id));
        let after = visible_columns(&mut renderer, &scene, &camera)?;
        assert_eq!(
            after, skinned,
            "注销 morph 不允许把仍在驱动的骨骼退回静态管线"
        );
        Ok(())
    })
}
