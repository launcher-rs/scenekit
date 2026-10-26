//! 呈现帧的记账：视口、显示时序，以及合成器期望的逐帧统计。

use core::time::Duration;

use scenekit_camera::XrEyeProjection;
use scenekit_math::Transform;

/// 运行时允许深度目标通过校验的最大视口缩放。
pub const XR_MAX_VIEWPORT_SCALE: f32 = 2.0;

/// 单眼交换链视口，以逻辑像素计。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrViewport {
    /// 逻辑宽度（像素）。
    pub width: u32,
    /// 逻辑高度（像素）。
    pub height: u32,
    /// 渲染目标缩放 `>= 1.0`；`1.0` 表示原生分辨率。
    pub scale: f32,
}

impl XrViewport {
    /// 创建原生缩放的视口。
    #[inline]
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            scale: 1.0,
        }
    }

    /// 返回设置了新渲染缩放的视口，缩放会被钳制到 [`XR_MAX_VIEWPORT_SCALE`]。
    #[inline]
    #[must_use]
    pub fn with_scale(self, scale: f32) -> Self {
        Self {
            scale: scale.clamp(1.0, XR_MAX_VIEWPORT_SCALE),
            ..self
        }
    }

    /// 原生像素缩放后的物理缓冲宽度。
    #[inline]
    #[must_use]
    pub fn physical_width(&self) -> u32 {
        ((scenekit_math::float::round(self.width as f32 * self.scale)) as u32).max(1)
    }

    /// 原生像素缩放后的物理缓冲高度。
    #[inline]
    #[must_use]
    pub fn physical_height(&self) -> u32 {
        ((scenekit_math::float::round(self.height as f32 * self.scale)) as u32).max(1)
    }

    /// 物理宽高比。
    #[inline]
    #[must_use]
    pub fn aspect(&self) -> f32 {
        self.physical_width() as f32 / self.physical_height() as f32
    }

    /// 双眼每帧的物理像素总数。
    #[inline]
    #[must_use]
    pub fn stereo_pixel_count(&self) -> u64 {
        let per_eye = self.physical_width() as u64 * self.physical_height() as u64;
        per_eye.saturating_mul(2)
    }
}

impl Default for XrViewport {
    #[inline]
    fn default() -> Self {
        // 取常见的保守值：2064x2208 一类面板。
        Self::new(2064, 2208)
    }
}

/// 帧循环携带的单调递增逐帧统计。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrFrameStats {
    /// 自会话开始递增的帧计数。
    pub frame_index: u64,
    /// 运行时预测的本帧显示时刻。
    pub predicted_display: Duration,
    /// 本帧准备阶段消耗的 CPU 时间，微秒。
    pub cpu_prep_us: u32,
    /// 本帧提交阶段消耗的 CPU 时间，微秒。
    pub submit_us: u32,
    /// CPU 模拟使用的跟踪时间步，秒。
    pub dt_seconds: f32,
}

impl XrFrameStats {
    /// 由上次显示间隔推算出的每秒帧数。
    #[inline]
    #[must_use]
    pub fn estimated_fps(&self) -> f32 {
        if self.dt_seconds <= 0.0 {
            0.0
        } else {
            1.0 / self.dt_seconds
        }
    }

    /// 本帧消耗的 CPU 总预算，微秒。
    #[inline]
    #[must_use]
    pub const fn total_cpu_us(&self) -> u32 {
        match self.cpu_prep_us.checked_add(self.submit_us) {
            Some(total) => total,
            None => u32::MAX,
        }
    }
}

/// 单个呈现帧的完整记账计划。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrFramePlan {
    /// 应用应与 GPU 耗时一并记录的逐帧统计。
    pub stats: XrFrameStats,
    /// 预测到显示时刻的头部变换。
    pub head: Transform,
    /// 运行时上报的单眼投影。
    pub eye: XrEyeProjection,
    /// 交换链视口。
    pub viewport: XrViewport,
}

impl XrFramePlan {
    /// 由头部姿态与 90° 立体布局创建帧计划。
    #[inline]
    #[must_use]
    pub fn new(head: Transform) -> Self {
        Self {
            stats: XrFrameStats::default(),
            head,
            eye: XrEyeProjection::default(),
            viewport: XrViewport::default(),
        }
    }

    /// 返回设置了新单眼投影的计划。
    #[inline]
    #[must_use]
    pub const fn with_eye(mut self, eye: XrEyeProjection) -> Self {
        self.eye = eye;
        self
    }

    /// 返回设置了新视口的计划。
    #[inline]
    #[must_use]
    pub const fn with_viewport(mut self, viewport: XrViewport) -> Self {
        self.viewport = viewport;
        self
    }

    /// 返回设置了新帧统计的计划。
    #[inline]
    #[must_use]
    pub const fn with_stats(mut self, stats: XrFrameStats) -> Self {
        self.stats = stats;
        self
    }

    /// 推进到下一帧并更新统计。
    #[must_use]
    pub fn next_frame(&self, head: Transform, dt_seconds: f32) -> Self {
        Self {
            stats: XrFrameStats {
                frame_index: self.stats.frame_index.saturating_add(1),
                predicted_display: self
                    .stats
                    .predicted_display
                    .saturating_add(Duration::from_secs_f32(dt_seconds.max(0.0))),
                cpu_prep_us: self.stats.cpu_prep_us,
                submit_us: self.stats.submit_us,
                dt_seconds: dt_seconds.max(0.0),
            },
            head,
            eye: self.eye,
            viewport: self.viewport,
        }
    }

    /// 为本帧的头部姿态构建立体相机装置。
    #[inline]
    #[must_use]
    pub fn camera_rig(&self) -> scenekit_camera::XrCameraRig {
        scenekit_camera::XrCameraRig::new()
            .with_head(self.head)
            .with_eye(self.eye)
    }
}

impl Default for XrFramePlan {
    #[inline]
    fn default() -> Self {
        Self::new(Transform::IDENTITY)
    }
}
