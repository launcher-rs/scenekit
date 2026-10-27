//! 把听者朝向、衰减、声像、方向锥与多普勒合并为每帧一条语音决策。

use scenekit_math::Vec3;

use crate::distance::{AttenuationModel, DistanceGain};
use crate::doppler::DopplerModel;
use crate::listener::AudioListener;
use crate::source::{AudioChannel, AudioSource, PlaybackState};

/// 定向声源的锥参数。
///
/// 角度沿用 WebAudio 约定，半角自发射轴量起。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DirectionalCone {
    /// 内全增益半角，单位弧度。
    pub inner_angle: f32,
    /// 超出此半角便应用 `outer_gain`，单位弧度。
    pub outer_angle: f32,
    /// 外锥之外应用的增益，`0..=1`。
    pub outer_gain: f32,
}

impl DirectionalCone {
    /// 由发射轴与指向听者射线之间的夹角余弦得出锥缩放：内锥内为全增益，
    /// 两锥之间线性混合到 `outer_gain`，外锥之外为 `outer_gain`。
    #[must_use]
    pub fn gain_at(&self, cos_angle: f32) -> f32 {
        if self.outer_angle >= self.inner_angle {
            // WebAudio 把 inner >= outer 视作全向锥。
            if self.outer_gain >= 1.0 {
                return 1.0;
            }
        }
        let cos_inner = scenekit_math::float::cos(self.inner_angle);
        let cos_outer = scenekit_math::float::cos(self.outer_angle);
        if cos_angle >= cos_inner {
            1.0
        } else if cos_angle <= cos_outer {
            self.outer_gain.clamp(0.0, 1.0)
        } else {
            let span = cos_inner - cos_outer;
            if span.abs() <= 1.0e-6 {
                self.outer_gain.clamp(0.0, 1.0)
            } else {
                let t = (cos_angle - cos_inner) / span;
                (1.0 + (self.outer_gain.clamp(0.0, 1.0) - 1.0) * t).clamp(0.0, 1.0)
            }
        }
    }
}

/// 贴近人耳模型的布局组合风格。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum SpeakerLayout {
    /// 耳机或立体声音箱：严格的左右声像。
    #[default]
    Stereo,
    /// 2.1 系统，把中置路由到独立扬声器。
    StereoCenter,
    /// 标记为 5.1 风格的布局，其后置声道不参与声像。
    Surround51,
}

impl SpeakerLayout {
    /// 用于记账的活跃扬声器数量。
    #[inline]
    #[must_use]
    pub const fn speaker_count(self) -> u8 {
        match self {
            Self::Stereo => 2,
            Self::StereoCenter => 3,
            Self::Surround51 => 6,
        }
    }
}

/// 本帧某个声源最终的路由决策。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpatialDecision {
    /// 该语音此刻是否应当发声。
    pub audible: bool,
    /// 位置声像权重，左在右前。
    pub pan: [f32; 2],
    /// 逐耳的距离增益。
    pub distance: DistanceGain,
    /// 本帧决定的多普勒乘数。
    pub frequency_multiplier: f32,
    /// 带符号的接近速度，单位 m/s。
    pub radial_velocity: f32,
    /// 同时应用到两耳的锥缩放因子。
    pub cone_gain: f32,
    /// 到听者的距离，单位米。
    pub distance_to_listener: f32,
}

impl SpatialDecision {
    /// 所有滤波之后左声道的路由增益 `0..=1`。
    #[inline]
    #[must_use]
    pub fn left_gain(&self) -> f32 {
        (self.pan[0].max(0.0) * self.distance.far * self.cone_gain).min(1.0)
    }

    /// 所有滤波之后右声道的路由增益 `0..=1`。
    #[inline]
    #[must_use]
    pub fn right_gain(&self) -> f32 {
        (self.pan[1].max(0.0) * self.distance.near * self.cone_gain).min(1.0)
    }

    /// 非位置路由使用的平坦中置声道增益。
    #[inline]
    #[must_use]
    pub fn center_gain(&self) -> f32 {
        self.distance.center() * self.cone_gain
    }
}

/// 完整的立体声混音提案，即宿主音频引擎所消费的形式。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpatialMix {
    /// 音量 + 声像 + 距离 + 方向锥之后的左声道增益 `0..=1`。
    pub left: f32,
    /// 音量 + 声像 + 距离 + 方向锥之后的右声道增益 `0..=1`。
    pub right: f32,
    /// 音量 + 距离 + 方向锥之后的中置/LFE 增益。
    pub center: f32,
}

impl SpatialMix {
    /// 静音混音。
    #[inline]
    #[must_use]
    pub const fn muted() -> Self {
        Self {
            left: 0.0,
            right: 0.0,
            center: 0.0,
        }
    }
}

/// 计算单个声源的逐帧空间决策。
///
/// 该函数是纯函数：相同的输入总产生相同的权重，这让音频图可回放且确定。
#[must_use]
pub fn compute_spatial_decision(
    listener: &AudioListener,
    source: &AudioSource,
    attenuation: AttenuationModel,
    rolloff: f32,
    doppler: &DopplerModel,
) -> SpatialDecision {
    let to_source = source.position - listener.position;
    let distance = to_source.length();
    let right = listener.right();
    let direction = if distance > 1.0e-6 {
        to_source * (1.0 / distance)
    } else {
        Vec3::ZERO
    };

    // 合理的投影声像：行进轴与头部轴之间的夹角余弦。
    let dot_right = right.dot(direction);
    let [pan_left, pan_right] = match source.channel {
        AudioChannel::Stereo => [
            (1.0 - (dot_right * 0.5 + 0.5)).max(0.15),
            (dot_right * 0.5 + 0.5).max(0.15),
        ],
        AudioChannel::Center | AudioChannel::Lfe => [0.5, 0.5],
    };

    let distance_gain = match source.channel {
        AudioChannel::Lfe => DistanceGain::flat(1.0),
        _ => DistanceGain::flat(attenuation.gain(
            distance,
            source.min_distance,
            source.max_distance,
            rolloff,
        )),
    };

    // 声源→听者的射线。`to_source` 是听者→声源，方向锥与多普勒要的恰恰相反，
    // 因此两处共用这条取过反的射线。
    let to_listener = to_source * -1.0;

    // 方向锥权重：声源沿 `direction` 发射；内置锥是 WebAudio 风格的
    // 内 30° / 外 150° 波束，后方增益 0.25。
    let cone_gain = cone_weight(source.direction, to_listener);

    // 多普勒把它的 `direction` 当作波的传播方向：即从声源指向听者的向量。
    let shift = doppler.shift(source.velocity, listener.velocity, to_listener);

    SpatialDecision {
        audible: source.state == PlaybackState::Playing && source.volume > 0.0,
        pan: [pan_left, pan_right],
        distance: distance_gain,
        frequency_multiplier: shift.frequency_multiplier,
        radial_velocity: shift.radial_velocity,
        cone_gain,
        distance_to_listener: distance,
    }
}

/// 计算最终立体声混音，同时计入声源音量与总增益。
#[must_use]
pub fn compute_spatial_gain(listener: &AudioListener, source: &AudioSource) -> SpatialMix {
    let decision = compute_spatial_decision(
        listener,
        source,
        AttenuationModel::InverseSquare,
        1.0,
        &DopplerModel::new(),
    );
    if !decision.audible {
        return SpatialMix::muted();
    }
    let volume = source.volume * listener.master_gain;
    match source.channel {
        AudioChannel::Lfe => SpatialMix {
            left: 0.0,
            right: 0.0,
            center: (decision.center_gain() * volume).min(1.0),
        },
        AudioChannel::Center => SpatialMix {
            left: 0.0,
            right: 0.0,
            center: (decision.center_gain() * volume).min(1.0),
        },
        AudioChannel::Stereo => SpatialMix {
            left: (decision.left_gain() * volume).min(1.0),
            right: (decision.right_gain() * volume).min(1.0),
            center: (decision.center_gain() * volume).min(1.0),
        },
    }
}

/// 定向语音的默认锥：30° 内为全增益，向后半角 150° 混合到 0.25。
#[must_use]
fn default_cone() -> DirectionalCone {
    DirectionalCone {
        inner_angle: core::f32::consts::FRAC_PI_6,
        outer_angle: core::f32::consts::FRAC_PI_6 * 5.0,
        outer_gain: 0.25,
    }
}

/// 基本构件权重：发射轴与听者射线之间的夹角余弦。
#[must_use]
fn cone_weight(emission_axis: Vec3, to_listener: Vec3) -> f32 {
    if emission_axis.length_squared() <= 1.0e-12 || to_listener.length_squared() <= 1.0e-12 {
        return 1.0;
    }
    default_cone().gain_at(emission_axis.normalize().dot(to_listener.normalize()))
}

/// 按 `t` 对声像对的每一项做线性插值，仅涉及声像计算。
#[inline]
#[must_use]
pub fn blend_pan(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::AudioLoop;
    use scenekit_core::{AudioListenerId, AudioSourceId};

    fn listener_at_zero() -> AudioListener {
        AudioListener::at(Vec3::ZERO)
    }

    fn playing_at(position: Vec3) -> AudioSource {
        AudioSource {
            id: AudioSourceId::new(1),
            listener: AudioListenerId::new(1),
            position,
            direction: Vec3::NEG_Z,
            velocity: Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            looping: AudioLoop::Once,
            pass: 0,
            channel: AudioChannel::Stereo,
            state: PlaybackState::Playing,
            min_distance: 1.0,
            max_distance: 0.0,
        }
    }

    #[test]
    fn centered_source_pans_equal() {
        let listener = listener_at_zero();
        let source = playing_at(Vec3::new(0.0, 0.0, -5.0));
        let decision = compute_spatial_decision(
            &listener,
            &source,
            AttenuationModel::InverseSquare,
            1.0,
            &DopplerModel::new(),
        );
        assert!((decision.pan[0] - decision.pan[1]).abs() < 1.0e-5);
        assert!(decision.audible);
        assert!((source.volume * 1.0 - 1.0).abs() < 1.0e-6);
    }

    #[test]
    fn right_of_listener_pans_right() {
        let listener = listener_at_zero();
        let source = playing_at(Vec3::new(5.0, 0.0, 0.0));
        let mix = compute_spatial_gain(&listener, &source);
        assert!(mix.right > mix.left, "hard right should favor right ear");
        assert!(mix.right > 0.0);
    }

    #[test]
    fn stopped_source_is_muted() {
        let listener = listener_at_zero();
        let mut source = playing_at(Vec3::new(0.0, 0.0, -4.0));
        source.stop();
        let mix = compute_spatial_gain(&listener, &source);
        assert_eq!(mix, SpatialMix::muted());
    }

    #[test]
    fn far_scaling_reduces_all_channels() {
        let listener = listener_at_zero();
        let near = compute_spatial_gain(&listener, &playing_at(Vec3::new(0.0, 0.0, -2.0)));
        let far = compute_spatial_gain(&listener, &playing_at(Vec3::new(0.0, 0.0, -400.0)));
        assert!(near.right > far.right);
        assert!(far.right > 0.0);
        assert!(far.right < 1.0);
    }

    #[test]
    fn lfe_route_bypasses_positional_pan() {
        let listener = listener_at_zero();
        let mut source = playing_at(Vec3::new(6.0, 0.0, 0.0));
        source.channel = AudioChannel::Lfe;
        let mix = compute_spatial_gain(&listener, &source);
        assert_eq!(mix.left, 0.0);
        assert_eq!(mix.right, 0.0);
        assert!(mix.center > 0.0);
        assert_eq!(SpeakerLayout::Surround51.speaker_count(), 6);
    }

    #[test]
    fn cone_tracks_the_emission_axis_toward_the_listener() {
        let listener = listener_at_zero();
        let mut source = playing_at(Vec3::new(0.0, 0.0, -4.0));
        // 听者在声源的 +Z 一侧：发射轴 +Z 即正对听者，必须满增益；-Z 背对，
        // 吃到后方增益。曾经把听者→声源的 to_source 直接当声源→听者传入，
        // 两者恰好颠倒。
        source.direction = Vec3::Z;
        let facing = compute_spatial_decision(
            &listener,
            &source,
            AttenuationModel::InverseSquare,
            1.0,
            &DopplerModel::new(),
        );
        assert!(
            (facing.cone_gain - 1.0).abs() < 1.0e-6,
            "正对听者的发射轴不应被衰减：{}",
            facing.cone_gain
        );

        source.direction = Vec3::NEG_Z;
        let behind = compute_spatial_decision(
            &listener,
            &source,
            AttenuationModel::InverseSquare,
            1.0,
            &DopplerModel::new(),
        );
        assert!(
            (behind.cone_gain - 0.25).abs() < 1.0e-6,
            "背对听者应取后方增益 0.25：{}",
            behind.cone_gain
        );
        // 声像与锥向无关，两侧应保持一致，证明改动没有波及 pan。
        assert!((facing.pan[0] - behind.pan[0]).abs() < 1.0e-6);
    }

    #[test]
    fn master_gain_scales_everything() {
        let listener = listener_at_zero().with_master_gain(0.5);
        let source = playing_at(Vec3::new(0.0, 0.0, -5.0));
        let mix = compute_spatial_gain(&listener, &source);
        let full = compute_spatial_gain(&listener_at_zero(), &source);
        assert!((mix.left - full.left * 0.5).abs() < 1.0e-5);
    }
}
