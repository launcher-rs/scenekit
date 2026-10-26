//! 用于高度图生成的确定性 2D 值噪声与 fBm。
//!
//! 生成器是无状态的：每次采样都是 `(seed, x, z, config)` 的纯函数，
//! 因此地形在任意主机、任意线程顺序下的构建结果一致。这一约定沿用了
//! `scenekit-particles` 在 v1.7.0 中采用的确定性仿真策略，
//! 即输出只取决于输入。

use alloc::vec::Vec;

/// 无缝平铺的 2D 值噪声配置。
///
/// 频率以每米周期数计；`amplitude` 由调用方在 fBm 求值之后施加
/// （fBm 自身返回的大致范围是 `[-1, 1]`）。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NoiseConfig {
    /// 混入每个被哈希坐标的整数种子。
    pub seed: u64,
    /// 以每米周期数计的基础频率。
    pub frequency: f32,
    /// 倍频数量（采样时至少钳制为 1）。
    pub octaves: u32,
    /// 每个倍频的频率乘数。
    pub lacunarity: f32,
    /// 每个倍频的振幅乘数，通常取 `0.35..=0.75`。
    pub gain: f32,
}

impl NoiseConfig {
    /// 在 `frequency` 上创建单倍频配置。
    #[inline]
    pub const fn new(seed: u64, frequency: f32) -> Self {
        Self {
            seed,
            frequency,
            octaves: 1,
            lacunarity: 2.0,
            gain: 0.5,
        }
    }

    /// 返回把倍频数设为 `octaves` 的该配置。
    #[inline]
    pub const fn with_octaves(mut self, octaves: u32) -> Self {
        self.octaves = octaves;
        self
    }

    /// 返回把倍频比例设为 `(lacunarity, gain)` 的该配置。
    #[inline]
    pub const fn with_lacunarity(mut self, lacunarity: f32) -> Self {
        self.lacunarity = lacunarity;
        self
    }

    /// 返回把倍频增益设为 `gain` 的该配置。
    #[inline]
    pub const fn with_gain(mut self, gain: f32) -> Self {
        self.gain = gain;
        self
    }

    /// 在 `(x, z)` 米处求噪声场，结果大致落在 `[-1, 1]`。
    ///
    /// 每个倍频在缩放后的位置采样值噪声，并以 `gain` 累加；倍频越高，
    /// 贡献的细节越少。只要 `seed` 固定，累加和就是确定的，
    /// 与求值顺序无关。
    #[must_use]
    pub fn sample(&self, x: f32, z: f32) -> f32 {
        // Octave count clamps to at least one so even `new()` sums a base
        // layer instead of returning a zero field.
        let octaves = self.octaves.max(1);
        let mut value = 0.0;
        let mut amplitude = 1.0;
        let mut frequency = self.frequency.max(1.0e-6);
        let mut total = 0.0;
        let mut octave = 0;
        while octave < octaves {
            value += amplitude * Self::value_noise(self.seed, x * frequency, z * frequency);
            total += amplitude;
            amplitude *= self.gain;
            frequency *= self.lacunarity;
            octave += 1;
        }
        if total == 0.0 { 0.0 } else { value / total }
    }

    /// 带平滑插值的单倍频格点值噪声。
    #[inline]
    fn value_noise(seed: u64, x: f32, z: f32) -> f32 {
        let floor_x = Self::floor(x);
        let floor_z = Self::floor(z);
        let base_u = Self::hash(seed, floor_x, floor_z);
        let base_v = Self::hash(seed, floor_x + 1.0, floor_z);
        let base_w = Self::hash(seed, floor_x, floor_z + 1.0);
        let base_t = Self::hash(seed, floor_x + 1.0, floor_z + 1.0);
        Self::bilinear(
            base_u,
            base_v,
            base_w,
            base_t,
            Self::smoothstep(x - floor_x),
            Self::smoothstep(z - floor_z),
        )
    }

    /// 不依赖 std 的 floor：先截断，若截断把值抬高了就再减 1。
    #[inline]
    const fn floor(value: f32) -> f32 {
        let truncated = value as i64 as f32;
        if value < truncated {
            truncated - 1.0
        } else {
            truncated
        }
    }

    /// 整数种子与两个格点坐标的混合，结果保持在 52 位安全范围内。
    #[inline]
    fn hash(seed: u64, x: f32, z: f32) -> f32 {
        // Bit patterns of finite f32 coordinates hold ~1000 distinct
        // sign+mantissa hashes per unit step; both coordinates arrive as
        // lattice integers already.
        let mut mixed = seed ^ (x.to_bits() as u64).rotate_left(23);
        mixed ^= (z.to_bits() as u64).rotate_left(41);
        mixed = mixed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        mixed ^= mixed >> 31;
        mixed = mixed.wrapping_mul(0xd6e8_feb8_6659_7b93);
        mixed ^= mixed >> 29;
        ((mixed & 0x00ff_ffff) as f32 / 16_777_216.0) * 2.0 - 1.0
    }

    /// 在格点插值之前施加的五次平滑曲线。
    #[inline]
    fn smoothstep(t: f32) -> f32 {
        let clamped = t.clamp(0.0, 1.0);
        clamped * clamped * clamped * (clamped * (clamped * 6.0 - 15.0) + 10.0)
    }

    /// 格点四角的平滑混合。
    #[inline]
    fn bilinear(a: f32, b: f32, c: f32, d: f32, su: f32, sv: f32) -> f32 {
        let top = a + (b - a) * su;
        let bottom = c + (d - c) * su;
        top + (bottom - top) * sv
    }
}

/// 依据噪声配置填充 `heights`（行主序，`width × depth`）。
#[must_use]
pub fn noise_heights(width: u32, depth: u32, cell_size: f32, config: &NoiseConfig) -> Vec<f32> {
    let cell = if cell_size <= 0.0 { 1.0 } else { cell_size };
    let mut heights = Vec::with_capacity((width * depth) as usize);
    for iz in 0..depth {
        for ix in 0..width {
            heights.push(config.sample(ix as f32 * cell, iz as f32 * cell));
        }
    }
    heights
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{NoiseConfig, noise_heights};

    #[test]
    fn equal_inputs_give_equal_samples_across_seeds() {
        let a = NoiseConfig::new(7, 0.02).with_octaves(4);
        let b = NoiseConfig::new(9, 0.02).with_octaves(4);
        assert_eq!(a.sample(1.25, 3.5), a.sample(1.25, 3.5));
        assert!((a.sample(1.25, 3.5) - b.sample(1.25, 3.5)).abs() > 1.0e-9);
    }

    #[test]
    fn samples_stay_within_the_promised_range() {
        let config = NoiseConfig::new(1, 0.05).with_octaves(5).with_gain(0.42);
        let heights = noise_heights(32, 32, 1.0, &config);
        let extremes = heights.iter().fold(0.0_f32, |worst, h| worst.max(h.abs()));
        assert!(extremes <= 1.0 + 1.0e-6, "abs overflow {extremes}");
        assert!(extremes > 0.01, "field is dead-flat {extremes}");
    }

    #[test]
    fn zero_octaves_still_places_a_field() {
        let config = NoiseConfig::new(3, 0.1);
        let heights: Vec<f32> = noise_heights(8, 8, 1.0, &config);
        assert_eq!(heights.len(), 64);
    }
}
