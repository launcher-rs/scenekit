//! 粒子属性的关键帧值曲线。
//!
//! 两种曲线覆盖了常见的粒子编辑需求：[`ScalarCurve`] 用于尺寸和旋转速度
//! 乘数，[`ColorCurve`] 用于 rgba 渐变。两者都在 `[0, 1]` 范围内对 `t` 求值，
//! 关键帧之间线性插值，超出首尾关键帧时钳位，并保持关键帧严格升序，
//! 以便求值分支可预测。

use alloc::vec::Vec;

#[cfg(feature = "std")]
use scenekit_core::Color;

/// [`ScalarCurve`] 中的一个关键帧。
pub type ScalarKey = (f32, f32);

/// [`ColorCurve`] 中的一个关键帧（线性 rgba）。
pub type ColorKey = (f32, [f32; 4]);

/// 单个标量通道的已排序关键帧列表。
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ScalarCurve {
    keys: Vec<ScalarKey>,
}

impl ScalarCurve {
    /// 由关键帧创建曲线；它们无需预先排序。
    #[inline]
    pub fn new(mut keys: Vec<ScalarKey>) -> Self {
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { keys }
    }

    /// 创建处处求值为 `value` 的曲线。
    #[inline]
    pub fn constant(value: f32) -> Self {
        Self {
            keys: alloc::vec![(0.0, value), (1.0, value)],
        }
    }

    /// 返回已排序的关键帧。
    #[inline]
    pub fn keys(&self) -> &[ScalarKey] {
        &self.keys
    }

    /// 返回曲线是否没有关键帧。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// 在 `t` 处求值；`t` 会钳位到关键帧跨度，因此跨度之外的值
    /// 重复首/尾关键帧。空曲线返回 `1.0`。
    pub fn eval(&self, t: f32) -> f32 {
        let keys = self.keys.as_slice();
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            return 1.0;
        };
        // NaN 时间键经 total_cmp 排到末尾，min > max 会让 clamp 断言 panic；
        // 此时不做钳位，求值循环自然回退到末键值。
        let t = if first.0 <= last.0 {
            t.clamp(first.0, last.0)
        } else {
            t
        };
        for window in keys.windows(2) {
            let (t0, v0) = (window[0].0, window[0].1);
            let (t1, v1) = (window[1].0, window[1].1);
            if t >= t0 && t <= t1 {
                let span = t1 - t0;
                if span <= f32::EPSILON {
                    return v1;
                }
                return v0 + (v1 - v0) * ((t - t0) / span);
            }
        }
        last.1
    }
}

/// 单个 rgba 通道的已排序关键帧列表（逐分量线性混合）。
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorCurve {
    keys: Vec<ColorKey>,
}

impl ColorCurve {
    /// 由未排序的关键帧创建曲线。
    #[inline]
    pub fn new(mut keys: Vec<ColorKey>) -> Self {
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self { keys }
    }

    /// 创建沿 `[0, 1]` 从 `from` 渐变到 `to` 的曲线。
    #[inline]
    pub fn from_to(from: [f32; 4], to: [f32; 4]) -> Self {
        Self {
            keys: alloc::vec![(0.0, from), (1.0, to)],
        }
    }

    /// 返回已排序的关键帧。
    #[inline]
    pub fn keys(&self) -> &[ColorKey] {
        &self.keys
    }

    /// 返回曲线是否没有关键帧。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// 在 `t` 处求值；钳位到关键帧跨度，逐分量线性。
    /// 空曲线返回白色。
    pub fn eval(&self, t: f32) -> [f32; 4] {
        let keys = self.keys.as_slice();
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            return [1.0, 1.0, 1.0, 1.0];
        };
        // 与 [`ScalarCurve::eval`] 相同：NaN 末键不能触发 clamp 的 min>max 断言。
        let t = if first.0 <= last.0 {
            t.clamp(first.0, last.0)
        } else {
            t
        };
        for window in keys.windows(2) {
            let (t0, v0) = (window[0].0, window[0].1);
            let (t1, v1) = (window[1].0, window[1].1);
            if t >= t0 && t <= t1 {
                let span = t1 - t0;
                if span <= f32::EPSILON {
                    return v1;
                }
                let k = (t - t0) / span;
                let mut out = [0.0_f32; 4];
                for channel in 0..4 {
                    out[channel] = v0[channel] + (v1[channel] - v0[channel]) * k;
                }
                return out;
            }
        }
        last.1
    }
}

#[cfg(feature = "std")]
impl ColorCurve {
    /// 由给定颜色创建曲线，按线性 rgba 求值。
    #[inline]
    pub fn from_colors(keys: Vec<(f32, Color)>) -> Self {
        Self::new(
            keys.into_iter()
                .map(|(t, color)| (t, color.to_array()))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_curve_sorts_keys_and_evaluates_linearly() {
        let curve = ScalarCurve::new(alloc::vec![(0.0, 0.5), (0.8, 1.0), (-1.0, 0.0)]);
        let keys = curve.keys();
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[0].0, -1.0);
        assert_eq!(keys[1].0, 0.0);
        assert_eq!(keys[2].0, 0.8);
        assert_eq!(curve.eval(-1.5), 0.0);
        assert_eq!(curve.eval(1.5), 1.0);
        assert!((curve.eval(0.4) - 0.75).abs() < 1e-6, "halfway 0..0.8");
    }

    #[test]
    fn curves_are_total_order_stable() {
        // NaN keys would poison a plain sort; total_cmp pins them
        // deterministically so evaluation never misbehaves.
        let curve = ScalarCurve::new(alloc::vec![(1.0, 1.0), (f32::NAN, 0.5), (0.5, 0.2)]);
        assert_eq!(curve.keys().len(), 3);
        assert!(curve.keys()[0].0 <= curve.keys()[1].0);
    }

    #[test]
    fn empty_curves_return_neutral_values() {
        assert_eq!(ScalarCurve::default().eval(0.5), 1.0);
        assert_eq!(ColorCurve::default().eval(0.5), [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn color_curve_blends_componentwise() {
        let curve = ColorCurve::from_to([1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.0]);
        let mid = curve.eval(0.5);
        assert!((mid[0] - 0.5) < 1e-6 && (mid[1] - 0.5) < 1e-6);
        assert!((mid[3] - 0.5) < 1e-6);
        assert_eq!(curve.eval(-1.0), [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn nan_time_keys_do_not_poison_evaluation() {
        // total_cmp 把 NaN 排到末尾，此时 clamp(first, NaN) 的 min > max
        // 断言会 panic；求值必须保持有限。
        let scalar = ScalarCurve::new(alloc::vec![(1.0, 1.0), (f32::NAN, 0.5), (0.5, 0.2)]);
        let value = scalar.eval(0.75);
        assert!(value.is_finite(), "scalar eval produced {value}");
        let color = ColorCurve::new(alloc::vec![
            (1.0, [1.0; 4]),
            (f32::NAN, [0.5; 4]),
            (0.5, [0.2; 4]),
        ]);
        let rgba = color.eval(0.75);
        assert!(
            rgba.iter().all(|channel| channel.is_finite()),
            "color eval produced {rgba:?}"
        );
    }
}
