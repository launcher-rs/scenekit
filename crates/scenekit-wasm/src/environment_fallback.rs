//! 浏览器回退渲染器的环境能力说明（scenekit v1.8.0）。
//!
//! `scenekit-renderer` 的 `environment` 功能（地形 splat、天空穹顶、水面）驱动
//! wgpu（浏览器中即 WebGPU）。每个 scenekit 浏览器回退同样需要一份明确的环境
//! 方案，好让 WASM 目标可预测地降级：
//!
//! * **WebGPU** — 完全对齐：三条 WGSL 管线加上水面所需的反射/折射渲染目标读取
//!   都能编译。
//! * **WebGL 2** — 帧缓冲和浮点纹理真实可用，因此反射/折射仍然保留，但动态
//!   uniform 偏移带不可用；宿主把每个环境材质转换成一组静态 GLSL uniform 并按
//!   槽位重新上传。
//! * **WebGL 1** — 不保证支持输出到浮点纹理和实例化；回退方案用顶点颜色属性上
//!   CPU 预烘焙的 splat 权重为展开的地形/水几何着色，仅凭顶点颜色驱动天空穹顶，
//!   并放弃屏幕空间水效果。
//!
//! [`environment_fallback_plan`] 将 [`WebGlCapabilityLevel`] 转换为上述决策，
//! 让调用方只需分支一次，而不必对标签做字符串匹配。

use crate::WebGlCapabilityLevel;

/// 浏览器回退渲染环境材质所采用的方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnvironmentFallbackPlan {
    /// WGSL 管线 + 反射/折射目标（WebGPU）。
    Full,
    /// 每个槽位一组静态 GLSL uniform；屏幕空间水效果仍可用。
    StaticUniforms,
    /// CPU 预烘焙的顶点颜色着色；没有屏幕空间水效果。
    VertexColorTint,
}

impl EnvironmentFallbackPlan {
    /// 返回水能否读取反射/折射渲染目标。
    #[inline]
    pub const fn supports_screen_space_water(self) -> bool {
        match self {
            Self::Full => true,
            Self::StaticUniforms => true,
            Self::VertexColorTint => false,
        }
    }

    /// 返回 CPU 是否必须把 splat 权重预烘焙进顶点颜色。
    #[inline]
    pub const fn bakes_splat_weights(self) -> bool {
        matches!(self, Self::VertexColorTint)
    }

    /// 紧凑的诊断标签。
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "environment-full",
            Self::StaticUniforms => "environment-static-uniforms",
            Self::VertexColorTint => "environment-vertex-color",
        }
    }
}

/// 解析在给定浏览器能力级别下可用的环境方案。
#[inline]
pub const fn environment_fallback_plan(level: WebGlCapabilityLevel) -> EnvironmentFallbackPlan {
    match level {
        WebGlCapabilityLevel::WebGl1 => EnvironmentFallbackPlan::VertexColorTint,
        WebGlCapabilityLevel::WebGl2 => EnvironmentFallbackPlan::StaticUniforms,
    }
}

#[cfg(test)]
mod tests {
    use super::{EnvironmentFallbackPlan as Plan, environment_fallback_plan};
    use crate::WebGlCapabilityLevel;

    #[test]
    fn webgl1_tints_vertices_and_webgl2_uses_static_uniforms() {
        let webgl1 = environment_fallback_plan(WebGlCapabilityLevel::WebGl1);
        assert_eq!(webgl1, Plan::VertexColorTint);
        assert!(webgl1.bakes_splat_weights());
        assert!(!webgl1.supports_screen_space_water());
        assert_eq!(webgl1.label(), "environment-vertex-color");

        let webgl2 = environment_fallback_plan(WebGlCapabilityLevel::WebGl2);
        assert_eq!(webgl2, Plan::StaticUniforms);
        assert!(!webgl2.bakes_splat_weights());
        assert!(webgl2.supports_screen_space_water());
        assert_eq!(webgl2.label(), "environment-static-uniforms");

        let full = Plan::Full;
        assert!(full.supports_screen_space_water());
        assert!(!full.bakes_splat_weights());
        assert_eq!(full.label(), "environment-full");
    }
}
