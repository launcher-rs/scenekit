use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::graph::{NodeDiagnostic, ShaderGraph, ShaderNodeId};
use crate::node::{NodeInput, ShaderNodeKind, Stage, ToneMapKind};
use crate::value::{NodeValue, NodeValueKind};

/// 内置预设使用的后处理参数槽位，WGSL/GLSL 后端将其暴露为
/// `values0`/`values1`（合计 `[f32; 8]`）。宿主每帧通过后处理参数 uniform
/// 驱动这些旋钮。
pub mod slots {
    /// 暗角强度（`0`..`1`，数值越大越暗）。
    pub const VIGNETTE_STRENGTH: u8 = 0;
    /// 去饱和量（`0`..`1`）。
    pub const DESATURATE_AMOUNT: u8 = 0;
    /// 色调分离的档数（整数 `>= 2`）。
    pub const POSTERIZE_LEVELS: u8 = 0;
    /// 像素化网格尺寸（整数 `>= 2`）。
    pub const PIXELATE_GRID: u8 = 0;
    /// 调色的饱和度乘数。
    pub const GRADE_SATURATION: u8 = 0;
    /// 调色的亮度乘数。
    pub const GRADE_BRIGHTNESS: u8 = 1;
    /// 调色的对比度乘数（1.0 为保持不变）。
    pub const GRADE_CONTRAST: u8 = 2;
}

/// 绑定到 scenekit 后处理通道约定的全屏节点图：在 `v_uv` 处采样源纹理，
/// 动态调节量经 8 个 float 的 `PostParam` 块传入，输出颜色以 `vec4` 返回。
///
/// 每个内置预设都能通过 [`Stage::Post`] 校验；自定义图经
/// [`PostNodeEffect::validate`] 做同样校验。与材质图不同，后处理图无法读取场景
/// uniform 或材质纹理——动态值经 `PostParam` 槽位传入，由宿主每帧填写。
///
/// # 示例
/// ```
/// use scenekit_nodes::{slots, PostNodeEffect};
///
/// let mut effect = PostNodeEffect::vignette();
/// assert!(effect.validate().is_empty());
/// assert_eq!(effect.name(), "vignette");
/// // 效果强度在绘制时通过槽位 0 驱动：
/// let strength = slots::VIGNETTE_STRENGTH; // [f32; 8] 块中的索引 0
/// assert!(strength < 8);
/// ```
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PostNodeEffect {
    name: String,
    graph: ShaderGraph,
}

impl PostNodeEffect {
    /// 由已校验的图创建后处理效果。
    #[must_use]
    pub fn new(name: impl Into<String>, graph: ShaderGraph) -> Self {
        Self {
            name: name.into(),
            graph,
        }
    }

    /// 设置效果名称。
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 返回效果名称。
    #[inline]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 返回图。
    #[inline]
    pub fn graph(&self) -> &ShaderGraph {
        &self.graph
    }

    /// 返回可变图（编辑后需重新校验）。
    #[inline]
    pub fn graph_mut(&mut self) -> &mut ShaderGraph {
        &mut self.graph
    }

    /// 为后处理阶段校验图。
    pub fn validate(&self) -> Vec<NodeDiagnostic> {
        self.graph.validate(Stage::Post)
    }

    /// 恒等效果：源画面原样通过。
    #[must_use]
    pub fn passthrough() -> Self {
        let mut graph = ShaderGraph::new();
        let source = base_source(&mut graph);
        graph.add_fragment_output(source, None);
        Self::new("passthrough", graph)
    }

    /// 径向变暗。`PostParam(0)` 是 `0..=1` 内的强度。
    #[must_use]
    pub fn vignette() -> Self {
        let mut graph = ShaderGraph::new();
        let uv = graph.push(ShaderNodeKind::PostUv);
        let centered = graph.add(
            ShaderNodeKind::Subtract,
            vec![node(uv), value(NodeValue::splat(NodeValueKind::Vec2, 0.5))],
        );
        let radius = graph.chain(ShaderNodeKind::Length, centered);
        let strength = graph.push(ShaderNodeKind::PostParam(slots::VIGNETTE_STRENGTH));
        let bell = graph.add(
            ShaderNodeKind::Smoothstep,
            vec![
                value(NodeValue::float(0.35)),
                value(NodeValue::float(0.9)),
                node(radius),
            ],
        );
        let falloff = graph.chain(ShaderNodeKind::OneMinus, bell);
        let gain = graph.add(
            ShaderNodeKind::Multiply,
            vec![node(falloff), node(strength)],
        );
        let clamped = graph.chain(ShaderNodeKind::Saturate, gain);
        let source = graph.chain(ShaderNodeKind::PostSource, uv);
        let output = graph.add(ShaderNodeKind::Multiply, vec![node(source), node(clamped)]);
        graph.add_fragment_output(output, None);
        Self::new("vignette", graph)
    }

    /// 保留亮度的去饱和。`PostParam(0)` 是 `0..=1` 内的用量。
    #[must_use]
    pub fn desaturate() -> Self {
        let mut graph = ShaderGraph::new();
        let source = base_source(&mut graph);
        let luma = graph.add(
            ShaderNodeKind::Dot,
            vec![
                node(source),
                value(NodeValue::vec4(scenekit_math::Vec4::new(
                    0.2126, 0.7152, 0.0722, 0.0,
                ))),
            ],
        );
        let gray = graph.chain(ShaderNodeKind::Splat(NodeValueKind::Vec4), luma);
        let amount = graph.push(ShaderNodeKind::PostParam(slots::DESATURATE_AMOUNT));
        let output = graph.add(
            ShaderNodeKind::Mix,
            vec![node(source), node(gray), node(amount)],
        );
        graph.add_fragment_output(output, None);
        Self::new("desaturate", graph)
    }

    /// 量化色带。`PostParam(0)` 是档数 `>= 2`。
    #[must_use]
    pub fn posterize() -> Self {
        let mut graph = ShaderGraph::new();
        let source = base_source(&mut graph);
        let levels = graph.push(ShaderNodeKind::PostParam(slots::POSTERIZE_LEVELS));
        let scaled = graph.add(ShaderNodeKind::Multiply, vec![node(source), node(levels)]);
        let floored = graph.chain(ShaderNodeKind::Floor, scaled);
        let quantized = graph.add(ShaderNodeKind::Divide, vec![node(floored), node(levels)]);
        let output = graph.chain(ShaderNodeKind::Saturate, quantized);
        graph.add_fragment_output(output, None);
        Self::new("posterize", graph)
    }

    /// 块状像素化。`PostParam(0)` 是网格尺寸 `>= 2`。
    #[must_use]
    pub fn pixelate() -> Self {
        let mut graph = ShaderGraph::new();
        let uv = graph.push(ShaderNodeKind::PostUv);
        let grid = graph.push(ShaderNodeKind::PostParam(slots::PIXELATE_GRID));
        let scaled = graph.add(ShaderNodeKind::Multiply, vec![node(uv), node(grid)]);
        let floored = graph.chain(ShaderNodeKind::Floor, scaled);
        let snapped = graph.add(ShaderNodeKind::Divide, vec![node(floored), node(grid)]);
        let source = graph.chain(ShaderNodeKind::PostSource, snapped);
        graph.add_fragment_output(source, None);
        Self::new("pixelate", graph)
    }

    /// 饱和度、亮度与对比度调色：
    /// `PostParam(0)` 饱和度、`PostParam(1)` 亮度、`PostParam(2)` 对比度
    /// （均为乘数，1.0 表示不变）。
    #[must_use]
    pub fn color_grade() -> Self {
        let mut graph = ShaderGraph::new();
        let source = base_source(&mut graph);
        let saturation = graph.push(ShaderNodeKind::PostParam(slots::GRADE_SATURATION));
        let brightness = graph.push(ShaderNodeKind::PostParam(slots::GRADE_BRIGHTNESS));
        let contrast = graph.push(ShaderNodeKind::PostParam(slots::GRADE_CONTRAST));
        let luma = graph.add(
            ShaderNodeKind::Dot,
            vec![
                node(source),
                value(NodeValue::vec4(scenekit_math::Vec4::new(
                    0.2126, 0.7152, 0.0722, 0.0,
                ))),
            ],
        );
        let gray = graph.chain(ShaderNodeKind::Splat(NodeValueKind::Vec4), luma);
        // 饱和度是乘数：1.0 保持原色、0.0 落到灰度，因此灰度是 mix 的 a 端。
        let desaturated = graph.add(
            ShaderNodeKind::Mix,
            vec![node(gray), node(source), node(saturation)],
        );
        let brightened = graph.add(
            ShaderNodeKind::Multiply,
            vec![node(desaturated), node(brightness)],
        );
        let shifted = graph.add(
            ShaderNodeKind::Subtract,
            vec![
                node(brightened),
                value(NodeValue::vec4(scenekit_math::Vec4::new(
                    0.5, 0.5, 0.5, 0.5,
                ))),
            ],
        );
        let weighted = graph.add(
            ShaderNodeKind::Multiply,
            vec![node(shifted), node(contrast)],
        );
        let output = graph.add(
            ShaderNodeKind::Add,
            vec![
                node(weighted),
                value(NodeValue::vec4(scenekit_math::Vec4::new(
                    0.5, 0.5, 0.5, 0.5,
                ))),
            ],
        );
        graph.add_fragment_output(output, None);
        Self::new("color_grade", graph)
    }

    /// 烘焙好曝光量的色调映射；该系数属于图标识的一部分。
    #[must_use]
    pub fn exposure(exposure: f32) -> Self {
        let mut graph = ShaderGraph::new();
        let source = base_source(&mut graph);
        let output = graph.chain(
            ShaderNodeKind::ToneMap(ToneMapKind::Exposure(exposure)),
            source,
        );
        graph.add_fragment_output(output, None);
        Self::new("exposure", graph)
    }
}

/// 经 `PostSource(PostUv)` 采样后处理源。
fn base_source(graph: &mut ShaderGraph) -> ShaderNodeId {
    let uv = graph.push(ShaderNodeKind::PostUv);
    graph.chain(ShaderNodeKind::PostSource, uv)
}

/// 把节点 id 包装为节点输入。
fn node(id: ShaderNodeId) -> NodeInput {
    NodeInput::Node(id)
}

/// 构造内联常量输入。
fn value(value: NodeValue) -> NodeInput {
    NodeInput::Value(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::UniformInput;

    #[test]
    fn presets_validate_for_post_stage() {
        let effects = vec![
            PostNodeEffect::passthrough(),
            PostNodeEffect::vignette(),
            PostNodeEffect::desaturate(),
            PostNodeEffect::posterize(),
            PostNodeEffect::pixelate(),
            PostNodeEffect::color_grade(),
            PostNodeEffect::exposure(1.25),
        ];
        for effect in effects {
            assert!(
                effect.validate().is_empty(),
                "{} graph rejected: {:?}",
                effect.name(),
                effect.validate()
            );
        }
    }

    #[test]
    fn color_grade_treats_saturation_as_a_multiplier() {
        // 文档承诺 PostParam(0) 是乘数：1.0 保持原色、0.0 才是灰度，因此 mix
        // 的 a 端必须是灰度、b 端是源纹理；顺序一旦颠倒，宿主按文档喂 1.0
        // 就得到整屏全灰。
        let effect = PostNodeEffect::color_grade();
        let graph = effect.graph();
        let mix = graph
            .ids()
            .filter_map(|id| graph.get(id))
            .find(|data| matches!(data.kind, ShaderNodeKind::Mix))
            .expect("color_grade 图里应有饱和度 Mix");
        assert_eq!(mix.inputs.len(), 3);
        let kind_of = |input: &NodeInput| match input {
            NodeInput::Node(id) => graph.get(*id).map(|data| &data.kind),
            NodeInput::Value(_) => None,
        };
        assert!(
            matches!(kind_of(&mix.inputs[0]), Some(&ShaderNodeKind::Splat(_))),
            "mix 的 a 端应是灰度"
        );
        assert!(
            matches!(kind_of(&mix.inputs[1]), Some(&ShaderNodeKind::PostSource)),
            "mix 的 b 端应是源纹理"
        );
        assert!(
            matches!(
                kind_of(&mix.inputs[2]),
                Some(&ShaderNodeKind::PostParam(slots::GRADE_SATURATION))
            ),
            "第三个端口应是饱和度参数"
        );
    }

    #[test]
    fn uniforms_are_rejected_in_post_graphs() {
        let mut graph = ShaderGraph::new();
        let time = graph.push(ShaderNodeKind::Uniform(UniformInput::Time));
        graph.add_fragment_output(time, None);
        let effect = PostNodeEffect::new("uniform_in_post", graph);
        assert!(!effect.validate().is_empty());
    }
}
