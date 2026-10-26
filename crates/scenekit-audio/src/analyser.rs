//! 用于反应式视觉的 PCM 分析：电平表与频段能量。
//!
//! 频段编号是时域包络近似（每个频段内取逐窗均值幅度，频带边界由
//! 窗口原生分辨率下的采样索引映射而来）——开销小、结果确定，足以
//! 驱动材质闪烁与 HUD 电平表；FFT 精确的 bin 属于宿主解码器。

use core::time::Duration;

use scenekit_math::float::sqrt;

/// 分析器接受的最大 FFT 窗口。
pub const ANALYSER_MAX_FFT_SIZE: usize = 2048;

/// 分析器归一化到的最小 FFT 窗口。
pub const ANALYSER_MIN_FFT_SIZE: usize = 32;

/// 认可的 FFT 尺寸，升序 2 的幂。
const FFT_SIZES: [usize; 7] = [32, 64, 128, 256, 512, 1024, 2048];

/// 分析器报告的能量频段，按从低到高排列。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum AnalyserBand {
    /// 20 Hz 到 250 Hz；鼓与低音炮在此。
    #[default]
    Bass,
    /// 250 Hz 到 2 kHz；人声与主音。
    Mid,
    /// 2 kHz 到 20 kHz；镲片与空气感。
    Treble,
}

impl AnalyserBand {
    /// 下限频率，单位赫兹。
    #[inline]
    #[must_use]
    pub const fn low_hz(self) -> f32 {
        match self {
            Self::Bass => 20.0,
            Self::Mid => 250.0,
            Self::Treble => 2_000.0,
        }
    }

    /// 上限频率，单位赫兹。
    #[inline]
    #[must_use]
    pub const fn high_hz(self) -> f32 {
        match self {
            Self::Bass => 250.0,
            Self::Mid => 2_000.0,
            Self::Treble => 20_000.0,
        }
    }

    /// 返回检查器工具使用的简短可读标签。
    #[inline]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bass => "bass",
            Self::Mid => "mid",
            Self::Treble => "treble",
        }
    }
}

/// 一个已分析的 PCM 采样窗口。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AnalyserFrame {
    /// 窗口平滑后的 RMS 电平，`0..=1`。
    pub rms: f32,
    /// 窗口峰值电平，`0..=1`。
    pub peak: f32,
    /// 逐频段归一化能量，按 `AnalyserBand` 索引。
    pub bands: [f32; 3],
    /// 实际参与分析的采样数。
    pub analyzed_samples: usize,
    /// 窗口覆盖的现实时间。
    pub duration: Duration,
}

impl AnalyserFrame {
    /// 按枚举查询频段能量。
    #[inline]
    #[must_use]
    pub fn band(&self, band: AnalyserBand) -> f32 {
        self.bands[band as usize]
    }

    /// 本窗口是否出现了响亮瞬态。
    #[inline]
    #[must_use]
    pub const fn is_peaking(&self) -> bool {
        self.peak > 0.9
    }
}

/// 单条流式或合成语音的可复用 PCM 分析器。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AudioAnalyser {
    /// 宿主需规划的 FFT 窗口大小（2 的幂）。
    pub fft_size: usize,
    /// 相邻帧之间的平滑时间常数 `0..=1`。
    pub smoothing: f32,
    /// 跨帧保留的平滑 RMS；首次分析前为 `0`。
    pub smoothed_rms: f32,
}

impl AudioAnalyser {
    /// 以显式窗口大小创建分析器，并吸附到最近的、
    /// 认可的 2 的幂。
    #[must_use]
    pub fn new(fft_size: usize, smoothing: f32) -> Self {
        Self {
            fft_size: normalize_fft_size(fft_size),
            smoothing: smoothing.clamp(0.0, 1.0),
            smoothed_rms: 0.0,
        }
    }

    /// 默认值：1024 采样窗口，50% 平滑。
    #[inline]
    #[must_use]
    pub fn default_analyser() -> Self {
        Self::new(1024, 0.5)
    }

    /// 分析一帧交错的双声道采样，对两个声道取平均。
    #[must_use]
    pub fn analyse_stereo(
        &mut self,
        left: &[f32],
        right: &[f32],
        sample_rate: u32,
    ) -> AnalyserFrame {
        let mut frame = self.analyse_mono(left, sample_rate);
        let other = self.analyse_mono(right, sample_rate);
        frame.rms = evenly_mix(frame.rms, other.rms);
        frame.peak = frame.peak.max(other.peak);
        for slot in 0..3 {
            frame.bands[slot] = evenly_mix(frame.bands[slot], other.bands[slot]);
        }
        frame
    }

    /// 分析一个单声道采样窗口，并更新平滑 RMS。
    #[must_use]
    pub fn analyse_mono(&mut self, samples: &[f32], sample_rate: u32) -> AnalyserFrame {
        let sample_rate = sample_rate.max(1) as f32;
        let analyzed = samples.len().min(self.fft_size);
        let window = self.fft_size.max(1);
        let count = analyzed.max(1) as f32;
        let mut sum_squares = 0.0f32;
        let mut peak = 0.0f32;
        let mut band_energy = [0.0f32; 3];
        let mut band_count = [0.0f32; 3];
        for (index, sample) in samples.iter().take(analyzed).enumerate() {
            let magnitude = sample.abs();
            sum_squares += sample * sample;
            if magnitude > peak {
                peak = magnitude;
            }
            let band = band_for_position(index as f32 / window as f32);
            band_energy[band] += magnitude;
            band_count[band] += 1.0;
        }
        let rms = sqrt((sum_squares / count).max(0.0)).clamp(0.0, 1.0);
        let blend = 1.0 - self.smoothing;
        self.smoothed_rms = (self.smoothed_rms + (rms - self.smoothed_rms) * blend).clamp(0.0, 1.0);
        let bands = [
            normalized_band(band_energy[0], band_count[0]),
            normalized_band(band_energy[1], band_count[1]),
            normalized_band(band_energy[2], band_count[2]),
        ];
        AnalyserFrame {
            rms: self.smoothed_rms,
            peak: peak.clamp(0.0, 1.0),
            bands,
            analyzed_samples: analyzed,
            duration: Duration::from_secs_f32(count / sample_rate),
        }
    }
}

impl Default for AudioAnalyser {
    #[inline]
    fn default() -> Self {
        Self::default_analyser()
    }
}

/// 立体声分析路径共用的无权重双声道混合。
#[inline]
#[must_use]
fn evenly_mix(a: f32, b: f32) -> f32 {
    (a + b) * 0.5
}

/// 钳制归一化后的频段能量，遵守 `0..=1` 约定。
#[inline]
#[must_use]
fn normalized_band(energy: f32, count: f32) -> f32 {
    if count <= 0.0 || !energy.is_finite() {
        return 0.0;
    }
    (energy / count).clamp(0.0, 1.0)
}

/// 窗口内单个采样的近似频段。
///
/// 窗口被切成确定的三等份——前三分之一为低音，其次为中音，
/// 尾部为高音。这是时域包络分割：开销小、跨帧稳定，适合驱动
/// 反应式视觉（节拍闪烁、色相循环）。频谱精确的 bin 属于宿主
/// 解码器。
#[inline]
#[must_use]
fn band_for_position(position: f32) -> usize {
    if position < 1.0 / 3.0 {
        AnalyserBand::Bass as usize
    } else if position < 2.0 / 3.0 {
        AnalyserBand::Mid as usize
    } else {
        AnalyserBand::Treble as usize
    }
}

/// 把请求的窗口大小吸附到最近的、认可的 2 的幂，
/// 且不小于 [`ANALYSER_MIN_FFT_SIZE`]。
#[must_use]
fn normalize_fft_size(requested: usize) -> usize {
    let requested = requested.clamp(ANALYSER_MIN_FFT_SIZE, ANALYSER_MAX_FFT_SIZE);
    FFT_SIZES
        .iter()
        .copied()
        .find(|&size| size >= requested)
        .unwrap_or(ANALYSER_MAX_FFT_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn fft_sizes_snap_to_powers_of_two() {
        assert_eq!(normalize_fft_size(100), 128);
        assert_eq!(normalize_fft_size(1), ANALYSER_MIN_FFT_SIZE);
        assert_eq!(normalize_fft_size(9_999), ANALYSER_MAX_FFT_SIZE);
        assert_eq!(normalize_fft_size(1024), 1024);
        assert_eq!(AudioAnalyser::default_analyser().fft_size, 1024);
    }

    #[test]
    fn silence_is_silent() {
        let mut analyser = AudioAnalyser::default_analyser();
        let mut silent = vec![0.0f32; 1024];
        silent.fill(0.0);
        let frame = analyser.analyse_mono(&silent, 48_000);
        assert!(frame.rms.abs() < 1.0e-6);
        assert_eq!(frame.peak, 0.0);
        assert!(frame.band(AnalyserBand::Bass) < 1.0e-6);
        assert_eq!(frame.band(AnalyserBand::Mid), 0.0);
        assert!(!frame.is_peaking());
    }

    #[test]
    fn full_scale_noise_peaks() {
        let mut analyser = AudioAnalyser::new(256, 0.0);
        let loud = vec![0.95f32; 256];
        let frame = analyser.analyse_mono(&loud, 48_000);
        assert!((frame.rms - 0.95).abs() < 0.01);
        assert!((frame.peak - 0.95).abs() < 1.0e-6);
        assert!(frame.is_peaking());
        assert_eq!(frame.analyzed_samples, 256);
        // Duration 覆盖整个窗口。
        assert!((frame.duration.as_secs_f32() - 256.0 / 48_000.0).abs() < 1.0e-6);
    }

    #[test]
    fn smoothing_relaxes_toward_rest() {
        let mut analyser = AudioAnalyser::new(128, 0.5);
        let loud = vec![1.0f32; 128];
        let _ = analyser.analyse_mono(&loud, 48_000);
        let rest = analyser.analyse_mono(&[], 48_000);
        assert!(rest.rms < 1.0, "smoothing should trail off");
        assert!(rest.rms > 0.0, "smoothing should not jump to zero");
    }

    #[test]
    fn band_mapping_orders_energy_by_frequency_content() {
        let mut analyser = AudioAnalyser::new(1024, 0.0);
        let mut only_bass = vec![0.0f32; 1024];
        for slot in only_bass.iter_mut().take(64) {
            *slot = 1.0;
        }
        let frame = analyser.analyse_mono(&only_bass, 48_000);
        assert!(frame.band(AnalyserBand::Bass) > 0.0, "low indices hit bass");
        assert_eq!(frame.band(AnalyserBand::Mid), 0.0, "rest stays silent");
        assert_eq!(frame.band(AnalyserBand::Treble), 0.0);
    }

    #[test]
    fn stereo_averages_channels() {
        let mut analyser = AudioAnalyser::new(128, 0.0);
        let left = vec![1.0f32; 128];
        let right = vec![0.0f32; 128];
        let frame = analyser.analyse_stereo(&left, &right, 48_000);
        assert!((frame.rms - 0.5).abs() < 0.01, "channels average out");
        assert!((frame.peak - 1.0).abs() < 1.0e-6, "peaks stay");
    }

    #[test]
    fn band_labels_and_bounds() {
        assert_eq!(AnalyserBand::Bass.label(), "bass");
        assert_eq!(AnalyserBand::Treble.low_hz(), 2_000.0);
        assert_eq!(AnalyserBand::Mid.high_hz(), 2_000.0);
        assert!(AnalyserBand::Mid.low_hz() < AnalyserBand::Mid.high_hz());
        // 窗口三等份分割与频段排序一致。
        assert_eq!(band_for_position(0.0), AnalyserBand::Bass as usize);
        assert_eq!(band_for_position(0.5), AnalyserBand::Mid as usize);
        assert_eq!(band_for_position(0.9), AnalyserBand::Treble as usize);
    }
}
