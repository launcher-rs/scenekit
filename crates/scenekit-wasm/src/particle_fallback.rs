//! 浏览器回退渲染器的粒子能力说明（scenekit v1.7.0）。
//!
//! `scenekit-renderer` 的 particle 功能驱动 wgpu（浏览器中即 WebGPU）。每个
//! scenekit 浏览器回退同样需要一份明确的粒子方案，以便 WASM 目标可预测地降级：
//!
//! * **WebGPU** — 完全对齐：公告板绘制路径加上可选的 48 字节池计算模拟都能编译。
//! * **WebGL 2** — 通过核心实例化数组属性支持实例化公告板四边形，但计算路径不可
//!   用；宿主把 `scenekit_particles::ParticleSystem` 留在 CPU 上，并逐帧上传批次。
//! * **WebGL 1** — 实例化属性只在 `ANGLE_instanced_arrays` 扩展下存在，而并非
//!   每个 WebGL 1 上下文都暴露该扩展；因此 scenekit 的 WebGL 1 回退把公告板展开
//!   成真正的四边形几何（`scenekit_mesh::quad_geometry`）并逐粒子重绘。
//!
//! [`particle_fallback_plan`] 将 [`WebGlCapabilityLevel`] 转换为上述决策，让调用方
//! 只需分支一次，而不必对标签做字符串匹配。

use crate::WebGlCapabilityLevel;

/// 浏览器回退渲染单个粒子系统所采用的方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParticleFallbackPlan {
    /// 公告板绘制路径 + 可选的计算模拟（WebGPU）。
    Full,
    /// 实例化公告板四边形；粒子在 CPU 上模拟。
    InstancedBillboards,
    /// 逐粒子重绘四边形几何；兼容性最广的路径。
    ExpandedQuads,
}

impl ParticleFallbackPlan {
    /// 返回该方案是否运行计算模拟。
    #[inline]
    pub const fn supports_compute(self) -> bool {
        matches!(self, Self::Full)
    }

    /// 紧凑的诊断标签。
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "particles-full",
            Self::InstancedBillboards => "particles-instanced",
            Self::ExpandedQuads => "particles-expanded",
        }
    }
}

/// 解析在给定浏览器能力级别下可用的粒子方案。
#[inline]
pub const fn particle_fallback_plan(level: WebGlCapabilityLevel) -> ParticleFallbackPlan {
    match level {
        WebGlCapabilityLevel::WebGl1 => ParticleFallbackPlan::ExpandedQuads,
        WebGlCapabilityLevel::WebGl2 => ParticleFallbackPlan::InstancedBillboards,
    }
}

#[cfg(test)]
mod tests {
    use super::{ParticleFallbackPlan, particle_fallback_plan};
    use crate::WebGlCapabilityLevel;

    #[test]
    fn webgl1_expands_quads_and_webgl2_instances() {
        assert_eq!(
            particle_fallback_plan(WebGlCapabilityLevel::WebGl1),
            ParticleFallbackPlan::ExpandedQuads
        );
        assert!(!particle_fallback_plan(WebGlCapabilityLevel::WebGl1).supports_compute());

        assert_eq!(
            particle_fallback_plan(WebGlCapabilityLevel::WebGl2),
            ParticleFallbackPlan::InstancedBillboards
        );
        assert!(!particle_fallback_plan(WebGlCapabilityLevel::WebGl2).supports_compute());
    }
}
