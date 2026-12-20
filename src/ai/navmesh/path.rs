use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::{sanitize_radius, NavLayer, NavLink, NavMesh, HEIGHT_EPS};
use crate::math::Vec3;

impl NavMesh {
    pub(super) fn find_path_layered(
        &self,
        start: Vec3,
        goal: Vec3,
        links: &[NavLink],
        agent_height: f32,
    ) -> Option<Vec<Vec3>> {
        if self.width == 0 || self.depth == 0 || self.walkable.is_empty() || self.heights.is_empty()
        {
            return None;
        }
        if !start.is_finite() || !goal.is_finite() {
            return None;
        }
        let graph = LayerGraph::new(self, agent_height);
        if graph.states.is_empty() {
            return None;
        }
        let start_state = graph.nearest_state(start)?;
        let goal_state = graph.nearest_state(goal)?;
        let n_states = graph.states.len();

        // Expand off-mesh links into directed edges with resolved endpoint layers.
        let mut directed: Vec<(usize, usize, Vec3, Vec3, f32)> = Vec::new();
        for link in links {
            if !link.from.is_finite() || !link.to.is_finite() {
                continue;
            }
            let (Some(fc), Some(tc)) =
                (graph.nearest_state(link.from), graph.nearest_state(link.to))
            else {
                continue;
            };
            if fc == tc {
                continue;
            }
            let auto = (link.to - link.from).magnitude();
            let cost = link
                .cost
                .filter(|c| c.is_finite() && *c >= 0.0)
                .unwrap_or(auto);
            directed.push((fc, tc, link.from, link.to, cost));
            if link.bidirectional {
                directed.push((tc, fc, link.to, link.from, cost));
            }
        }

        #[derive(Clone, Copy, Debug)]
        struct Open {
            f: f32,
            g: f32,
            seq: u64,
            idx: usize,
        }
        impl PartialEq for Open {
            fn eq(&self, other: &Self) -> bool {
                self.f.to_bits() == other.f.to_bits() && self.seq == other.seq
            }
        }
        impl Eq for Open {}
        impl Ord for Open {
            fn cmp(&self, other: &Self) -> Ordering {
                // Min-heap by f, then insertion order for determinism.
                other
                    .f
                    .partial_cmp(&self.f)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| other.seq.cmp(&self.seq))
            }
        }
        impl PartialOrd for Open {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        let mut g_score = vec![f32::INFINITY; n_states];
        let mut parent = vec![usize::MAX; n_states];
        let mut parent_link: Vec<Option<(usize, usize, Vec3, Vec3)>> = vec![None; n_states];
        let mut heap = BinaryHeap::new();
        let mut seq = 0u64;
        g_score[start_state] = 0.0;
        heap.push(Open {
            f: graph.heuristic(start_state, goal_state),
            g: 0.0,
            seq,
            idx: start_state,
        });
        seq += 1;

        let neighbor_offsets: [(i32, i32); 8] = [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ];

        while let Some(node) = heap.pop() {
            if !node.g.is_finite() || !node.f.is_finite() {
                continue;
            }
            // Skip stale entries.
            if node.g > g_score[node.idx] + 1e-5 {
                continue;
            }
            if node.idx == goal_state {
                break;
            }
            let cur_cell = graph.states[node.idx];
            let cur_g = g_score[node.idx];
            for (dx, dz) in neighbor_offsets {
                let Some((first, end)) =
                    graph.cell_range(cur_cell.cell_x + dx, cur_cell.cell_z + dz)
                else {
                    continue;
                };
                let step = if dx != 0 && dz != 0 {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                } * self.cell_size;
                for nidx in first..end {
                    if !graph.step_allowed(node.idx, nidx) {
                        continue;
                    }
                    let ng = cur_g + step;
                    if ng + 1e-6 < g_score[nidx] {
                        g_score[nidx] = ng;
                        parent[nidx] = node.idx;
                        parent_link[nidx] = None;
                        let f = ng + graph.heuristic(nidx, goal_state);
                        if f.is_finite() {
                            heap.push(Open {
                                f,
                                g: ng,
                                seq,
                                idx: nidx,
                            });
                            seq += 1;
                        }
                    }
                }
            }
            for (fc, tc, fpos, tpos, cost) in &directed {
                if *fc != node.idx {
                    continue;
                }
                let ng = cur_g + *cost;
                if ng + 1e-6 < g_score[*tc] {
                    g_score[*tc] = ng;
                    parent[*tc] = node.idx;
                    parent_link[*tc] = Some((*fc, *tc, *fpos, *tpos));
                    let f = ng + graph.heuristic(*tc, goal_state);
                    if f.is_finite() {
                        heap.push(Open {
                            f,
                            g: ng,
                            seq,
                            idx: *tc,
                        });
                        seq += 1;
                    }
                }
            }
        }

        if !g_score[goal_state].is_finite() {
            return None;
        }

        // Reconstruct the state chain and which edges used off-mesh links.
        let mut chain: Vec<usize> = Vec::new();
        let mut cur = goal_state;
        let mut guard = 0usize;
        loop {
            chain.push(cur);
            if cur == start_state {
                break;
            }
            let p = parent[cur];
            if p == usize::MAX || p >= n_states {
                return None;
            }
            cur = p;
            guard += 1;
            if guard > n_states + 1 {
                return None;
            }
        }
        chain.reverse();
        let edge_links: Vec<Option<(usize, usize, Vec3, Vec3)>> =
            chain.iter().skip(1).map(|&i| parent_link[i]).collect();

        let mut result: Vec<Vec3> = Vec::new();
        let mut run: Vec<usize> = vec![chain[0]];
        for (k, edge) in edge_links.iter().enumerate() {
            let next_state = chain[k + 1];
            match edge {
                None => run.push(next_state),
                Some((_, _, fpos, tpos)) => {
                    for p in graph.string_pull(&run) {
                        push_unique(&mut result, p);
                    }
                    let fy = graph.states[chain[k]].height;
                    let ty = graph.states[next_state].height;
                    push_unique(&mut result, Vec3::new(fpos.x, fy, fpos.z));
                    push_unique(&mut result, Vec3::new(tpos.x, ty, tpos.z));
                    run = vec![next_state];
                }
            }
        }
        for p in graph.string_pull(&run) {
            push_unique(&mut result, p);
        }
        if result.is_empty() {
            return None;
        }

        let gc_world = graph.state_world(goal_state);
        let goal_point = match self.world_to_cell(goal) {
            Some(c)
                if graph.states[goal_state].cell_x == c.0
                    && graph.states[goal_state].cell_z == c.1
                    && graph.clear[goal_state] =>
            {
                Vec3::new(goal.x, gc_world.y, goal.z)
            }
            _ => gc_world,
        };
        if let Some(last) = result.last_mut() {
            *last = goal_point;
        }
        Some(result)
    }
}

fn layer_fits(headroom: f32, agent_height: f32) -> bool {
    let height = if agent_height.is_finite() {
        agent_height.max(0.0)
    } else {
        0.0
    };
    if height <= HEIGHT_EPS {
        return true;
    }
    (headroom.is_finite() && headroom + HEIGHT_EPS >= height)
        || (headroom.is_infinite() && headroom > 0.0)
}

#[derive(Clone, Copy, Debug)]
struct LayerState {
    cell_x: i32,
    cell_z: i32,
    height: f32,
}

struct LayerGraph {
    origin: Vec3,
    cell_size: f32,
    width: usize,
    depth: usize,
    climb: f32,
    radius: f32,
    agent_height: f32,
    states: Vec<LayerState>,
    starts: Vec<(usize, usize)>,
    usable: Vec<bool>,
    clear: Vec<bool>,
}

impl LayerGraph {
    fn new(mesh: &NavMesh, agent_height: f32) -> Self {
        let len = mesh.width.saturating_mul(mesh.depth);
        let mut layers: Vec<Vec<NavLayer>> = Vec::with_capacity(len);
        for idx in 0..len {
            let mut list = mesh.effective_cell_layers(idx);
            list.sort_by(|a, b| b.height.total_cmp(&a.height));
            layers.push(list);
        }
        let mut starts = vec![(0usize, 0usize); len];
        let mut states = Vec::new();
        let mut headrooms = Vec::new();
        for z in 0..mesh.depth {
            for x in 0..mesh.width {
                let idx = z * mesh.width + x;
                let offset = states.len();
                for layer in &layers[idx] {
                    states.push(LayerState {
                        cell_x: x as i32,
                        cell_z: z as i32,
                        height: layer.height,
                    });
                    headrooms.push(layer.headroom);
                }
                starts[idx] = (offset, states.len() - offset);
            }
        }
        let climb = if mesh.climb.is_finite() {
            mesh.climb.max(0.0)
        } else {
            0.0
        };
        let mut graph = Self {
            origin: mesh.origin,
            cell_size: mesh.cell_size.max(1e-4),
            width: mesh.width,
            depth: mesh.depth,
            climb,
            radius: sanitize_radius(mesh.agent_radius),
            agent_height: if agent_height.is_finite() && agent_height > 0.0 {
                agent_height
            } else {
                0.0
            },
            states,
            starts,
            usable: Vec::new(),
            clear: Vec::new(),
        };
        graph.usable = headrooms
            .iter()
            .map(|headroom| layer_fits(*headroom, graph.agent_height))
            .collect();
        let clear: Vec<bool> = (0..graph.states.len())
            .map(|id| graph.usable[id] && graph.compute_clear(id))
            .collect();
        graph.clear = clear;
        graph
    }

    fn cell_range(&self, x: i32, z: i32) -> Option<(usize, usize)> {
        if x < 0 || z < 0 || x as usize >= self.width || z as usize >= self.depth {
            return None;
        }
        let idx = z as usize * self.width + x as usize;
        let (offset, count) = *self.starts.get(idx)?;
        Some((offset, offset + count))
    }

    fn state_world(&self, id: usize) -> Vec3 {
        let s = self.states[id];
        Vec3::new(
            self.origin.x + (s.cell_x as f32 + 0.5) * self.cell_size,
            s.height,
            self.origin.z + (s.cell_z as f32 + 0.5) * self.cell_size,
        )
    }

    fn cell_has_usable_layer_near(&self, x: i32, z: i32, reference_height: f32) -> bool {
        let Some((first, end)) = self.cell_range(x, z) else {
            return false;
        };
        for id in first..end {
            if self.usable[id]
                && (self.states[id].height - reference_height).abs() <= self.climb + HEIGHT_EPS
            {
                return true;
            }
        }
        false
    }

    fn compute_clear(&self, id: usize) -> bool {
        if self.radius <= 1e-6 {
            return true;
        }
        let s = &self.states[id];
        let r_cells = ((self.radius / self.cell_size).ceil() as i32).min(8);
        for dz in -r_cells..=r_cells {
            for dx in -r_cells..=r_cells {
                if dx == 0 && dz == 0 {
                    continue;
                }
                let dist = ((dx * dx + dz * dz) as f32).sqrt() * self.cell_size;
                if dist <= self.radius + HEIGHT_EPS
                    && !self.cell_has_usable_layer_near(s.cell_x + dx, s.cell_z + dz, s.height)
                {
                    return false;
                }
            }
        }
        true
    }

    fn step_allowed(&self, from: usize, to: usize) -> bool {
        if from == to {
            return false;
        }
        let a = &self.states[from];
        let b = &self.states[to];
        let dx = b.cell_x - a.cell_x;
        let dz = b.cell_z - a.cell_z;
        if dx.abs() > 1 || dz.abs() > 1 || (dx == 0 && dz == 0) {
            return false;
        }
        if !self.clear.get(to).copied().unwrap_or(false) {
            return false;
        }
        if (b.height - a.height).abs() > self.climb + HEIGHT_EPS {
            return false;
        }
        if dx != 0 && dz != 0 {
            let o1 = (a.cell_x + dx, a.cell_z);
            let o2 = (a.cell_x, a.cell_z + dz);
            if !self.cell_has_usable_layer_near(o1.0, o1.1, a.height)
                || !self.cell_has_usable_layer_near(o1.0, o1.1, b.height)
                || !self.cell_has_usable_layer_near(o2.0, o2.1, a.height)
                || !self.cell_has_usable_layer_near(o2.0, o2.1, b.height)
            {
                return false;
            }
        }
        true
    }

    fn nearest_state(&self, world: Vec3) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        // Only snap to a layer that is close to the requested point. Without these limits a
        // tall agent standing beneath a low overhang could snap up onto the roof layer after its
        // ground layer was filtered out by headroom.
        let horizontal_limit = self.cell_size + HEIGHT_EPS;
        let vertical_limit = self.climb.max(1.0) + HEIGHT_EPS;
        for id in 0..self.states.len() {
            if !self.clear.get(id).copied().unwrap_or(false) {
                continue;
            }
            let p = self.state_world(id);
            if (p.y - world.y).abs() > vertical_limit {
                continue;
            }
            let dx = p.x - world.x;
            let dz = p.z - world.z;
            if dx * dx + dz * dz > horizontal_limit * horizontal_limit {
                continue;
            }
            let d = (p - world).sqr_magnitude();
            if d.is_finite() && best.map(|(bd, _)| d < bd - 1e-9).unwrap_or(true) {
                best = Some((d, id));
            }
        }
        best.map(|(_, id)| id)
    }

    fn nearest_clear_in_cell(&self, x: i32, z: i32, target_height: f32) -> Option<usize> {
        let (first, end) = self.cell_range(x, z)?;
        let mut best: Option<(f32, usize)> = None;
        for id in first..end {
            if !self.clear.get(id).copied().unwrap_or(false) {
                continue;
            }
            let dh = (self.states[id].height - target_height).abs();
            if dh.is_finite() && best.map(|(bd, _)| dh < bd - 1e-6).unwrap_or(true) {
                best = Some((dh, id));
            }
        }
        best.map(|(_, id)| id)
    }

    fn heuristic(&self, a: usize, b: usize) -> f32 {
        let sa = self.states[a];
        let sb = self.states[b];
        let dx = (sa.cell_x - sb.cell_x).abs() as f32;
        let dz = (sa.cell_z - sb.cell_z).abs() as f32;
        let straight = (dx - dz).abs();
        let diagonal = dx.min(dz);
        (diagonal * std::f32::consts::SQRT_2 + straight) * self.cell_size
    }

    fn string_pull(&self, states: &[usize]) -> Vec<Vec3> {
        if states.is_empty() {
            return Vec::new();
        }
        let mut out = vec![self.state_world(states[0])];
        if states.len() == 1 {
            return out;
        }
        let mut anchor = 0usize;
        while anchor + 1 < states.len() {
            let mut far = anchor + 1;
            let mut j = states.len() - 1;
            while j > anchor + 1 {
                if self.line_clear(states[anchor], states[j]) {
                    far = j;
                    break;
                }
                j -= 1;
            }
            out.push(self.state_world(states[far]));
            anchor = far;
        }
        out
    }

    fn line_clear(&self, a: usize, b: usize) -> bool {
        if a == b {
            return self.clear.get(a).copied().unwrap_or(false);
        }
        if !self.clear[a] || !self.clear[b] {
            return false;
        }
        let sa = self.states[a];
        let sb = self.states[b];
        let dx = (sb.cell_x - sa.cell_x) as f32;
        let dz = (sb.cell_z - sa.cell_z) as f32;
        let dist = (dx * dx + dz * dz).sqrt();
        if !dist.is_finite() {
            return false;
        }
        let steps = ((dist * 4.0).ceil() as usize).clamp(1, 4096);
        let mut prev = a;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let cx = (sa.cell_x as f32 + dx * t).round() as i32;
            let cz = (sa.cell_z as f32 + dz * t).round() as i32;
            let p = self.states[prev];
            if cx == p.cell_x && cz == p.cell_z {
                continue;
            }
            let target_h = sa.height + (sb.height - sa.height) * t;
            let next = if i == steps {
                b
            } else if cx == sa.cell_x && cz == sa.cell_z {
                a
            } else {
                match self.nearest_clear_in_cell(cx, cz, target_h) {
                    Some(id) => id,
                    None => return false,
                }
            };
            if next == prev {
                continue;
            }
            if (self.states[next].cell_x - p.cell_x).abs() > 1
                || (self.states[next].cell_z - p.cell_z).abs() > 1
                || !self.step_allowed(prev, next)
            {
                return false;
            }
            prev = next;
        }
        prev == b
    }
}

fn push_unique(out: &mut Vec<Vec3>, p: Vec3) {
    if !p.is_finite() {
        return;
    }
    if let Some(last) = out.last() {
        if (*last - p).sqr_magnitude() < 1e-8 {
            return;
        }
    }
    out.push(p);
}
