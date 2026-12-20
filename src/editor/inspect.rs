//! Read-only hierarchy and inspector views.

use std::collections::HashSet;

use crate::core::Entity;

use super::{Editor, HierarchyNode, InspectorModel};

impl Editor {
    /// Depth-first hierarchy rows (roots in scene order, children in attachment order).
    pub fn hierarchy(&self) -> Vec<HierarchyNode> {
        let mut out = Vec::new();
        let mut visited = HashSet::new();
        for &root in &self.engine.scene.roots {
            self.hierarchy_visit(root, None, 0, true, &mut visited, &mut out);
        }
        out
    }

    fn hierarchy_visit(
        &self,
        id: Entity,
        parent: Option<Entity>,
        depth: usize,
        ancestors_active: bool,
        visited: &mut HashSet<Entity>,
        out: &mut Vec<HierarchyNode>,
    ) {
        if !visited.insert(id) {
            return;
        }
        let Some(obj) = self.engine.scene.get(id) else {
            return;
        };
        let active = ancestors_active && obj.active_self;
        out.push(HierarchyNode {
            id,
            name: obj.name.clone(),
            parent,
            depth,
            active,
            active_self: obj.active_self,
            children: obj.transform.children.clone(),
            components: obj
                .component_names()
                .into_iter()
                .map(|s| s.to_string())
                .collect(),
        });
        for &child in &obj.transform.children {
            self.hierarchy_visit(child, Some(id), depth + 1, active, visited, out);
        }
    }

    /// Inspector data for the selected object, or `None` when nothing valid is selected.
    pub fn inspector(&self) -> Option<InspectorModel> {
        let id = self.selected?;
        let scene = &self.engine.scene;
        let obj = scene.get(id)?;
        Some(InspectorModel {
            id,
            name: obj.name.clone(),
            active: scene.is_active(id),
            active_self: obj.active_self,
            tag: obj.tag.clone(),
            layer: obj.layer,
            parent: scene.parent(id),
            position: scene.position(id),
            rotation: scene.euler_angles(id),
            local_position: scene.local_position(id),
            local_rotation: scene.local_euler_angles(id),
            local_scale: scene.local_scale(id),
            scale: scene.lossy_scale(id),
            child_count: scene.children(id).len(),
            components: obj
                .component_names()
                .into_iter()
                .map(|s| s.to_string())
                .collect(),
        })
    }
}
