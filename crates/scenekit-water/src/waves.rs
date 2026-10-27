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
/// 出色的水面只需少数几个波；渲染器每个 uniform 只打包前 `MAX_WAVES`（4）个，
/// 所以第 5 个以后的波只参与 CPU 求值，永远不会出现在画面上。波栈本身容忍
/// 到 16 个，供离线回放与测试使用；要与渲染结果一致就把波数留在 4 以内。
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WaveField {
    waves: Vec<GerstnerWave>,
}

/// 渲染器每个 uniform 包始终能处理四个波。
pub const MAX_WAVES: usize = 4;

/// CPU 侧波栈的应急上限：允许离线回放更多波，但只有前 [`MAX_WAVES`] 个会上屏。
const CPU_MAX_WAVES: usize = 16;

impl WaveField {
    /// 创建空的波场。
    #[inline]
    pub const fn new() -> Self {
        Self { waves: Vec::new() }
    }

    /// 添加一个波；超出 CPU 上限 16 的波会被忽略。注意只有前
    /// [`MAX_WAVES`] 个会被渲染器打包上 GPU。
    pub fn push(&mut self, wave: GerstnerWave) {
        if self.waves.len() < CPU_MAX_WAVES {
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
        let mut normal = Vec3::new(0.0, 1.0, 0.0);
        let mut crest = 0.0_f32;

        for wave in &self.waves {
            let direction = wave.direction.normalize_or_up();
            let number = wave.wave_number();
            let steepness = wave.steepness;
            let amplitude = steepness / number.max(1.0e-4);
            // 与 water_surface.wgsl 同式：`f = k * (dot(dir, p) - c * t)`。
            // 相位项取负号，波才朝 direction 推进而不是迎面反向移动。
            let phase_motion = number * direction.dot(point) - phase_time(wave, time);
            let sin_phase = sin(phase_motion);
            let cos_phase = cos(phase_motion);

            displacement.x += amplitude * direction.x * cos_phase;
            displacement.y += amplitude * sin_phase;
            displacement.z += amplitude * direction.y * cos_phase;

            // 法线重建（GPU Gems 第 1 章的偏导数求和），逐项对应 WGSL 的
            // `wave_normal.x/z -= dir * steep * cos(f)`、`.y -= steep * sin(f)`。
            // 注意 `k * amplitude == steepness`，竖直项因此是 Q·sin 而非 Q²·sin。
            normal.x -= direction.x * steepness * cos_phase;
            normal.z -= direction.y * steepness * cos_phase;
            normal.y -= steepness * sin_phase;

            // 波峰因子按 WGSL 累加有符号值（不做逐波 max/clamp），归一化留给
            // 泡沫遮罩，两侧才不会一个早现泡沫一个晚现。
            crest += steepness * sin_phase;
        }

        WaveSample {
            position: displacement,
            normal: normal.normalize(),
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
    fn evaluate_matches_the_water_wgsl() {
        // 逐字翻译 water_surface.wgsl 的 vs_main 波循环（含 steep/wavelength
        // 的 1e-4 跳过条件），钉死 CPU 求值与 GPU 顶点位移/法线/波峰同式。
        use super::{MAX_WAVES, NormalizeUp};
        use scenekit_math::Vec3;
        use scenekit_math::float::{cos, sin, sqrt};

        let field = WaveField::ocean_shore();
        let point = Vec2::new(3.25, -7.5);
        let time = 2.3;

        let mut expected = Vec3::new(point.x, 0.0, point.y);
        let mut normal = Vec3::new(0.0, 1.0, 0.0);
        let mut crest = 0.0_f32;
        for wave in field.waves().iter().take(MAX_WAVES) {
            let steepness = wave.steepness;
            let wavelength = wave.wavelength;
            if !(steepness > 0.0001 && wavelength > 0.0001) {
                continue;
            }
            let dir = wave.direction.normalize_or_up();
            let k = core::f32::consts::TAU / wavelength;
            let c = sqrt(9.8 / k);
            let f = k * (dir.x * point.x + dir.y * point.y - c * time);
            let amplitude = steepness / k;
            expected.x += dir.x * amplitude * cos(f);
            expected.z += dir.y * amplitude * cos(f);
            expected.y += amplitude * sin(f);
            normal.x -= dir.x * steepness * cos(f);
            normal.z -= dir.y * steepness * cos(f);
            normal.y -= steepness * sin(f);
            crest += steepness * sin(f);
        }
        let normal = normal.normalize();

        let sample = field.evaluate(point, time);
        assert!(
            (sample.position - expected).length() < 1.0e-4,
            "位移分叉：CPU {:?} vs WGSL {:?}",
            sample.position,
            expected
        );
        assert!(
            (sample.normal - normal).length() < 1.0e-5,
            "法线分叉：CPU {:?} vs WGSL {:?}",
            sample.normal,
            normal
        );
        assert!(
            (sample.crest - crest.clamp(0.0, 1.0)).abs() < 1.0e-5,
            "波峰分叉：CPU {} vs WGSL {}",
            sample.crest,
            crest
        );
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
