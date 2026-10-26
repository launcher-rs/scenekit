//! 空间锚点与检测平面，记录顺序保持确定性。

use alloc::vec::Vec;

use scenekit_core::XrAnchorId;
use scenekit_math::Vec3;

use crate::controllers::XrPose;

/// 锚点连续多少帧未被观测就会被存储清理，单位为帧。
pub const XR_ANCHOR_MAX_AGE: u64 = 120;

/// 运行时产生的世界锁定锚点。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrAnchor {
    /// 不透明的锚点标识。
    pub id: XrAnchorId,
    /// 会话参考空间中的姿态。
    pub pose: XrPose,
    /// 运行时置信度 `0..=1`。
    pub confidence: f32,
    /// 最近一次以有效状态被观测到的帧序号。
    pub last_seen_frame: u64,
    /// 运行时是否报告该锚点自上一帧发生了变化。
    pub needs_update: bool,
    /// 锚点是否已过期或被运行时删除。
    pub expired: bool,
}

impl XrAnchor {
    /// 创建一个刚被跟踪、置信度满值的锚点。
    #[inline]
    #[must_use]
    pub fn new(id: XrAnchorId, pose: XrPose, frame: u64) -> Self {
        Self {
            id,
            pose,
            confidence: 1.0,
            last_seen_frame: frame,
            needs_update: false,
            expired: false,
        }
    }

    /// 应用运行时给出的姿态更新与置信度。
    #[inline]
    pub fn update(&mut self, pose: XrPose, confidence: f32, frame: u64) {
        self.pose = pose;
        self.confidence = confidence.clamp(0.0, 1.0);
        self.last_seen_frame = frame.max(self.last_seen_frame);
        self.needs_update = true;
        self.expired = false;
    }

    /// 返回相对 `current_frame` 的锚点年龄，以帧计。
    #[inline]
    #[must_use]
    pub const fn age(&self, current_frame: u64) -> u64 {
        current_frame.saturating_sub(self.last_seen_frame)
    }

    /// 姿态与置信度的内存拷贝，供高频序列化路径使用。
    #[inline]
    #[must_use]
    pub fn pack(&self) -> ([f32; 7], f32) {
        let pose = self.pose;
        (
            [
                pose.position.x,
                pose.position.y,
                pose.position.z,
                pose.orientation.x,
                pose.orientation.y,
                pose.orientation.z,
                pose.orientation.w,
            ],
            self.confidence,
        )
    }
}

/// 定容量锚点存储，按 id 排序保证记录顺序确定。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrAnchorStore {
    anchors: Vec<XrAnchor>,
    capacity: usize,
}

impl XrAnchorStore {
    /// 按指定容量创建存储。
    #[inline]
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            anchors: Vec::new(),
            capacity: capacity.max(1),
        }
    }

    /// 创建默认的 32 槽存储。
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(32)
    }

    /// 插入新跟踪的锚点；存储已满时淘汰置信度最低的过期条目。
    pub fn insert(&mut self, anchor: XrAnchor) -> bool {
        if self.contains(anchor.id) {
            return false;
        }
        if self.anchors.len() >= self.capacity {
            let eviction = self
                .anchors
                .iter()
                .enumerate()
                .min_by(|(ia, a), (ib, b)| {
                    a.confidence
                        .total_cmp(&b.confidence)
                        .then(b.last_seen_frame.cmp(&a.last_seen_frame))
                        .then((*ia as u64).cmp(&(*ib as u64)))
                })
                .map(|(index, _)| index);
            if let Some(index) = eviction {
                self.anchors.swap_remove(index);
            } else {
                return false;
            }
        }
        self.anchors.push(anchor);
        self.sort_for_determinism();
        true
    }

    /// 返回 `id` 是否被跟踪。
    #[inline]
    #[must_use]
    pub fn contains(&self, id: XrAnchorId) -> bool {
        self.anchors.iter().any(|anchor| anchor.id == id)
    }

    /// 返回 `id` 对应的锚点。
    #[inline]
    #[must_use]
    pub fn get(&self, id: XrAnchorId) -> Option<&XrAnchor> {
        self.anchors.iter().find(|anchor| anchor.id == id)
    }

    /// 返回 `id` 对应的可变锚点。
    #[inline]
    #[must_use]
    pub fn get_mut(&mut self, id: XrAnchorId) -> Option<&mut XrAnchor> {
        self.anchors.iter_mut().find(|anchor| anchor.id == id)
    }

    /// 对 `id` 应用运行时更新。
    #[inline]
    pub fn update(&mut self, id: XrAnchorId, pose: XrPose, confidence: f32, frame: u64) {
        if let Some(anchor) = self.get_mut(id) {
            anchor.update(pose, confidence, frame);
        }
    }

    /// 标记超过 [`XR_ANCHOR_MAX_AGE`] 未被观测的锚点。
    #[must_use]
    pub fn prune(&mut self, current_frame: u64) -> Vec<XrAnchorId> {
        let mut pruned = Vec::new();
        for anchor in self.anchors.iter_mut() {
            if anchor.age(current_frame) > XR_ANCHOR_MAX_AGE {
                anchor.expired = true;
                pruned.push(anchor.id);
            }
        }
        self.anchors.retain(|anchor| !anchor.expired);
        pruned
    }

    /// 存活（未过期）锚点的数量。
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.anchors.len()
    }

    /// 返回存储中是否已无锚点。
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.anchors.is_empty()
    }

    /// 按确定 id 顺序排列的存活锚点。
    #[inline]
    #[must_use]
    pub fn anchors(&self) -> &[XrAnchor] {
        &self.anchors
    }

    /// 置信度最高的存活锚点。
    #[must_use]
    pub fn best(&self) -> Option<&XrAnchor> {
        self.anchors.iter().max_by(|a, b| {
            a.confidence
                .total_cmp(&b.confidence)
                .then(a.id.get().cmp(&b.id.get()))
        })
    }

    #[inline]
    fn sort_for_determinism(&mut self) {
        self.anchors.sort_unstable_by_key(|anchor| anchor.id.get());
    }
}

impl Default for XrAnchorStore {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// 检测平面的朝向分类。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum XrPlaneKind {
    /// 朝上的地面。
    HorizontalUp,
    /// 朝下的天花板。
    HorizontalDown,
    /// 墙面或其他竖直面。
    Vertical,
    /// 未分类的朝向。
    #[default]
    Arbitrary,
}

impl XrPlaneKind {
    /// 返回该平面是否可作为地面采信。
    #[inline]
    #[must_use]
    pub const fn is_floor(self) -> bool {
        matches!(self, Self::HorizontalUp)
    }
}

/// 检测到的真实世界平面。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrPlane {
    /// 不透明的运行时平面标识。
    pub id: u64,
    /// 运行时分类器给出的类别。
    pub kind: XrPlaneKind,
    /// 平面矩形的中心姿态。
    pub center_pose: XrPose,
    /// 沿平面局部右轴的宽度，米。
    pub extent_x: f32,
    /// 沿平面局部平行上轴的长度，米。
    pub extent_z: f32,
    /// 法线背离墙面程度的置信度 `0..=1`。
    pub confidence: f32,
}

impl XrPlane {
    /// 以中心姿态和尺寸创建平面。
    #[inline]
    #[must_use]
    pub fn new(
        id: u64,
        kind: XrPlaneKind,
        center_pose: XrPose,
        extent_x: f32,
        extent_z: f32,
    ) -> Self {
        Self {
            id,
            kind,
            center_pose,
            extent_x: extent_x.max(0.0),
            extent_z: extent_z.max(0.0),
            confidence: 1.0,
        }
    }

    /// 平面矩形的面积，平方米。
    #[inline]
    #[must_use]
    pub const fn area(&self) -> f32 {
        self.extent_x * self.extent_z
    }

    /// 跟踪空间中的表面法线。
    #[inline]
    #[must_use]
    pub fn normal(&self) -> Vec3 {
        match self.kind {
            XrPlaneKind::HorizontalUp => Vec3::Y,
            XrPlaneKind::HorizontalDown => Vec3::new(0.0, -1.0, 0.0),
            XrPlaneKind::Vertical | XrPlaneKind::Arbitrary => self.center_pose.up(),
        }
    }

    /// 插入时按 id 排序，保证存储顺序确定。
    #[inline]
    #[must_use]
    pub const fn is_before(&self, other: &Self) -> bool {
        self.id < other.id
    }
}

/// 定容量平面列表，按 id 排序以保证逐帧结果确定。
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XrPlaneStore {
    planes: Vec<XrPlane>,
    capacity: usize,
}

impl XrPlaneStore {
    /// 创建默认的 32 槽平面存储。
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self {
            planes: Vec::new(),
            capacity: 32,
        }
    }

    /// 用 `detected` 替换检测平面集合，保持 id 顺序确定，并返回其中是否包含地面。
    pub fn reconcile(&mut self, detected: Vec<XrPlane>) -> bool {
        detected.into_iter().take(self.capacity).for_each(|plane| {
            self.planes.retain(|existing| existing.id != plane.id);
            self.planes.push(plane);
        });
        self.planes
            .sort_unstable_by_key(|plane| (plane.id, plane.kind as u8));
        self.planes.iter().any(|plane| plane.kind.is_floor())
    }

    /// 按确定顺序排列的存活平面。
    #[inline]
    #[must_use]
    pub fn planes(&self) -> &[XrPlane] {
        &self.planes
    }

    /// 清空全部检测结果，供新的运行时帧使用。
    #[inline]
    pub fn clear(&mut self) {
        self.planes.clear();
    }

    /// 返回面积最大的平面，面积相同时按 id 决出。
    #[must_use]
    pub fn largest(&self) -> Option<&XrPlane> {
        self.planes
            .iter()
            .max_by(|a, b| a.area().total_cmp(&b.area()).then(b.id.cmp(&a.id)))
    }
}

impl Default for XrPlaneStore {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}
