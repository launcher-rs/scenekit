use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::error::Error;
use core::fmt;

use crate::node::{FogStyle, LightingStyle, NodeInput, ShaderNodeData, ShaderNodeKind, Stage};
use crate::value::{NodeValue, NodeValueKind};

pub use crate::node::{ShaderNodeId, ToneMapKind, UniformInput, VertexAttribute};

/// 每个活动子图允许的最大节点数。
pub const NODE_GRAPH_LIMIT: usize = 1024;

/// 用于图与着色器标识的稳定 FNV-1a 哈希。
#[inline]
pub fn fnv1a_hash(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    let mut hash = OFFSET;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// 图与后端报告的校验或代码生成诊断。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeDiagnostic {
    /// 诊断所指向的节点，若已知。
    pub node: Option<ShaderNodeId>,
    /// 诊断类别。
    pub kind: NodeDiagnosticKind,
}

impl NodeDiagnostic {
    /// 创建指向某个节点的诊断。
    #[inline]
    pub fn at_node(kind: NodeDiagnosticKind, node: ShaderNodeId) -> Self {
        Self {
            node: Some(node),
            kind,
        }
    }

    /// 创建图级别的诊断。
    #[inline]
    pub fn graph_level(kind: NodeDiagnosticKind) -> Self {
        Self { node: None, kind }
    }
}

impl fmt::Display for NodeDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.node {
            Some(node) => write!(f, "{} at {node}", self.kind),
            None => fmt::Display::fmt(&self.kind, f),
        }
    }
}

impl Error for NodeDiagnostic {}

/// 校验与后端产生的诊断类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeDiagnosticKind {
    /// 端口引用了未知的节点 id。
    UnknownNode(ShaderNodeId),
    /// 活动子图中存在经过此节点的引用环。
    Cycle(ShaderNodeId),
    /// 必需的输入端口未设置。
    MissingInput { node: ShaderNodeId, slot: usize },
    /// 输入端口的值类型不正确。
    TypeMismatch {
        node: ShaderNodeId,
        slot: usize,
        expected: NodeValueKind,
        found: NodeValueKind,
    },
    /// 输入必须是向量（`vec2`/`vec3`/`vec4`）。
    VectorExpected {
        node: ShaderNodeId,
        slot: usize,
        found: NodeValueKind,
    },
    /// 该节点类别在请求的阶段不可用。
    StageUnsupported {
        node: ShaderNodeId,
        found: &'static str,
    },
    /// 活动子图超出 [`NODE_GRAPH_LIMIT`]。
    GraphTooLarge { max: usize },
    /// 片元颜色输出端口未设置。
    MissingFragmentOutput,
    /// 输出端口的类型不受支持。
    OutputTypeMismatch {
        found: &'static str,
        expected: &'static str,
    },
    /// `Component` 选择器超出输入类型的通道范围。
    ComponentOutOfRange {
        node: ShaderNodeId,
        index: u8,
        max: u8,
    },
    /// 某节点以内置槽位 0 之外的材质纹理槽位作为键。
    UnsupportedTextureSlot { node: ShaderNodeId },
    /// 光照风格携带无效的分档参数。
    InvalidLightingStyle { node: ShaderNodeId },
    /// 雾风格携带无效的参数。
    InvalidFogStyle { node: ShaderNodeId },
}

impl fmt::Display for NodeDiagnosticKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNode(id) => write!(f, "references unknown {id}"),
            Self::Cycle(id) => write!(f, "cycle through {id}"),
            Self::MissingInput { node, slot } => write!(f, "{node} misses input {slot}"),
            Self::TypeMismatch {
                slot,
                expected,
                found,
                ..
            } => write!(f, "input {slot} expects {expected}, found {found}"),
            Self::VectorExpected { slot, found, .. } => {
                write!(f, "input {slot} must be a vector, found {found}")
            }
            Self::StageUnsupported { found, .. } => {
                write!(f, "op `{found}` is not available in this stage")
            }
            Self::GraphTooLarge { max } => write!(f, "live subgraph exceeds {max} nodes"),
            Self::MissingFragmentOutput => write!(f, "fragment color output is unset"),
            Self::OutputTypeMismatch { found, expected } => {
                write!(f, "output is {found}, expected {expected}")
            }
            Self::ComponentOutOfRange { index, max, .. } => {
                write!(f, "component {index} out of range for {max} channels")
            }
            Self::UnsupportedTextureSlot { .. } => {
                write!(f, "v1.6 binds only material texture slot 0")
            }
            Self::InvalidLightingStyle { .. } => write!(f, "lighting style parameter invalid"),
            Self::InvalidFogStyle { .. } => write!(f, "fog style parameters invalid"),
        }
    }
}

impl From<NodeDiagnostic> for scenekit_core::ValidationError {
    fn from(_diagnostic: NodeDiagnostic) -> Self {
        scenekit_core::ValidationError::InvalidState
    }
}

/// 尚未附加所属节点 id 的已解析端口不匹配项。
enum PortDiagnostic {
    TypeMismatch {
        slot: usize,
        expected: NodeValueKind,
        found: NodeValueKind,
    },
    VectorExpected {
        slot: usize,
        found: NodeValueKind,
    },
    ComponentOutOfRange {
        index: u8,
        max: u8,
    },
}

/// 供诊断使用的人类可读类型标签。
pub(crate) fn type_label(kind: NodeValueKind) -> &'static str {
    kind.wgsl_type()
}

/// 校验期间使用的节点 DFS 状态。
enum Visit {
    Discovered,
    Finished,
}

/// 类型化着色器节点图：经过校验的 DAG，由确定性后端生成代码。
///
/// 输出端口直接挂在图上——`fragment_color`、可选的 `fragment_alpha` 以及可选的
/// `vertex_offset`——而不是专门的输出节点。只有从输出端口可达的活动子图会被
/// 校验并生成代码；不可达节点属于死代码，会被剪除。
///
/// # 示例
/// ```
/// use scenekit_nodes::{LightingStyle, NodeValue, ShaderGraph, ShaderNodeKind, UniformInput};
///
/// let mut graph = ShaderGraph::new();
/// let base_color = graph.push(ShaderNodeKind::Uniform(UniformInput::BaseColor));
/// let shaded = graph.chain(ShaderNodeKind::Lighting(LightingStyle::Lambert), base_color);
/// graph.add_fragment_output(shaded, None);
/// assert!(graph.validate(scenekit_nodes::Stage::Fragment).is_empty());
/// ```
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ShaderGraph {
    nodes: BTreeMap<ShaderNodeId, ShaderNodeData>,
    next_id: u32,
    fragment_color: Option<NodeInput>,
    fragment_alpha: Option<NodeInput>,
    vertex_offset: Option<NodeInput>,
}

impl ShaderGraph {
    /// 创建空图。
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// 返回已存储的节点数量（包含被剪除的死节点）。
    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// 返回图是否不含任何节点。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// 返回 `id` 处的节点。
    #[inline]
    pub fn get(&self, id: ShaderNodeId) -> Option<&ShaderNodeData> {
        self.nodes.get(&id)
    }

    /// 返回图是否持有 `id`。
    #[inline]
    pub fn contains(&self, id: ShaderNodeId) -> bool {
        self.nodes.contains_key(&id)
    }

    /// 返回片元颜色输出端口。
    #[inline]
    pub fn fragment_color(&self) -> Option<&NodeInput> {
        self.fragment_color.as_ref()
    }

    /// 返回片元 alpha 输出端口（若已编写）。
    #[inline]
    pub fn fragment_alpha(&self) -> Option<&NodeInput> {
        self.fragment_alpha.as_ref()
    }

    /// 返回可选的顶点位移端口。
    #[inline]
    pub fn vertex_offset(&self) -> Option<&NodeInput> {
        self.vertex_offset.as_ref()
    }

    /// 分配新的节点句柄并推进游标。同一图的生命周期内句柄绝不复用。
    fn allocate(&mut self) -> ShaderNodeId {
        let id = ShaderNodeId(self.next_id);
        self.next_id += 1;
        id
    }

    /// 由已解析的类别和输入端口列表添加节点。同一图的生命周期内图句柄
    /// 绝不复用。
    pub fn add(&mut self, kind: ShaderNodeKind, inputs: Vec<NodeInput>) -> ShaderNodeId {
        let id = self.allocate();
        self.nodes.insert(id, ShaderNodeData::new(id, kind, inputs));
        id
    }

    /// 添加零输入节点。
    #[inline]
    pub fn push(&mut self, kind: ShaderNodeKind) -> ShaderNodeId {
        self.add(kind, Vec::new())
    }

    /// 添加带单个内联常量输入的节点。
    #[inline]
    pub fn constant(&mut self, value: NodeValue) -> ShaderNodeId {
        self.push(ShaderNodeKind::Constant(value))
    }

    /// 添加带一个已解析输入（`node` 或内联值）的节点。
    #[inline]
    pub fn chain(&mut self, kind: ShaderNodeKind, input: impl Into<NodeInput>) -> ShaderNodeId {
        self.add(kind, alloc::vec![input.into()])
    }

    /// 移除全部节点并重置所有输出端口。
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.next_id = 0;
        self.fragment_color = None;
        self.fragment_alpha = None;
        self.vertex_offset = None;
    }

    /// 设置片元颜色输出，并可选设置 alpha 输出。
    #[inline]
    pub fn add_fragment_output(&mut self, color: impl Into<NodeInput>, alpha: Option<NodeInput>) {
        self.fragment_color = Some(color.into());
        self.fragment_alpha = alpha;
    }

    /// 设置或清除顶点位移端口（局部空间 `Vec3`）。
    #[inline]
    pub fn set_vertex_offset(&mut self, offset: Option<ShaderNodeId>) {
        self.vertex_offset = offset.map(NodeInput::Node);
    }

    /// 替换 `id` 的输入列表（编辑器式的重新连线）。
    ///
    /// # 错误
    /// 节点不属于该图时返回 `UnknownNode`。
    pub fn set_node_inputs(
        &mut self,
        id: ShaderNodeId,
        inputs: Vec<NodeInput>,
    ) -> Result<(), NodeDiagnostic> {
        if !self.nodes.contains_key(&id) {
            return Err(NodeDiagnostic::graph_level(
                NodeDiagnosticKind::UnknownNode(id),
            ));
        }
        if let Some(node) = self.nodes.get_mut(&id) {
            node.inputs = inputs;
        }
        Ok(())
    }

    /// 按升序收集全部已存储的节点 id。
    #[inline]
    pub fn ids(&self) -> impl Iterator<Item = ShaderNodeId> + '_ {
        self.nodes.keys().copied()
    }

    /// 返回图内容的稳定 FNV-1a 标识。
    pub fn shader_hash(&self) -> u64 {
        let mut payload = Vec::new();
        for node in self.nodes.values() {
            encode_node(node, &mut payload);
        }
        encode_port(self.fragment_color.as_ref(), &mut payload);
        encode_port(self.fragment_alpha.as_ref(), &mut payload);
        encode_port(self.vertex_offset.as_ref(), &mut payload);
        fnv1a_hash(&payload)
    }

    /// 返回三个输出端口所引用的节点句柄。
    fn port_roots(&self) -> Vec<ShaderNodeId> {
        let mut roots = Vec::with_capacity(3);
        for port in [
            self.fragment_color.as_ref(),
            self.fragment_alpha.as_ref(),
            self.vertex_offset.as_ref(),
        ] {
            if let Some(NodeInput::Node(id)) = port
                && self.nodes.contains_key(id)
            {
                roots.push(*id);
            }
        }
        roots
    }

    /// 为 `stage` 校验活动子图。
    ///
    /// 返回发现的全部诊断；结果为空表示图已可生成代码。每次调用的校验
    /// 开销为 O(活动节点数)。
    pub fn validate(&self, stage: Stage) -> Vec<NodeDiagnostic> {
        let mut diagnostics = Vec::new();
        match self.fragment_color.as_ref() {
            None => {
                diagnostics.push(NodeDiagnostic::graph_level(
                    NodeDiagnosticKind::MissingFragmentOutput,
                ));
                return diagnostics;
            }
            Some(NodeInput::Value(value)) => {
                if !matches!(value.kind(), NodeValueKind::Vec3 | NodeValueKind::Vec4) {
                    diagnostics.push(NodeDiagnostic::graph_level(
                        NodeDiagnosticKind::OutputTypeMismatch {
                            found: type_label(value.kind()),
                            expected: "vec3<f32> or vec4<f32>",
                        },
                    ));
                }
            }
            Some(NodeInput::Node(id)) => {
                if !self.nodes.contains_key(id) {
                    diagnostics.push(NodeDiagnostic::graph_level(
                        NodeDiagnosticKind::UnknownNode(*id),
                    ));
                }
            }
        }

        if let Some(NodeInput::Value(value)) = self.fragment_alpha.as_ref()
            && value.kind() != NodeValueKind::Float
        {
            diagnostics.push(NodeDiagnostic::graph_level(
                NodeDiagnosticKind::OutputTypeMismatch {
                    found: type_label(value.kind()),
                    expected: "f32 alpha",
                },
            ));
        }
        if let Some(NodeInput::Node(id)) = self.vertex_offset.as_ref()
            && !self.nodes.contains_key(id)
        {
            diagnostics.push(NodeDiagnostic::graph_level(
                NodeDiagnosticKind::UnknownNode(*id),
            ));
        }

        // `Some(kind)` 解析出一个节点；`None` 使该节点被污染，于是祖先节点
        // 不再级联报告此处已经报告过的错误。
        let mut resolved: BTreeMap<ShaderNodeId, Option<NodeValueKind>> = BTreeMap::new();
        let mut visits: BTreeMap<ShaderNodeId, Visit> = BTreeMap::new();

        for root in self.port_roots() {
            if let alloc::collections::btree_map::Entry::Vacant(entry) = visits.entry(root) {
                entry.insert(Visit::Discovered);
                self.walk_and_check(root, stage, &mut resolved, &mut visits, &mut diagnostics);
            }
        }

        if resolved.len() > NODE_GRAPH_LIMIT {
            diagnostics.push(NodeDiagnostic::graph_level(
                NodeDiagnosticKind::GraphTooLarge {
                    max: NODE_GRAPH_LIMIT,
                },
            ));
        }

        let check_port = |port: Option<&NodeInput>,
                          expected: &'static str,
                          accept: &dyn Fn(NodeValueKind) -> bool,
                          diagnostics: &mut Vec<NodeDiagnostic>| {
            if let Some(NodeInput::Node(id)) = port
                && let Some(Some(kind)) = resolved.get(id)
                && !accept(*kind)
            {
                diagnostics.push(NodeDiagnostic::graph_level(
                    NodeDiagnosticKind::OutputTypeMismatch {
                        found: type_label(*kind),
                        expected,
                    },
                ));
            }
        };
        check_port(
            self.fragment_color.as_ref(),
            "vec3<f32> or vec4<f32>",
            &|kind| matches!(kind, NodeValueKind::Vec3 | NodeValueKind::Vec4),
            &mut diagnostics,
        );
        check_port(
            self.fragment_alpha.as_ref(),
            "f32 alpha",
            &|kind| kind == NodeValueKind::Float,
            &mut diagnostics,
        );
        check_port(
            self.vertex_offset.as_ref(),
            "vec3<f32> vertex offset",
            &|kind| kind == NodeValueKind::Vec3,
            &mut diagnostics,
        );

        diagnostics
    }

    /// 迭代式后序 DFS，对每个可达节点做类型检查。
    fn walk_and_check(
        &self,
        root: ShaderNodeId,
        stage: Stage,
        resolved: &mut BTreeMap<ShaderNodeId, Option<NodeValueKind>>,
        visits: &mut BTreeMap<ShaderNodeId, Visit>,
        diagnostics: &mut Vec<NodeDiagnostic>,
    ) {
        let limit_hit = core::cell::Cell::new(false);
        let mut frames = alloc::vec![(root, 0_usize)];

        while let Some((id, cursor)) = frames.pop() {
            if resolved.len() > NODE_GRAPH_LIMIT {
                if !limit_hit.get() {
                    limit_hit.set(true);
                    diagnostics.push(NodeDiagnostic::graph_level(
                        NodeDiagnosticKind::GraphTooLarge {
                            max: NODE_GRAPH_LIMIT,
                        },
                    ));
                }
                return;
            }

            let mut descend = None;
            let node = self.nodes.get(&id);
            if let Some(node) = node {
                let mut cursor = cursor;
                while cursor < node.inputs.len() {
                    match &node.inputs[cursor] {
                        NodeInput::Value(_) => cursor += 1,
                        NodeInput::Node(child) => {
                            if !self.nodes.contains_key(child) {
                                diagnostics.push(NodeDiagnostic::at_node(
                                    NodeDiagnosticKind::UnknownNode(*child),
                                    id,
                                ));
                                cursor += 1;
                            } else {
                                match visits.get(child) {
                                    Some(Visit::Finished) => cursor += 1,
                                    Some(Visit::Discovered) => {
                                        diagnostics.push(NodeDiagnostic::at_node(
                                            NodeDiagnosticKind::Cycle(*child),
                                            *child,
                                        ));
                                        cursor += 1;
                                    }
                                    None => {
                                        visits.insert(*child, Visit::Discovered);
                                        descend = Some(*child);
                                        cursor += 1;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(child) = descend {
                    frames.push((id, cursor));
                    frames.push((child, 0));
                    continue;
                }
            }

            if let Some(node) = node {
                let _ = visits.insert(id, Visit::Finished);
                self.type_check_node(node, stage, resolved, diagnostics);
            }
        }
    }

    /// 对单个节点做类型检查并记录其输出类别。
    fn type_check_node(
        &self,
        node: &ShaderNodeData,
        stage: Stage,
        resolved: &mut BTreeMap<ShaderNodeId, Option<NodeValueKind>>,
        diagnostics: &mut Vec<NodeDiagnostic>,
    ) {
        let id = node.id;
        let kind = &node.kind;

        if !kind.stage_kind().allows(stage) {
            diagnostics.push(NodeDiagnostic::at_node(
                NodeDiagnosticKind::StageUnsupported {
                    node: id,
                    found: kind.identifier(),
                },
                id,
            ));
            resolved.insert(id, None);
            return;
        }
        if let ShaderNodeKind::Lighting(style) = kind
            && !style.is_valid()
        {
            diagnostics.push(NodeDiagnostic::at_node(
                NodeDiagnosticKind::InvalidLightingStyle { node: id },
                id,
            ));
            resolved.insert(id, None);
            return;
        }
        if let ShaderNodeKind::Fog(style) = kind {
            let color_kind = match style {
                FogStyle::Exponential { color, .. } | FogStyle::Linear { color, .. } => {
                    color.kind()
                }
            };
            if !matches!(color_kind, NodeValueKind::Vec3) {
                diagnostics.push(NodeDiagnostic::at_node(
                    NodeDiagnosticKind::InvalidFogStyle { node: id },
                    id,
                ));
                resolved.insert(id, None);
                return;
            }
        }

        if node.inputs.len() < kind.port_count() {
            let slot = node.inputs.len();
            diagnostics.push(NodeDiagnostic::at_node(
                NodeDiagnosticKind::MissingInput { node: id, slot },
                id,
            ));
            resolved.insert(id, None);
            return;
        }

        let mut kinds = Vec::with_capacity(kind.port_count());
        for (slot, input) in node.inputs.iter().enumerate().take(kind.port_count()) {
            let found = match input {
                NodeInput::Value(value) => Some(value.kind()),
                NodeInput::Node(child) => resolved.get(child).copied().flatten(),
            };
            let Some(found) = found else {
                // 输入未知或已被污染：上游已经报告过。
                resolved.insert(id, None);
                return;
            };
            if let Some(expected) = kind.input_expectation(slot)
                && found != expected
            {
                diagnostics.push(NodeDiagnostic::at_node(
                    NodeDiagnosticKind::TypeMismatch {
                        node: id,
                        slot,
                        expected,
                        found,
                    },
                    id,
                ));
                resolved.insert(id, None);
                return;
            }
            kinds.push(found);
        }

        if let Some(port) = check_ports(kind, &kinds) {
            let diagnostic = match port {
                PortDiagnostic::TypeMismatch {
                    slot,
                    expected,
                    found,
                } => NodeDiagnosticKind::TypeMismatch {
                    node: id,
                    slot,
                    expected,
                    found,
                },
                PortDiagnostic::VectorExpected { slot, found } => {
                    NodeDiagnosticKind::VectorExpected {
                        node: id,
                        slot,
                        found,
                    }
                }
                PortDiagnostic::ComponentOutOfRange { index, max } => {
                    NodeDiagnosticKind::ComponentOutOfRange {
                        node: id,
                        index,
                        max,
                    }
                }
            };
            diagnostics.push(NodeDiagnostic::at_node(diagnostic, id));
            resolved.insert(id, None);
            return;
        }

        resolved.insert(id, Some(kind.output_kind(&kinds)));
    }

    /// 从每个输出端口可达的活动节点的确定性后序发射列表（叶子在前）。后端
    /// 正是按这一确切顺序生成语句；共享子表达式只出现一次。
    pub fn evaluation_order(&self) -> Vec<ShaderNodeId> {
        self.walk_order(&self.port_roots())
    }

    /// 片元可达活动子图的后序发射顺序。
    pub fn fragment_order(&self) -> Vec<ShaderNodeId> {
        let mut roots = Vec::with_capacity(2);
        for port in [self.fragment_color.as_ref(), self.fragment_alpha.as_ref()] {
            if let Some(NodeInput::Node(id)) = port
                && self.nodes.contains_key(id)
            {
                roots.push(*id);
            }
        }
        self.walk_order(&roots)
    }

    /// 可选顶点位移子图的后序发射顺序。
    pub fn vertex_order(&self) -> Option<Vec<ShaderNodeId>> {
        match self.vertex_offset.as_ref() {
            Some(NodeInput::Node(id)) if self.nodes.contains_key(id) => {
                Some(self.walk_order(&[*id]))
            }
            _ => None,
        }
    }

    /// 在给定的若干根之上共用的后序遍历器。
    fn walk_order(&self, roots: &[ShaderNodeId]) -> Vec<ShaderNodeId> {
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut live: BTreeMap<ShaderNodeId, ()> = BTreeMap::new();
        for root in roots {
            collect_live(self, *root, &mut live);
        }

        let mut done: BTreeMap<ShaderNodeId, ()> = BTreeMap::new();
        for root in roots {
            if done.contains_key(root) {
                continue;
            }
            done.insert(*root, ());
            let mut frames = alloc::vec![(*root, 0_usize)];
            while let Some((id, cursor)) = frames.pop() {
                let mut descend = None;
                if let Some(node) = self.nodes.get(&id) {
                    let mut cursor = cursor;
                    while cursor < node.inputs.len() {
                        if let NodeInput::Node(child) = &node.inputs[cursor]
                            && live.contains_key(child)
                            && !done.contains_key(child)
                        {
                            done.insert(*child, ());
                            descend = Some(*child);
                            break;
                        }
                        cursor += 1;
                    }
                }
                if let Some(child) = descend {
                    frames.push((id, cursor + 1));
                    frames.push((child, 0));
                    continue;
                }
                if self.nodes.contains_key(&id) {
                    order.push(id);
                }
            }
        }
        order
    }

    /// 在校验成功后解析活动节点的输出类别。
    ///
    /// 返回代码后端使用的映射；校验未通过时返回首个失败诊断。
    pub fn resolve(
        &self,
        stage: Stage,
    ) -> Result<BTreeMap<ShaderNodeId, Option<NodeValueKind>>, NodeDiagnostic> {
        let diagnostics = self.validate(stage);
        if let Some(first) = diagnostics.first() {
            return Err(first.clone());
        }

        let mut resolved: BTreeMap<ShaderNodeId, Option<NodeValueKind>> = BTreeMap::new();
        let mut visits: BTreeMap<ShaderNodeId, Visit> = BTreeMap::new();
        let mut sink = Vec::new();
        for root in self.port_roots() {
            if let alloc::collections::btree_map::Entry::Vacant(entry) = visits.entry(root) {
                entry.insert(Visit::Discovered);
                self.walk_and_check(root, stage, &mut resolved, &mut visits, &mut sink);
            }
        }
        Ok(resolved)
    }
}

/// 深度优先的活动节点集合收集器。
fn collect_live(graph: &ShaderGraph, root: ShaderNodeId, live: &mut BTreeMap<ShaderNodeId, ()>) {
    let mut frames = alloc::vec![root];
    while let Some(id) = frames.pop() {
        if live.contains_key(&id) {
            continue;
        }
        let Some(node) = graph.get(id) else {
            continue;
        };
        let _ = live.insert(id, ());
        for input in &node.inputs {
            if let NodeInput::Node(child) = input
                && graph.contains(*child)
            {
                frames.push(*child);
            }
        }
    }
}

/// 类型灵活的类别所使用的跨端口类型规则。
fn check_ports(kind: &ShaderNodeKind, kinds: &[NodeValueKind]) -> Option<PortDiagnostic> {
    /// 接受匹配的向量类型，或把 float 操作数广播。
    fn float_or_match(a: NodeValueKind, b: NodeValueKind) -> bool {
        a == b || a.is_float() || b.is_float()
    }

    /// 判断类别是否为任意形状的向量。
    fn is_vector(kind: NodeValueKind) -> bool {
        !kind.is_float()
    }

    // 颜色类的节点输入接受 rgb 或 rgba 颜色；生成代码时会丢弃 alpha。
    if matches!(
        kind,
        ShaderNodeKind::Lighting(_)
            | ShaderNodeKind::ToneMap(_)
            | ShaderNodeKind::Fog(_)
            | ShaderNodeKind::SrgbToLinear
            | ShaderNodeKind::LinearToSrgb
    ) && kinds.first().is_some_and(|found| !is_vector(*found))
    {
        return Some(PortDiagnostic::VectorExpected {
            slot: 0,
            found: kinds[0],
        });
    }

    match kind {
        ShaderNodeKind::Add
        | ShaderNodeKind::Subtract
        | ShaderNodeKind::Multiply
        | ShaderNodeKind::Divide
        | ShaderNodeKind::Min
        | ShaderNodeKind::Max => {
            if !float_or_match(kinds[0], kinds[1]) {
                return Some(PortDiagnostic::TypeMismatch {
                    slot: 1,
                    expected: kinds[0],
                    found: kinds[1],
                });
            }
            None
        }
        ShaderNodeKind::Dot => {
            if kinds[0] != kinds[1] || !is_vector(kinds[0]) {
                return Some(PortDiagnostic::TypeMismatch {
                    slot: 1,
                    expected: kinds[0],
                    found: kinds[1],
                });
            }
            None
        }
        ShaderNodeKind::Cross => {
            if kinds != [NodeValueKind::Vec3, NodeValueKind::Vec3] {
                return Some(PortDiagnostic::TypeMismatch {
                    slot: 1,
                    expected: NodeValueKind::Vec3,
                    found: kinds[1],
                });
            }
            None
        }
        ShaderNodeKind::Length | ShaderNodeKind::Normalize => {
            if !is_vector(kinds[0]) {
                return Some(PortDiagnostic::VectorExpected {
                    slot: 0,
                    found: kinds[0],
                });
            }
            None
        }
        ShaderNodeKind::Mix | ShaderNodeKind::Clamp => {
            if kinds[0] != kinds[1] {
                return Some(PortDiagnostic::TypeMismatch {
                    slot: 1,
                    expected: kinds[0],
                    found: kinds[1],
                });
            }
            None
        }
        ShaderNodeKind::Splat(_) => {
            if kinds[0] != NodeValueKind::Float {
                return Some(PortDiagnostic::TypeMismatch {
                    slot: 0,
                    expected: NodeValueKind::Float,
                    found: kinds[0],
                });
            }
            None
        }
        ShaderNodeKind::Component(index) => {
            if !is_vector(kinds[0]) {
                return Some(PortDiagnostic::VectorExpected {
                    slot: 0,
                    found: kinds[0],
                });
            }
            let max = kinds[0].components() as u8;
            if index.index() >= max {
                return Some(PortDiagnostic::ComponentOutOfRange {
                    index: index.index(),
                    max,
                });
            }
            None
        }
        // 颜色类输入接受 vec3 或 vec4（vec4 时忽略 alpha）。
        ShaderNodeKind::Lighting(_)
        | ShaderNodeKind::ToneMap(_)
        | ShaderNodeKind::Fog(_)
        | ShaderNodeKind::SrgbToLinear
        | ShaderNodeKind::LinearToSrgb => {
            if !matches!(kinds[0], NodeValueKind::Vec3 | NodeValueKind::Vec4) {
                return Some(PortDiagnostic::TypeMismatch {
                    slot: 0,
                    expected: NodeValueKind::Vec3,
                    found: kinds[0],
                });
            }
            None
        }
        _ => None,
    }
}

/// 以确定性方式编码节点内容用于哈希。
fn encode_node(node: &ShaderNodeData, payload: &mut Vec<u8>) {
    payload.extend_from_slice(&node.id.0.to_le_bytes());
    encode_kind_payload(&node.kind, payload);
    for input in &node.inputs {
        encode_port(Some(input), payload);
    }
}

/// 编码类别参数（不含节点 id 与输入端口），使后端能够构建完全相同的
/// CSE 键。
pub(crate) fn encode_kind_payload(kind: &ShaderNodeKind, payload: &mut Vec<u8>) {
    payload.extend_from_slice(kind.identifier().as_bytes());
    match kind {
        ShaderNodeKind::Constant(value) => encode_value(value, payload),
        ShaderNodeKind::Uniform(uniform) => {
            payload.extend_from_slice(uniform.identifier().as_bytes());
        }
        ShaderNodeKind::Attribute(attribute) => {
            payload.extend_from_slice(attribute.varying_name().as_bytes());
        }
        ShaderNodeKind::Splat(target) => payload.push(kind_tag(*target)),
        ShaderNodeKind::Component(index) => payload.push(index.index()),
        ShaderNodeKind::Fresnel(power) => {
            payload.extend_from_slice(&power.to_bits().to_le_bytes());
        }
        ShaderNodeKind::Lighting(style) => match style {
            LightingStyle::Lambert => payload.push(0),
            LightingStyle::Phong => payload.push(1),
            LightingStyle::Toon(bands) => payload.extend_from_slice(&bands.to_le_bytes()),
        },
        ShaderNodeKind::ToneMap(tonemap) => match tonemap {
            crate::node::ToneMapKind::None => payload.push(0),
            crate::node::ToneMapKind::Reinhard => payload.push(1),
            crate::node::ToneMapKind::Aces => payload.push(2),
            crate::node::ToneMapKind::Exposure(exposure) => {
                payload.push(3);
                payload.extend_from_slice(&exposure.to_bits().to_le_bytes());
            }
        },
        ShaderNodeKind::Fog(style) => match style {
            FogStyle::Exponential { density, color } => {
                payload.extend_from_slice(&density.to_bits().to_le_bytes());
                encode_value(color, payload);
            }
            FogStyle::Linear { near, far, color } => {
                payload.extend_from_slice(&near.to_bits().to_le_bytes());
                payload.extend_from_slice(&far.to_bits().to_le_bytes());
                encode_value(color, payload);
            }
        },
        ShaderNodeKind::PostParam(index) => payload.push(*index),
        _ => {}
    }
}

/// 以确定性方式编码内联值用于哈希。
fn encode_value(value: &NodeValue, payload: &mut Vec<u8>) {
    for word in value.bit_pattern() {
        payload.extend_from_slice(&word.to_le_bytes());
    }
}

/// 以确定性方式编码输出端口用于哈希。
fn encode_port(port: Option<&NodeInput>, payload: &mut Vec<u8>) {
    match port {
        Some(NodeInput::Node(id)) => {
            payload.push(0);
            payload.extend_from_slice(&id.0.to_le_bytes());
        }
        Some(NodeInput::Value(value)) => {
            payload.push(1);
            encode_value(value, payload);
        }
        None => payload.push(2),
    }
}

/// 值类别的单字节标签。
#[inline]
const fn kind_tag(kind: NodeValueKind) -> u8 {
    match kind {
        NodeValueKind::Float => 0,
        NodeValueKind::Vec2 => 1,
        NodeValueKind::Vec3 => 2,
        NodeValueKind::Vec4 => 3,
    }
}
