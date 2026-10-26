use std::string::String;
use std::vec::Vec;

use scenekit_core::{Color, MaterialId, TextureId};
use scenekit_material::{PbrMaterial, PhysicalMaterial};
use scenekit_math::Vec3;

/// 单位材质字段的钳制区间（metallic、roughness、sheen……）。
pub const MATERIAL_UNIT_MAX: f32 = 1.0;

/// 折射率的钳制区间（下界 [`MATERIAL_IOR_MIN`]，上界为最大值）。
pub const MATERIAL_IOR_MIN: f32 = 1.0;
/// IOR 的上限钳制。
pub const MATERIAL_IOR_MAX: f32 = 2.5;

/// 保留的材质变更条目上限。
pub const MATERIAL_LOG_DEFAULT_CAP: usize = 128;

/// 可写的 PBR 基础字段，其值由 [`apply_pbr_field`] 预先钳制。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PbrField {
    /// 显示名称。
    Name(String),
    /// 线性 RGBA 下的基础颜色。
    AlbedoColor(Color),
    /// 金属度，范围 `0..=1`。
    Metallic(f32),
    /// 粗糙度，范围 `0..=1`。
    Roughness(f32),
    /// 线性空间下的自发光 RGB。
    Emissive(Vec3),
    /// 双面渲染标志。
    DoubleSided(bool),
}

/// [`PbrMaterial`] 上可指派的纹理槽位。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TextureSlot {
    /// 基础颜色纹理。
    Albedo,
    /// 打包的金属-粗糙度纹理。
    MetallicRoughness,
    /// 切线空间法线贴图。
    Normal,
    /// 环境光遮蔽纹理。
    Occlusion,
    /// 自发光遮罩/颜色纹理。
    Emissive,
}

/// 指派一个纹理（`None` 清空该槽位），返回变更标签。
pub fn assign_texture(
    material: &mut PbrMaterial,
    slot: TextureSlot,
    texture: Option<TextureId>,
) -> &'static str {
    match slot {
        TextureSlot::Albedo => {
            material.albedo_texture = texture;
            "assign_pbr_albedo_texture"
        }
        TextureSlot::MetallicRoughness => {
            material.metallic_roughness_texture = texture;
            "assign_pbr_metallic_roughness_texture"
        }
        TextureSlot::Normal => {
            material.normal_texture = texture;
            "assign_pbr_normal_texture"
        }
        TextureSlot::Occlusion => {
            material.occlusion_texture = texture;
            "assign_pbr_occlusion_texture"
        }
        TextureSlot::Emissive => {
            material.emissive_texture = texture;
            "assign_pbr_emissive_texture"
        }
    }
}

/// 可写的物理扩展字段（[`PhysicalMaterial`]）。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PhysicalField {
    /// 清漆层强度，范围 `0..=1`。
    Clearcoat(f32),
    /// 织物光泽强度，范围 `0..=1`。
    Sheen(f32),
    /// 玻璃透射，范围 `0..=1`。
    Transmission(f32),
    /// 折射率，范围 `[1.0, 2.5]`。
    Ior(f32),
    /// 薄膜虹彩，范围 `0..=1`。
    Iridescence(f32),
}

/// 带编辑器钳制写入一个 PBR 字段，返回变更标签。
pub fn apply_pbr_field(material: &mut PbrMaterial, field: PbrField) -> &'static str {
    match field {
        PbrField::Name(name) => {
            material.name = name;
            "set_material_name"
        }
        PbrField::AlbedoColor(color) => {
            material.albedo = color;
            "set_material_albedo"
        }
        PbrField::Metallic(value) => {
            material.metallic = value.clamp(0.0, MATERIAL_UNIT_MAX);
            "set_material_metallic"
        }
        PbrField::Roughness(value) => {
            material.roughness = value.clamp(0.0, MATERIAL_UNIT_MAX);
            "set_material_roughness"
        }
        PbrField::Emissive(emissive) => {
            material.emissive = emissive;
            "set_material_emissive"
        }
        PbrField::DoubleSided(double_sided) => {
            material.double_sided = double_sided;
            "set_material_double_sided"
        }
    }
}

/// 带编辑器钳制写入一个物理扩展字段。
pub fn apply_physical_field(material: &mut PhysicalMaterial, field: PhysicalField) -> &'static str {
    match field {
        PhysicalField::Clearcoat(value) => {
            material.clearcoat = value.clamp(0.0, MATERIAL_UNIT_MAX);
            "set_physical_clearcoat"
        }
        PhysicalField::Sheen(value) => {
            material.sheen = value.clamp(0.0, MATERIAL_UNIT_MAX);
            "set_physical_sheen"
        }
        PhysicalField::Transmission(value) => {
            material.transmission = value.clamp(0.0, MATERIAL_UNIT_MAX);
            "set_physical_transmission"
        }
        PhysicalField::Ior(value) => {
            material.ior = value.clamp(MATERIAL_IOR_MIN, MATERIAL_IOR_MAX);
            "set_physical_ior"
        }
        PhysicalField::Iridescence(value) => {
            material.iridescence = value.clamp(0.0, MATERIAL_UNIT_MAX);
            "set_physical_iridescence"
        }
    }
}

/// 一行材质变更：所属材质加上动作标签。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialChange {
    /// 该编辑所触及的材质。
    pub material: MaterialId,
    /// 来自 apply 函数的稳定动作标签。
    pub label: &'static str,
}

/// 有界的材质编辑变更日志。
///
/// 材质存放在宿主的资源存储中，因此——不同于图编辑——撤销的接线由宿主负责；
/// 此日志的存在，是让宿主界面能够按材质显示并重放材质面板所做的改动。
#[derive(Clone, Debug, Default)]
pub struct MaterialEditorLog {
    changes: Vec<MaterialChange>,
    cap: usize,
}

impl MaterialEditorLog {
    /// 保留 [`MATERIAL_LOG_DEFAULT_CAP`] 条的日志。
    pub fn new() -> Self {
        Self::with_capacity(MATERIAL_LOG_DEFAULT_CAP)
    }

    /// 自定义保留量的日志。
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            changes: Vec::new(),
            cap,
        }
    }

    /// 记录一次变更（超过上限时丢弃最旧的条目）。
    pub fn record(&mut self, material: MaterialId, label: &'static str) {
        self.changes.push(MaterialChange { material, label });
        if self.changes.len() > self.cap {
            self.changes.remove(0);
        }
    }

    /// 按应用顺序返回已记录的变更。
    pub fn changes(&self) -> &[MaterialChange] {
        &self.changes
    }

    /// 已记录变更的数量。
    pub fn len(&self) -> usize {
        self.changes.len()
    }

    /// 是否尚未记录任何变更。
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// 触及 `material` 的变更数。
    pub fn changes_for(&self, material: MaterialId) -> usize {
        self.changes
            .iter()
            .filter(|change| change.material == material)
            .count()
    }

    /// 清空日志（保存检查点）。
    pub fn clear(&mut self) {
        self.changes.clear();
    }
}
