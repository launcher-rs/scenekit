use scenekit_animato::{LoopAdvance, LoopMode};

/// 拖拽条所吸附的帧网格。
pub const TIMELINE_SNAP_FPS: f32 = 60.0;

/// 最小播放倍率。
pub const TIMELINE_RATE_MIN: f32 = 0.05;
/// 最大播放倍率。
pub const TIMELINE_RATE_MAX: f32 = 8.0;

/// 一次求解器 tick 的结果，对应 animato 的 [`LoopAdvance`] 各字段。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineFrame {
    /// 局部时间，范围 `[0, duration]`。
    pub time: f32,
    /// tick 之后的迭代计数。
    pub iteration: u32,
    /// 本次 tick 是否发生了循环回绕。
    pub wrapped: bool,
    /// 本次 tick 播放方向是否翻转（乒乓折返）。
    pub flipped: bool,
    /// 播放是否已结束（Once 耗尽或达到最大迭代）。
    pub finished: bool,
}

impl From<LoopAdvance> for TimelineFrame {
    fn from(advance: LoopAdvance) -> Self {
        Self {
            time: advance.time,
            iteration: advance.iteration,
            wrapped: advance.wrapped,
            flipped: advance.flipped,
            finished: advance.finished,
        }
    }
}

/// 单个片段的 CPU 时间轴预览状态。
///
/// 播放委托给 animato 的 `LoopMode::advance`——运行的是完全相同的求解器运行时
/// 动作——因此编辑器预览不会与游戏行为相悖。拖拽会吸附到 [`TIMELINE_SNAP_FPS`]
/// 帧网格，从而使关键帧行与渲染帧对齐。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimelinePreview {
    /// 片段时长（秒）。
    pub duration: f32,
    /// 播放倍率（`rate > 0`）。
    pub rate: f32,
    /// advance 是否会移动播放头。
    pub playing: bool,
    /// 循环回绕行为。
    pub loop_mode: LoopMode,
    time: f32,
    iteration: u32,
    forward: bool,
}

impl TimelinePreview {
    /// 对 `duration` 秒的预览，暂停、重复、倍率为一。
    pub fn new(duration: f32) -> Self {
        Self {
            duration: duration.max(0.0),
            rate: 1.0,
            playing: false,
            loop_mode: LoopMode::REPEAT,
            time: 0.0,
            iteration: 0,
            forward: true,
        }
    }

    /// 当前播放头（秒）。
    pub fn time(&self) -> f32 {
        self.time
    }

    /// 当前迭代计数。
    pub fn iteration(&self) -> u32 {
        self.iteration
    }

    /// 当前播放方向（`true` = 正向）。
    pub fn forward(&self) -> bool {
        self.forward
    }

    /// 按墙上时间 `delta_seconds` 前进，并乘以播放倍率。
    ///
    /// 暂停的预览原样返回当前播放头；已结束的片段保持固定，并在宿主每次询问时
    /// 报告 `finished`。
    pub fn advance(&mut self, delta_seconds: f32) -> TimelineFrame {
        if !self.playing || self.duration <= 0.0 {
            return TimelineFrame {
                time: self.time,
                iteration: self.iteration,
                wrapped: false,
                flipped: false,
                finished: self.finished_now(),
            };
        }
        let advance = self.loop_mode.advance(
            self.time,
            delta_seconds * self.rate,
            self.duration,
            self.iteration,
            self.forward,
        );
        self.time = advance.time;
        self.iteration = advance.iteration;
        self.forward = if advance.flipped {
            !self.forward
        } else {
            self.forward
        };
        TimelineFrame::from(advance)
    }

    /// 拖拽播放头，吸附到帧网格。
    pub fn scrub(&mut self, time_seconds: f32) -> TimelineFrame {
        let snapped = (time_seconds * TIMELINE_SNAP_FPS).round() / TIMELINE_SNAP_FPS;
        // duration 是 pub 字段，可经 serde 还原为负值或非有限值。
        let limit = if self.duration.is_finite() {
            self.duration.max(0.0)
        } else {
            0.0
        };
        let snapped = if snapped.is_finite() { snapped } else { 0.0 };
        self.time = snapped.clamp(0.0, limit);
        TimelineFrame {
            time: self.time,
            iteration: self.iteration,
            wrapped: false,
            flipped: false,
            finished: false,
        }
    }

    /// 切换播放，返回新的播放状态。
    pub fn toggle_play(&mut self) -> bool {
        self.playing = !self.playing;
        self.playing
    }

    /// 设置倍率，钳制到 `[MIN, MAX]`。
    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate.clamp(TIMELINE_RATE_MIN, TIMELINE_RATE_MAX);
    }

    /// 替换片段时长（播放头钳制到新的跨度内）。
    pub fn set_duration(&mut self, duration: f32) {
        self.duration = duration.max(0.0);
        self.time = self.time.clamp(0.0, self.duration);
    }

    /// 替换循环行为（迭代/时间状态得以保留）。
    pub fn set_loop_mode(&mut self, mode: LoopMode) {
        self.loop_mode = mode;
    }

    fn finished_now(&self) -> bool {
        matches!(self.loop_mode, LoopMode::Once) && self.time >= self.duration
    }
}

#[cfg(test)]
mod tests {
    use super::TimelinePreview;

    #[test]
    fn negative_duration_does_not_panic_on_scrub() {
        // duration 是 pub 字段且可经 serde 还原，负值绕过了 new() 的钳制。
        let mut preview = TimelinePreview::new(2.0);
        preview.duration = -1.0;
        let frame = preview.scrub(0.5);
        assert_eq!(frame.time, 0.0);
        assert!((preview.time() - 0.0).abs() < 1.0e-6);
    }
}
