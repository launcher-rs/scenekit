//! 每帧把物理世界的变换同步到场景节点。

use alloc::vec::Vec;

use scenekit_core::PhysicsBodyId;
use scenekit_math::Transform;

/// 一次刚体 → 节点的回写决定。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SyncEntry {
    /// 被回写了变换的刚体。
    pub body: PhysicsBodyId,
    /// 节点本帧应采用的变换。
    pub transform: Transform,
    /// 供引擎工具使用的调试层标记。
    pub layer: u8,
}

/// 引擎循环产生的逐帧回写队列。
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SyncQueue {
    entries: Vec<SyncEntry>,
}

impl SyncQueue {
    /// 追加一个条目。
    #[inline]
    pub fn push(&mut self, entry: SyncEntry) {
        self.entries.push(entry);
    }

    /// 本帧脏节点的数量。
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 无需写入任何节点时为 true。
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 按刚体 id 排序的条目，保证场景写入顺序确定。
    #[must_use]
    pub fn sorted(&self) -> Vec<SyncEntry> {
        let mut entries = self.entries.clone();
        entries.sort_unstable_by_key(|entry| entry.body.get());
        entries
    }

    /// 按条目的原始顺序遍历。
    #[inline]
    #[must_use]
    pub fn entries(&self) -> &[SyncEntry] {
        &self.entries
    }

    /// 清空队列，供下一帧使用。
    #[inline]
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// 跨帧保留的刚体 → 节点持久映射。
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PhysicsTransformSync {
    bindings: Vec<(PhysicsBodyId, u64)>,
}

impl PhysicsTransformSync {
    /// 创建空映射。
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 把刚体绑定到场景节点（不透明的 `u64` 节点句柄）。
    #[inline]
    #[must_use]
    pub fn bind(&mut self, body: PhysicsBodyId, node: u64) -> bool {
        if self.bindings.iter().any(|(b, _)| *b == body) {
            return false;
        }
        self.bindings.push((body, node));
        true
    }

    /// 解除某个刚体的绑定。
    #[inline]
    pub fn unbind(&mut self, body: PhysicsBodyId) -> bool {
        let before = self.bindings.len();
        self.bindings.retain(|(b, _)| *b != body);
        self.bindings.len() != before
    }

    /// 现有绑定的数量。
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// 尚未绑定任何对象时为 true。
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// 采集一次队列快照：每个已绑定的刚体都用最新变换生成一条 `SyncEntry`。
    /// 静态刚体会被跳过，以保持写入列表简短。
    #[must_use]
    pub fn collect(&self, world: &crate::world::PhysicsWorld) -> SyncQueue {
        let mut queue = SyncQueue::default();
        for (body_id, node) in self.bindings.iter() {
            let Some(body) = world.body(*body_id) else {
                continue;
            };
            if body.kind.can_be_pushed() {
                queue.push(SyncEntry {
                    body: *body_id,
                    transform: body.transform,
                    layer: (*node & 0xFF) as u8,
                });
            }
        }
        queue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::{PhysicsBody, RigidBodyKind};
    use crate::world::PhysicsWorld;
    use scenekit_math::Vec3;

    fn demo_world() -> PhysicsWorld {
        let mut world = PhysicsWorld::earth();
        let ball = PhysicsBody::new(Transform::new(
            Vec3::new(0.0, 5.0, 0.0),
            scenekit_math::Quat::IDENTITY,
            Vec3::ONE,
        ))
        .with_kind(RigidBodyKind::Dynamic);
        let id = world.add_body(ball);
        let _ball_collider =
            world.attach_collider(id, crate::colliders::ColliderShape::sphere(0.5));
        let anchor = PhysicsBody::new(Transform::IDENTITY).with_kind(RigidBodyKind::Static);
        let static_id = world.add_body(anchor);
        let _floor_collider = world.attach_collider(
            static_id,
            crate::colliders::ColliderShape::boxy(4.0, 0.5, 4.0),
        );
        world
    }

    #[test]
    fn bindings_are_one_to_one() {
        let mut sync = PhysicsTransformSync::new();
        assert!(sync.bind(PhysicsBodyId::new(1), 7));
        assert!(!sync.bind(PhysicsBodyId::new(1), 8));
        assert_eq!(sync.len(), 1);
        assert!(sync.unbind(PhysicsBodyId::new(1)));
        assert!(sync.is_empty());
    }

    #[test]
    fn collection_skips_statics_and_sorts() {
        let world = demo_world();
        let mut sync = PhysicsTransformSync::new();
        let dynamic = PhysicsBodyId::new(1);
        let static_id = PhysicsBodyId::new(2);
        assert!(sync.bind(static_id, 0x2));
        assert!(sync.bind(dynamic, 0x1));
        let queue = sync.collect(&world);
        assert_eq!(queue.len(), 1, "statics are skipped");
        assert_eq!(queue.entries()[0].body, dynamic);
        assert_eq!(queue.sorted().first().copied().map(|e| e.layer), Some(0x1));
    }

    #[test]
    fn queued_entries_clear() {
        let mut queue = SyncQueue::default();
        queue.push(SyncEntry {
            body: PhysicsBodyId::new(3),
            transform: Transform::IDENTITY,
            layer: 0,
        });
        assert_eq!(queue.len(), 1);
        queue.clear();
        assert!(queue.is_empty());
    }
}
