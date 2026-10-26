//! 系统的空间听觉基准点。

use scenekit_math::Vec3;

/// 单个听者每帧处理的位置声源上限。
///
/// 固定这份预算能让空间混音保持确定，也让 WGSL uniform 布局
/// 易于打包。
pub const AUDIO_LISTENER_MAX_SOURCES: usize = 32;

/// 所有空间化模型共用的头部与双耳状态。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AudioListener {
    /// 不透明的听者标识。
    pub id: scenekit_core::AudioListenerId,
    /// 头部在世界空间中的位置。
    pub position: Vec3,
    /// 前向轴（通常是视线方向）。
    pub forward: Vec3,
    /// 上方向轴；构造后与 `forward` 互相正交。
    pub up: Vec3,
    /// 用于多普勒计算的头部速度，单位 m/s。
    pub velocity: Vec3,
    /// 逐声源混音之后应用的总输出增益 `0..=1`。
    pub master_gain: f32,
}

impl AudioListener {
    /// 以稳定的默认 id 和场景朝向创建听者。
    #[must_use]
    pub fn at(position: Vec3) -> Self {
        Self {
            id: scenekit_core::AudioListenerId::new(1),
            position,
            forward: Vec3::NEG_Z,
            up: Vec3::Y,
            velocity: Vec3::ZERO,
            master_gain: 1.0,
        }
    }

    /// 由头部轴构建听者，把 `forward` 相对 `up` 正交化，
    /// 以获得确定的、哑光般的双耳效果。
    #[must_use]
    pub fn axes(position: Vec3, forward: Vec3, up: Vec3) -> Self {
        let forward = if forward.length_squared() <= 1.0e-12 {
            Vec3::NEG_Z
        } else {
            forward.normalize()
        };
        let right = forward.cross(up);
        let up = if right.length_squared() <= 1.0e-12 {
            Vec3::Y
        } else {
            right.cross(forward).normalize()
        };
        Self {
            id: scenekit_core::AudioListenerId::new(1),
            position,
            forward,
            up,
            velocity: Vec3::ZERO,
            master_gain: 1.0,
        }
    }

    /// 返回带新的世界位置的听者。
    #[inline]
    #[must_use]
    pub fn with_position(mut self, position: Vec3) -> Self {
        self.position = position;
        self
    }

    /// 返回带新的头部速度的听者。
    #[inline]
    #[must_use]
    pub const fn with_velocity(mut self, velocity: Vec3) -> Self {
        self.velocity = velocity;
        self
    }

    /// 返回带新的总增益（`0..=1`）的听者。
    #[inline]
    #[must_use]
    pub const fn with_master_gain(mut self, gain: f32) -> Self {
        self.master_gain = gain.clamp(0.0, 1.0);
        self
    }

    /// 返回带新 id 的听者。
    #[inline]
    #[must_use]
    pub const fn with_id(mut self, id: scenekit_core::AudioListenerId) -> Self {
        self.id = id;
        self
    }

    /// 正交化之后的右耳轴。
    #[inline]
    #[must_use]
    pub fn right(&self) -> Vec3 {
        let right = self.forward.cross(self.up);
        if right.length_squared() <= 1.0e-12 {
            Vec3::X
        } else {
            right.normalize()
        }
    }

    /// 绕头部分配功率时使用的中置声道份额。
    #[inline]
    #[must_use]
    pub const fn scale_hint(&self) -> f32 {
        CENTER_CHANNEL_WEIGHT
    }

    /// 头部朝向退化、需要重建时为真。
    #[inline]
    #[must_use]
    pub fn orientation_is_degenerate(&self) -> bool {
        self.forward.length_squared() <= 1.0e-12
            || self.up.length_squared() <= 1.0e-12
            || self.forward.dot(self.up).abs() > 0.999
    }
}

impl Default for AudioListener {
    #[inline]
    fn default() -> Self {
        Self::at(Vec3::ZERO)
    }
}

/// 分配中置声道功率时使用的三分之一常量。
pub const CENTER_CHANNEL_WEIGHT: f32 = 1.0 / 3.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_listener_faces_into_scene() {
        let listener = AudioListener::default();
        assert_eq!(listener.forward, Vec3::NEG_Z);
        assert_eq!(listener.up, Vec3::Y);
        assert_eq!(listener.master_gain, 1.0);
        assert_eq!(listener.id, scenekit_core::AudioListenerId::new(1));
        assert!((CENTER_CHANNEL_WEIGHT - listener.scale_hint()).abs() < 1.0e-7);
    }

    #[test]
    fn axes_orthonormalize() {
        let listener = AudioListener::axes(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
        assert!(!listener.orientation_is_degenerate());
        assert!((listener.right().dot(listener.forward)).abs() < 1.0e-5);
        assert!((listener.right().dot(listener.up)).abs() < 1.0e-5);
        assert!((listener.forward.dot(listener.up)).abs() < 1.0e-5);
    }

    #[test]
    fn degenerate_up_falls_back() {
        // forward 与 up 平行是退化基底。
        let listener = AudioListener::axes(Vec3::ZERO, Vec3::Y, Vec3::Y);
        assert!(listener.orientation_is_degenerate());
        let up = listener.up;
        assert!(!(up.x.is_nan() || up.y.is_nan() || up.z.is_nan()));
    }
}
