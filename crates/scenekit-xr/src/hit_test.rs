//! 真实世界命中测试：探测请求与确定结果。

use alloc::vec::Vec;

use scenekit_math::{Ray3, Vec3};

/// 单次探测帧保留的最大命中结果数。
pub const XR_HIT_MAX_RESULTS: usize = 4;

/// 探测射线击中的真实表面类型。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrHitSurface {
    /// 击中检测到的平面（地面、墙面、桌面等）。
    Plane,
    /// 击中运行时维护的持久锚点。
    Anchor,
    /// 击中基于深度的点云网格或重建表面。
    #[default]
    Mesh,
    /// 在探测射程耗尽前未击中任何物体。
    Missed,
}

impl XrHitSurface {
    /// 返回是否确实击中了可定位的表面。
    #[inline]
    #[must_use]
    pub const fn is_hit(self) -> bool {
        !matches!(self, Self::Missed)
    }
}

/// 针对真实世界的一次探测请求。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrHitTestProbe {
    /// 探测射线在跟踪空间中的起点。
    pub origin: Vec3,
    /// 探测射线的单位方向。
    pub direction: Vec3,
    /// 最大行进距离，米；`0` 表示使用运行时默认值。
    pub max_distance: f32,
    /// 检测平面是否作为候选。
    pub request_planes: bool,
    /// 持久锚点是否作为候选。
    pub request_anchors: bool,
    /// 检测网格是否作为候选。
    pub request_meshes: bool,
}

impl XrHitTestProbe {
    /// 由未归一化的方向创建探测；方向会在构造时归一化。
    #[must_use]
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: normalize_direction(direction),
            max_distance: 0.0,
            request_planes: true,
            request_anchors: true,
            request_meshes: true,
        }
    }

    /// 返回设置了新射程上限（米）的探测。
    #[inline]
    #[must_use]
    pub const fn with_max_distance(mut self, meters: f32) -> Self {
        self.max_distance = meters.max(0.0);
        self
    }

    /// 返回仅启用指定表面类型的探测。
    #[inline]
    #[must_use]
    pub const fn with_surfaces(mut self, planes: bool, anchors: bool, meshes: bool) -> Self {
        self.request_planes = planes;
        self.request_anchors = anchors;
        self.request_meshes = meshes;
        self
    }

    /// 返回探测所用的射线。
    #[inline]
    #[must_use]
    pub fn ray(&self) -> Ray3 {
        Ray3::new(self.origin, self.direction)
    }

    /// 依据候选结果解析命中，输出按距离排序并过滤后的列表。
    ///
    /// 候选顺序是确定的：距离更近的命中在前，并列时按表面优先级
    /// （锚点 > 平面 > 网格）决出。
    #[must_use]
    pub fn resolve(&self, candidates: &[XrHit]) -> Vec<XrHit> {
        let mut hits: Vec<XrHit> = candidates
            .iter()
            .copied()
            .filter(|hit| hit.distance >= 0.0 && self.allows(hit.surface))
            .collect();
        hits.sort_unstable_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(b.rank().total_cmp(&a.rank()))
        });
        hits.truncate(XR_HIT_MAX_RESULTS);
        hits
    }

    #[inline]
    #[must_use]
    const fn allows(&self, surface: XrHitSurface) -> bool {
        matches!(
            (
                surface,
                self.request_planes,
                self.request_anchors,
                self.request_meshes
            ),
            (XrHitSurface::Plane, true, _, _)
                | (XrHitSurface::Anchor, _, true, _)
                | (XrHitSurface::Mesh, _, _, true)
        )
    }
}

/// 解析出的单个真实世界命中。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrHit {
    /// 沿探测射线的距离，米。
    pub distance: f32,
    /// 命中处的表面法线，跟踪空间。
    pub normal: Vec3,
    /// 被击中的表面类型。
    pub surface: XrHitSurface,
}

impl XrHit {
    /// 由距离与法线创建命中。
    #[inline]
    #[must_use]
    pub const fn new(distance: f32, normal: Vec3, surface: XrHitSurface) -> Self {
        Self {
            distance,
            normal,
            surface,
        }
    }

    /// 给定探测时命中点的世界位置。
    #[inline]
    #[must_use]
    pub fn position(&self, probe: &XrHitTestProbe) -> Vec3 {
        probe.origin + probe.direction * self.distance
    }

    /// 用于确定性决出并列的表面优先级：锚点 > 平面 > 网格。
    #[inline]
    #[must_use]
    pub const fn rank(&self) -> f32 {
        match self.surface {
            XrHitSurface::Anchor => 3.0,
            XrHitSurface::Plane => 2.0,
            XrHitSurface::Mesh => 1.0,
            XrHitSurface::Missed => 0.0,
        }
    }
}

/// `Vec3::normalize` 在 `core` 中已稳定，但零向量会把 NaN 传播进探测；
/// 这里改为钳制到 `-Z`，与运行时的做法一致。
#[inline]
#[must_use]
fn normalize_direction(direction: Vec3) -> Vec3 {
    if direction.length_squared() <= 1.0e-12 {
        return Vec3::NEG_Z;
    }
    direction.normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_normalizes_fractional_directions() {
        let probe = XrHitTestProbe::new(Vec3::ZERO, Vec3::new(0.0, 0.0, -5.0));
        assert!((probe.direction.z + 1.0).abs() < 1e-5);

        let degenerate = XrHitTestProbe::new(Vec3::ZERO, Vec3::ZERO);
        assert_eq!(degenerate.direction, Vec3::NEG_Z);
    }

    #[test]
    fn resolve_sorts_and_filters() {
        let probe = XrHitTestProbe::new(Vec3::ZERO, Vec3::NEG_Z).with_surfaces(true, false, false);
        let candidates = [
            XrHit::new(3.0, Vec3::Y, XrHitSurface::Mesh),
            XrHit::new(1.0, Vec3::Y, XrHitSurface::Plane),
            XrHit::new(1.0, Vec3::Y, XrHitSurface::Anchor),
            XrHit::new(-1.0, Vec3::Y, XrHitSurface::Plane),
        ];
        let hits = probe.resolve(&candidates);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].surface, XrHitSurface::Plane);
        assert!((hits[0].distance - 1.0).abs() < 1e-6);
    }

    #[test]
    fn resolve_breaks_ties_by_surface_rank() {
        let probe = XrHitTestProbe::new(Vec3::ZERO, Vec3::NEG_Z);
        let candidates = [
            XrHit::new(1.0, Vec3::Y, XrHitSurface::Mesh),
            XrHit::new(1.0, Vec3::Y, XrHitSurface::Anchor),
            XrHit::new(1.0, Vec3::Y, XrHitSurface::Plane),
        ];
        let hits = probe.resolve(&candidates);
        assert_eq!(hits[0].surface, XrHitSurface::Anchor);
        assert_eq!(hits[1].surface, XrHitSurface::Plane);
        assert_eq!(hits[2].surface, XrHitSurface::Mesh);
    }

    #[test]
    fn hit_positions_follow_probe() {
        let probe = XrHitTestProbe::new(Vec3::new(0.0, 1.0, 0.0), Vec3::NEG_Z);
        let hit = XrHit::new(2.0, Vec3::Y, XrHitSurface::Mesh);
        let position = hit.position(&probe);
        assert!((position.z + 2.0).abs() < 1e-5);
        assert!((position.y - 1.0).abs() < 1e-5);
    }
}
