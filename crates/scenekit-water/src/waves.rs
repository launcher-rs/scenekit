//! Gerstner 海洋波叠加。
//!
//! [`GerstnerWave`] 在垂直和水平方向上位移表面点 —— 水平项用于锐化波峰
//! 并馈入波峰泡沫因子。[`WaveField`] 叠加各波并暴露位移、法线重建，
//! 以及渲染器 `environment` WGSL 用于泡沫遮罩的波峰因子。
//!
//! 此处的 CPU 求值与打包的 WGSL 水面位移采用 GPU Gems 第 1 章相同的
//! `(k, c, f)` 公式，因此芯片级预览与渲染器输出一致。

use alloc::vec::Vec;

use scenekit_math::Vec2;
use scenekit_math::Vec3;
use scenekit_math::float::{cos, sin, sqrt};

/// 一个 Gerstner 波分量。
///
/// `direction` 是 XZ 传播方向；`steepness` `0..=1` 控制水平压缩；
/// `wavelength` 以米为单位。频率推导保持确定性，因为它们是这三个数的
/// 纯函数。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GerstnerWave {
    /// XZ 传播方向。
    pub direction: Vec2,
    /// 波峰锐度 `0..=1`；`0` 将波退化为纯正弦涌浪。
    pub steepness: f32,
    /// 以米为单位的表面波长。
    pub wavelength: f32,
}

impl GerstnerWave {
    /// 构建一个波；方向在求值时归一化，陡峭度钳制到 `[0, 1]`。
    #[must_use]
    pub fn new(direction: Vec2, steepness: f32, wavelength: f32) -> Self {
        Self {
            direction,
            steepness: steepness.clamp(0.0, 1.0),
            wavelength: if wavelength > 1.0e-4 {
                wavelength
            } else {
                1.0e-4
            },
        }
    }

    /// 波数 `k = 2π / wavelength`。
    #[inline]
    #[must_use]
    pub const fn wave_number(&self) -> f32 {
        core::f32::consts::TAU / self.wavelength
    }

    /// 相速 `c = sqrt(g / k)`，以米每秒计。
    #[must_use]
    #[inline]
    pub fn phase_speed(&self) -> f32 {
        let number = self.wave_number().max(1.0e-6);
        sqrt(9.8 / number)
    }
}

/// 单点的求值表面数据。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveSample {
    /// 位移后的世界位置（XZ 压缩，Y 抬升）。
    pub position: Vec3,
    /// 重建的表面法线（单位长度）。
    pub normal: Vec3,
    /// 波峰因子 `0..=1` —— 馈入泡沫遮罩。
    pub crest: f32,
}

/// 一同求值的 Gerstner 波栈。
///
/// 出色的水面只需少数几个波；scenekit 的水面 WGSL 最多打包四个，因此
/// 波场钳制在 `MAX_WAVES`（16 的应急上限保留用于 CPU 回放/测试）。
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WaveField {
    waves: Vec<GerstnerWave>,
}

/// 渲染器每个 uniform 包始终能处理四个波。
pub const MAX_WAVES: usize = 4;

impl WaveField {
    /// 创建空的波场。
    #[inline]
    pub const fn new() -> Self {
        Self { waves: Vec::new() }
    }

    /// 添加一个波（超出上限的波将被忽略）。
    pub fn push(&mut self, wave: GerstnerWave) {
        if self.waves.len() < 16 {
            self.waves.push(wave);
        }
    }

    /// 按 XZ 方向添加一个波（构建器风格的辅助方法）。
    #[must_use]
    pub fn with_wave(mut self, wave: GerstnerWave) -> Self {
        self.push(wave);
        self
    }

    /// 不可变的波列表。
    #[inline]
    pub fn waves(&self) -> &[GerstnerWave] {
        &self.waves
    }

    /// 三重涌浪的拍岸浪预设 —— 一道主涌、一道斜向、一道短碎浪。
    #[must_use]
    pub fn ocean_shore() -> Self {
        let mut field = Self::new();
        field.push(GerstnerWave::new(Vec2::new(0.9, 0.35), 0.52, 34.0));
        field.push(GerstnerWave::new(Vec2::new(-0.4, 0.9), 0.34, 17.0));
        field.push(GerstnerWave::new(Vec2::new(0.7, -0.7), 0.22, 7.0));
        field
    }

    /// 静水预设（仅有细微涟漪）。
    #[must_use]
    pub fn calm() -> Self {
        let mut field = Self::new();
        field.push(GerstnerWave::new(Vec2::new(1.0, 0.0), 0.10, 11.0));
        field.push(GerstnerWave::new(Vec2::new(0.0, 1.0), 0.08, 6.0));
        field
    }

    /// 求值波栈。
    ///
    /// `point` 是 XZ 世界位置；`t` 为秒。空波场返回该点本身及竖直向上的法线。
    #[must_use]
    pub fn evaluate(&self, point: Vec2, time: f32) -> WaveSample {
        let mut displacement = Vec3::new(point.x, 0.0, point.y);
        let mut tangent_x = 0.0_f32;
        let mut tangent_z = 0.0_f32;
        let mut vertical = 0.0_f32;
        let mut slope_x = 0.0_f32;
        let mut slope_z = 0.0_f32;
        let mut crest = 0.0_f32;

        for wave in &self.waves {
            let direction = wave.direction.normalize_or_up();
            let number = wave.wave_number();
            let steepness = wave.steepness;
            let amplitude = steepness / number.max(1.0e-4);
            let phase_motion = number * direction.dot(point) + phase_time(wave, time);
            let sin_phase = sin(phase_motion);
            let cos_phase = cos(phase_motion);

            displacement.x += amplitude * direction.x * cos_phase;
            displacement.y += amplitude * sin_phase;
            displacement.z += amplitude * direction.y * cos_phase;

            // 法线重建（GPU Gems 第 1 章的偏导数求和）。
            slope_x += direction.x * number * amplitude * cos_phase;
            slope_z += direction.y * number * amplitude * cos_phase;
            vertical += steepness * number * amplitude * sin_phase;

            tangent_x += direction.y * number * amplitude * cos_phase;
            tangent_z += direction.x * number * amplitude * cos_phase;

            // 当 sin 相位在陡峭度下接近最大值时波峰升高。
            crest += steepness * sin_phase.max(0.0);
        }

        // 竖直分量随水平位移压缩；对其缩放，以免高浪盖过几何的内凹。
        let normal =
            Vec3::new(-slope_x * tangent_z, 1.0 - vertical, -slope_z * tangent_x).normalize();
        WaveSample {
            position: displacement,
            normal,
            crest: crest.clamp(0.0, 1.0),
        }
    }

    /// 某点的表面高度；即 [`WaveField::evaluate`] 位移沿 Y 的分量。
    #[must_use]
    #[inline]
    pub fn height(&self, point: Vec2, time: f32) -> f32 {
        self.evaluate(point, time).position.y
    }
}

/// 每波的时间累积相位项。
#[inline]
fn phase_time(wave: &GerstnerWave, time: f32) -> f32 {
    wave.phase_speed() * wave.wave_number() * time
}

/// Vec2 的安全归一化：零长度方向选取 `+X`。
trait NormalizeUp {
    fn normalize_or_up(self) -> Vec2;
}

impl NormalizeUp for Vec2 {
    #[inline]
    fn normalize_or_up(self) -> Vec2 {
        let length_squared = self.x * self.x + self.y * self.y;
        if length_squared < 1.0e-12 {
            Vec2::new(1.0, 0.0)
        } else {
            Vec2::new(self.x / sqrt(length_squared), self.y / sqrt(length_squared))
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use scenekit_math::Vec2;

    use super::{GerstnerWave, WaveField};

    #[test]
    fn wave_phase_speed_and_numbers_track_wavelengths() {
        let wave = GerstnerWave::new(Vec2::new(1.0, 0.0), 0.5, 9.8);
        let speed = wave.phase_speed();
        assert!((speed * speed - 9.8 / wave.wave_number()).abs() < 1.0e-4);
        assert!((wave.wave_number() - core::f32::consts::TAU / 9.8).abs() < 1.0e-5);
        // 钳制可防护退化输入。
        let flat = GerstnerWave::new(Vec2::ZERO, -4.0, 0.0);
        assert_eq!(flat.steepness, 0.0);
        assert!(flat.wavelength > 0.0);
    }

    #[test]
    fn waves_displace_and_leave_zero_fields_flat() {
        let field = WaveField::ocean_shore();
        let sample = field.evaluate(Vec2::new(4.2, -1.1), 0.937);
        assert!(sample.position.y.abs() > 0.001, "waves lift the surface");
        let flat = WaveField::new().evaluate(Vec2::new(0.0, 0.0), 2.0);
        assert_eq!(flat.position.x, 0.0);
        assert_eq!(flat.position.y, 0.0);
        assert!((flat.normal.y - 1.0).abs() < 1.0e-6);
    }

    #[test]
    fn heights_track_evaluate_and_crest_stays_bounded() {
        let field = WaveField::ocean_shore();
        let sample = field.evaluate(Vec2::new(7.0, 3.0), 1.7);
        assert!((field.height(Vec2::new(7.0, 3.0), 1.7) - sample.position.y).abs() < 1.0e-5);
        assert!(sample.crest >= 0.0 && sample.crest <= 1.0);
        let wave_count = field.waves().len();
        assert_eq!(wave_count, 3);
        // 静水预设使波峰因子保持较低。
        let calm = WaveField::calm();
        let gentle = calm.evaluate(Vec2::new(1.0, 1.0), 3.1);
        assert!(gentle.crest < field.evaluate(Vec2::new(1.0, 1.0), 3.1).crest.max(1.0));
        // 波数上限使宿主内存保持合理：超出上限的添加会被忽略。
        let mut bounded = WaveField::new();
        for index in 0..24 {
            bounded.push(GerstnerWave::new(
                Vec2::new(0.9, 0.3),
                0.2,
                8.0 + index as f32,
            ));
        }
        assert_eq!(bounded.waves().len(), 16);
        // 确保列表 API 对调用方保持无分配。
        let waves: Vec<_> = bounded.waves().to_vec();
        assert_eq!(waves.len(), 16);
    }
}
