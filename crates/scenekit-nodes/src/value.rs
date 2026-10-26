use core::fmt;
use core::hash::{Hash, Hasher};

use scenekit_math::{Vec2, Vec3, Vec4};

/// 着色器节点产出的浮点节点值类型。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NodeValueKind {
    /// 32 位浮点数。
    #[default]
    Float,
    /// 双分量向量。
    Vec2,
    /// 三分量向量。
    Vec3,
    /// 四分量向量。
    Vec4,
}

impl NodeValueKind {
    /// 返回 WGSL 类型名。
    #[inline]
    pub const fn wgsl_type(self) -> &'static str {
        match self {
            Self::Float => "f32",
            Self::Vec2 => "vec2<f32>",
            Self::Vec3 => "vec3<f32>",
            Self::Vec4 => "vec4<f32>",
        }
    }

    /// 返回 GLSL ES 类型名。
    #[inline]
    pub const fn glsl_type(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
            Self::Vec4 => "vec4",
        }
    }

    /// 返回标量分量的数量。
    #[inline]
    pub const fn components(self) -> usize {
        match self {
            Self::Float => 1,
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Vec4 => 4,
        }
    }

    /// 返回该类型是否为标量。
    #[inline]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::Float)
    }
}

impl fmt::Display for NodeValueKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.wgsl_type())
    }
}

/// 由节点或节点输入直接携带的内联常量值。
///
/// float 载荷按位模式比较与哈希，因此相同的常量（包括 `NaN` 与带符号零）
/// 能在公共子表达式消除中确定性地合并。
#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NodeValue {
    /// 标量常量。
    Float(f32),
    /// 双分量常量。
    Vec2(Vec2),
    /// 三分量常量。
    Vec3(Vec3),
    /// 四分量常量。
    Vec4(Vec4),
}

impl PartialEq for NodeValue {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.bit_pattern() == other.bit_pattern()
    }
}

impl Eq for NodeValue {}

impl Hash for NodeValue {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bit_pattern().hash(state);
    }
}

impl NodeValue {
    /// 创建标量常量。
    #[inline]
    pub const fn float(value: f32) -> Self {
        Self::Float(value)
    }

    /// 由线性 RGB 分量创建三分量常量。
    #[inline]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::Vec3(Vec3::new(r, g, b))
    }

    /// 创建四分量常量。
    #[inline]
    pub const fn vec4(values: Vec4) -> Self {
        Self::Vec4(values)
    }

    /// 创建 `kind` 类型、各分量均为 `value` 的常量。
    #[inline]
    pub fn splat(kind: NodeValueKind, value: f32) -> Self {
        match kind {
            NodeValueKind::Float => Self::Float(value),
            NodeValueKind::Vec2 => Self::Vec2(Vec2::new(value, value)),
            NodeValueKind::Vec3 => Self::Vec3(Vec3::new(value, value, value)),
            NodeValueKind::Vec4 => Self::Vec4(Vec4::new(value, value, value, value)),
        }
    }

    /// 返回值类型。
    #[inline]
    pub const fn kind(&self) -> NodeValueKind {
        match self {
            Self::Float(_) => NodeValueKind::Float,
            Self::Vec2(_) => NodeValueKind::Vec2,
            Self::Vec3(_) => NodeValueKind::Vec3,
            Self::Vec4(_) => NodeValueKind::Vec4,
        }
    }

    /// 返回用于相等比较与哈希的位模式。
    #[inline]
    pub(crate) const fn bit_pattern(&self) -> [u32; 4] {
        match self {
            Self::Float(value) => [value.to_bits(), 0, 0, 0],
            Self::Vec2(value) => [value.x.to_bits(), value.y.to_bits(), 0, 0],
            Self::Vec3(value) => [value.x.to_bits(), value.y.to_bits(), value.z.to_bits(), 0],
            Self::Vec4(value) => [
                value.x.to_bits(),
                value.y.to_bits(),
                value.z.to_bits(),
                value.w.to_bits(),
            ],
        }
    }

    /// 返回 `index` 处的标量；超出分量数量时返回 `None`。
    #[inline]
    pub(crate) fn component(&self, index: usize) -> Option<f32> {
        match self {
            Self::Float(value) if index == 0 => Some(*value),
            Self::Vec2(value) => match index {
                0 => Some(value.x),
                1 => Some(value.y),
                _ => None,
            },
            Self::Vec3(value) => match index {
                0 => Some(value.x),
                1 => Some(value.y),
                2 => Some(value.z),
                _ => None,
            },
            Self::Vec4(value) => match index {
                0 => Some(value.x),
                1 => Some(value.y),
                2 => Some(value.z),
                3 => Some(value.w),
                _ => None,
            },
            _ => None,
        }
    }

    /// 返回把标量广播到 `kind` 各分量后的副本。
    #[inline]
    pub fn broadcast(self, kind: NodeValueKind) -> Self {
        if self.kind() == kind {
            return self;
        }
        if matches!(self, Self::Float(_)) {
            let Self::Float(value) = self else {
                unreachable!("matched Float above")
            };
            return Self::splat(kind, value);
        }
        let first = self.component(0).unwrap_or(0.0);
        Self::splat(kind, first)
    }
}

impl Default for NodeValue {
    #[inline]
    fn default() -> Self {
        Self::Float(0.0)
    }
}
