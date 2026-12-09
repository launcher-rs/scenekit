//! 环境采样工具（scenekit v1.8.0 "Terrain, Sky, And Water"）。
//!
//! [`EquirectSampler`] 在 CPU 上以与
//! `scenekit_sky::bake::bake_equirectangular` 相同的行/列约定读取等距柱状
//! （经纬度）全景像素：第 0 行是顶点极点，经度从 `+x` 朝 `+z` 增长。
//! [`height_to_normal_map`] 从高度函数导出切线空间法线场，与
//! `scenekit_terrain::Heightmap::normal_at` 生成的 CPU 法线一致。

use alloc::vec::Vec;

use scenekit_core::ValidationError;
use scenekit_math::Vec3;
use scenekit_math::float::{acos, atan2, sqrt};

use crate::{Texture2D, TextureFormat};

/// 无 GPU 的双线性行主序等距柱状像素读取器。
///
/// 像素为行主序的 `RGBA` 浮点，第 0 行位于顶点极点（`v = 0`），与
/// `scenekit_sky::bake_equirectangular` 和
/// `scenekit_light::LightProbe::from_equirectangular_samples` 一致。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EquirectSampler {
    width: u32,
    height: u32,
    pixels: Vec<[f32; 4]>,
    intensity: f32,
}

impl EquirectSampler {
    /// 包装全景像素；至少需要 `2x2` 纹素。
    ///
    /// # 错误
    /// 当样本数量与 `width * height` 不匹配，或网格退化时，返回
    /// `ValidationError`。
    pub fn new(
        width: u32,
        height: u32,
        pixels: Vec<[f32; 4]>,
        intensity: f32,
    ) -> Result<Self, ValidationError> {
        if width < 2 || height < 2 {
            // Degenerate panorama sizes are out of the accepted range.
            return Err(ValidationError::OutOfRange);
        }
        let expected = (width as usize) * (height as usize);
        if pixels.len() != expected {
            return Err(ValidationError::OutOfRange);
        }
        Ok(Self {
            width,
            height,
            pixels,
            intensity: intensity.max(0.0),
        })
    }

    /// 全景宽度（纹素）。
    #[inline]
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// 全景高度（纹素）。
    #[inline]
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// 烘焙强度乘数。
    #[inline]
    #[must_use]
    pub const fn intensity(&self) -> f32 {
        self.intensity
    }

    /// 被包装的全景像素。
    #[inline]
    #[must_use]
    pub fn pixels(&self) -> &[[f32; 4]] {
        &self.pixels
    }

    /// 网格尺寸与像素数量是否自洽。
    ///
    /// 字段可经 serde 还原，因此不能假定 [`EquirectSampler::new`] 的校验一定
    /// 执行过。
    fn is_consistent(&self) -> bool {
        self.width > 0
            && self.height > 0
            && (self.width as usize).checked_mul(self.height as usize) == Some(self.pixels.len())
    }

    /// 在 panorama 坐标处做双线性 RGBA 采样，`u` 沿接缝回绕，`v` 钳位到两极。
    ///
    /// 非自洽网格（零尺寸或像素数不匹配）返回全透明黑。
    #[inline]
    #[must_use]
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        if !self.is_consistent() {
            return [0.0; 4];
        }
        // Texel-center mapping keeps the poles at texel centers like a GPU
        // sampler would.
        // sx lands in [0, width) so `as u32` truncation equals floor; sy is
        // clamped below the bottom-pole texel edge. `f32::rem_euclid` is
        // std-gated, so the euclidean remainder is expressed directly: the
        // `%` remainder carries the dividend's sign, and adding a positive
        // modulus shifts negative remainders back into range.
        let scaled = u * self.width as f32 - 0.5;
        let wrapped = scaled % self.width as f32;
        let sx = if wrapped < 0.0 {
            wrapped + self.width as f32
        } else {
            wrapped
        };
        let sy = (v * self.height as f32 - 0.5).clamp(0.0, self.height as f32 - 1.0e-3);
        let x0 = sx as u32;
        let y0 = sy as u32;
        let x1 = (x0 + 1) % self.width;
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = sx - x0 as f32;
        let ty = sy - y0 as f32;
        let a = self.pixels[y0 as usize * self.width as usize + x0 as usize];
        let b = self.pixels[y0 as usize * self.width as usize + x1 as usize];
        let c = self.pixels[y1 as usize * self.width as usize + x0 as usize];
        let d = self.pixels[y1 as usize * self.width as usize + x1 as usize];
        let mut out = [0.0; 4];
        for (channel, value) in out.iter_mut().enumerate() {
            let top = a[channel] + (b[channel] - a[channel]) * tx;
            let bottom = c[channel] + (d[channel] - c[channel]) * tx;
            *value = top + (bottom - top) * ty;
        }
        out
    }

    /// 沿归一化方向采样全景，使用烘焙器相同的经纬度约定（`v = 0` 顶点，
    /// `atan2(z, x)`）。
    #[must_use]
    pub fn sample_direction(&self, direction: Vec3) -> [f32; 4] {
        let length_squared = direction.length_squared();
        if length_squared < 1.0e-12 {
            return [0.0; 4];
        }
        let scale = 1.0 / sqrt(length_squared);
        let x = direction.x * scale;
        let y = direction.y * scale;
        let z = direction.z * scale;
        // 与烘焙器同序：行 0 是天顶，因此 v 就是自天顶量起的极角除以 π。
        let latitude = acos(y.clamp(-1.0, 1.0));
        let v = latitude / core::f32::consts::PI;
        let longitude = atan2(z, x);
        let u = if longitude < 0.0 {
            (longitude + core::f32::consts::TAU) / core::f32::consts::TAU
        } else {
            longitude / core::f32::consts::TAU
        };
        self.sample(u, v)
    }

    /// 将全景展平为适合 GPU 上传的 `Rgba8Unorm` [`Texture2D`]；通道值钳入
    /// `0..=1`。
    #[must_use]
    pub fn to_texture_2d(&self) -> Texture2D {
        if !self.is_consistent() {
            return Texture2D::new(1, 1, TextureFormat::Rgba8Unorm, Vec::from([0u8, 0, 0, 0]))
                .expect("1x1 rgba8 texture is valid");
        }
        let mut data = Vec::with_capacity(self.pixels.len() * 4);
        for pixel in &self.pixels {
            for channel in pixel {
                data.push((clamp01(*channel) * 255.0 + 0.5) as u8);
            }
        }
        Texture2D::new(self.width, self.height, TextureFormat::Rgba8Unorm, data)
            .expect("generated byte count matches the grid")
    }
}

/// 用中心差分从高度场导出单位切线空间法线。
///
/// `sample(x, y)` 在整数格点坐标处读取高度；越界探测是调用者的责任，相邻
/// 读取保持在网格内。`spacing` 是纹素之间的世界距离，`strength` 在重新归一化
/// 表面法线之前缩放水平斜率（scenekit 约定：`n = normalize(-dh/dx, 1, -dh/dz)`）。
#[must_use]
pub fn height_to_normal_map(
    width: u32,
    height: u32,
    spacing: f32,
    strength: f32,
    sample: impl Fn(u32, u32) -> f32,
) -> Vec<Vec3> {
    let width = width.max(1);
    let height = height.max(1);
    let spacing = if spacing > 1.0e-6 { spacing } else { 1.0e-6 };
    let strength = if strength >= 0.0 { strength } else { 0.0 };
    let mut normals = Vec::with_capacity((width * height) as usize);
    for row in 0..height {
        for column in 0..width {
            let left_x = column.saturating_sub(1);
            let right_x = (column + 1).min(width - 1);
            let up_y = row.saturating_sub(1);
            let down_y = (row + 1).min(height - 1);
            // 单像素宽的轴没有中心差分跨度，分母为 0 会得到 NaN 法线；
            // 该轴按零斜率处理，退化网格因此输出平法线。
            let span_x = (right_x - left_x) as f32 * spacing;
            let span_z = (down_y - up_y) as f32 * spacing;
            let slope_x = if span_x > 0.0 {
                (sample(right_x, row) - sample(left_x, row)) / span_x
            } else {
                0.0
            };
            let slope_z = if span_z > 0.0 {
                (sample(column, down_y) - sample(column, up_y)) / span_z
            } else {
                0.0
            };
            normals.push(Vec3::new(-slope_x * strength, 1.0, -slope_z * strength).normalize());
        }
    }
    normals
}

#[inline]
const fn clamp01(value: f32) -> f32 {
    if value < 0.0 {
        0.0
    } else if value > 1.0 {
        1.0
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::{EquirectSampler, height_to_normal_map};
    use scenekit_math::Vec3;

    #[test]
    fn sampler_round_trips_directions_to_pixels() {
        // 8x4 网格，每行一个不同的常数，用来钉死 v 的极轴映射：烘焙器与
        // LightProbe 都是行 0 = 天顶。列方向恒定，因此 u 不参与判断。
        let mut pixels = vec![[0.0; 4]; 32];
        for (index, pixel) in pixels.iter_mut().enumerate() {
            pixel[0] = (index / 8) as f32;
        }
        let sampler = EquirectSampler::new(8, 4, pixels, 1.0).expect("valid grid");

        assert!(
            (sampler.sample_direction(Vec3::new(0.0, 1.0, 0.0))[0] - 0.0).abs() < 1.0e-5,
            "天顶必须读第 0 行"
        );
        assert!(
            (sampler.sample_direction(Vec3::new(0.0, -1.0, 0.0))[0] - 3.0).abs() < 1.0e-5,
            "天底必须读最后一行"
        );
        // 地平线（latitude = π/2 → v = 0.5）落在中间两行正中。
        assert!(
            (sampler.sample_direction(Vec3::new(0.0, 0.0, 1.0))[0] - 1.5).abs() < 1.0e-3,
            "地平线应在第 1、2 行之间"
        );
        assert!(
            (sampler.sample_direction(Vec3::new(1.0, 0.0, 0.0))[0] - 1.5).abs() < 1.0e-3,
            "绕接缝一侧同样落在地平线"
        );
        // 45 度仰角：latitude = π/4 → v = 0.25 → sy = 0.5。
        let up45 = Vec3::new(0.0, 1.0, 1.0).normalize();
        assert!(
            (sampler.sample_direction(up45)[0] - 0.5).abs() < 1.0e-3,
            "上半球应按极角线性下行"
        );
        // 退化路径保持诚实：零方向是全透明黑。
        assert_eq!(sampler.sample_direction(Vec3::ZERO), [0.0; 4]);
        assert_eq!(sampler.intensity(), 1.0);
    }

    #[test]
    fn sampler_rejects_bad_grids() {
        let err = EquirectSampler::new(1, 2, vec![[0.0; 4]; 2], 1.0);
        assert!(err.is_err(), "1x2 grids are degenerate");
        let mismatch = EquirectSampler::new(2, 2, vec![[0.0; 4]; 3], 1.0);
        assert!(mismatch.is_err(), "pixel counts must match");
    }

    #[test]
    fn height_normals_tilt_away_from_slopes() {
        // A plane ramping up along +x tilts normals toward -x.
        let normals = height_to_normal_map(4, 4, 1.0, 1.0, |x, _y| x as f32 * 0.5);
        let top_right = normals[3];
        assert!(top_right.y > 0.8, "surface normal keeps the y component");
        assert!(top_right.x < 0.0, "ramp along +x pushes the normal to -x");
        let flat = height_to_normal_map(3, 3, 1.0, 4.0, |_, _| 0.0);
        assert_eq!(flat[4], Vec3::new(0.0, 1.0, 0.0));
        // Unit output everywhere.
        for normal in normals.iter().take(16) {
            assert!((normal.length() - 1.0).abs() < 1.0e-4);
        }
    }

    #[test]
    fn single_pixel_axes_keep_normals_finite() {
        // 1 像素宽的轴没有中心差分跨度；旧式子会算出 0/0，把整条法线污染成 NaN。
        for (width, height) in [(1, 3), (3, 1), (1, 1)] {
            let normals = height_to_normal_map(width, height, 1.0, 1.0, |_, _| 0.0);
            for normal in &normals {
                assert!(
                    normal.x.is_finite() && normal.y.is_finite() && normal.z.is_finite(),
                    "{width}x{height} 退化网格产出了非有限法线：{normal:?}"
                );
                assert_eq!(*normal, Vec3::Y, "{width}x{height} 平坦网格应是平法线");
            }
        }
    }

    #[test]
    fn deserialized_degenerate_panorama_is_honest() {
        // serde 可绕过 new() 的 2x2 校验；采样与上传都必须退化为全透明，
        // 而不是拿 0 宽做取模或越界索引。
        let empty = EquirectSampler {
            width: 0,
            height: 0,
            pixels: alloc::vec::Vec::new(),
            intensity: 1.0,
        };
        assert_eq!(empty.sample(0.5, 0.5), [0.0; 4]);
        assert_eq!(empty.sample_direction(Vec3::Y), [0.0; 4]);
        let texture = empty.to_texture_2d();
        assert_eq!((texture.width, texture.height), (1, 1));

        let mismatched = EquirectSampler {
            width: 4,
            height: 4,
            pixels: alloc::vec![[1.0; 4]],
            intensity: 1.0,
        };
        assert_eq!(mismatched.sample(0.1, 0.1), [0.0; 4]);
        let texture = mismatched.to_texture_2d();
        assert_eq!((texture.width, texture.height), (1, 1));
    }
}
