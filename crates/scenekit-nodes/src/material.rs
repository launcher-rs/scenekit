use alloc::string::String;
use alloc::vec::Vec;
use scenekit_core::{Color, TextureId};
use scenekit_material::{
    AlphaMode, FEATURE_ALBEDO_TEXTURE, FEATURE_CUSTOM_TEXTURES, FEATURE_DOUBLE_SIDED,
    FEATURE_NODE_GRAPH, Material, PipelineKey, ShaderKind,
};
use scenekit_math::Vec3;

use crate::graph::{NodeDiagnostic, ShaderGraph};
use crate::node::{ShaderNodeKind, Stage};

/// 与渲染器无关的节点驱动材质：[`ShaderGraph`] 加上为
/// [`crate::node::UniformInput`] 节点供数的实时 CPU 状态。
///
/// 该材质实现稳定的 v1 [`Material`] trait，因此节点材质在管线键、透明排序与剔除
/// 上的集成方式与内置材质完全一致。管线的着色器族为 [`ShaderKind::Custom`]，
/// 以图标识为键（[`ShaderGraph::shader_hash`]）。
///
/// CPU 状态（基础色、自发光、金属度、粗糙度）通过渲染器的材质 uniform 实时馈入
/// 生成的着色器——修改状态不会重新编译着色器。修改*图*本身会改变着色器标识，
/// 需要重新注册。
/// # 示例
/// ```
/// use scenekit_core::Color;
/// use scenekit_material::Material as _;
/// use scenekit_nodes::{
///     LightingStyle, NodeMaterial, ShaderGraph, ShaderNodeKind, UniformInput,
/// };
///
/// let mut graph = ShaderGraph::new();
/// let base = graph.push(ShaderNodeKind::Uniform(UniformInput::BaseColor));
/// let lit = graph.chain(ShaderNodeKind::Lighting(LightingStyle::Lambert), base);
/// graph.add_fragment_output(lit, None);
///
/// let material = NodeMaterial::new("dirt", graph).with_base_color(Color::WHITE);
/// assert!(material.validate().is_empty());
/// assert_ne!(material.pipeline_key().shader, scenekit_material::ShaderKind::Pbr,
///     "node materials are always Custom-shaded graphs");
/// ```
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NodeMaterial {
    name: String,
    graph: ShaderGraph,
    base_color: Color,
    emissive: Vec3,
    metallic: f32,
    roughness: f32,
    alpha_mode: AlphaMode,
    double_sided: bool,
    texture: Option<TextureId>,
}

impl NodeMaterial {
    /// 由图创建节点材质，使用默认的实时 CPU 状态：白色基础色、零自发光、
    /// 金属度 `0.0`、粗糙度 `0.5`、不透明 alpha、仅正面、无纹理。
    #[must_use]
    pub fn new(name: impl Into<String>, graph: ShaderGraph) -> Self {
        Self {
            name: name.into(),
            graph,
            base_color: Color::WHITE,
            emissive: Vec3::default(),
            metallic: 0.0,
            roughness: 0.5,
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
            texture: None,
        }
    }

    /// 设置材质名称。
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 设置馈入 `UniformInput::BaseColor` 的实时基础色。
    #[must_use]
    pub fn with_base_color(mut self, color: Color) -> Self {
        self.base_color = color;
        self
    }

    /// 设置馈入 `UniformInput::Emissive` 的实时自发光颜色。
    #[must_use]
    pub fn with_emissive(mut self, emissive: Vec3) -> Self {
        self.emissive = emissive;
        self
    }

    /// 设置馈入 `UniformInput::Metallic` 的实时金属度。
    #[must_use]
    pub fn with_metallic(mut self, metallic: f32) -> Self {
        self.metallic = metallic.clamp(0.0, 1.0);
        self
    }

    /// 设置馈入 `UniformInput::Roughness` 的实时粗糙度。
    #[must_use]
    pub fn with_roughness(mut self, roughness: f32) -> Self {
        self.roughness = roughness.clamp(0.0, 1.0);
        self
    }

    /// 设置 alpha 模式。
    #[must_use]
    pub fn with_alpha_mode(mut self, alpha_mode: AlphaMode) -> Self {
        self.alpha_mode = alpha_mode;
        self
    }

    /// 设置 alpha 测试阈值；`None` 恢复为不透明，`Some` 选择使用给定阈值的
    /// 遮罩 alpha。
    #[must_use]
    pub fn with_alpha_cutoff(mut self, cutoff: Option<f32>) -> Self {
        self.alpha_mode = match cutoff {
            Some(cutoff) => AlphaMode::Mask(cutoff),
            None => AlphaMode::Opaque,
        };
        self
    }

    /// 为 `true` 时双面渲染。
    #[must_use]
    pub fn with_double_sided(mut self, double_sided: bool) -> Self {
        self.double_sided = double_sided;
        self
    }

    /// 绑定由 `TextureSample` 节点采样的主纹理槽位。
    #[must_use]
    pub fn with_texture(mut self, texture: Option<TextureId>) -> Self {
        self.texture = texture;
        self
    }

    /// 返回材质名称。
    #[inline]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 就地设置材质名称。
    #[inline]
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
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

    /// 返回实时基础色。
    #[inline]
    pub fn base_color(&self) -> Color {
        self.base_color
    }

    /// 返回实时自发光颜色。
    #[inline]
    pub fn emissive(&self) -> Vec3 {
        self.emissive
    }

    /// 返回实时金属度。
    #[inline]
    pub fn metallic(&self) -> f32 {
        self.metallic
    }

    /// 返回实时粗糙度。
    #[inline]
    pub fn roughness(&self) -> f32 {
        self.roughness
    }

    /// 返回 alpha 模式。
    #[inline]
    pub fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    /// 返回 alpha 测试阈值（仅在遮罩模式下）。
    #[inline]
    pub fn alpha_cutoff(&self) -> Option<f32> {
        match self.alpha_mode {
            AlphaMode::Opaque | AlphaMode::Blend => None,
            AlphaMode::Mask(cutoff) => Some(cutoff),
        }
    }

    /// 返回是否禁用了背面剔除。
    #[inline]
    pub fn double_sided(&self) -> bool {
        self.double_sided
    }

    /// 返回已绑定的主纹理槽位，若存在。
    #[inline]
    pub fn texture(&self) -> Option<TextureId> {
        self.texture
    }

    /// 返回图是否对 `TextureSample` 采样。
    pub fn uses_texture(&self) -> bool {
        self.graph.ids().any(|id| {
            self.graph
                .get(id)
                .is_some_and(|node| matches!(node.kind, ShaderNodeKind::TextureSample))
        })
    }

    /// 返回通过 `pipeline_key` 上报的材质特性标志位。
    pub fn feature_bits(&self) -> u64 {
        let mut bits = FEATURE_NODE_GRAPH;
        if self.double_sided {
            bits |= FEATURE_DOUBLE_SIDED;
        }
        if self.texture.is_some() {
            bits |= FEATURE_ALBEDO_TEXTURE | FEATURE_CUSTOM_TEXTURES;
        }
        bits
    }

    /// 返回管线键使用的稳定图标识。
    #[inline]
    pub fn shader_hash(&self) -> u64 {
        self.graph.shader_hash()
    }

    /// 为材质片元阶段校验活动子图。
    pub fn validate(&self) -> Vec<NodeDiagnostic> {
        self.graph.validate(Stage::Fragment)
    }

    /// 替换图；调用方随后应执行 [`NodeMaterial::validate`]。
    #[inline]
    pub fn set_graph(&mut self, graph: ShaderGraph) {
        self.graph = graph;
    }
}

impl Material for NodeMaterial {
    #[inline]
    fn pipeline_key(&self) -> PipelineKey {
        PipelineKey::new(
            ShaderKind::Custom(self.graph.shader_hash()),
            self.alpha_mode.pipeline_alpha(),
            self.feature_bits(),
        )
    }

    #[inline]
    fn is_transparent(&self) -> bool {
        self.alpha_mode.is_transparent()
    }

    #[inline]
    fn double_sided(&self) -> bool {
        self.double_sided
    }

    #[inline]
    fn alpha_cutoff(&self) -> Option<f32> {
        self.alpha_cutoff()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::UniformInput;

    fn shaded_graph() -> ShaderGraph {
        let mut graph = ShaderGraph::new();
        let base = graph.push(ShaderNodeKind::Uniform(UniformInput::BaseColor));
        let lit = graph.chain(
            ShaderNodeKind::Lighting(crate::node::LightingStyle::Lambert),
            base,
        );
        graph.add_fragment_output(lit, None);
        graph
    }

    #[test]
    fn pipeline_key_reflects_graph_identity_and_state() {
        let graph_a = shaded_graph();
        let material_a = NodeMaterial::new("a", graph_a);
        let key_a = material_a.pipeline_key();
        assert!(key_a.shader != ShaderKind::Custom(0));
        assert!(!material_a.is_transparent());

        let mut graph_b = shaded_graph();
        graph_b.push(ShaderNodeKind::Uniform(UniformInput::Emissive));
        let material_b = NodeMaterial::new("b", graph_b);
        assert_ne!(
            material_a.pipeline_key().shader,
            material_b.pipeline_key().shader
        );
    }

    #[test]
    fn feature_bits_track_textures_and_double_sided() {
        let material = NodeMaterial::new("t", shaded_graph());
        assert_eq!(material.feature_bits(), FEATURE_NODE_GRAPH);

        let textured = material
            .clone()
            .with_double_sided(true)
            .with_texture(Some(TextureId::new(7)));
        assert!(textured.feature_bits() & FEATURE_ALBEDO_TEXTURE != 0);
        assert!(textured.feature_bits() & FEATURE_CUSTOM_TEXTURES != 0);
        assert!(textured.feature_bits() & FEATURE_DOUBLE_SIDED != 0);
    }

    #[test]
    fn valid_graph_passes_validation() {
        let material = NodeMaterial::new("v", shaded_graph());
        assert!(material.validate().is_empty());
    }
}
