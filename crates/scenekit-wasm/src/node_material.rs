//! 面向浏览器工具的独立着色器节点 GLSL 预检（scenekit v1.6.0），位于 `nodes`
//! 功能标志之后。
//!
//! 浏览器用户提交序列化的 [`scenekit_nodes::NodeMaterial`]；scenekit 解析图、
//! 生成两个 GLSL 阶段，并报告第一条诊断信息，全程不涉及 GPU 或渲染器状态。
//! 这样节点编辑器就能在任何内容上传之前呈现编译结果。

use wasm_bindgen::prelude::*;

use scenekit_nodes::{NodeMaterial, generate_material_glsl};

/// 序列化的 `NodeMaterial` -> 生成的 GLSL，如有问题附带一条诊断信息。
///
/// 返回的 [`NodeMaterialPreflight`] 从不抛出异常：失败通过它的 `error` getter
/// 呈现，便于编辑器界面内联显示。
#[wasm_bindgen(js_name = compileNodeMaterialGlsl)]
pub fn compile_node_material_glsl(material_json: &str) -> Result<NodeMaterialPreflight, JsValue> {
    let material: NodeMaterial = match serde_json::from_str(material_json) {
        Ok(material) => material,
        Err(error) => {
            return Ok(NodeMaterialPreflight::failed(format!(
                "invalid material json: {error}"
            )));
        }
    };
    Ok(match preflight(&material) {
        Ok(glsl) => NodeMaterialPreflight::compiled(glsl),
        Err(message) => NodeMaterialPreflight::failed(message),
    })
}

/// 校验序列化的 `NodeMaterial`，不生成任何着色器代码。
///
/// 材质有效时返回 `None`，否则返回第一条诊断文本。
#[wasm_bindgen(js_name = validateNodeMaterialJson)]
pub fn validate_node_material_json(material_json: &str) -> Result<Option<String>, JsValue> {
    let material: NodeMaterial = match serde_json::from_str(material_json) {
        Ok(material) => material,
        Err(error) => {
            return Err(JsValue::from_str(&format!(
                "invalid material json: {error}"
            )));
        }
    };
    let mut diagnostics = material.validate();
    if let Some(diagnostic) = diagnostics.pop() {
        return Ok(Some(diagnostic.to_string()));
    }
    Ok(None)
}

/// 解析并编译单个材质，得到（顶点、片元）GLSL。
fn preflight(material: &NodeMaterial) -> Result<(String, String), String> {
    if !material.validate().is_empty() {
        let diagnostic = material.validate()[0].to_string();
        return Err(diagnostic);
    }
    let glsl = generate_material_glsl(material, &scenekit_nodes::GlslOptions)
        .map_err(|diagnostic| diagnostic.to_string())?;
    Ok((
        glsl.vertex_source().to_owned(),
        glsl.fragment_source().to_owned(),
    ))
}

/// 与 JavaScript 交换的预检结果。
#[wasm_bindgen]
pub struct NodeMaterialPreflight {
    vertex_source: String,
    fragment_source: String,
    error: Option<String>,
}

#[wasm_bindgen]
impl NodeMaterialPreflight {
    /// 生成的顶点阶段；预检失败时为空。
    #[wasm_bindgen(getter)]
    pub fn vertex_source(&self) -> String {
        self.vertex_source.clone()
    }

    /// 生成的片元阶段；预检失败时为空。
    #[wasm_bindgen(getter)]
    pub fn fragment_source(&self) -> String {
        self.fragment_source.clone()
    }

    /// 两个阶段是否都干净地生成。
    #[wasm_bindgen(getter, js_name = ok)]
    pub fn ok(&self) -> bool {
        self.error.is_none()
    }

    /// 第一条诊断文本；编译干净时为 `undefined`。
    #[wasm_bindgen(getter)]
    pub fn error(&self) -> Option<String> {
        self.error.clone()
    }
}

impl NodeMaterialPreflight {
    /// 成功的预检负载。
    fn compiled(sources: (String, String)) -> Self {
        Self {
            vertex_source: sources.0,
            fragment_source: sources.1,
            error: None,
        }
    }

    /// 失败的预检负载，带一对空的着色阶段。
    fn failed(message: String) -> Self {
        Self {
            vertex_source: String::new(),
            fragment_source: String::new(),
            error: Some(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scenekit_nodes::{ShaderGraph, ShaderNodeKind, UniformInput};

    fn material_json() -> String {
        let material = NodeMaterial::new("preflight", passthrough_graph());
        serde_json::to_string(&material).unwrap()
    }

    fn passthrough_graph() -> ShaderGraph {
        let mut graph = ShaderGraph::new();
        let source = graph.push(ShaderNodeKind::Uniform(UniformInput::BaseColor));
        graph.add_fragment_output(source, None);
        graph
    }

    #[test]
    fn clean_json_compiles_both_stages() {
        let preflight = compile_node_material_glsl(&material_json()).unwrap();
        assert!(preflight.ok());
        assert!(preflight.vertex_source().contains("gl_Position"));
        assert!(preflight.fragment_source().contains("out vec4 frag_color"));
    }

    #[test]
    fn invalid_json_reports_parse_failure() {
        let preflight = compile_node_material_glsl("{not json").unwrap();
        assert!(!preflight.ok());
        assert!(preflight.error().unwrap().contains("invalid material json"));
    }

    #[test]
    fn broken_graph_reports_port_diagnostics() {
        // 让 ScreenUv（Vec2）接入 Saturate，本应期望 float 或匹配的形状；
        // Vec2 -> vec4 的 saturate 失配必须作为诊断信息呈现。
        let mut graph = ShaderGraph::new();
        let screen_uv = graph.push(ShaderNodeKind::ScreenUv);
        let flat = graph.chain(
            ShaderNodeKind::Splat(scenekit_nodes::NodeValueKind::Float),
            screen_uv,
        );
        graph.add_fragment_output(flat, None);
        let material = NodeMaterial::new("broken", graph);
        let json = serde_json::to_string(&material).unwrap();
        let preflight = compile_node_material_glsl(&json).unwrap();
        assert!(!preflight.ok());
        assert!(preflight.error().is_some());
    }
}
