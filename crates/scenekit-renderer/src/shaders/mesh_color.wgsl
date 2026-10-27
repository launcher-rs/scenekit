struct FrameUniform {
    view_projection: mat4x4<f32>,
    camera_position_frame: vec4<f32>,
    resolution: vec4<f32>,
};

// 逐绘制皮肤寻址信息，随 world 一起放在 object uniform 里。
// 全局皮肤存储按 `*_base` 偏移索引，避免为蒙皮新增第 5 个绑组。
struct SkinBlock {
    joint_base: u32,
    morph_base: u32,
    weight_base: u32,
    flags: u32,
    vertex_count: u32,
    morph_count: u32,
    reserved0: u32,
    reserved1: u32,
};

struct ObjectUniform {
    world: mat4x4<f32>,
    skin: SkinBlock,
};

struct MaterialUniform {
    base_color: vec4<f32>,
    emissive_cutoff: vec4<f32>,
    params: vec4<f32>,
};

struct LightUniform {
    ambient: vec4<f32>,
    directional_direction: vec4<f32>,
    directional_color: vec4<f32>,
    point_position_range: vec4<f32>,
    point_color: vec4<f32>,
    spot_direction_angle: vec4<f32>,
    spot_color: vec4<f32>,
    environment: vec4<f32>,
    counts: vec4<f32>,
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) world_position: vec3<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
// 皮肤存储：所有网格的关节最终矩阵、morph 增量与 morph 权重各占一只只读
// 存储缓冲，顶点阶段只读满足 WebGPU 对顶点存储缓冲的只读限制。
@group(0) @binding(1) var<storage, read> skin_joints: array<mat4x4<f32>>;
@group(0) @binding(2) var<storage, read> skin_morph_deltas: array<vec3<f32>>;
@group(0) @binding(3) var<storage, read> skin_morph_weights: array<f32>;
@group(1) @binding(0) var<uniform> object: ObjectUniform;
@group(2) @binding(0) var<uniform> material: MaterialUniform;
@group(2) @binding(1) var material_sampler: sampler;
@group(2) @binding(2) var material_albedo: texture_2d<f32>;
@group(3) @binding(0) var<uniform> lights: LightUniform;

const SKIN_FLAG_JOINTS: u32 = 1u;
const SKIN_FLAG_MORPH: u32 = 2u;
const SKIN_NORMAL_EPSILON: f32 = 0.000001;

/// 长度足够时归一化，否则返回零向量（与 CPU 侧 `Vec3::normalize` 一致）。
fn normalize_or_zero(value: vec3<f32>) -> vec3<f32> {
    let magnitude = length(value);
    return select(vec3<f32>(0.0, 0.0, 0.0), value / magnitude, magnitude > SKIN_NORMAL_EPSILON);
}

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    let world_position = object.world * vec4<f32>(position, 1.0);
    let world_normal = normalize((object.world * vec4<f32>(normal, 0.0)).xyz);
    out.position = frame.view_projection * world_position;
    out.color = material.base_color * vec4<f32>(color.rgb, max(color.a, 1.0));
    out.normal = world_normal;
    out.uv = uv;
    out.world_position = world_position.xyz;
    return out;
}

// 蒙皮/变形变体：与 vs_main 同模块的第二个入口点，由管线按需选择。
// naga 没有预处理器，所以不能用 #ifdef 复用 vs_main。
@vertex
fn vs_main_skinned(
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(5) joints: vec4<u32>,
    @location(6) weights: vec4<f32>,
    @builtin(vertex_index) vertex_index: u32,
) -> VsOut {
    var out: VsOut;
    var local_position = position;
    var local_normal = normal;
    let skin = object.skin;

    if ((skin.flags & SKIN_FLAG_MORPH) != 0u) {
        let stride = skin.vertex_count * 2u;
        for (var morph: u32 = 0u; morph < skin.morph_count; morph = morph + 1u) {
            let weight = skin_morph_weights[skin.weight_base + morph];
            if (weight == 0.0) {
                continue;
            }
            let block = skin.morph_base + morph * stride;
            local_position = local_position + skin_morph_deltas[block + vertex_index] * weight;
            local_normal = local_normal
                + skin_morph_deltas[block + skin.vertex_count + vertex_index] * weight;
        }
    }

    var world_position: vec4<f32>;
    var world_normal: vec3<f32>;
    if ((skin.flags & SKIN_FLAG_JOINTS) != 0u) {
        // 关节矩阵已是 world * inverse_bind，因此这里不再乘 object.world，
        // 与 scenekit_mesh::skin::cpu_skin 的公式保持一致。
        var blended_position = vec4<f32>(0.0, 0.0, 0.0, 0.0);
        var blended_normal = vec3<f32>(0.0, 0.0, 0.0);
        for (var influence: u32 = 0u; influence < 4u; influence = influence + 1u) {
            let weight = weights[influence];
            if (weight == 0.0) {
                continue;
            }
            let joint = skin_joints[skin.joint_base + joints[influence]];
            blended_position = blended_position + joint * vec4<f32>(local_position, 1.0) * weight;
            blended_normal = blended_normal + (joint * vec4<f32>(local_normal, 0.0)).xyz * weight;
        }
        world_position = blended_position;
        world_normal = blended_normal;
    } else {
        world_position = object.world * vec4<f32>(local_position, 1.0);
        world_normal = (object.world * vec4<f32>(local_normal, 0.0)).xyz;
    }

    out.position = frame.view_projection * world_position;
    out.color = material.base_color * vec4<f32>(color.rgb, max(color.a, 1.0));
    out.normal = normalize_or_zero(world_normal);
    out.uv = uv;
    out.world_position = world_position.xyz;
    return out;
}

fn has_feature(bits: f32, flag: f32) -> bool {
    let divided = floor(bits / flag);
    return divided - floor(divided * 0.5) * 2.0 >= 1.0;
}

@fragment
fn fs_main(
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) world_position: vec3<f32>,
) -> @location(0) vec4<f32> {
    let shader_code = material.params.z;
    let feature_bits = material.params.w;
    let n = normalize(normal);
    if (shader_code > 5.5) {
        return vec4<f32>(n * 0.5 + vec3<f32>(0.5), color.a);
    }

    var base = color;
    if (has_feature(feature_bits, 2.0)) {
        base *= textureSample(material_albedo, material_sampler, uv);
    }
    if (material.emissive_cutoff.a >= 0.0 && base.a < material.emissive_cutoff.a) {
        discard;
    }

    let light_dir = normalize(-lights.directional_direction.xyz);
    var diffuse = max(dot(n, light_dir), 0.0) * lights.directional_color.a;
    let to_point = lights.point_position_range.xyz - world_position;
    let point_distance = max(length(to_point), 0.001);
    let point_range = lights.point_position_range.w;
    let point_attenuation = select(
        1.0 / (point_distance * point_distance),
        max(1.0 - point_distance / max(point_range, 0.001), 0.0),
        point_range > 0.0,
    );
    // 距离已钳到 0.001，直接用它归一化：光源与片元重合时也不会出现 0/0。
    diffuse += max(dot(n, to_point / point_distance), 0.0) * lights.point_color.a * point_attenuation;

    if (shader_code > 3.5 && shader_code < 4.5) {
        diffuse = floor(diffuse * 4.0) / 3.0;
    }
    let ambient = lights.ambient.rgb + lights.environment.rgb * lights.environment.a;
    let metallic = material.params.x;
    let roughness = max(material.params.y, 0.04);
    let specular_boost = (1.0 - roughness) * (0.16 + metallic * 0.5);
    let physical_boost = select(0.0, 0.08, shader_code > 0.5 && shader_code < 1.5);
    let unlit = shader_code > 1.5 && shader_code < 2.5;
    let lambert = shader_code > 2.5 && shader_code < 3.5;
    let light_scale = select(
        ambient + vec3<f32>(diffuse + specular_boost + physical_boost),
        vec3<f32>(1.0),
        unlit,
    );
    let lambert_scale = select(vec3<f32>(1.0), vec3<f32>(0.86), lambert);
    var lit = base.rgb * light_scale * lambert_scale + material.emissive_cutoff.rgb;
    if (lights.directional_direction.w > 0.5 && world_position.y < 0.04) {
        let contact = smoothstep(2.2, 0.1, length(world_position.xz));
        lit *= 1.0 - contact * 0.22;
    }
    let wire_boost = select(vec3<f32>(1.0), vec3<f32>(1.22), shader_code > 4.5 && shader_code < 5.5);
    return vec4<f32>(lit * wire_boost, base.a);
}
