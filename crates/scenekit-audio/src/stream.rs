//! 供调度器使用的流式音频缓冲记账。

/// 单条流跟踪的缓冲块数上限。
pub const STREAM_MAX_CHUNKS: usize = 8;

/// underrun 计数器的回绕点。
pub const STREAM_UNDERRUN_CAPACITY: usize = 4096;

/// 单个流式声源的线路格式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum StreamFormat {
    /// 16 位有符号 PCM，交错排列。
    Pcm16,
    /// 32 位浮点 PCM，交错排列（WebAudio 默认）。
    PcmF32,
    /// 压缩字节（Opus/MP3），透传给后端。
    Compressed,
}

impl StreamFormat {
    /// PCM 格式的每样本字节数；压缩流为 `0`。
    #[inline]
    #[must_use]
    pub const fn bytes_per_sample(self) -> usize {
        match self {
            Self::Pcm16 => 2,
            Self::PcmF32 => 4,
            Self::Compressed => 0,
        }
    }

    /// 后端是否逐帧原生解码该格式。
    #[inline]
    #[must_use]
    pub const fn is_pcm(self) -> bool {
        !matches!(self, Self::Compressed)
    }
}

/// 单个流式声源缓冲区的状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum StreamState {
    /// 无缓冲音频；没有可排队的声音。
    #[default]
    Empty,
    /// 已排队若干块；就绪数量足够则播放健康。
    Buffered,
    /// 饥饿：就绪块过少，预计会出现可听的间断。
    Underrun,
    /// 推入缓冲的媒体已到末尾。
    Finished,
}

impl StreamState {
    /// 返回本流这一帧是否应尝试调度。
    #[inline]
    #[must_use]
    pub const fn is_schedulable(self) -> bool {
        matches!(self, Self::Buffered)
    }
}

/// 单个流式声源的调度记账。
///
/// 针对采样率跟踪一圈块标志，由已缓冲的毫秒数推导就绪度，让宿主引擎
/// 能决定何时补料。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AudioStreamPlan {
    /// 不透明的流标识。
    pub id: scenekit_core::AudioSourceId,
    /// 已缓冲块的线路格式。
    pub format: StreamFormat,
    /// 采样率，单位 Hz（每声道，交错帧）。
    pub sample_rate: u32,
    /// 声源的声道数。
    pub channels: u16,
    /// 完全有效且就绪的块数。
    pub ready_chunks: u8,
    /// 已预留但仍在路上的块数。
    pub pending_chunks: u8,
    /// 自流开始已被调度器消费的块数。
    pub consumed_chunks: u64,
    /// 观测到的 underrun 事件，饱和到容量上限。
    pub underruns: u32,
    /// 流的当前状态。
    pub state: StreamState,
}

impl AudioStreamPlan {
    /// 创建一个健康、环形缓冲为空的流计划。
    #[must_use]
    pub fn new(id: u64, format: StreamFormat, sample_rate: u32, channels: u16) -> Self {
        Self {
            id: scenekit_core::AudioSourceId::new(id),
            format,
            sample_rate: sample_rate.max(1),
            channels: channels.max(1),
            ready_chunks: 0,
            pending_chunks: 0,
            consumed_chunks: 0,
            underruns: 0,
            state: StreamState::Empty,
        }
    }

    /// 当前占据环形缓冲的总块数。
    #[inline]
    #[must_use]
    pub const fn buffered_chunks(&self) -> u8 {
        self.ready_chunks.saturating_add(self.pending_chunks)
    }

    /// 可用于调度的已缓冲毫秒数。
    ///
    /// PENDING 的块不计入；只有完全校验通过的字节才算。
    #[must_use]
    pub fn buffered_milliseconds(&self, chunk_frames: u32) -> f32 {
        let frames = f32::from(self.ready_chunks) * chunk_frames.max(1) as f32;
        let seconds = frames / self.sample_rate.max(1) as f32;
        seconds * 1000.0
    }

    /// 该流线路格式下单个块的环形缓冲字节预算。
    #[must_use]
    pub fn chunk_byte_budget(&self, chunk_frames: u32) -> usize {
        let frames = chunk_frames.max(1) as usize;
        frames.saturating_mul(self.channels as usize) * self.format.bytes_per_sample()
    }

    /// 记录一次新的到达，绝不会使环形缓冲溢出。
    #[inline]
    pub fn accept_chunk(&mut self) {
        if self.pending_chunks < STREAM_MAX_CHUNKS as u8 {
            self.pending_chunks += 1;
            self.state = StreamState::Buffered;
        }
    }

    /// 把一个到达的块标记为完全校验通过。
    #[must_use]
    pub fn promote_pending(&mut self) -> bool {
        if self.pending_chunks == 0 {
            return false;
        }
        self.pending_chunks -= 1;
        self.ready_chunks = self.ready_chunks.min(STREAM_MAX_CHUNKS as u8 - 1) + 1;
        if self.state != StreamState::Finished {
            self.state = StreamState::Buffered;
        }
        true
    }

    /// 消费一个就绪块用于调度。
    #[must_use]
    pub fn consume_chunk(&mut self) -> bool {
        if self.ready_chunks == 0 {
            return false;
        }
        self.ready_chunks -= 1;
        self.consumed_chunks = self.consumed_chunks.saturating_add(1);
        if self.ready_chunks == 0 {
            self.state = if self.pending_chunks > 0 {
                StreamState::Buffered
            } else {
                StreamState::Underrun
            };
        }
        true
    }

    /// 记录一次可听间断事件，计数器饱和。
    #[inline]
    pub fn register_underrun(&mut self) {
        self.underruns = self.underruns.saturating_add(1);
        if self.ready_chunks == 0 {
            self.state = StreamState::Underrun;
        }
    }

    /// 媒体终止后清空环形缓冲。
    #[inline]
    pub fn finish(&mut self) {
        self.state = StreamState::Finished;
        self.pending_chunks = 0;
    }

    /// 为重播重置。
    #[inline]
    pub fn reset(&mut self) {
        self.ready_chunks = 0;
        self.pending_chunks = 0;
        self.consumed_chunks = 0;
        self.underruns = 0;
        self.state = StreamState::Empty;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_formats() {
        assert_eq!(StreamFormat::Pcm16.bytes_per_sample(), 2);
        assert_eq!(StreamFormat::PcmF32.bytes_per_sample(), 4);
        assert_eq!(StreamFormat::Compressed.bytes_per_sample(), 0);
        assert!(StreamFormat::PcmF32.is_pcm());
        assert!(!StreamFormat::Compressed.is_pcm());
    }

    #[test]
    fn buffer_health_math() {
        let mut plan = AudioStreamPlan::new(2, StreamFormat::PcmF32, 48_000, 2);
        assert_eq!(plan.buffered_chunks(), 0);
        plan.accept_chunk();
        assert!(plan.promote_pending());
        assert_eq!(plan.buffered_chunks(), 1);
        assert_eq!(plan.ready_chunks, 1);
        // 48 kHz 下 1024 帧立体声 float32 约为 21.3 ms。
        let ms = plan.buffered_milliseconds(1024);
        assert!((ms - 1024.0 * 1000.0 / 48_000.0).abs() < 1.0e-3);
        assert_eq!(
            plan.chunk_byte_budget(1024),
            1024 * 2 * 4,
            "f32 stereo budget"
        );
    }

    #[test]
    fn consumption_drains_to_underrun() {
        let mut plan = AudioStreamPlan::new(2, StreamFormat::Pcm16, 22_050, 1);
        plan.accept_chunk();
        plan.accept_chunk();
        assert!(plan.promote_pending());
        assert!(plan.promote_pending());
        assert_eq!(plan.ready_chunks, 2);
        assert!(plan.consume_chunk());
        assert!(plan.consume_chunk());
        assert!(!plan.consume_chunk());
        assert_eq!(plan.state, StreamState::Underrun);
        plan.register_underrun();
        assert_eq!(plan.underruns, 1);
        plan.reset();
        assert_eq!(plan.state, StreamState::Empty);
    }

    #[test]
    fn finish_and_replay() {
        let mut plan = AudioStreamPlan::new(2, StreamFormat::Compressed, 48_000, 2);
        plan.accept_chunk();
        assert!(plan.promote_pending());
        plan.finish();
        assert_eq!(plan.state, StreamState::Finished);
        assert_eq!(plan.pending_chunks, 0);
        plan.accept_chunk();
        assert_eq!(plan.state, StreamState::Buffered, "replay revives buffers");
        plan.reset();
        assert_eq!(plan.state, StreamState::Empty);
    }

    #[test]
    fn considers_underruns_schedulable() {
        assert!(StreamState::Buffered.is_schedulable());
        assert!(!StreamState::Underrun.is_schedulable());
        assert!(!StreamState::Finished.is_schedulable());
        assert_eq!(STREAM_MAX_CHUNKS, 8);
        assert_eq!(STREAM_UNDERRUN_CAPACITY, 4096);
    }
}
