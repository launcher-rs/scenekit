//! GPU 蒙皮 + 变形的上传权威。
//!
//! `GpuSkinningRegistry` 持有每个网格的关节矩阵、每顶点和加权属性、morph
//! 增量与 morph 权重，并把它们线性装箱进三只全局只读存储缓冲
//! （`SkinStorage`）。着色器按 object uniform 里的 `SkinBlock` 基址偏移取用，
//! 因此蒙皮不需要额外的绑定组。
//!
//! CPU 回退方案（`scenekit_mesh::skin::{cpu_skin, apply_morph}`）与这里的
//! 索引公式逐目标一致，是无头测试的对拍基准。

use std::collections::BTreeMap;

use scenekit_core::MeshId;
use scenekit_math::Mat4;
use scenekit_mesh::{MorphTarget, SkinningAttributes};

/// 每个关节矩阵在存储缓冲中占用的字节数（`mat4x4<f32>`）。
pub const SKIN_JOINT_BYTES: u64 = 64;
/// 每个 morph 增量元素占用的字节数（`vec3<f32>`，按 16 字节对齐补位）。
pub const SKIN_DELTA_BYTES: u64 = 16;
/// 每个 morph 权重占用的字节数（`f32`）。
pub const SKIN_WEIGHT_BYTES: u64 = 4;

/// 单网格在皮肤存储中的槽位偏移。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkinSlot {
    /// 关节矩阵起始索引。
    pub joint_base: u32,
    /// 关节矩阵数量。
    pub joint_count: u32,
    /// morph 增量起始索引（元素计）。
    pub morph_base: u32,
    /// morph 权重起始索引。
    pub weight_base: u32,
    /// 已上传的权重槽位数。
    pub weight_count: u32,
    /// 顶点数量，决定每目标的增量跨度。
    pub vertex_count: u32,
    /// 已上传的 morph 目标数量。
    pub morph_count: u32,
}

impl SkinSlot {
    /// 返回该网格占用的 morph 增量元素数：每目标 `2 × 顶点数`（位置后接法线）。
    #[inline]
    pub const fn delta_elements(&self) -> u32 {
        self.morph_count * self.vertex_count * 2
    }

    /// 返回是否应使用带关节混合的顶点入口点。
    #[inline]
    pub const fn is_skinned(&self) -> bool {
        self.joint_count > 0
    }

    /// 返回该槽位是否携带 morph 变形。
    #[inline]
    pub const fn has_morph(&self) -> bool {
        self.morph_count > 0
    }

    /// 返回 `SkinBlock::flags` 位掩码。
    pub const fn flags(&self) -> u32 {
        let mut flags = 0;
        if self.joint_count > 0 {
            flags |= SKIN_FLAG_JOINTS;
        }
        if self.morph_count > 0 {
            flags |= SKIN_FLAG_MORPH;
        }
        flags
    }
}

/// `SkinSlot::flags` 位：关节矩阵混合有效（对应 WGSL 的 `SKIN_FLAG_JOINTS`）。
pub const SKIN_FLAG_JOINTS: u32 = 1;
/// `SkinSlot::flags` 位：morph 增量有效（对应 WGSL 的 `SKIN_FLAG_MORPH`）。
pub const SKIN_FLAG_MORPH: u32 = 2;

/// 重建布局所需的存储容量。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkinDemand {
    /// 关节矩阵元素数。
    pub joints: u32,
    /// morph 增量元素数。
    pub deltas: u32,
    /// morph 权重元素数。
    pub weights: u32,
}

impl SkinDemand {
    /// 返回是否没有任何需要上传的皮肤数据。
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.joints == 0 && self.deltas == 0 && self.weights == 0
    }
}

/// 渲染器拥有的每网格 GPU 蒙皮状态。
#[derive(Default)]
pub struct GpuSkinningRegistry {
    joints: BTreeMap<MeshId, Vec<Mat4>>,
    morph_weights: BTreeMap<MeshId, Vec<f32>>,
    attributes: BTreeMap<MeshId, SkinningAttributes>,
    morph_geometry: BTreeMap<MeshId, Vec<MorphTarget>>,
    vertex_counts: BTreeMap<MeshId, u32>,
    layout: BTreeMap<MeshId, SkinSlot>,
    layout_dirty: bool,
    revision: u64,
}

impl GpuSkinningRegistry {
    /// 创建空的注册表。
    pub const fn new() -> Self {
        Self {
            joints: BTreeMap::new(),
            morph_weights: BTreeMap::new(),
            attributes: BTreeMap::new(),
            morph_geometry: BTreeMap::new(),
            vertex_counts: BTreeMap::new(),
            layout: BTreeMap::new(),
            layout_dirty: false,
            revision: 0,
        }
    }

    /// 注册（或替换）`mesh_id` 的骨骼矩阵缓冲区。
    pub fn register_skin(&mut self, mesh_id: MeshId, bones: Vec<Mat4>) {
        self.joints.insert(mesh_id, bones);
        self.layout_dirty = true;
    }

    /// 更新 `mesh_id` 的骨骼矩阵缓冲区。如果网格没有已注册的蒙皮则返回 `false`。
    pub fn update_bone_matrices(&mut self, mesh_id: MeshId, bones: &[Mat4]) -> bool {
        let Some(slot) = self.joints.get_mut(&mesh_id) else {
            return false;
        };
        let resized = slot.len() != bones.len();
        slot.clear();
        slot.extend_from_slice(bones);
        if resized {
            self.layout_dirty = true;
        }
        true
    }

    /// 注销 `mesh_id` 的蒙皮。
    pub fn unregister_skin(&mut self, mesh_id: MeshId) -> bool {
        let removed = self.joints.remove(&mesh_id).is_some();
        self.layout_dirty = true;
        removed
    }

    /// 注册（或替换）`mesh_id` 的变形权重缓冲区。
    pub fn register_morph_targets(&mut self, mesh_id: MeshId, weights: Vec<f32>) {
        self.morph_weights.insert(mesh_id, weights);
        self.layout_dirty = true;
    }

    /// 更新 `mesh_id` 的变形权重缓冲区。
    pub fn update_morph_weights(&mut self, mesh_id: MeshId, weights: &[f32]) -> bool {
        let Some(slot) = self.morph_weights.get_mut(&mesh_id) else {
            return false;
        };
        let resized = slot.len() != weights.len();
        slot.clear();
        slot.extend_from_slice(weights);
        if resized {
            self.layout_dirty = true;
        }
        true
    }

    /// 注销 `mesh_id` 的变形权重。
    pub fn unregister_morph(&mut self, mesh_id: MeshId) -> bool {
        let removed = self.morph_weights.remove(&mesh_id).is_some();
        self.layout_dirty = true;
        removed
    }

    /// 返回 `mesh_id` 的骨骼矩阵切片（如果已注册）。
    #[inline]
    pub fn bones(&self, mesh_id: MeshId) -> Option<&[Mat4]> {
        self.joints.get(&mesh_id).map(|v| v.as_slice())
    }

    /// 返回 `mesh_id` 的变形权重切片（如果已注册）。
    #[inline]
    pub fn morph_weights(&self, mesh_id: MeshId) -> Option<&[f32]> {
        self.morph_weights.get(&mesh_id).map(|v| v.as_slice())
    }

    /// 返回 `mesh_id` 是否有已注册的蒙皮。
    #[inline]
    pub fn has_skin(&self, mesh_id: MeshId) -> bool {
        self.joints.contains_key(&mesh_id)
    }

    /// 返回 `mesh_id` 是否有已注册的变形权重。
    #[inline]
    pub fn has_morph(&self, mesh_id: MeshId) -> bool {
        self.morph_weights.contains_key(&mesh_id)
    }

    /// 返回已注册的蒙皮数量。
    #[inline]
    pub fn skin_count(&self) -> usize {
        self.joints.len()
    }

    /// 返回已注册的变形权重堆栈数量。
    #[inline]
    pub fn morph_count(&self) -> usize {
        self.morph_weights.len()
    }

    /// 注册（或替换）`mesh_id` 的每顶点关节索引与权重属性。
    ///
    /// 属性长度必须与顶点数一致，否则返回 `false` 且不改动已有数据。
    pub fn register_skin_attributes(
        &mut self,
        mesh_id: MeshId,
        vertex_count: u32,
        attributes: SkinningAttributes,
    ) -> bool {
        if !attributes.matches(vertex_count as usize) {
            return false;
        }
        self.vertex_counts.insert(mesh_id, vertex_count);
        self.attributes.insert(mesh_id, attributes);
        self.layout_dirty = true;
        true
    }

    /// 返回 `mesh_id` 的每顶点蒙皮属性。
    #[inline]
    pub fn skin_attributes(&self, mesh_id: MeshId) -> Option<&SkinningAttributes> {
        self.attributes.get(&mesh_id)
    }

    /// 注册（或替换）`mesh_id` 的 morph 目标增量。
    ///
    /// 每目标的增量按 `vertex_count` 截断：glTF 允许目标数组比基几何更短，
    /// 多出来的部分在着色器里按零处理。
    ///
    /// 目标顺序原样保留：空增量的目标仍然占位，因为权重按同一索引寻址
    /// （`weights[i]` 对应 `targets[i]`），压缩列表会让后续目标集体错位。
    pub fn register_morph_geometry(
        &mut self,
        mesh_id: MeshId,
        vertex_count: u32,
        targets: &[MorphTarget],
    ) -> bool {
        let limit = vertex_count as usize;
        let stored: Vec<MorphTarget> = targets
            .iter()
            .map(|target| {
                let mut trimmed = target.clone();
                trimmed.positions_delta.truncate(limit);
                trimmed.normals_delta.truncate(limit);
                trimmed
            })
            .collect();
        let uploaded = !stored.is_empty();
        self.vertex_counts.insert(mesh_id, vertex_count);
        if uploaded {
            self.morph_geometry.insert(mesh_id, stored);
        } else {
            self.morph_geometry.remove(&mesh_id);
        }
        self.layout_dirty = true;
        uploaded
    }

    /// 注销 `mesh_id` 的 morph 增量。
    pub fn unregister_morph_geometry(&mut self, mesh_id: MeshId) -> bool {
        let removed = self.morph_geometry.remove(&mesh_id).is_some();
        self.layout_dirty = true;
        removed
    }

    /// 注销 `mesh_id` 的全部皮肤状态（骨骼、属性、增量与权重）。
    pub fn unregister_mesh(&mut self, mesh_id: MeshId) {
        self.joints.remove(&mesh_id);
        self.morph_weights.remove(&mesh_id);
        self.attributes.remove(&mesh_id);
        self.morph_geometry.remove(&mesh_id);
        self.vertex_counts.remove(&mesh_id);
        self.layout_dirty = true;
    }

    /// 清空全部皮肤状态。
    pub fn clear(&mut self) {
        self.joints.clear();
        self.morph_weights.clear();
        self.attributes.clear();
        self.morph_geometry.clear();
        self.vertex_counts.clear();
        self.layout.clear();
        self.layout_dirty = true;
    }

    /// 返回 `mesh_id` 是否有已注册的蒙皮属性。
    #[inline]
    pub fn has_skin_attributes(&self, mesh_id: MeshId) -> bool {
        self.attributes.contains_key(&mesh_id)
    }

    /// 返回 `mesh_id` 是否有已上传的 morph 增量。
    #[inline]
    pub fn has_morph_geometry(&self, mesh_id: MeshId) -> bool {
        self.morph_geometry.contains_key(&mesh_id)
    }

    /// 返回 `mesh_id` 在皮肤存储中的槽位（若有）。
    #[inline]
    pub fn slot(&self, mesh_id: MeshId) -> Option<SkinSlot> {
        self.layout.get(&mesh_id).copied()
    }

    /// 返回重建布局后各存储缓冲需要的元素数。
    pub fn demand(&mut self) -> SkinDemand {
        self.ensure_layout();
        let mut demand = SkinDemand::default();
        for slot in self.layout.values() {
            demand.joints += slot.joint_count;
            demand.deltas += slot.delta_elements();
            demand.weights += slot.weight_count;
        }
        demand
    }

    /// 打包全部关节矩阵为列主序 `f32` 流，顺序与槽位一致。
    pub fn pack_joints(&mut self) -> Vec<f32> {
        self.ensure_layout();
        let mut out = Vec::new();
        for (mesh_id, slot) in &self.layout {
            let bones = self
                .joints
                .get(mesh_id)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            for index in 0..slot.joint_count as usize {
                push_matrix(
                    &mut out,
                    bones.get(index).copied().unwrap_or(Mat4::IDENTITY),
                );
            }
        }
        out
    }

    /// 打包全部 morph 增量为 `vec3` 元素流（每元素 4 个 f32，第 4 个补零）。
    pub fn pack_morph_deltas(&mut self) -> Vec<f32> {
        self.ensure_layout();
        let mut out = Vec::new();
        for (mesh_id, slot) in &self.layout {
            let Some(targets) = self.morph_geometry.get(mesh_id) else {
                continue;
            };
            for target in targets.iter().take(slot.morph_count as usize) {
                for index in 0..slot.vertex_count as usize {
                    push_vec3(&mut out, target.positions_delta.get(index).copied());
                }
                for index in 0..slot.vertex_count as usize {
                    push_vec3(&mut out, target.normals_delta.get(index).copied());
                }
            }
        }
        out
    }

    /// 打包全部 morph 权重，顺序与槽位一致。
    pub fn pack_morph_weights(&mut self) -> Vec<f32> {
        self.ensure_layout();
        let mut out = Vec::new();
        for (mesh_id, slot) in &self.layout {
            let weights = self
                .morph_weights
                .get(mesh_id)
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            for index in 0..slot.weight_count as usize {
                out.push(weights.get(index).copied().unwrap_or(0.0));
            }
        }
        out
    }

    /// 标记布局过期；下一次读取时重算槽位。
    pub fn invalidate_layout(&mut self) {
        self.layout_dirty = true;
    }

    /// 在需要时重算槽位布局。
    pub fn ensure_layout(&mut self) {
        if !self.layout_dirty {
            return;
        }
        self.rebuild_layout();
    }

    /// 按 `MeshId` 顺序线性装箱三类数据，因此每类缓冲的已用区间是连续的。
    fn rebuild_layout(&mut self) {
        let mut meshes: Vec<MeshId> = self
            .joints
            .keys()
            .chain(self.morph_weights.keys())
            .chain(self.morph_geometry.keys())
            .copied()
            .collect();
        meshes.sort_unstable();
        meshes.dedup();
        self.layout.clear();
        let (mut joint_base, mut morph_base, mut weight_base) = (0_u32, 0_u32, 0_u32);
        for mesh_id in meshes {
            // 没有逐顶点关节/权重属性就没法混合：骨骼矩阵仍留在注册表里，但
            // 着色器不会拿到 JOINTS 位，避免全零权重把顶点压到原点。
            let has_attributes = self.attributes.contains_key(&mesh_id);
            let joint_count = if has_attributes {
                self.joints
                    .get(&mesh_id)
                    .map(|bones| bones.len() as u32)
                    .unwrap_or(0)
            } else {
                0
            };
            let morph_count = self
                .morph_geometry
                .get(&mesh_id)
                .map(|targets| targets.len() as u32)
                .unwrap_or(0);
            let vertex_count = self.vertex_counts.get(&mesh_id).copied().unwrap_or(0);
            let weight_count = self
                .morph_weights
                .get(&mesh_id)
                .map(|weights| weights.len() as u32)
                .unwrap_or(0);
            // 没有顶点数就无法按 `target * vertex_count + vertex` 定位增量。
            let morph_count = if vertex_count == 0 { 0 } else { morph_count };
            // 权重区至少覆盖已上传的目标数，多出的权重仍可按名寻址。
            let weight_count = morph_count.max(weight_count);
            let slot = SkinSlot {
                joint_base,
                joint_count,
                morph_base,
                weight_base,
                weight_count,
                vertex_count,
                morph_count,
            };
            joint_base += joint_count;
            morph_base += slot.delta_elements();
            weight_base += weight_count;
            self.layout.insert(mesh_id, slot);
        }
        self.layout_dirty = false;
        self.revision += 1;
    }

    /// 返回布局版本号；每次重算槽位都会推进，供渲染器判断增量缓冲是否过期。
    #[inline]
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

/// 以列主序写入 `mat4x4<f32>`。
fn push_matrix(out: &mut Vec<f32>, matrix: Mat4) {
    for column in matrix.cols {
        out.extend_from_slice(&[column.x, column.y, column.z, column.w]);
    }
}

/// 以 16 字节对齐写入 `vec3<f32>`，缺失的增量补零。
fn push_vec3(out: &mut Vec<f32>, value: Option<scenekit_math::Vec3>) {
    let value = value.unwrap_or(scenekit_math::Vec3::ZERO);
    out.extend_from_slice(&[value.x, value.y, value.z, 0.0]);
}

/// 皮肤数据的起始容量（元素计）。
const SKIN_JOINT_MIN: u32 = 256;
/// 见 [`SKIN_JOINT_MIN`]。
const SKIN_DELTA_MIN: u32 = 4096;
/// 见 [`SKIN_JOINT_MIN`]。
const SKIN_WEIGHT_MIN: u32 = 512;

/// 全局皮肤存储：所有网格共用的三只只读存储缓冲。
///
/// 顶点阶段只读满足 WebGPU 对顶点存储缓冲的限制，也避开 WebGL 后端不支持
/// 可写存储缓冲的问题。缓冲绑在 `@group(0) @binding(1/2/3)`，逐绘制的基址由
/// object uniform 提供，因此不需要第 5 个绑定组。
#[derive(Debug)]
pub struct SkinStorage {
    joints: wgpu::Buffer,
    deltas: wgpu::Buffer,
    weights: wgpu::Buffer,
    joint_capacity: u32,
    delta_capacity: u32,
    weight_capacity: u32,
}

impl SkinStorage {
    /// 以最小容量创建存储。
    pub fn new(device: &wgpu::Device) -> Self {
        let mut this = Self {
            joints: storage_buffer(device, "scenekit.skin.joints", 0),
            deltas: storage_buffer(device, "scenekit.skin.deltas", 0),
            weights: storage_buffer(device, "scenekit.skin.weights", 0),
            joint_capacity: 0,
            delta_capacity: 0,
            weight_capacity: 0,
        };
        this.grow(
            device,
            SkinDemand {
                joints: SKIN_JOINT_MIN,
                deltas: SKIN_DELTA_MIN,
                weights: SKIN_WEIGHT_MIN,
            },
        );
        this
    }

    /// 返回当前容量是否足以容纳 `demand`。
    #[inline]
    pub fn fits(&self, demand: SkinDemand) -> bool {
        self.joint_capacity >= demand.joints
            && self.delta_capacity >= demand.deltas
            && self.weight_capacity >= demand.weights
    }

    /// 扩容到至少 `demand`，返回是否真的重建了缓冲。
    pub fn grow(&mut self, device: &wgpu::Device, demand: SkinDemand) -> bool {
        let joints = grown_capacity(self.joint_capacity.max(SKIN_JOINT_MIN), demand.joints);
        let deltas = grown_capacity(self.delta_capacity.max(SKIN_DELTA_MIN), demand.deltas);
        let weights = grown_capacity(self.weight_capacity.max(SKIN_WEIGHT_MIN), demand.weights);
        if joints == self.joint_capacity
            && deltas == self.delta_capacity
            && weights == self.weight_capacity
        {
            return false;
        }
        self.joint_capacity = joints;
        self.delta_capacity = deltas;
        self.weight_capacity = weights;
        self.joints = storage_buffer(
            device,
            "scenekit.skin.joints",
            u64::from(joints) * SKIN_JOINT_BYTES,
        );
        self.deltas = storage_buffer(
            device,
            "scenekit.skin.deltas",
            u64::from(deltas) * SKIN_DELTA_BYTES,
        );
        self.weights = storage_buffer(
            device,
            "scenekit.skin.weights",
            u64::from(weights) * SKIN_WEIGHT_BYTES,
        );
        true
    }

    /// 构建包含帧 uniform 与三只存储缓冲的 group 0 绑定组。
    pub fn frame_bind_group(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        frame: &wgpu::Buffer,
        frame_bytes: usize,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scenekit.frame.bind_group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: frame,
                        offset: 0,
                        size: wgpu::BufferSize::new(frame_bytes as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.joints.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.deltas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.weights.as_entire_binding(),
                },
            ],
        })
    }

    /// 上传关节矩阵流；超出已用区间的容量保持上一帧内容。
    pub fn write_joints(&self, queue: &wgpu::Queue, values: &[f32]) {
        if !values.is_empty() {
            queue.write_buffer(&self.joints, 0, bytemuck::cast_slice(values));
        }
    }

    /// 上传 morph 增量流。
    pub fn write_deltas(&self, queue: &wgpu::Queue, values: &[f32]) {
        if !values.is_empty() {
            queue.write_buffer(&self.deltas, 0, bytemuck::cast_slice(values));
        }
    }

    /// 上传 morph 权重流。
    pub fn write_weights(&self, queue: &wgpu::Queue, values: &[f32]) {
        if !values.is_empty() {
            queue.write_buffer(&self.weights, 0, bytemuck::cast_slice(values));
        }
    }
}

/// 从 `current` 起步，翻倍到至少 `need`。
fn grown_capacity(current: u32, need: u32) -> u32 {
    let mut capacity = current;
    while capacity < need {
        capacity = capacity.saturating_mul(2).max(1);
    }
    capacity
}

fn storage_buffer(device: &wgpu::Device, label: &'static str, bytes: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.max(4),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// 渲染器蒙皮顶点路径所使用的 WGSL 声明，供宿主复用同一套绑定约定。
///
/// 这些声明与 `shaders/mesh_color.wgsl` 中的 `vs_main_skinned` 一致：关节与
/// morph 数据放在 group 0 的只读存储缓冲里，逐绘制的基址偏移来自 group 1 的
/// object uniform（`SkinBlock`）。蒙皮变体是同一模块里的第二个入口点，因为
/// naga 没有预处理器，`SKINNING` 之类的 define 无法展开。
pub const SKINNING_WGSL: &str = r#"// 全局皮肤存储：绑定在 group 0，逐绘制基址偏移来自 object uniform。
@group(0) @binding(1) var<storage, read> skin_joints: array<mat4x4<f32>>;
@group(0) @binding(2) var<storage, read> skin_morph_deltas: array<vec3<f32>>;
@group(0) @binding(3) var<storage, read> skin_morph_weights: array<f32>;

const SKIN_FLAG_JOINTS: u32 = 1u;
const SKIN_FLAG_MORPH: u32 = 2u;

// 关节矩阵已是 world * inverse_bind，因此权重和直接给出世界位置。
fn skin_position(
    in_pos: vec3<f32>,
    joint_base: u32,
    joint_indices: vec4<u32>,
    influences: vec4<f32>,
) -> vec4<f32> {
    var blended = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    for (var k: u32 = 0u; k < 4u; k = k + 1u) {
        blended = blended + skin_joints[joint_base + joint_indices[k]] * vec4<f32>(in_pos, 1.0) * influences[k];
    }
    return blended;
}

// 法线按方向（w = 0）变换，与 cpu_skin 一样不做齐次除法。
fn skin_normal(
    in_normal: vec3<f32>,
    joint_base: u32,
    joint_indices: vec4<u32>,
    influences: vec4<f32>,
) -> vec3<f32> {
    var blended = vec3<f32>(0.0, 0.0, 0.0);
    for (var k: u32 = 0u; k < 4u; k = k + 1u) {
        blended = blended + (skin_joints[joint_base + joint_indices[k]] * vec4<f32>(in_normal, 0.0)).xyz * influences[k];
    }
    return blended;
}
"#;
