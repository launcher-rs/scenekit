//! 阶段 9 的一级验证：不依赖 GPU 的着色器编译断言与皮肤存储对拍。
//!
//! 这些测试在常开门禁里跑：wgpu 30 没有 software/null 后端，所以 GPU 端到端
//! 断言留在 `tests/skin_gpu.rs`（`SCENEKIT_RUN_GPU_TESTS=1`），而这里用 naga 前端
//! 直接编译 WGSL、用 `apply_morph`/`cpu_skin` 当索引公式的参考实现。

use naga::valid::{Capabilities, ValidationFlags, Validator};
use naga::{AddressSpace, ResourceBinding, StorageAccess};
use scenekit_core::MeshId;
use scenekit_math::{Mat4, Vec3};
use scenekit_mesh::skin::{apply_morph, cpu_skin};
use scenekit_mesh::{Geometry, MorphTarget, SkinningAttributes};
use scenekit_renderer::skinning::GpuSkinningRegistry;
use scenekit_renderer::{MESH_COLOR_WGSL, SKINNING_WGSL};

/// 用 naga 前端编译一段 WGSL，语法/类型/绑定错误都在这里暴露。
fn compile(source: &str) -> naga::Module {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|error| panic!("WGSL 编译失败：\n{}", error.emit_to_string(source)));
    let mut validator = Validator::new(ValidationFlags::all(), Capabilities::all());
    validator
        .validate(&module)
        .unwrap_or_else(|error| panic!("WGSL 校验失败：{error}"));
    module
}

/// 返回模块里所有存储缓冲的绑定位，按声明顺序。
fn storage_bindings(module: &naga::Module) -> Vec<(ResourceBinding, StorageAccess)> {
    module
        .global_variables
        .iter()
        .filter_map(|(_, variable)| match variable.space {
            AddressSpace::Storage { access } => {
                let binding = variable.binding.expect("存储变量必须有 @group/@binding");
                Some((binding, access))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn mesh_color_wgsl_exposes_both_vertex_entry_points() {
    let module = compile(MESH_COLOR_WGSL);
    let mut names: Vec<&str> = module
        .entry_points
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        vec!["fs_main", "vs_main", "vs_main_skinned"],
        "蒙皮变体必须是同一模块里的第二个入口点"
    );

    let skinned = module
        .entry_points
        .iter()
        .find(|entry| entry.name == "vs_main_skinned")
        .expect("vs_main_skinned 必须存在");
    // 4 个通用属性 + joints/weights + vertex_index。
    assert_eq!(
        skinned.function.arguments.len(),
        7,
        "vs_main_skinned 必须声明 @location(5) joints 与 @location(6) weights"
    );
    let names: Vec<Option<&str>> = skinned
        .function
        .arguments
        .iter()
        .map(|argument| argument.name.as_deref())
        .collect();
    assert_eq!(
        names,
        vec![
            Some("position"),
            Some("normal"),
            Some("uv"),
            Some("color"),
            Some("joints"),
            Some("weights"),
            Some("vertex_index")
        ],
        "蒙皮入口点的参数顺序必须与 SkinVertex 的属性槽位一致"
    );
}

#[test]
fn skin_storage_binds_to_group_zero_and_stays_read_only() {
    // 这是「不新增第 5 个绑定组」与「顶点阶段存储缓冲必须只读」两条约束的守卫。
    let module = compile(MESH_COLOR_WGSL);
    let bindings = storage_bindings(&module);
    let slots: Vec<u32> = bindings
        .iter()
        .map(|(binding, _)| binding.binding)
        .collect();
    assert_eq!(
        slots,
        vec![1, 2, 3],
        "皮肤存储必须占 group 0 的 binding 1..3"
    );
    for (binding, access) in &bindings {
        assert_eq!(binding.group, 0, "皮肤存储不能落到别的绑定组");
        assert_eq!(
            *access,
            StorageAccess::LOAD,
            "顶点阶段的存储缓冲只能只读，否则 WebGPU 会拒绝设备"
        );
    }
}

#[test]
fn skinning_snippet_compiles_on_its_own() {
    // SKINNING_WGSL 是给宿主复用绑定约定的片段，自身必须是合法模块。
    let module = compile(SKINNING_WGSL);
    let bindings = storage_bindings(&module);
    assert_eq!(bindings.len(), 3);
    assert!(
        bindings.iter().all(|(binding, _)| binding.group == 0),
        "片段里的声明必须与 mesh_color.wgsl 用同一套 group 0 绑定"
    );
}

/// 构造一个 `vertex_count` 顶点的平面网格，位置沿 X 递增。
fn grid_geometry(vertex_count: usize) -> Geometry {
    let mut geometry = Geometry::default();
    for index in 0..vertex_count {
        geometry.positions.push(Vec3::new(index as f32, 0.0, 0.0));
        geometry.normals.push(Vec3::new(0.0, 0.0, 1.0));
    }
    geometry
}

/// 从 16 字节对齐的增量流里取第 `index` 个 `vec3`。
fn delta_at(stream: &[f32], index: u32) -> Vec3 {
    let base = index as usize * 4;
    Vec3::new(stream[base], stream[base + 1], stream[base + 2])
}

/// 按列主序从关节流里取第 `index` 个矩阵，等价于着色器里的 `mat4x4<f32>`。
fn joint_at(stream: &[f32], index: u32) -> Mat4 {
    let base = index as usize * 16;
    Mat4::from_cols_array(
        stream[base..base + 16]
            .try_into()
            .expect("关节流必须按 16 个 f32 对齐"),
    )
}

#[test]
fn packed_morph_layout_matches_apply_morph_oracle() {
    const VERTEX_COUNT: u32 = 5;
    let geometry = grid_geometry(VERTEX_COUNT as usize);
    let targets = vec![
        {
            let mut target = MorphTarget::new("eyeBlinkLeft".to_owned());
            target.positions_delta = (0..VERTEX_COUNT)
                .map(|index| Vec3::new(0.0, 1.0 + index as f32, 0.0))
                .collect();
            target.normals_delta = (0..VERTEX_COUNT)
                .map(|_| Vec3::new(0.5, 0.0, 0.0))
                .collect();
            target
        },
        {
            let mut target = MorphTarget::new("mouthSmile".to_owned());
            target.positions_delta = (0..VERTEX_COUNT)
                .map(|_| Vec3::new(0.0, 0.0, 2.0))
                .collect();
            target
        },
    ];
    let weights = [0.3_f32, 0.7];

    let mut registry = GpuSkinningRegistry::new();
    assert!(registry.register_morph_geometry(MeshId::new(1), VERTEX_COUNT, &targets));
    registry.register_morph_targets(MeshId::new(1), weights.to_vec());
    registry.ensure_layout();

    let slot = registry.slot(MeshId::new(1)).expect("槽位必须存在");
    assert_eq!(slot.vertex_count, VERTEX_COUNT);
    assert_eq!(slot.morph_count, 2);
    assert_eq!(slot.delta_elements(), 2 * VERTEX_COUNT * 2);
    assert_eq!(slot.flags(), 2, "只有 morph 位应被置起");

    let deltas = registry.pack_morph_deltas();
    let packed_weights = registry.pack_morph_weights();
    assert_eq!(deltas.len(), slot.delta_elements() as usize * 4);
    assert_eq!(packed_weights.len(), slot.weight_count as usize);

    // GPU 索引公式：block = morph_base + target * (2 * vertex_count)，
    // 位置在 block + vertex，法线在 block + vertex_count + vertex。
    let mut positions = geometry.positions.clone();
    let mut normals = geometry.normals.clone();
    for target in 0..slot.morph_count {
        let weight = packed_weights[target as usize];
        let block = slot.morph_base + target * VERTEX_COUNT * 2;
        for vertex in 0..VERTEX_COUNT {
            positions[vertex as usize] += delta_at(&deltas, block + vertex) * weight;
            normals[vertex as usize] += delta_at(&deltas, block + VERTEX_COUNT + vertex) * weight;
        }
    }
    for normal in &mut normals {
        *normal = normal.normalize();
    }

    let oracle = apply_morph(&geometry, &targets, &weights);
    for vertex in 0..VERTEX_COUNT as usize {
        assert!(
            (oracle.positions[vertex] - positions[vertex]).length() < 1.0e-6,
            "顶点 {vertex} 的位置对拍失败：{:?} vs {:?}",
            oracle.positions[vertex],
            positions[vertex]
        );
        assert!(
            (oracle.normals[vertex] - normals[vertex]).length() < 1.0e-6,
            "顶点 {vertex} 的法线对拍失败：{:?} vs {:?}",
            oracle.normals[vertex],
            normals[vertex]
        );
    }
}

#[test]
fn packed_joint_stream_matches_cpu_skin() {
    const VERTEX_COUNT: u32 = 3;
    let geometry = grid_geometry(VERTEX_COUNT as usize);
    let bones = vec![
        Mat4::IDENTITY,
        Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0)),
    ];
    let attributes = SkinningAttributes {
        joints: vec![[0, 1, 0, 0], [1, 0, 0, 0], [1, 1, 0, 0]],
        weights: vec![
            [0.0, 1.0, 0.0, 0.0],
            [0.25, 0.75, 0.0, 0.0],
            [0.5, 0.5, 0.0, 0.0],
        ],
    };

    let mut registry = GpuSkinningRegistry::new();
    registry.register_skin(MeshId::new(7), bones.clone());
    assert!(registry.register_skin_attributes(MeshId::new(7), VERTEX_COUNT, attributes.clone()));
    registry.ensure_layout();

    let slot = registry.slot(MeshId::new(7)).expect("槽位必须存在");
    assert_eq!(slot.joint_count, 2);
    assert_eq!(slot.flags(), 1, "只有蒙皮位应被置起");
    let joints = registry.pack_joints();
    assert_eq!(joints.len(), slot.joint_count as usize * 16);

    // 着色器公式：world = Σ joints[joint_base + joints[i][k]] * vec4(pos, 1) * w
    let skinned = cpu_skin(&geometry, &attributes, &bones);
    for vertex in 0..VERTEX_COUNT as usize {
        let (indices, weights) = (attributes.joints[vertex], attributes.weights[vertex]);
        let mut blended = Vec3::ZERO;
        for (index, weight) in indices.iter().zip(weights.iter()) {
            if *weight == 0.0 {
                continue;
            }
            let matrix = joint_at(&joints, slot.joint_base + u32::from(*index));
            let position = geometry.positions[vertex];
            let transformed = matrix.mul_vec4(scenekit_math::Vec4::new(
                position.x, position.y, position.z, 1.0,
            ));
            blended += Vec3::new(transformed.x, transformed.y, transformed.z) * *weight;
        }
        assert!(
            (skinned.positions[vertex] - blended).length() < 1.0e-6,
            "顶点 {vertex} 的蒙皮对拍失败：{:?} vs {:?}",
            skinned.positions[vertex],
            blended
        );
    }
}

#[test]
fn layout_is_contiguous_and_rebuilt_after_shape_changes() {
    let mut registry = GpuSkinningRegistry::new();
    let first = MeshId::new(1);
    let second = MeshId::new(2);
    registry.register_skin(first, vec![Mat4::IDENTITY; 3]);
    registry.register_skin(second, vec![Mat4::IDENTITY; 5]);
    let attributes = SkinningAttributes {
        joints: vec![[0, 0, 0, 0]; 2],
        weights: vec![[1.0, 0.0, 0.0, 0.0]; 2],
    };
    assert!(registry.register_skin_attributes(first, 2, attributes.clone()));
    assert!(registry.register_skin_attributes(second, 2, attributes));
    registry.ensure_layout();

    let first_slot = registry.slot(first).expect("first slot");
    let second_slot = registry.slot(second).expect("second slot");
    assert_eq!(first_slot.joint_base, 0);
    assert_eq!(second_slot.joint_base, first_slot.joint_count);
    assert_eq!(
        registry.demand().joints,
        first_slot.joint_count + second_slot.joint_count
    );

    // 形状变化必须推进版本号，morph 增量才会被重新上传。
    let before = registry.revision();
    registry.register_morph_geometry(second, 2, &[MorphTarget::new("a".to_owned())]);
    let demand = registry.demand();
    assert!(demand.joints > 0);
    assert!(registry.revision() > before, "重算槽位必须推进版本号");
}

#[test]
fn bones_without_attributes_do_not_enable_joint_blending() {
    // 全零权重会把顶点压到原点：没有逐顶点属性时 JOINTS 位必须保持关闭。
    let mesh_id = MeshId::new(11);
    let mut registry = GpuSkinningRegistry::new();
    registry.register_skin(mesh_id, vec![Mat4::IDENTITY; 4]);
    registry.ensure_layout();
    let slot = registry.slot(mesh_id).expect("槽位必须存在");
    assert_eq!(slot.flags(), 0);
    assert!(!slot.is_skinned());
    assert_eq!(registry.demand().joints, 0);
}

#[test]
fn skin_slot_offsets_survive_unregistering_a_mesh() {
    let first = MeshId::new(1);
    let second = MeshId::new(2);
    let mut registry = GpuSkinningRegistry::new();
    let attributes = SkinningAttributes {
        joints: vec![[0, 0, 0, 0]; 2],
        weights: vec![[1.0, 0.0, 0.0, 0.0]; 2],
    };
    registry.register_skin(first, vec![Mat4::IDENTITY; 2]);
    registry.register_skin(second, vec![Mat4::IDENTITY; 3]);
    assert!(registry.register_skin_attributes(first, 2, attributes.clone()));
    assert!(registry.register_skin_attributes(second, 2, attributes));
    registry.unregister_mesh(first);
    registry.ensure_layout();
    let slot = registry.slot(second).expect("second slot");
    assert_eq!(slot.joint_base, 0, "重装箱后基址必须连续");
    assert_eq!(registry.demand().joints, 3);
}

#[test]
fn demand_empty_check() {
    let mut registry = GpuSkinningRegistry::new();
    assert!(registry.demand().is_empty());
    registry.register_morph_targets(MeshId::new(3), vec![0.5]);
    assert!(!registry.demand().is_empty());
}
