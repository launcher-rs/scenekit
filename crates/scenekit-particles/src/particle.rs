//! 每粒子的模拟状态。
//!
//! [`Particle`] 是纯数据：CPU 模拟器持有一块紧凑的粒子池，对其进行积分，
//! 并折叠进渲染批次。没有 GPU 类型，没有 trait —— 只有值。

use scenekit_math::Vec3;

/// 一个存活粒子的模拟状态。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Particle {
    /// 世界空间位置。
    pub position: Vec3,
    /// 世界空间速度。
    pub velocity: Vec3,
    /// 当前色调颜色，线性 rgba。
    ///
    /// 由发射器颜色播种；修改器曲线可能覆写它。
    pub color: [f32; 4],
    /// 出生时的 rgba，寿命曲线的参照基值。
    ///
    /// 生成时快照（包含 `on_spawn` 的调整），生命周期修改器每步都从它
    /// 重新推导 [`Particle::color`]，因此曲线是乘数而非逐帧复合。
    pub base_color: [f32; 4],
    /// 公告板当前的世界空间半长。
    pub size: f32,
    /// 出生时的世界空间半长，[`Particle::base_color`] 的尺寸对应物。
    pub base_size: f32,
    /// 公告板绕视轴的旋转（弧度）。
    pub rotation: f32,
    /// 自生成以来的秒数。
    pub age: f32,
    /// 总寿命（秒）；零或负值表示“永不消亡”。
    pub lifetime: f32,
}

impl Particle {
    /// 返回归一化的寿命进度，位于 `[0, 1]`。
    ///
    /// 没有寿命的粒子永远报告 `0.0`。
    #[inline]
    pub fn life_fraction(&self) -> f32 {
        if self.lifetime <= 0.0 {
            return 0.0;
        }
        let fraction = self.age / self.lifetime;
        if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// 返回粒子是否已老化超过其寿命。
    #[inline]
    pub fn is_dead(&self) -> bool {
        self.lifetime > 0.0 && self.age >= self.lifetime
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn life_fraction_clamps_and_zero_lifetime_never_progresses() {
        let mut particle = Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            color: [1.0; 4],
            base_color: [1.0; 4],
            size: 1.0,
            base_size: 1.0,
            rotation: 0.0,
            age: 0.75,
            lifetime: 1.0,
        };
        assert_eq!(particle.life_fraction(), 0.75);
        assert!(!particle.is_dead());
        particle.age = 2.0;
        assert_eq!(particle.life_fraction(), 1.0);
        assert!(particle.is_dead());

        particle.lifetime = 0.0;
        particle.age = 10.0;
        assert_eq!(particle.life_fraction(), 0.0);
        assert!(!particle.is_dead(), "eternal particle");
    }
}
