//! 物理碰撞体调试辅助工具。
//!
//! 本身不持有任何几何体：线框直接来自 scenekit-physics 的
//! `debug_wireframe`，按碰撞体重新着色为 `LineGeometry`，因此面向渲染器的
//! 调试管线保持不变。在 `physics` 特性背后启用。

use crate::LineGeometry;
use scenekit_core::Color;
use scenekit_math::Transform;
use scenekit_physics::{ColliderShape, PhysicsWorld, debug_wireframe};

/// 按碰撞体类别着色的碰撞体线框辅助工具。
///
/// 实体碰撞体默认为青色，传感器碰撞体为暖橙色，这样在调试列表中触发体积
/// 能与实体墙区分开来。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColliderDebugHelper {
    /// 实体碰撞体的线框颜色。
    pub solid_color: Color,
    /// 传感器碰撞体的线框颜色。
    pub sensor_color: Color,
}

impl ColliderDebugHelper {
    /// 实体青色 / 传感器橙色的默认值。
    #[inline]
    pub const fn new() -> Self {
        Self {
            solid_color: Color::rgb(0.15, 0.85, 0.95),
            sensor_color: Color::rgb(1.0, 0.65, 0.15),
        }
    }

    /// 设置自定义颜色。
    #[inline]
    pub const fn with_colors(mut self, solid_color: Color, sensor_color: Color) -> Self {
        self.solid_color = solid_color;
        self.sensor_color = sensor_color;
        self
    }

    /// 在某个变换下为一个碰撞体形状绘制线框。
    pub fn shape_to_geometry(
        &self,
        shape: &ColliderShape,
        transform: &Transform,
        color: Color,
    ) -> LineGeometry {
        let mut geometry = LineGeometry::new();
        for (start, end) in debug_wireframe(shape, transform) {
            geometry.push_segment(start, end, color);
        }
        geometry
    }

    /// 为 `world` 中的每个碰撞体绘制线框，按传感器/实体类别着色。
    pub fn world_to_geometry(&self, world: &PhysicsWorld) -> LineGeometry {
        let mut geometry = LineGeometry::new();
        for collider in world.colliders() {
            let Some(body) = world.body(collider.body_id) else {
                continue;
            };
            let color = if collider.sensor {
                self.sensor_color
            } else {
                self.solid_color
            };
            for (start, end) in debug_wireframe(&collider.shape, &body.transform) {
                geometry.push_segment(start, end, color);
            }
        }
        geometry
    }
}

impl Default for ColliderDebugHelper {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}
