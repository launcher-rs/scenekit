#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 的 CPU 侧音频系统。
//!
//! 本 crate 是 `v1.9.0` 的音频桥接层：空间化听者、带播放状态机的 3D 声源、
//! 确定的距离衰减与带方向锥的等功率声像、多普勒频移、流式缓冲区的记账，
//! 以及用于反应式视觉的 PCM 分析。它**不含 GPU 与驱动代码** —— 真正的
//! 音频后端（wasm 上的 WebAudio `AudioContext`，原生的 OpenAL/CoreAudio）
//! 消费这些逐帧的语音决策。
//!
//! # 快速开始
//!
//! ```rust
//! use scenekit_audio::{AudioListener, AudioSource, PlaybackState, compute_spatial_gain};
//! use scenekit_math::Vec3;
//!
//! let listener = AudioListener::at(Vec3::new(0.0, 1.6, 0.0));
//! let mut source = AudioSource::new(7, PlaybackState::Playing)
//!     .at_position(Vec3::new(2.0, 1.6, 0.0));
//! let decision = compute_spatial_gain(&listener, &source);
//! assert!((decision.left + decision.right).is_finite());
//!
//! source.stop();
//! assert_eq!(source.state, PlaybackState::Stopped);
//! ```
//!
//! # 内部约定
//!
//! * 模拟是确定性的 CPU 状态：每个增益决策都是 `(listener, source)` 的
//!   逐帧纯函数。
//! * 校验是完备的：声源在 `stop()` 之后绝不会上报 `Playing`，而流式缓冲区
//!   会记录 underrun 次数，而不是在延迟上撒谎。

extern crate alloc;

mod analyser;
mod distance;
mod doppler;
mod listener;
mod source;
mod spatial;
mod stream;

pub use analyser::{AnalyserBand, AnalyserFrame, AudioAnalyser};
pub use distance::{AttenuationModel, DistanceGain};
pub use doppler::{DopplerModel, DopplerShift, SPEED_OF_SOUND};
pub use listener::{AUDIO_LISTENER_MAX_SOURCES, AudioListener};
pub use source::{AudioChannel, AudioLoop, AudioSource, PlaybackState};
pub use spatial::{
    SpatialDecision, SpatialMix, SpeakerLayout, blend_pan, compute_spatial_decision,
    compute_spatial_gain,
};
pub use stream::{
    AudioStreamPlan, STREAM_MAX_CHUNKS, STREAM_UNDERRUN_CAPACITY, StreamFormat, StreamState,
};

/// 音频工具链上报的 crate 版本。
pub const AUDIO_VERSION: &str = "1.10.0";
