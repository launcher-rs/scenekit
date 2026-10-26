#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 渲染器 API 的门面 crate。
//!
//! 此版本重新导出了基础 crate、无 GPU 场景图、
//! CPU 端几何体、材质、灯光、纹理、相机、可选加载器、
//! 射线投射、调试辅助几何体、可选 Animato 和 WASM 集成、
//! 可选后处理以及可选渲染器 API。

extern crate alloc;

pub use scenekit_core::*;
pub use scenekit_input::*;
pub use scenekit_math::*;

#[cfg(feature = "scene")]
pub use scenekit_scene::*;

#[cfg(feature = "camera")]
pub use scenekit_camera::*;

#[cfg(feature = "mesh")]
pub use scenekit_mesh::*;

#[cfg(feature = "material")]
pub use scenekit_material::*;

// v1.8.0 environment crates: GPU-free terrain/sky/water math. The scene
// schema (TerrainId/SkyId/WaterId) and material descriptors arrive via the
// core and material globs above. Terrain/sky lists are curated because the
// `lod`/`sky`/`sun` module names collide with the scene, material, and
// light crate module globs.
#[cfg(feature = "terrain")]
pub use scenekit_terrain::{
    ChunkCoord, ChunkStreamer, Heightmap, LodBand, LodPolicy, NoiseConfig, SPLAT_LAYER_COUNT,
    SplatLayer, SplatMap, StreamDiff, TerrainChunk, TerrainCollider, TerrainConfig, TerrainGrid,
    noise_heights,
};

#[cfg(feature = "sky")]
pub use scenekit_sky::{
    GroundedSkybox, SkyAmbient, SkyModel, SunPosition, bake_ambient, bake_equirectangular,
    bake_light_probe,
};

#[cfg(feature = "water")]
pub use scenekit_water::*;

// v1.9.0 CPU bridges: XR session planning, spatial audio systems, and the
// deterministic physics penalty solver. All three are GPU-free CPU
// source-of-truth crates with no engine or SDK dependency. Curated lists
// beyond v1.8-style globs: the crates' module namespaces (`xr`, `audio`,
// `physics`, `world`, `sync`, ...) and constants would shadow the
// scene/input glob re-exports above, and the camera stereo surface
// (`XrCameraRig`, `XrEyeProjection`, `XrFov`) already arrives via the
// `camera` glob.
#[cfg(feature = "xr")]
pub use scenekit_xr::{
    FEATURE_NAMES, JOINT_INDEX_TIP, JOINT_THUMB_TIP, JOINT_WRIST, XR_ANCHOR_MAX_AGE,
    XR_FEATURE_COUNT, XR_HAND_JOINT_COUNT, XR_HIT_MAX_RESULTS, XR_MAX_VIEWPORT_SCALE, XR_VERSION,
    XrAmbientEstimate, XrAnchor, XrAnchorStore, XrController, XrControllerBay,
    XrControllerSnapshot, XrFeatureIter, XrFeatures, XrFoveation, XrFramePlan, XrFrameStats,
    XrHandFrame, XrHit, XrHitSurface, XrHitTestProbe, XrJointPose, XrLightEstimate,
    XrLightEstimationMode, XrPlane, XrPlaneKind, XrPlaneStore, XrPose, XrReferenceSpace,
    XrSessionMode, XrSessionPlan, XrSessionPlanError, XrSessionState, XrSpace, XrViewport,
};

#[cfg(feature = "audio")]
pub use scenekit_audio::{
    AUDIO_LISTENER_MAX_SOURCES, AUDIO_VERSION, AnalyserBand, AnalyserFrame, AttenuationModel,
    AudioAnalyser, AudioChannel, AudioListener, AudioLoop, AudioSource, AudioStreamPlan,
    DistanceGain, DopplerModel, DopplerShift, PlaybackState, SPEED_OF_SOUND, STREAM_MAX_CHUNKS,
    STREAM_UNDERRUN_CAPACITY, SpatialDecision, SpatialMix, SpeakerLayout, StreamFormat,
    StreamState, blend_pan, compute_spatial_decision, compute_spatial_gain,
};

#[cfg(feature = "physics")]
pub use scenekit_physics::{
    CharacterInput, CharacterState, CharacterStepResult, Collider, ColliderGroup, ColliderShape,
    Contact, ContactEvent, GRAVITY_DEFAULT, GroundContact, MAX_LINEAR_VELOCITY, MAX_SUBSTEP_DT,
    MAX_SUBSTEPS, MIN_BODY_MASS, MIN_FRICTION, PHYSICS_DEFAULT_STEP_OFFSET,
    PHYSICS_GROUND_REATTACH_SPEED, PHYSICS_MAX_CLIMBABLE_SLOPE, PHYSICS_VERSION, PhysicsBody,
    PhysicsTransformSync, PhysicsWorld, REST_CONTACT_VELOCITY, RigidBodyKind,
    SLEEP_FRAME_THRESHOLD, SLEEP_MOTION_THRESHOLD, SpatialQueryHit, SyncEntry, SyncQueue,
    WIREFRAME_SEGMENTS, WORLD_MAX_BODIES, WireframeSeg, WorldEvent, debug_wireframe,
    debug_wireframe_world, wireframe_box, wireframe_capsule, wireframe_sphere,
};

#[cfg(all(feature = "physics", feature = "helpers"))]
pub use scenekit_helpers::ColliderDebugHelper;

// v1.10.0 UI tooling: the renderer-agnostic model layer behind editor and
// debug overlays — anchor/edge layout, docked panel stacks with the space
// solver, rolling renderer stats with budget policies, tool widgets, and the
// bounded per-frame overlay composition. Curated rather than a glob:
// `scenekit-ui`'s names (`FrameSample`, `OverlayFrame`, free functions)
// otherwise invite future collisions with runtime crates, and tooling
// benefits from one explicit list here.
#[cfg(feature = "ui")]
pub use scenekit_ui::{
    Anchor, BudgetPolicy, BudgetWarning, Button, ColorSwatch, DOCK_MAX_FRACTION, DockKind,
    DockedLayout, Edges, FOCUS_CHAIN_MAX, FocusChain, FrameSample, MAX_OVERLAY_RECTS,
    MAX_OVERLAY_TEXTS, OverlayFrame, PANEL_BACKDROP_ALPHA, PANEL_MAX_THICKNESS,
    PANEL_MIN_THICKNESS, PanelEvent, PanelId, PanelSpec, PanelStack, Rect, RendererStats,
    SLIDER_DEFAULT_STEP, STATS_BACKDROP_ALPHA, STATS_HISTORY_FRAMES, Slider, SmallTextBuffer,
    TEXT_BUFFER_CAP, Toggle, UI_VERSION, UiRect, UiScale, UiText, WidgetEvent, WidgetId,
    compose_panel_overlay, panel_placement, safe_rect, widget_hit,
};

// v1.10.0 editor tooling: owning sessions over a scene graph with exact
// inverse-command undo/redo, gizmo drag math, scene-tree row models, the
// selected-node inspector surface, material field editing, and project
// metadata. The facade `editor` feature forward-enables the editor crate's
// own `inspector` and `material` features, so those surfaces re-export
// unconditionally here; asset-browser rows arrive with `loader` and timeline
// previews with `animato`.
#[cfg(feature = "editor")]
pub use scenekit_editor::{
    ActiveGizmo, COALESCE_WINDOW_TICKS, EDITOR_VERSION, EditCommand, EditHistory, EditorSession,
    GIZMO_COALESCE_KEY, GIZMO_HALF_LENGTH, GIZMO_PICK_THRESHOLD, GizmoAxis, GizmoMode,
    GizmoSettings, HISTORY_DEFAULT_CAP, HistoryEntry, INSPECTOR_ROW_LIMIT, InspectorEdit,
    MATERIAL_IOR_MAX, MATERIAL_IOR_MIN, MATERIAL_LOG_DEFAULT_CAP, MATERIAL_UNIT_MAX,
    MaterialChange, MaterialEditorLog, PANEL_ASSETS, PANEL_INSPECTOR, PANEL_MATERIAL,
    PANEL_SCENE_TREE, PANEL_TIMELINE, PROJECT_SCHEMA_VERSION, PbrField, PhysicalField,
    ROTATE_SNAP_RADIANS, SCALE_SNAP_STEP, SCENE_PANEL_ROW_LIMIT, TRANSLATE_SNAP_STEP, TextureSlot,
    TransformDelta, apply_axis_delta, apply_pbr_field, apply_physical_field, assign_texture,
    axis_pick, kind_short_name, scene_rows, snap_translation, standard_panels,
};

#[cfg(all(feature = "editor", feature = "loader"))]
pub use scenekit_editor::{
    AssetBrowserModel, AssetBrowserRow, AssetStatusClass, BROWSER_LABEL_CAP, BROWSER_ROW_LIMIT,
};

#[cfg(all(feature = "editor", feature = "animato"))]
pub use scenekit_editor::{
    TIMELINE_RATE_MAX, TIMELINE_RATE_MIN, TIMELINE_SNAP_FPS, TimelineFrame, TimelinePreview,
};

#[cfg(all(feature = "editor", feature = "serde"))]
pub use scenekit_editor::{ProjectError, ProjectMetadata, SceneRoute};

// v1.7.0 particle surface: CPU systems + the material/texture types the
// GPU draw path consumes. The dot-names collide with `scenekit_material`'s
// `particle` module and `scenekit_texture`'s `flipbook` module, so this is a
// curated list rather than a glob. Renderer particle APIs land through the
// `renderer` glob when both features are on.
#[cfg(feature = "particles")]
pub use scenekit_particles::{
    ColorCurve, ColorKey, ColorOverLifetime, ConfineBox, DeterministicRng, Drag, EmissionShape,
    FlipbookConfig, Gravity, PARTICLE_POOL_LIMIT, Particle, ParticleEmitter, ParticleModifier,
    ParticleRenderBatch, ParticleRenderItem, ParticleSystem, ScalarCurve, ScalarKey,
    SizeOverLifetime, SpinOverLife,
};

// Node-surface re-exports are curated: scenekit-nodes declares `graph`,
// `node`, and `value` modules plus its own `VertexAttribute` enum, all of
// which collide with the scene/mesh glob re-exports above.
#[cfg(feature = "nodes")]
pub use scenekit_nodes::{
    ComponentIndex, FogStyle, GlslOptions, LightingStyle, NODE_GRAPH_LIMIT, NodeDiagnostic,
    NodeDiagnosticKind, NodeGlslProgram, NodeInput, NodeMaterial, NodeValue, NodeValueKind,
    NodeWgslProgram, PostNodeEffect, ShaderGraph, ShaderNodeData, ShaderNodeId, ShaderNodeKind,
    Stage, StageKind, ToneMapKind, UniformInput, WgslOptions, generate_material_glsl,
    generate_material_wgsl, generate_post_glsl, generate_post_wgsl,
};

#[cfg(feature = "nodes")]
pub use scenekit_nodes::slots;

#[cfg(feature = "light")]
pub use scenekit_light::*;

#[cfg(feature = "texture")]
pub use scenekit_texture::*;

#[cfg(feature = "raycaster")]
pub use scenekit_raycaster::*;

#[cfg(feature = "helpers")]
pub use scenekit_helpers::*;

#[cfg(feature = "animato")]
pub use scenekit_animato::*;

#[cfg(feature = "wasm")]
pub use scenekit_wasm::*;

#[cfg(feature = "loader")]
pub use scenekit_loader::*;

#[cfg(feature = "post")]
pub use scenekit_post::*;

#[cfg(feature = "renderer")]
pub use scenekit_renderer::*;

#[cfg(all(feature = "loader", feature = "renderer"))]
/// 上传资产包到渲染器后返回的计数。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UploadedAssetStats {
    /// 已注册的网格数。
    pub meshes: usize,
    /// 已注册的材质数。
    pub materials: usize,
    /// 已注册的纹理数。
    pub textures: usize,
    /// 已注册的灯光数。
    pub lights: usize,
}

#[cfg(all(feature = "loader", feature = "renderer"))]
/// 从 CPU 资产包到渲染器拥有的资源的便捷上传桥接。
pub trait RendererAssetExt {
    /// 从资产包注册网格、材质、纹理和灯光。
    fn register_asset_package(
        &mut self,
        package: &scenekit_loader::AssetPackage,
    ) -> Result<UploadedAssetStats, scenekit_core::ScenixError>;
}

#[cfg(all(feature = "loader", feature = "renderer"))]
impl RendererAssetExt for scenekit_renderer::Renderer {
    fn register_asset_package(
        &mut self,
        package: &scenekit_loader::AssetPackage,
    ) -> Result<UploadedAssetStats, scenekit_core::ScenixError> {
        let mut stats = UploadedAssetStats::default();

        for (texture_id, texture) in &package.textures {
            let sampler = package
                .samplers
                .get(texture_id)
                .copied()
                .unwrap_or_default();
            self.register_texture2d(*texture_id, texture, sampler)?;
            stats.textures += 1;
        }
        for (texture_id, texture) in &package.texture_cubes {
            let sampler = package
                .samplers
                .get(texture_id)
                .copied()
                .unwrap_or_default();
            self.register_texture_cube(*texture_id, texture, sampler)?;
            stats.textures += 1;
        }

        if package.loaded_materials.is_empty() {
            for (material_id, material) in &package.materials {
                self.register_pbr_material(*material_id, material)?;
                stats.materials += 1;
            }
        } else {
            for (material_id, material) in &package.loaded_materials {
                match material {
                    scenekit_loader::LoadedMaterial::Pbr(material) => {
                        self.register_pbr_material(*material_id, material)?;
                    }
                    scenekit_loader::LoadedMaterial::Physical(material) => {
                        self.register_physical_material(*material_id, material)?;
                    }
                    scenekit_loader::LoadedMaterial::Unlit(material) => {
                        self.register_unlit_material(*material_id, material)?;
                    }
                }
                stats.materials += 1;
            }
        }

        for (mesh_id, geometry) in &package.meshes {
            self.register_mesh(*mesh_id, geometry)?;
            stats.meshes += 1;
        }

        for (light_id, light) in &package.lights {
            match light {
                scenekit_loader::LoadedLight::Directional(light) => {
                    self.register_directional_light(*light_id, *light)?;
                }
                scenekit_loader::LoadedLight::Point(light) => {
                    self.register_point_light(*light_id, *light)?;
                }
                scenekit_loader::LoadedLight::Spot(light) => {
                    self.register_spot_light(*light_id, *light)?;
                }
            }
            stats.lights += 1;
        }

        Ok(stats)
    }
}

/// 将加载器导入的 [`scenekit_loader::LoadedAnimationClip`] 转换为
/// 运行时 [`scenekit_animato::AnimationClip`]，通过 `node_index_to_id` 映射 glTF 节点索引到
/// 场景 [`scenekit_core::NodeId`]。
///
/// 需要同时启用 `loader` 和 `animato` 功能。剪辑通道使用
/// 类型化的 [`scenekit_animato::PropertyBinding`]；未映射的节点索引将被跳过。
/// 三次样条通道在 v1.4 中回退到线性采样。
#[cfg(all(feature = "loader", feature = "animato"))]
pub fn clip_from_loaded(
    loaded: &scenekit_loader::LoadedAnimationClip,
    node_index_to_id: &[scenekit_core::NodeId],
) -> scenekit_animato::AnimationClip {
    use alloc::vec::Vec;
    use scenekit_animato::{
        AnimationClip, ClipChannel, ClipTrack, KeyframeInterpolation, KeyframeQuat, KeyframeScalar,
        KeyframeVec3, NodeProperty, PropertyBinding,
    };
    use scenekit_loader::{LoadedAnimationInterpolation, LoadedAnimationProperty};

    let interp = loaded
        .channels
        .first()
        .map(|c| match c.interpolation {
            LoadedAnimationInterpolation::Linear => KeyframeInterpolation::Linear,
            LoadedAnimationInterpolation::Step => KeyframeInterpolation::Step,
            LoadedAnimationInterpolation::CubicSpline => KeyframeInterpolation::CubicSpline,
        })
        .unwrap_or(KeyframeInterpolation::Linear);

    let mut channels = Vec::new();
    for ch in &loaded.channels {
        let Some(&node_id) = node_index_to_id.get(ch.node_index) else {
            continue;
        };

        // 将打包的 `output` 字节解码为关键帧值。加载器为每个关键帧存储
        // `output_components`（1 标量、3 vec3、4 四元数/颜色）。
        let key_count = ch.times.len();
        let comps = ch.output_components.max(1);

        let track = match ch.property {
            LoadedAnimationProperty::Translation | LoadedAnimationProperty::Scale => {
                let mut values = Vec::with_capacity(key_count);
                for k in 0..key_count {
                    let base = k * comps;
                    let x = ch.output.get(base).copied().unwrap_or(0.0);
                    let y = ch.output.get(base + 1).copied().unwrap_or(0.0);
                    let z = ch.output.get(base + 2).copied().unwrap_or(0.0);
                    values.push(scenekit_math::Vec3::new(x, y, z));
                }
                ClipTrack::Vec3(KeyframeVec3::new(ch.times.clone(), values, interp))
            }
            LoadedAnimationProperty::Rotation => {
                let mut values = Vec::with_capacity(key_count);
                for k in 0..key_count {
                    let base = k * comps;
                    let x = ch.output.get(base).copied().unwrap_or(0.0);
                    let y = ch.output.get(base + 1).copied().unwrap_or(0.0);
                    let z = ch.output.get(base + 2).copied().unwrap_or(0.0);
                    let w = ch.output.get(base + 3).copied().unwrap_or(1.0);
                    values.push(scenekit_math::Quat::new(x, y, z, w));
                }
                ClipTrack::Quat(KeyframeQuat::new(ch.times.clone(), values, interp))
            }
            LoadedAnimationProperty::MorphTargetWeights => {
                let mut values = Vec::with_capacity(key_count);
                for k in 0..key_count {
                    // 每个关键帧的第一个变形目标权重（多目标变形剪辑超出
                    // v1.4 范围；使用第一个权重）。
                    values.push(ch.output.get(k * comps).copied().unwrap_or(0.0));
                }
                ClipTrack::Scalar(KeyframeScalar::new(ch.times.clone(), values, interp))
            }
        };

        let property = match ch.property {
            LoadedAnimationProperty::Translation => NodeProperty::Translation,
            LoadedAnimationProperty::Rotation => NodeProperty::Rotation,
            LoadedAnimationProperty::Scale => NodeProperty::Scale,
            LoadedAnimationProperty::MorphTargetWeights => NodeProperty::Scale,
        };

        channels.push(ClipChannel {
            binding: PropertyBinding::Node { node_id, property },
            track,
        });
    }

    let mut clip = AnimationClip {
        name: loaded.name.clone(),
        duration: loaded.duration,
        channels,
        markers: Vec::new(),
    };
    clip.recompute_duration();
    clip
}
