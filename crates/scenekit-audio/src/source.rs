//! 位置音频声源及其播放状态机。

use scenekit_math::Vec3;

/// 位置声源的播放生命周期。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum PlaybackState {
    /// 不发声，也没有缓冲的播放请求。
    #[default]
    Stopped,
    /// 可听，正在消费流块或 PCM 缓冲。
    Playing,
    /// 中途冻结；`play()` 时恢复。
    Paused,
}

impl PlaybackState {
    /// 返回此刻是否存在可听信号。
    #[inline]
    #[must_use]
    pub const fn is_audible(self) -> bool {
        matches!(self, Self::Playing)
    }

    /// 返回检查器工具使用的简短可读标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Playing => "playing",
            Self::Paused => "paused",
        }
    }
}

/// 流渲染到的扬声器输出。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum AudioChannel {
    /// 左右立体声对（默认场景布局）。
    #[default]
    Stereo,
    /// 中置扬声器，忽略位置声像。
    Center,
    /// 低频效果声道；由低音炮驱动。
    Lfe,
}

impl AudioChannel {
    /// 返回位置声像是否适用。
    #[inline]
    #[must_use]
    pub const fn is_positional(self) -> bool {
        matches!(self, Self::Stereo)
    }
}

/// 带显式次数、便于确定调度的循环标志。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum AudioLoop {
    /// 恰好播放一次。
    Once,
    /// 永远播放。
    Infinite,
    /// 播放 `count` 整轮后停止。
    Times(u32),
}

impl AudioLoop {
    /// 返回刚结束的这轮之后是否还有下一轮。
    ///
    /// `passes_done` 统计已完成的轮数，包含正在结束的这轮。
    #[inline]
    #[must_use]
    pub const fn has_next_pass(self, passes_done: u32) -> bool {
        match self {
            Self::Once => false,
            Self::Infinite => true,
            Self::Times(count) => passes_done < count,
        }
    }

    /// 调度的总轮数；`u32::MAX` 表示无上限。
    #[inline]
    #[must_use]
    pub const fn total_passes(self) -> u32 {
        match self {
            Self::Once => 1,
            Self::Infinite => u32::MAX,
            Self::Times(count) => {
                if count > 1 {
                    count
                } else {
                    1
                }
            }
        }
    }
}

/// 带确定播放状态机的位置声源。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AudioSource {
    /// 不透明的声源标识。
    pub id: scenekit_core::AudioSourceId,
    /// 听到该声源的听者。
    pub listener: scenekit_core::AudioListenerId,
    /// 跟踪空间中的世界位置。
    pub position: Vec3,
    /// 声源指向的方向，用于方向锥滤波。
    pub direction: Vec3,
    /// 用于多普勒计算的速度，单位 m/s。
    pub velocity: Vec3,
    /// 语音增益乘数 `0..=1`。
    pub volume: f32,
    /// 播放速率乘数 `>= 0`。
    pub pitch: f32,
    /// 循环调度。
    pub looping: AudioLoop,
    /// 当前正在播放的轮次，首轮为 `0`。
    pub pass: u32,
    /// 输出路由。
    pub channel: AudioChannel,
    /// 当前的播放生命周期。
    pub state: PlaybackState,
    /// 音量几乎不衰减的距离，单位米。
    pub min_distance: f32,
    /// 应用增益下限的截止距离，单位米（0 表示无）。
    pub max_distance: f32,
}

impl AudioSource {
    /// 以默认的 id/路由/立体声目标创建声源。
    #[must_use]
    pub fn new(id: u64, state: PlaybackState) -> Self {
        Self {
            id: scenekit_core::AudioSourceId::new(id),
            listener: scenekit_core::AudioListenerId::new(1),
            position: Vec3::ZERO,
            direction: Vec3::NEG_Z,
            velocity: Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            looping: AudioLoop::Once,
            pass: 0,
            channel: AudioChannel::Stereo,
            state,
            min_distance: 1.0,
            max_distance: 0.0,
        }
    }

    /// 返回带新的世界位置的声源。
    #[inline]
    #[must_use]
    pub fn at_position(mut self, position: Vec3) -> Self {
        self.position = position;
        self
    }

    /// 返回沿 `direction` 指向的声源（输入退化时归一化为零向量）。
    #[must_use]
    pub fn with_direction(mut self, direction: Vec3) -> Self {
        self.direction = if direction.length_squared() <= 1.0e-12 {
            Vec3::NEG_Z
        } else {
            direction.normalize()
        };
        self
    }

    /// 返回设置了新多普勒速度的声源。
    #[inline]
    #[must_use]
    pub const fn with_velocity(mut self, velocity: Vec3) -> Self {
        self.velocity = velocity;
        self
    }

    /// 返回音量在 `0..=1` 内的新声源。
    #[inline]
    #[must_use]
    pub const fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume.clamp(0.0, 1.0);
        self
    }

    /// 返回音高在 `0.1..=4.0` 内的新声源。
    #[inline]
    #[must_use]
    pub const fn with_pitch(mut self, pitch: f32) -> Self {
        self.pitch = pitch.clamp(0.1, 4.0);
        self
    }

    /// 返回设置了新循环调度的声源。
    #[inline]
    #[must_use]
    pub const fn with_looping(mut self, looping: AudioLoop) -> Self {
        self.looping = looping;
        self
    }

    /// 返回绑定到新听者的声源。
    #[inline]
    #[must_use]
    pub const fn with_listener(mut self, listener: scenekit_core::AudioListenerId) -> Self {
        self.listener = listener;
        self
    }

    /// 返回路由到 `channel` 的声源。
    #[inline]
    #[must_use]
    pub const fn with_channel(mut self, channel: AudioChannel) -> Self {
        self.channel = channel;
        self
    }

    /// 返回设置了新衰减距离的声源。
    #[inline]
    #[must_use]
    pub const fn with_distances(mut self, min: f32, max: f32) -> Self {
        self.min_distance = min.max(0.001);
        self.max_distance = max.max(0.0);
        self
    }

    /// 从 `Stopped` 或 `Paused` 进入可听状态。
    #[inline]
    pub fn play(&mut self) {
        if self.state != PlaybackState::Playing {
            self.state = PlaybackState::Playing;
        }
    }

    /// 冻结播放，保留位置与轮数。
    #[inline]
    pub fn pause(&mut self) {
        if self.state == PlaybackState::Playing {
            self.state = PlaybackState::Paused;
        }
    }

    /// 停止发声并回卷调度；循环计数器重置。
    #[inline]
    pub fn stop(&mut self) {
        self.state = PlaybackState::Stopped;
        self.pass = 0;
    }

    /// 该语音在播完第 `pass` 轮后，是否可申请下一轮调度。
    /// 无上限时返回 `false`。
    ///
    /// `completion_notifications` 是循环状态的纯函数，因此调度器
    /// 绝不会从混合路径改写共享计数器。
    #[inline]
    #[must_use]
    pub fn scheduler_wants_next_pass(&self) -> bool {
        if self.state != PlaybackState::Playing {
            return false;
        }
        match self.looping {
            AudioLoop::Once => false,
            AudioLoop::Infinite => true,
            AudioLoop::Times(count) => self.pass < count,
        }
    }

    /// `dt` 秒后音频线程在 burst 单位上的偏移，流式层用它决定
    /// 缓冲区何时翻转。
    #[inline]
    #[must_use]
    pub fn burst_offset(&self, dt: f32) -> f32 {
        if dt <= 0.0 {
            0.0
        } else {
            self.pitch * dt.max(0.0)
        }
    }
}

impl Default for AudioSource {
    #[inline]
    fn default() -> Self {
        Self::new(0, PlaybackState::Stopped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine_transitions() {
        let mut source = AudioSource::new(3, PlaybackState::Paused);
        assert!(!source.state.is_audible());
        source.pause(); // 已暂停时是无操作
        assert_eq!(source.state, PlaybackState::Paused);
        source.play();
        assert_eq!(source.state, PlaybackState::Playing);
        source.stop();
        assert_eq!(source.state, PlaybackState::Stopped);
        assert_eq!(source.pass, 0);
        assert!(!source.state.is_audible());
    }

    #[test]
    fn gain_and_pitch_clamp() {
        let source = AudioSource::new(3, PlaybackState::Playing)
            .with_volume(4.0)
            .with_pitch(0.0);
        assert_eq!(source.volume, 1.0);
        assert_eq!(source.pitch, 0.1);
        assert!((source.burst_offset(0.5) - 0.05).abs() < 1.0e-6);
    }

    #[test]
    fn loop_schedules() {
        assert!(!AudioLoop::Once.has_next_pass(0));
        assert!(AudioLoop::Infinite.has_next_pass(1_000_000));
        assert!(AudioLoop::Times(3).has_next_pass(2));
        assert!(!AudioLoop::Times(3).has_next_pass(3));
        assert_eq!(AudioLoop::Times(0).total_passes(), 1);
    }

    #[test]
    fn scheduler_respects_state() {
        let mut source =
            AudioSource::new(3, PlaybackState::Playing).with_looping(AudioLoop::Times(3));
        source.pass = 1;
        assert!(source.scheduler_wants_next_pass(), "two passes remain");
        source.pass = 3;
        assert!(!source.scheduler_wants_next_pass(), "all passes completed");
        source.pause();
        assert!(!source.scheduler_wants_next_pass());
    }

    #[test]
    fn direction_normalization() {
        let source = AudioSource::new(1, PlaybackState::Stopped).with_direction(Vec3::ZERO);
        assert_eq!(source.direction, Vec3::NEG_Z);
        let source = AudioSource::new(1, PlaybackState::Stopped).with_direction(Vec3::Y);
        assert!((source.direction.length() - 1.0).abs() < 1.0e-5);
        assert!(
            source.channel.is_positional(),
            "a set direction makes the source positional"
        );
    }
}
