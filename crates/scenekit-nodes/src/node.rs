use alloc::vec::Vec;
use core::fmt;

use crate::value::{NodeValue, NodeValueKind};

/// 单个节点输出的图内局部句柄。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ShaderNodeId(pub u32);

impl fmt::Display for ShaderNodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "node{}", self.0)
    }
}

/// 节点的一个输入端口：内联数据，或另一个节点的输出。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NodeInput {
    /// 读取另一个节点的输出。
    Node(ShaderNodeId),
    /// 内联常量（参与公共子表达式消除）。
    Value(NodeValue),
}

impl From<ShaderNodeId> for NodeInput {
    #[inline]
    fn from(id: ShaderNodeId) -> Self {
        Self::Node(id)
    }
}

impl From<NodeValue> for NodeInput {
    #[inline]
    fn from(value: NodeValue) -> Self {
        Self::Value(value)
    }
}

impl From<f32> for NodeInput {
    #[inline]
    fn from(value: f32) -> Self {
        Self::Value(NodeValue::float(value))
    }
}

/// 通过固定 varying 暴露给片元阶段的可渲染属性。
///
/// 属性位于顶点阶段，但每个读取它们的图都会对其插值，与 scenekit 渲染器的网格
/// 布局一致（`position`、`normal`、`uv`、顶点 `color` 和 `tangent`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum VertexAttribute {
    /// 局部空间的顶点位置。
    #[default]
    Position,
    /// 局部空间的顶点法线。
    Normal,
    /// 主纹理坐标。
    Uv,
    /// 切线向量，手性存放在 `w`。
    Tangent,
    /// 逐顶点颜色。
    Color,
}

impl VertexAttribute {
    /// 返回插值到片元阶段的值类型。
    #[inline]
    pub const fn value_kind(self) -> NodeValueKind {
        match self {
            Self::Position | Self::Normal => NodeValueKind::Vec3,
            Self::Uv => NodeValueKind::Vec2,
            Self::Tangent | Self::Color => NodeValueKind::Vec4,
        }
    }

    /// 返回两个后端共用的固定 varying 名称。
    #[inline]
    pub const fn varying_name(self) -> &'static str {
        match self {
            Self::Position => "v_position",
            Self::Normal => "v_normal",
            Self::Uv => "v_uv",
            Self::Tangent => "v_tangent",
            Self::Color => "v_color",
        }
    }
}

/// 以 uniform 形式暴露给节点图的只读实时 CPU 状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum UniformInput {
    /// 自程序启动以来经过的秒数。
    #[default]
    Time,
    /// 渲染分辨率，单位为像素（`x`、`y`）。
    Resolution,
    /// 世界空间的相机位置。
    CameraPosition,
    /// 实时材质基础色（线性 RGBA）。
    BaseColor,
    /// 实时材质自发光颜色（线性 RGB）。
    Emissive,
    /// 实时材质金属度。
    Metallic,
    /// 实时材质粗糙度。
    Roughness,
    /// alpha 测试阈值；未启用 alpha 测试时为负值。
    AlphaCutoff,
}

impl UniformInput {
    /// 返回 uniform 的值类型。
    #[inline]
    pub const fn value_kind(self) -> NodeValueKind {
        match self {
            Self::Time | Self::Metallic | Self::Roughness | Self::AlphaCutoff => {
                NodeValueKind::Float
            }
            Self::Resolution => NodeValueKind::Vec2,
            Self::CameraPosition | Self::Emissive => NodeValueKind::Vec3,
            Self::BaseColor => NodeValueKind::Vec4,
        }
    }

    /// 返回两个后端共用的标准启用名称。
    #[inline]
    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Time => "time",
            Self::Resolution => "resolution",
            Self::CameraPosition => "camera_position",
            Self::BaseColor => "material_base_color",
            Self::Emissive => "material_emissive",
            Self::Metallic => "material_metallic",
            Self::Roughness => "material_roughness",
            Self::AlphaCutoff => "material_alpha_cutoff",
        }
    }

    /// 返回该 uniform 在后处理图中是否可用。
    #[inline]
    pub const fn available_in_post(self) -> bool {
        matches!(self, Self::Time | Self::Resolution)
    }
}

/// `Lighting` 节点使用的表面着色求值方式。
///
/// 光照按渲染器上传的场景灯光求值（环境光 + 平行光 + 点光源贡献，与内置 v1
/// 预览着色一致），且仅在片元阶段可用。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum LightingStyle {
    /// 包裹式漫反射，含环境光与点光源贡献。
    #[default]
    Lambert,
    /// 漫反射之上由材质粗糙度驱动的 Blinn-Phong 高光。
    Phong,
    /// 离散卡通分档；参数为分档数量（`>= 2`）。
    Toon(u32),
}

impl LightingStyle {
    /// 在构造时校验分档参数。
    #[inline]
    pub const fn is_valid(self) -> bool {
        match self {
            Self::Lambert | Self::Phong => true,
            Self::Toon(bands) => bands >= 2,
        }
    }

    /// 返回两个后端共用的标准启用名称。
    #[inline]
    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Lambert => "scenekit_light_lambert",
            Self::Phong => "scenekit_light_phong",
            Self::Toon(_) => "scenekit_light_toon",
        }
    }
}

/// 材质图与后处理图都可用的色调映射算子。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ToneMapKind {
    /// 保持颜色不变。
    #[default]
    None,
    /// Reinhard 算子 `c / (1 + c)`。
    Reinhard,
    /// 受 ACES 启发的胶片曲线。
    Aces,
    /// 使用所存曝光值的指数曝光曲线。
    Exposure(f32),
}

impl ToneMapKind {
    /// 返回两个后端共用的启用名称。
    #[inline]
    pub const fn identifier(self) -> &'static str {
        match self {
            Self::None => "scenekit_tonemap_none",
            Self::Reinhard => "scenekit_tonemap_reinhard",
            Self::Aces => "scenekit_tonemap_aces",
            Self::Exposure(_) => "scenekit_tonemap_exposure",
        }
    }
}

/// `Fog` 节点使用的雾求值方式（仅片元阶段）。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FogStyle {
    /// 朝 `color` 混合的指数密度雾。
    Exponential {
        /// 雾密度系数。
        density: f32,
        /// 线性 RGB 空间的雾颜色。
        color: NodeValue,
    },
    /// 朝 `color` 混合的线性距离范围雾。
    Linear {
        /// 近端距离。
        near: f32,
        /// 远端距离。
        far: f32,
        /// 线性 RGB 空间的雾颜色。
        color: NodeValue,
    },
}

/// `Component` 节点的通道选择器。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ComponentIndex {
    /// `.x` 通道。
    #[default]
    X,
    /// `.y` 通道。
    Y,
    /// `.z` 通道。
    Z,
    /// `.w` 通道。
    W,
}

impl ComponentIndex {
    /// 返回零基的通道索引。
    #[inline]
    pub const fn index(self) -> u8 {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
            Self::W => 3,
        }
    }

    /// 返回两个后端共用的 swizzle 字母。
    #[inline]
    pub const fn letter(self) -> char {
        match self {
            Self::X => 'x',
            Self::Y => 'y',
            Self::Z => 'z',
            Self::W => 'w',
        }
    }
}

/// 节点类别在各阶段的可用性。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StageKind {
    /// 仅可用于材质片元阶段。
    FragmentOnly,
    /// 可用于材质的顶点与片元阶段。
    VertexFragment,
    /// 可用于材质片元阶段与后处理阶段。
    FragmentAndPost,
    /// 仅可用于后处理阶段。
    PostOnly,
    /// 处处可用，后处理图也不例外。
    Any,
}

impl StageKind {
    /// 返回在生成 `stage` 代码时该类别是否可用。
    #[inline]
    pub const fn allows(self, stage: Stage) -> bool {
        match stage {
            Stage::Vertex => matches!(self, Self::VertexFragment | Self::Any),
            Stage::Fragment => matches!(
                self,
                Self::VertexFragment | Self::FragmentAndPost | Self::FragmentOnly | Self::Any
            ),
            Stage::Post => matches!(self, Self::FragmentAndPost | Self::PostOnly | Self::Any),
        }
    }
}

/// 图所校验并生成代码的编译阶段。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Stage {
    /// 材质顶点阶段（位移表达式）。
    Vertex,
    /// 材质片元阶段。
    #[default]
    Fragment,
    /// 全屏后处理阶段。
    Post,
}

/// 一种节点类别：操作本身加上内联参数。
///
/// 带 float 载荷的类别按逐位精确的模式比较，使代码生成器能够确定性地
/// 合并节点。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ShaderNodeKind {
    // -- 数据 -----------------------------------------------------------------
    /// 内联常量。
    Constant(NodeValue),
    /// [`UniformInput`] 描述的实时 CPU uniform。
    Uniform(UniformInput),
    /// 插值后的网格属性（[`VertexAttribute`]）。
    Attribute(VertexAttribute),
    /// 插值后的世界空间位置。
    WorldPosition,
    /// 插值后的世界空间单位法线。
    WorldNormal,
    /// 由表面指向相机的单位方向。
    ViewDirection,
    /// 由片元坐标导出的屏幕 UV，范围 `0..=1`。
    ScreenUv,
    /// 读取后处理参数块的第 `index` 项（`0..=7`）。
    PostParam(u8),

    /// 使用 `uv` 输入采样材质纹理槽位 0。
    TextureSample,
    /// 把 float 输入广播为 `kind`。
    Splat(NodeValueKind),
    /// 从 vec2/3/4 输入中取出第 `index` 个分量。
    Component(ComponentIndex),

    // -- 数学 -----------------------------------------------------------------
    /// `a + b`（允许标量广播）。
    Add,
    /// `a - b`（允许标量广播）。
    Subtract,
    /// `a * b`（允许标量广播）。
    Multiply,
    /// `a / b`（允许标量广播）。
    Divide,
    /// `min(a, b)`（允许标量广播）。
    Min,
    /// `max(a, b)`（允许标量广播）。
    Max,
    /// `dot(a, b)`；两个输入必须在 `Vec2`..=`Vec4` 中一致。
    Dot,
    /// `cross(a, b)`；两个输入均为 `Vec3`。
    Cross,
    /// `length(v)`；输入为 `Vec2`..=`Vec4`。
    Length,
    /// `normalize(v)`。
    Normalize,
    /// `mix(a, b, t)`，其中 `t` 是 `0..=1` 内的 float。
    Mix,
    /// `clamp(x, lo, hi)`；所有输入共用同一类型。
    Clamp,
    /// `clamp(x, 0, 1)`。
    Saturate,
    /// `abs(x)`。
    Abs,
    /// `pow(x, exponent)`；两个输入均为 float。
    Power,
    /// `sin(x)`。
    Sin,
    /// `cos(x)`。
    Cos,
    /// `1 - x`（允许标量广播）。
    OneMinus,
    /// `fract(x)`。
    Fract,
    /// `floor(x)`。
    Floor,
    /// `step(edge, x)`；两个输入均为 float。
    Step,
    /// `smoothstep(edge0, edge1, x)`；所有输入均为 float。
    Smoothstep,
    /// 把 `x` 从一个区间线性重映射到另一个区间；所有输入均为 float。
    /// 输入依次为：`x`、`from_min`、`from_max`、`to_min`、`to_max`。
    Remap,
    /// 菲涅尔边缘系数 `pow(1 - |dot(n, view_dir)|, power)`。
    Fresnel(f32),

    // -- 颜色与光照 -----------------------------------------------------
    /// sRGB → 线性转换；输入为 `Vec3`。
    SrgbToLinear,
    /// 线性 → sRGB 转换；输入为 `Vec3`。
    LinearToSrgb,
    /// 场景光照求值（[`LightingStyle`]）。
    Lighting(LightingStyle),
    /// 色调映射求值（[`ToneMapKind`]）。
    ToneMap(ToneMapKind),
    /// 雾求值（[`FogStyle`]）。
    Fog(FogStyle),

    // -- 后处理阶段 ------------------------------------------------------
    /// 在 `uv` 输入处采样后处理源纹理。
    PostSource,
    /// 插值后的全屏通道 UV，范围 `0..=1`。
    PostUv,
}

impl ShaderNodeKind {
    /// 该类别的固定输入端口数量。
    #[inline]
    pub const fn port_count(&self) -> usize {
        match self {
            Self::Constant(_)
            | Self::Uniform(_)
            | Self::Attribute(_)
            | Self::WorldPosition
            | Self::WorldNormal
            | Self::ViewDirection
            | Self::ScreenUv
            | Self::PostParam(_) => 0,
            Self::PostUv => 0,
            Self::TextureSample
            | Self::Splat(_)
            | Self::Component(_)
            | Self::Length
            | Self::Normalize
            | Self::Saturate
            | Self::Abs
            | Self::Sin
            | Self::Cos
            | Self::OneMinus
            | Self::Fract
            | Self::Floor
            | Self::Fresnel(_)
            | Self::SrgbToLinear
            | Self::LinearToSrgb
            | Self::Lighting(_)
            | Self::ToneMap(_)
            | Self::Fog(_)
            | Self::PostSource => 1,
            Self::Add
            | Self::Subtract
            | Self::Multiply
            | Self::Divide
            | Self::Min
            | Self::Max
            | Self::Dot
            | Self::Cross
            | Self::Power
            | Self::Step => 2,
            Self::Mix | Self::Clamp | Self::Smoothstep => 3,
            Self::Remap => 5,
        }
    }

    /// 依据已解析的输入类型给出输出的值类型。
    pub fn output_kind(&self, inputs: &[NodeValueKind]) -> NodeValueKind {
        match self {
            Self::Constant(value) => value.kind(),
            Self::Uniform(uniform) => uniform.value_kind(),
            Self::Attribute(attribute) => attribute.value_kind(),
            Self::WorldPosition | Self::WorldNormal | Self::ViewDirection => NodeValueKind::Vec3,
            Self::ScreenUv | Self::PostUv => NodeValueKind::Vec2,
            Self::PostParam(_) => NodeValueKind::Float,
            Self::TextureSample | Self::PostSource => NodeValueKind::Vec4,
            Self::Splat(kind) => *kind,
            Self::Component(_) => NodeValueKind::Float,
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide | Self::Min | Self::Max => {
                broadcast_kind(inputs[0], inputs[1])
            }
            Self::Dot | Self::Length => NodeValueKind::Float,
            Self::Cross => NodeValueKind::Vec3,
            Self::Normalize => inputs[0],
            Self::Mix => inputs[0],
            Self::Clamp
            | Self::Saturate
            | Self::Abs
            | Self::OneMinus
            | Self::Fract
            | Self::Floor => inputs[0],
            Self::Power | Self::Sin | Self::Cos | Self::Step | Self::Smoothstep | Self::Remap => {
                NodeValueKind::Float
            }
            Self::Fresnel(_) => NodeValueKind::Float,
            Self::SrgbToLinear | Self::LinearToSrgb | Self::Lighting(_) | Self::ToneMap(_) => {
                NodeValueKind::Vec3
            }
            Self::Fog(_) => NodeValueKind::Vec3,
        }
    }

    /// 该类别的阶段可用性。
    #[inline]
    pub const fn stage_kind(&self) -> StageKind {
        match self {
            Self::Constant(_) => StageKind::Any,
            // uniform 走材质 UBO，而属性在顶点布局与片元 varying 之间形态不同——
            // 两者在后处理阶段都不做绑定。
            Self::Uniform(_) | Self::Attribute(_) => StageKind::VertexFragment,
            Self::PostSource | Self::PostParam(_) | Self::PostUv => StageKind::PostOnly,
            Self::WorldPosition
            | Self::WorldNormal
            | Self::ViewDirection
            | Self::ScreenUv
            | Self::TextureSample
            | Self::Fresnel(_)
            | Self::SrgbToLinear
            | Self::LinearToSrgb
            | Self::Lighting(_)
            | Self::Fog(_) => StageKind::FragmentOnly,
            Self::ToneMap(_) => StageKind::FragmentAndPost,
            _ => StageKind::Any,
        }
    }

    /// 每个端口固定的输入类型预期；`None` 表示类型灵活。
    #[inline]
    pub const fn input_expectation(&self, slot: usize) -> Option<NodeValueKind> {
        match self {
            Self::TextureSample | Self::PostSource if slot == 0 => Some(NodeValueKind::Vec2),
            Self::Cross | Self::Fresnel(_) => Some(NodeValueKind::Vec3),
            Self::Mix if slot == 2 => Some(NodeValueKind::Float),
            Self::Power | Self::Step | Self::Smoothstep | Self::Remap => Some(NodeValueKind::Float),
            _ => None,
        }
    }

    /// 返回两个后端渲染出的标准 op 标识符。
    pub const fn identifier(&self) -> &'static str {
        match self {
            Self::Constant(_) => "constant",
            Self::Uniform(_) => "uniform",
            Self::Attribute(_) => "attribute",
            Self::WorldPosition => "world_position",
            Self::WorldNormal => "world_normal",
            Self::ViewDirection => "view_direction",
            Self::ScreenUv => "screen_uv",
            Self::TextureSample => "texture_sample",
            Self::Splat(_) => "splat",
            Self::Component(_) => "component",
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Multiply => "multiply",
            Self::Divide => "divide",
            Self::Min => "min",
            Self::Max => "max",
            Self::Dot => "dot",
            Self::Cross => "cross",
            Self::Length => "length",
            Self::Normalize => "normalize",
            Self::Mix => "mix",
            Self::Clamp => "clamp",
            Self::Saturate => "saturate",
            Self::Abs => "abs",
            Self::Power => "power",
            Self::Sin => "sin",
            Self::Cos => "cos",
            Self::OneMinus => "one_minus",
            Self::Fract => "fract",
            Self::Floor => "floor",
            Self::Step => "step",
            Self::Smoothstep => "smoothstep",
            Self::Remap => "remap",
            Self::Fresnel(_) => "fresnel",
            Self::SrgbToLinear => "srgb_to_linear",
            Self::LinearToSrgb => "linear_to_srgb",
            Self::Lighting(_) => "lighting",
            Self::ToneMap(_) => "tonemap",
            Self::Fog(_) => "fog",
            Self::PostSource => "post_source",
            Self::PostParam(_) => "post_param",
            Self::PostUv => "post_uv",
        }
    }
}

/// 算术节点采用的广播规则：类型相同则原样通过，
/// 否则把 float 操作数广播到另一侧。
#[inline]
pub(crate) fn broadcast_kind(a: NodeValueKind, b: NodeValueKind) -> NodeValueKind {
    if a == b || !a.is_float() { a } else { b }
}

/// 一个图节点：类别加上已解析的输入。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ShaderNodeData {
    /// 目标句柄。
    pub id: ShaderNodeId,
    /// 操作与内联参数。
    pub kind: ShaderNodeKind,
    /// 输入（每个端口一项；较短的列表表示末尾端口未设置）。
    pub inputs: Vec<NodeInput>,
}

impl ShaderNodeData {
    /// 由类别和输入列表创建节点。
    #[inline]
    pub fn new(id: ShaderNodeId, kind: ShaderNodeKind, inputs: Vec<NodeInput>) -> Self {
        Self { id, kind, inputs }
    }

    /// 返回 `slot` 处的输入（若已设置）。
    #[inline]
    pub fn input(&self, slot: usize) -> Option<&NodeInput> {
        self.inputs.get(slot)
    }
}

impl fmt::Display for ShaderNodeData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.id, self.kind.identifier())
    }
}
