#![cfg_attr(not(feature = "std"), no_std)]

//! scenekit 的自定义标量 `f32` 数学原语。
//!
//! 该 crate 刻意保持最少依赖，可在无 `std` 的环境下使用。
//! 在面向需要可移植三角函数的 `no_std` 平台时，启用 `libm` feature。

pub mod bounds;
pub mod cylindrical;
pub mod euler;
pub mod mat;
pub mod plane;
pub mod quat;
pub mod ray;
pub mod spherical;
pub mod transform;
pub mod vec;

pub use bounds::{Aabb, Sphere};
pub use cylindrical::Cylindrical;
pub use euler::{Euler, RotationOrder};
pub use mat::{Mat3, Mat4};
pub use plane::Plane;
pub use quat::Quat;
pub use ray::Ray3;
pub use spherical::Spherical;
pub use transform::Transform;
pub use vec::{Vec2, Vec3, Vec4};

pub(crate) const EPSILON: f32 = 1.0e-6;

#[inline]
pub(crate) fn clamp(value: f32, min: f32, max: f32) -> f32 {
    value.max(min).min(max)
}

/// 可移植的 `f32` 内部函数（`sqrt`、三角、反三角、立方根），带有
/// `libm`/`std`/回退 的选择。对于必须保持 `no_std` 友好的 scenekit crate，
/// 这是首选的公开路径。
pub mod float;

// Legacy crate-internal paths (e.g. `use crate::{cos, sin}`) keep resolving.
pub(crate) use self::float::{acos, asin, atan2, cos, sin, sqrt, tan};

#[cfg(test)]
pub(crate) fn assert_close(a: f32, b: f32) {
    assert!((a - b).abs() <= 1.0e-4, "{a} != {b}");
}
