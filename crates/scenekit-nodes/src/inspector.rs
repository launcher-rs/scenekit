//! `inspector` feature 背后节点产物的 `Inspectable` 快照。
//!
//! 节点材质与后处理效果在场景检视器中的呈现与内置材质完全一致：每个产物
//! 一行，带有 egui/WASM 前端可渲染的只读类型化字段。

use scenekit_core::inspector::{Inspectable, InspectorId, InspectorItem, InspectorSnapshot};

use crate::material::NodeMaterial;
use crate::post::PostNodeEffect;

/// 递增的、快照内部专用的 id 来源。
struct IdSource(u64);

impl IdSource {
    fn next(&mut self) -> InspectorId {
        self.0 += 1;
        InspectorId(self.0)
    }
}

impl Inspectable for NodeMaterial {
    fn inspect(&self, snapshot: &mut InspectorSnapshot) {
        let mut ids = IdSource(0);
        let mut item = InspectorItem::new(ids.next(), self.name(), "NodeMaterial")
            .field("nodes", self.graph().len())
            .field("base_color", self.base_color())
            .field("emissive", self.emissive())
            .field("metallic", self.metallic())
            .field("roughness", self.roughness())
            .field("double_sided", self.double_sided())
            .field("uses_texture", self.uses_texture());
        if let Some(cutoff) = self.alpha_cutoff() {
            item = item.field("alpha_cutoff", cutoff);
        }
        snapshot.push(item);
    }
}

impl Inspectable for PostNodeEffect {
    fn inspect(&self, snapshot: &mut InspectorSnapshot) {
        let mut ids = IdSource(0);
        let item = InspectorItem::new(ids.next(), self.name(), "PostNodeEffect")
            .field("nodes", self.graph().len());
        snapshot.push(item);
    }
}
