use alloc::format;
use alloc::string::{String, ToString};
use core::fmt;

use crate::graph::NodeDiagnostic;
use crate::material::NodeMaterial;
use crate::node::Stage;
use crate::post::PostNodeEffect;
use crate::value::NodeValueKind;
use crate::wgsl::{Engine, Needs, Scope};

/// 供 GLSL 生成使用的保留配置；仅为与 [`crate::wgsl::WgslOptions`] 保持后端对等
/// 而保留。
#[derive(Clone, Copy, Debug, Default)]
pub struct GlslOptions;

/// 生成的 GLSL ES 3.00 程序对（顶点 + 片元源码）。
///
/// 宿主按名称绑定属性（`position`、`normal`、`uv`、`color`、`tangent`；后处理那
/// 一套用 `gl_VertexID` 合成顶点），并按源码中声明的扁平化名称绑定 uniform。节点
/// 语句与 [`crate::wgsl`] 的 WGSL 输出逐字节一致，只有类型构造器和 uniform 访问
/// 方式不同。
#[derive(Clone, Debug)]
pub struct NodeGlslProgram {
    label: Option<String>,
    vertex_source: String,
    fragment_source: String,
}

impl NodeGlslProgram {
    /// 返回程序标签，若已设置。
    #[inline]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// 返回顶点阶段的 GLSL 源码。
    #[inline]
    pub fn vertex_source(&self) -> &str {
        &self.vertex_source
    }

    /// 返回片元阶段的 GLSL 源码。
    #[inline]
    pub fn fragment_source(&self) -> &str {
        &self.fragment_source
    }
}

impl fmt::Display for NodeGlslProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("-- vertex --\n")?;
        f.write_str(&self.vertex_source)?;
        f.write_str("\n-- fragment --\n")?;
        f.write_str(&self.fragment_source)
    }
}

/// 为节点材质生成 GLSL ES 3.00 程序对。
///
/// # 错误
/// 返回图校验产生的第一条 [`NodeDiagnostic`]。
pub fn generate_material_glsl(
    material: &NodeMaterial,
    _options: &GlslOptions,
) -> Result<NodeGlslProgram, NodeDiagnostic> {
    let graph = material.graph();
    let resolved = graph.resolve(Stage::Fragment)?;
    let order = graph.fragment_order();

    let mut fs = Engine::new(false, Scope::Fragment, graph, &resolved);
    fs.compile_order(&order);
    let color_text = fs.color_port_text();
    let alpha_text = fs.alpha_port_text();
    let library = glsl_library(&fs.needs);
    let color_kind =
        crate::wgsl::port_resolved_kind(&resolved, graph.fragment_color(), NodeValueKind::Vec4);

    let mut vs = Engine::new(false, Scope::Vertex, graph, &resolved);
    let mut vertex_statements = String::new();
    let mut vertex_offset_text = String::new();
    if let Some(vertex_order) = graph.vertex_order() {
        vs.compile_order(&vertex_order);
        vertex_offset_text = vs.port_text(graph.vertex_offset());
        vertex_statements = vs.statements;
    }

    Ok(NodeGlslProgram {
        label: Some(material.name().to_string()),
        vertex_source: material_vertex_stage(&vertex_statements, &vertex_offset_text, &library),
        fragment_source: material_fragment_stage(
            &fs.statements,
            &color_text,
            &alpha_text,
            &library,
            color_kind,
        ),
    })
}

/// 为后处理节点效果生成 GLSL ES 3.00 程序对。
///
/// # 错误
/// 返回图校验产生的第一条 [`NodeDiagnostic`]。
pub fn generate_post_glsl(
    effect: &PostNodeEffect,
    _options: &GlslOptions,
) -> Result<NodeGlslProgram, NodeDiagnostic> {
    let graph = effect.graph();
    let resolved = graph.resolve(Stage::Post)?;
    let order = graph.fragment_order();

    let mut fs = Engine::new(false, Scope::Post, graph, &resolved);
    fs.compile_order(&order);
    let color_text = fs.color_port_text();
    let color_kind =
        crate::wgsl::port_resolved_kind(&resolved, graph.fragment_color(), NodeValueKind::Vec4);

    Ok(NodeGlslProgram {
        label: Some(effect.name().to_string()),
        vertex_source: post_vertex_stage(),
        fragment_source: post_fragment_stage(
            &fs.statements,
            &color_text,
            &glsl_library(&fs.needs),
            color_kind,
        ),
    })
}

/// 两个材质阶段共享的扁平 uniform 声明；宿主按名称绑定，未使用的条目
/// 依然是合法 GLSL。
fn push_glsl_uniforms(source: &mut String) {
    source.push_str("uniform mat4 view_projection;\n");
    source.push_str("uniform mat4 world;\n");
    source.push_str("uniform vec2 resolution;\n");
    source.push_str("uniform float time;\n");
    source.push_str("uniform vec3 camera_position;\n");
    source.push_str("uniform vec4 material_base_color;\n");
    source.push_str("uniform vec3 material_emissive;\n");
    source.push_str("uniform float material_metallic;\n");
    source.push_str("uniform float material_roughness;\n");
    source.push_str("uniform float material_alpha_cutoff;\n");
    source.push_str("uniform vec4 ambient;\n");
    source.push_str("uniform vec4 directional_direction;\n");
    source.push_str("uniform vec4 directional_color;\n");
    source.push_str("uniform vec4 point_position_range;\n");
    source.push_str("uniform vec4 point_color;\n");
    source.push_str("uniform vec4 environment;\n");
    source.push_str("uniform sampler2D material_albedo;\n");
}

/// 材质 GLSL 顶点阶段。
fn material_vertex_stage(statements: &str, offset_text: &str, library: &str) -> String {
    let mut source = String::with_capacity(1024);
    source.push_str("#version 300 es\n");
    source.push_str("precision highp float;\n\n");
    source.push_str("// scenekit v1.6 node material — GLSL ES 3.00 (WebGL2), vertex stage\n\n");
    source.push_str("in vec3 position;\n");
    source.push_str("in vec3 normal;\n");
    source.push_str("in vec2 uv;\n");
    source.push_str("in vec4 color;\n");
    source.push_str("in vec4 tangent;\n\n");
    push_glsl_uniforms(&mut source);
    source.push_str("\nout vec4 v_color;\nout vec3 v_normal;\nout vec2 v_uv;\nout vec3 v_world_position;\nout vec4 v_tangent;\nout vec3 v_position;\n\n");
    source.push_str(library);
    source.push_str("\nvoid main() {\n");
    source.push_str("    vec3 displaced = position;\n");
    source.push_str(statements);
    if !offset_text.is_empty() {
        source.push_str(&format!("    displaced = displaced + {};\n", offset_text));
    }
    source.push_str("    vec4 world4 = world * vec4(displaced, 1.0);\n");
    source.push_str("    gl_Position = view_projection * world4;\n");
    source.push_str("    v_color = color;\n");
    source.push_str("    v_normal = normalize((world * vec4(normal, 0.0)).xyz);\n");
    source.push_str("    v_uv = uv;\n");
    source.push_str("    v_world_position = world4.xyz;\n");
    source.push_str("    v_tangent = tangent;\n");
    source.push_str("    v_position = displaced;\n}\n");
    source
}

/// 材质 GLSL 片元阶段。
fn material_fragment_stage(
    statements: &str,
    color_text: &str,
    alpha_text: &str,
    library: &str,
    color_kind: NodeValueKind,
) -> String {
    let mut source = String::with_capacity(1024);
    source.push_str("#version 300 es\n");
    source.push_str("precision highp float;\n\n");
    source.push_str("// scenekit v1.6 node material — GLSL ES 3.00 (WebGL2), fragment stage\n\n");
    source.push_str("in vec4 v_color;\n");
    source.push_str("in vec3 v_normal;\n");
    source.push_str("in vec2 v_uv;\n");
    source.push_str("in vec3 v_world_position;\n");
    source.push_str("in vec4 v_tangent;\n");
    source.push_str("in vec3 v_position;\n\n");
    source.push_str("out vec4 frag_color;\n\n");
    push_glsl_uniforms(&mut source);
    source.push('\n');
    source.push_str(library);
    source.push_str("\nvoid main() {\n");
    source.push_str(statements);
    match color_kind {
        // vec3 结果（光照、雾）不能经由 GLSL 的 vec4(vec3) 构造器丢掉 alpha，
        // 该构造器会把 w 补成 0。
        NodeValueKind::Vec3 => {
            source.push_str(&format!(
                "    vec4 final_color = vec4({}, {});\n",
                color_text, alpha_text
            ));
        }
        _ => {
            source.push_str(&format!(
                "    vec4 final_color = vec4({});\n    final_color.a = {};\n",
                color_text, alpha_text
            ));
        }
    }
    source.push_str("    if (material_alpha_cutoff >= 0.0 && final_color.a < material_alpha_cutoff) {\n        discard;\n    }\n");
    source.push_str("    frag_color = final_color;\n}\n");
    source
}

/// 后处理 GLSL 全屏三角形顶点阶段（对应 scenekit 后处理通道）。
fn post_vertex_stage() -> String {
    let mut source = String::with_capacity(512);
    source.push_str("#version 300 es\n");
    source.push_str("precision highp float;\n\n");
    source.push_str("// scenekit v1.6 post node effect — GLSL ES 3.00 (WebGL2), vertex stage\n\n");
    source.push_str("out vec2 v_uv;\n\nvoid main() {\n");
    source.push_str(
        "    vec2 positions[3] = vec2[3](vec2(-1.0, -3.0), vec2(3.0, 1.0), vec2(-1.0, 1.0));\n",
    );
    source.push_str("    vec2 position = positions[gl_VertexID];\n");
    source.push_str("    gl_Position = vec4(position, 0.0, 1.0);\n");
    source.push_str("    v_uv = position * vec2(0.5, -0.5) + vec2(0.5, 0.5);\n}\n");
    source
}

/// 后处理 GLSL 片元阶段。
fn post_fragment_stage(
    statements: &str,
    color_text: &str,
    library: &str,
    color_kind: NodeValueKind,
) -> String {
    let mut source = String::with_capacity(768);
    source.push_str("#version 300 es\n");
    source.push_str("precision highp float;\n\n");
    source
        .push_str("// scenekit v1.6 post node effect — GLSL ES 3.00 (WebGL2), fragment stage\n\n");
    source.push_str("in vec2 v_uv;\n\nout vec4 frag_color;\n\n");
    source.push_str("uniform sampler2D post_texture;\n");
    source.push_str("uniform vec4 values0;\n");
    source.push_str("uniform vec4 values1;\n");
    source.push_str("uniform vec2 resolution;\n");
    source.push_str("uniform float time;\n\n");
    source.push_str(library);
    source.push_str("\nvoid main() {\n");
    source.push_str(statements);
    match color_kind {
        NodeValueKind::Vec3 => {
            source.push_str(&format!("    frag_color = vec4({}, 1.0);\n", color_text));
        }
        _ => {
            source.push_str(&format!("    frag_color = vec4({});\n", color_text));
        }
    }
    source
}

/// 按需生成的 GLSL 辅助函数库（对应 [`crate::wgsl`] 的 WGSL 库）。
fn glsl_library(needs: &Needs) -> String {
    let mut source = String::new();
    if needs.any_lighting() {
        source.push_str(
            "vec3 scenekit_light_lambert(vec3 base_color, vec3 n, vec3 world_position) {\n",
        );
        source.push_str("    vec3 light_dir = normalize(-directional_direction.xyz);\n");
        source.push_str("    float diffuse = max(dot(n, light_dir), 0.0) * directional_color.a;\n");
        source.push_str("    vec3 to_point = point_position_range.xyz - world_position;\n");
        source.push_str("    float point_distance = max(length(to_point), 0.001);\n");
        source.push_str("    float point_range = point_position_range.w;\n");
        source.push_str("    float point_attenuation = point_range > 0.0 ? max(1.0 - point_distance / max(point_range, 0.001), 0.0) : 1.0 / (point_distance * point_distance);\n");
        source.push_str("    diffuse += max(dot(n, normalize(to_point)), 0.0) * point_color.a * point_attenuation;\n");
        source
            .push_str("    vec3 scene_ambient = ambient.rgb + environment.rgb * environment.a;\n");
        source.push_str("    return base_color * (scene_ambient + vec3(diffuse));\n}\n\n");
    }
    if needs.phong {
        source.push_str(
            "vec3 scenekit_light_phong(vec3 base_color, vec3 n, vec3 world_position) {\n",
        );
        source.push_str("    vec3 lit = scenekit_light_lambert(base_color, n, world_position);\n");
        source.push_str("    vec3 light_dir = normalize(-directional_direction.xyz);\n");
        source.push_str("    vec3 view_dir = normalize(camera_position - world_position);\n");
        source.push_str("    vec3 half_dir = normalize(light_dir + view_dir);\n");
        source.push_str("    float roughness = max(material_roughness, 0.04);\n");
        source.push_str("    float spec_exp = 8.0 + (1.0 - roughness) * 88.0;\n");
        source.push_str(
            "    float specular = pow(max(dot(n, half_dir), 0.0), spec_exp) * (1.0 - roughness);\n",
        );
        source.push_str("    return lit + vec3(specular) * directional_color.rgb;\n}\n\n");
    }
    if needs.toon {
        source.push_str(
            "vec3 scenekit_light_toon(vec3 base_color, vec3 n, vec3 world_position, float bands) {\n",
        );
        source.push_str("    vec3 lit = scenekit_light_lambert(base_color, n, world_position);\n");
        source.push_str("    vec3 light_scale = max(lit, vec3(0.001));\n");
        source.push_str("    vec3 quantized = floor(light_scale * bands) / (bands - 1.0);\n");
        source.push_str("    return clamp(quantized, vec3(0.0), vec3(1.0));\n}\n\n");
    }
    if needs.tonemap_reinhard {
        source.push_str("vec3 scenekit_tonemap_reinhard(vec3 color) {\n    return color / (vec3(1.0) + color);\n}\n\n");
    }
    if needs.tonemap_aces {
        source.push_str("vec3 scenekit_tonemap_aces(vec3 color) {\n");
        source.push_str("    const float a = 2.51;\n    const float b = 0.03;\n    const float c = 2.43;\n    const float d = 0.59;\n    const float e = 0.14;\n");
        source.push_str("    return clamp((color * (a * color + vec3(b))) / (color * (c * color + vec3(d)) + vec3(e)), vec3(0.0), vec3(1.0));\n}\n\n");
    }
    if needs.tonemap_exposure {
        source.push_str("vec3 scenekit_tonemap_exposure(vec3 color, float exposure) {\n    return vec3(1.0) - exp(-color * vec3(exposure));\n}\n\n");
    }
    if needs.srgb_to_linear || needs.linear_to_srgb {
        source.push_str("float scenekit_srgb_channel_to_linear(float channel) {\n");
        source.push_str("    float low = channel / 12.92;\n");
        source.push_str("    float high = pow((channel + 0.055) / 1.055, 2.4);\n");
        source.push_str("    return channel <= 0.04045 ? low : high;\n}\n");
        source.push_str("float scenekit_srgb_channel_from_linear(float channel) {\n");
        source.push_str("    float low = max(channel, 0.0) * 12.92;\n");
        source.push_str("    float high = 1.055 * pow(max(channel, 0.0), 1.0 / 2.4) - 0.055;\n");
        source.push_str("    return channel <= 0.0031308 ? low : high;\n}\n");
    }
    if needs.srgb_to_linear {
        source.push_str("vec3 scenekit_srgb_to_linear(vec3 color) {\n");
        source.push_str("    return vec3(scenekit_srgb_channel_to_linear(color.r), scenekit_srgb_channel_to_linear(color.g), scenekit_srgb_channel_to_linear(color.b));\n}\n");
    }
    if needs.linear_to_srgb {
        source.push_str("vec3 scenekit_linear_to_srgb(vec3 color) {\n");
        source.push_str("    return vec3(scenekit_srgb_channel_from_linear(color.r), scenekit_srgb_channel_from_linear(color.g), scenekit_srgb_channel_from_linear(color.b));\n}\n");
    }
    source
}
