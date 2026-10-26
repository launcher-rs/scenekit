//! scenekit 各 crate 共享的可移植 `f32` 内部函数。
//!
//! 每个函数为目标挑选最佳实现：`libm` feature 开启时使用 `libm` crate，
//! 有托管环境构建时使用硬件/`std` 内部函数，否则回退到一个小的多项式或
//! 牛顿迭代。这些 shim 的存在是为了让 `scenekit-particles` 之类的 crate
//! 保持能在 `no_std` 下编译的纯 CPU 模拟路径。

#[cfg(all(not(feature = "libm"), not(feature = "std")))]
use crate::EPSILON;

#[cfg(all(not(feature = "libm"), not(feature = "std")))]
const PI: f32 = core::f32::consts::PI;
#[cfg(all(not(feature = "libm"), not(feature = "std")))]
const FRAC_PI_2: f32 = core::f32::consts::FRAC_PI_2;

/// 正的平方根；在回退（`no_std`、无 `libm`）目标上，非正输入钳位为
/// `0.0`，而 `libm`/`std` 目标对负输入保留平台的 `NaN` 行为。
#[must_use]
#[inline]
pub fn sqrt(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::sqrtf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.sqrt()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        if value <= 0.0 {
            return 0.0;
        }
        let mut x = if value >= 1.0 { value } else { 1.0 };
        let mut i = 0;
        while i < 8 {
            x = 0.5 * (x + value / x);
            i += 1;
        }
        x
    }
}

/// 指数函数 `e^value`。
///
/// 回退目标会诚实地饱和：`value > 88` 返回 `INFINITY`，
/// `value < -87` 下溢为 `0.0`（次正规区）。
#[must_use]
#[inline]
pub fn exp(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::expf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.exp()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        exp_fallback(value)
    }
}

#[cfg(all(not(feature = "libm"), not(feature = "std")))]
fn exp_fallback(value: f32) -> f32 {
    if value > 88.0 {
        return f32::INFINITY;
    }
    if value < -87.0 {
        return 0.0;
    }
    // exp(value) = 2^k * e^r with |r| <= ln(2)/2.
    let scaled = value * core::f32::consts::LOG2_E;
    // Round-half-up (f32::round is std-only): keeps |r| <= ln(2)/2.
    let quotient = if scaled >= 0.0 {
        (scaled + 0.5) as i32
    } else {
        (scaled - 0.5) as i32
    };
    let r = (scaled - quotient as f32) * core::f32::consts::LN_2;
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut order = 1;
    while order < 12 {
        term *= r / order as f32;
        sum += term;
        order += 1;
    }
    // Scale by 2^quotient through the exponent field.
    let exponent = ((quotient + 127) as u32) << 23;
    sum * f32::from_bits(exponent)
}

/// `value` 的正弦（弧度）。
#[must_use]
#[inline]
pub fn sin(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::sinf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.sin()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        let x = reduce_half_pi(value);
        let x2 = x * x;
        x * (1.0 - x2 / 6.0 + (x2 * x2) / 120.0 - (x2 * x2 * x2) / 5040.0
            + (x2 * x2 * x2 * x2) / 362_880.0)
    }
}

/// `value` 的余弦（弧度）。
#[must_use]
#[inline]
pub fn cos(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::cosf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.cos()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        let mut x = reduce_pi(value);
        let mut sign = 1.0;
        if x > FRAC_PI_2 {
            x = PI - x;
            sign = -1.0;
        } else if x < -FRAC_PI_2 {
            x = -PI - x;
            sign = -1.0;
        }
        let x2 = x * x;
        sign * (1.0 - x2 / 2.0 + (x2 * x2) / 24.0 - (x2 * x2 * x2) / 720.0
            + (x2 * x2 * x2 * x2) / 40_320.0)
    }
}

/// `value` 的正切（弧度）；在垂直渐近线处返回带符号的无穷大。
#[must_use]
#[inline]
pub fn tan(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::tanf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.tan()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        let c = cos(value);
        if c.abs() <= EPSILON {
            if value >= 0.0 {
                f32::INFINITY
            } else {
                -f32::INFINITY
            }
        } else {
            sin(value) / c
        }
    }
}

/// 立方根；保留 `value` 的符号（奇次根）。
#[must_use]
#[inline]
pub fn cbrt(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::cbrtf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.cbrt()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        if value == 0.0 {
            return 0.0;
        }
        let sign = value.signum();
        let abs = value.abs();
        // Seed with a power-of-two cube root of the input's exponent floor:
        // for `abs` in `[2^k, 2^(k+1))` the root lies in
        // `[2^(k/3), 2^((k+1)/3))`, so one `div_euclid` step bounds the
        // relative gap by ~2.67 and the six Newton steps converge to f32
        // precision. Plain Newton from `abs` needs a third of the exponent
        // in iterations first.
        let biased_decay = ((abs.to_bits() >> 23) & 0xff) as i32 - 127;
        let seed_bits = ((biased_decay.div_euclid(3) + 127) << 23) as u32;
        let mut x = f32::from_bits(seed_bits);
        let mut i = 0;
        while i < 6 {
            x = (2.0 * x + abs / (x * x)) / 3.0;
            i += 1;
        }
        sign * x
    }
}

/// 反余弦（弧度）；`value` 在回退目标上钳位到 `[-1, 1]`（否则对 `NaN`
/// 输入触发无效运算）。
#[must_use]
#[inline]
pub fn acos(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::acosf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.acos()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        FRAC_PI_2 - asin(value)
    }
}

/// 反正弦（弧度）；`value` 在所有目标上都钳位到 `[-1, 1]`。
#[must_use]
#[inline]
pub fn asin(value: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::asinf(value)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        value.asin()
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        let x = value.clamp(-1.0, 1.0);
        atan2(x, sqrt((1.0 - x * x).max(0.0)))
    }
}

/// `y / x` 的四象限反正切（弧度）。
#[must_use]
#[inline]
pub fn atan2(y: f32, x: f32) -> f32 {
    #[cfg(feature = "libm")]
    {
        libm::atan2f(y, x)
    }
    #[cfg(all(not(feature = "libm"), feature = "std"))]
    {
        y.atan2(x)
    }
    #[cfg(all(not(feature = "libm"), not(feature = "std")))]
    {
        if x > 0.0 {
            atan_approx(y / x)
        } else if x < 0.0 && y >= 0.0 {
            atan_approx(y / x) + PI
        } else if x < 0.0 && y < 0.0 {
            atan_approx(y / x) - PI
        } else if y > 0.0 {
            FRAC_PI_2
        } else if y < 0.0 {
            -FRAC_PI_2
        } else {
            0.0
        }
    }
}

#[cfg(all(not(feature = "libm"), not(feature = "std")))]
#[inline]
fn reduce_pi(mut value: f32) -> f32 {
    let two_pi = 2.0 * PI;
    while value > PI {
        value -= two_pi;
    }
    while value < -PI {
        value += two_pi;
    }
    value
}

#[cfg(all(not(feature = "libm"), not(feature = "std")))]
#[inline]
fn reduce_half_pi(value: f32) -> f32 {
    let value = reduce_pi(value);
    if value > FRAC_PI_2 {
        PI - value
    } else if value < -FRAC_PI_2 {
        -PI - value
    } else {
        value
    }
}

#[cfg(all(not(feature = "libm"), not(feature = "std")))]
#[inline]
fn atan_approx(value: f32) -> f32 {
    let sign = value.signum();
    let abs = value.abs();
    if abs > 1.0 {
        sign * FRAC_PI_2 - sign * atan_approx(1.0 / abs)
    } else if abs > 0.414_213_57 {
        sign * (core::f32::consts::FRAC_PI_4 + atan_approx((abs - 1.0) / (abs + 1.0)))
    } else {
        let x2 = value * value;
        value
            * (1.0 - x2 / 3.0 + (x2 * x2) / 5.0 - (x2 * x2 * x2) / 7.0 + (x2 * x2 * x2 * x2) / 9.0
                - (x2 * x2 * x2 * x2 * x2) / 11.0)
    }
}

/// 不大于 `value` 的最大整数，以 `f32` 返回。
///
/// 纯算术 —— 在每个目标上都一致。`NaN` 和无穷原样透传，而达到或超过
/// `2^24` 的量在 `f32` 中本就是整数值，因此也原样透传。
#[must_use]
#[inline]
pub fn floor(value: f32) -> f32 {
    if !value.is_finite() || value.abs() >= 16_777_216.0 {
        return value;
    }
    let truncated = value as i64 as f32;
    if truncated > value {
        (value as i64 - 1) as f32
    } else {
        truncated
    }
}

/// 不小于 `value` 的最小整数，以 `f32` 返回。
///
/// 纯算术 —— 在每个目标上都一致。`NaN` 和无穷原样透传，而达到或超过
/// `2^24` 的量在 `f32` 中本就是整数值，因此也原样透传。
#[must_use]
#[inline]
pub fn ceil(value: f32) -> f32 {
    if !value.is_finite() || value.abs() >= 16_777_216.0 {
        return value;
    }
    let truncated = value as i64 as f32;
    if truncated < value {
        (value as i64 + 1) as f32
    } else {
        truncated
    }
}

/// 最接近 `value` 的整数，半值远离零（与 `std` 一致），以 `f32` 返回。
/// `NaN` 和无穷原样透传。
#[must_use]
#[inline]
pub fn round(value: f32) -> f32 {
    if !value.is_finite() || value.abs() >= 16_777_216.0 {
        return value;
    }
    if value >= 0.0 {
        floor(value + 0.5)
    } else {
        ceil(value - 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::{acos, asin, atan2, cbrt, ceil, cos, floor, round, sin, sqrt, tan};
    use crate::assert_close;

    #[test]
    fn intrinsics_match_reference_values() {
        assert_close(sqrt(4.0), 2.0);
        assert_close(sqrt(0.25), 0.5);
        #[cfg(all(not(feature = "libm"), not(feature = "std")))]
        assert_eq!(sqrt(-1.0), 0.0, "negative inputs clamp to zero");
        #[cfg(any(feature = "libm", feature = "std"))]
        assert!(sqrt(-1.0).is_nan(), "platform NaN behavior preserved");
        assert_close(sin(core::f32::consts::FRAC_PI_2), 1.0);
        assert_close(cos(0.0), 1.0);
        assert_close(cos(core::f32::consts::PI), -1.0);
        assert_close(tan(0.0), 0.0);
        assert_close(acos(1.0), 0.0);
        assert_close(asin(0.0), 0.0);
        assert_close(atan2(0.0, 1.0), 0.0);
        assert_close(atan2(1.0, 1.0), core::f32::consts::FRAC_PI_4);
    }

    #[test]
    fn cbrt_preserves_sign_and_accuracy() {
        assert_eq!(cbrt(0.0), 0.0);
        assert_close(cbrt(8.0), 2.0);
        assert_close(cbrt(0.001), 0.1);
        assert_close(cbrt(1.0e6), 100.0);
        assert!(
            (cbrt(-27.0) + 3.0).abs() <= 1.0e-4,
            "odd root keeps the sign"
        );
    }

    #[test]
    fn integer_rounding_matches_std_semantics() {
        assert_eq!(floor(2.9), 2.0);
        assert_eq!(floor(-2.1), -3.0);
        assert_eq!(floor(4.0), 4.0);
        assert_eq!(ceil(2.1), 3.0);
        assert_eq!(ceil(-2.9), -2.0);
        assert_eq!(ceil(-5.0), -5.0);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -3.0);
        assert_eq!(round(2.4), 2.0);
        assert_eq!(floor(1.0e9), 1.0e9, "integral magnitudes pass through");
        assert!(floor(f32::NAN).is_nan());
        assert_eq!(ceil(f32::INFINITY), f32::INFINITY);
    }
}
