//! Delaunay refinement with surface encroachment handling.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::hash::Hash;
use std::ops::Range;

use super::delaunay::Delaunay;
use super::imprint::Imprint;
use super::recover::{
    Recovered, feature_edge, inner_triangle, project_face, project_feature, split_recovered_face,
};
use super::{IdMap, Lock, Point, group, plural, volume};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, sub};

const FACES: [[usize; 3]; 4] = [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]];
const CAVITY: usize = 256;
const CLAIM: usize = 5;

/// A positively oriented inside mesh with compact node ids.
#[derive(Clone)]
pub struct Refined {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 4]>,
    /// Outward triangles aligned with `face_ids`.
    pub boundary: Vec<[u32; 3]>,
    pub face_ids: Vec<u32>,
    pub warnings: Vec<String>,
    pub interior_inserted: usize,
    pub surface_inserted: usize,
}

struct Metric {
    center: Point,
    radius: f64,
    shortest: (u32, u32),
    shortest_length: f64,
}

#[derive(Clone, Copy, Debug)]
struct QueueEntry {
    id: u32,
    nodes: [u32; 4],
    radius: f64,
}

impl PartialEq for QueueEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.nodes == other.nodes
            && self.radius.to_bits() == other.radius.to_bits()
    }
}

impl Eq for QueueEntry {}

impl PartialOrd for QueueEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for QueueEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.radius
            .total_cmp(&other.radius)
            .then_with(|| self.id.cmp(&other.id))
            .then_with(|| self.nodes.cmp(&other.nodes))
    }
}

fn distance2(a: Point, b: Point) -> f64 {
    dot(sub(a, b), sub(a, b))
}

fn midpoint(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0)
}

fn face_key(mut face: [u32; 3]) -> [u32; 3] {
    face.sort_unstable();
    face
}

fn tet_key(mut tet: [u32; 4]) -> [u32; 4] {
    tet.sort_unstable();
    tet
}

fn change_count<K: Ord + Copy>(counts: &mut BTreeMap<K, usize>, key: K, count: usize, add: bool) {
    if add {
        *counts.entry(key).or_default() += count;
        return;
    }
    let remaining = counts.get_mut(&key).expect("missing counted entity");
    *remaining = remaining
        .checked_sub(count)
        .expect("counted entity underflow");
    if *remaining == 0 {
        counts.remove(&key);
    }
}

fn change_hash_count<K: Eq + Hash + Copy>(
    counts: &mut HashMap<K, usize>,
    key: K,
    count: usize,
    add: bool,
) {
    if add {
        *counts.entry(key).or_default() += count;
        return;
    }
    let remaining = counts.get_mut(&key).expect("missing counted entity");
    *remaining = remaining
        .checked_sub(count)
        .expect("counted entity underflow");
    if *remaining == 0 {
        counts.remove(&key);
    }
}

fn centroid(points: &[Point]) -> Point {
    [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64)
}

fn tet_metric(nodes: &[Point], tet: [u32; 4]) -> Option<Metric> {
    let p = tet.map(|node| nodes[node as usize]);
    let u = sub(p[1], p[0]);
    let v = sub(p[2], p[0]);
    let w = sub(p[3], p[0]);
    let denominator = 2.0 * dot(u, cross(v, w));
    if denominator == 0.0 || !denominator.is_finite() {
        return None;
    }
    let a = cross(v, w).map(|x| x * dot(u, u));
    let b = cross(w, u).map(|x| x * dot(v, v));
    let c = cross(u, v).map(|x| x * dot(w, w));
    let offset = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / denominator);
    let center = [0, 1, 2].map(|k| p[0][k] + offset[k]);
    let radius = dot(offset, offset).sqrt();
    let mut shortest = (tet[0], tet[1]);
    let mut shortest_length = distance2(p[0], p[1]);
    for i in 0..4 {
        for j in i + 1..4 {
            let length = distance2(p[i], p[j]);
            if length.total_cmp(&shortest_length).is_lt() {
                shortest = (tet[i], tet[j]);
                shortest_length = length;
            }
        }
    }
    if shortest_length == 0.0 || !shortest_length.is_finite() {
        return None;
    }
    Some(Metric {
        center,
        radius,
        shortest,
        shortest_length: shortest_length.sqrt(),
    })
}

fn is_bad(metric: &Metric, h: &impl Fn(Point) -> f64, b: f64) -> bool {
    !metric.center.iter().all(|x| x.is_finite())
        || !metric.radius.is_finite()
        || metric.radius / metric.shortest_length > b
        || metric.radius > h(metric.center)
}

fn triangle_circle(points: [Point; 3]) -> Option<(Point, f64)> {
    let ab = sub(points[1], points[0]);
    let ac = sub(points[2], points[0]);
    let normal = cross(ab, ac);
    let scale = 2.0 * dot(normal, normal);
    if scale == 0.0 || !scale.is_finite() {
        return None;
    }
    let x = cross(ac, normal).map(|v| v * dot(ab, ab));
    let y = cross(normal, ab).map(|v| v * dot(ac, ac));
    let center = [0, 1, 2].map(|k| points[0][k] + (x[k] + y[k]) / scale);
    Some((center, distance2(points[0], center)))
}

fn encroaching_triangle(surface: &SurfaceCache, center: Point) -> Option<usize> {
    let cell = center
        .iter()
        .all(|x| x.is_finite())
        .then(|| surface.grid.get(&surface.cell(center)))
        .flatten();
    let mut best: Option<(f64, usize)> = None;
    for &index in surface
        .large_spheres
        .iter()
        .chain(cell.into_iter().flatten())
    {
        let Some((circle_center, radius2)) = surface.circles[index] else {
            continue;
        };
        let d2 = distance2(center, circle_center);
        if radius2 > 0.0 && d2 < radius2 {
            let strength = 1.0 - d2 / radius2;
            if best.is_none_or(|(old, old_index)| {
                strength.total_cmp(&old).then(old_index.cmp(&index)).is_gt()
            }) {
                best = Some((strength, index));
            }
        }
    }
    best.map(|(_, index)| index)
}

fn nearest_triangle(
    recovered: &Recovered,
    centroids: &[Point],
    geometry: &Geometry,
    bvh: &Bvh,
    center: Point,
) -> Option<usize> {
    let face = center
        .iter()
        .all(|x| x.is_finite())
        .then(|| bvh.closest(&geometry.mesh, center).2)
        .and_then(|t| geometry.triangle_face.get(t as usize))
        .copied();
    let same_face = face.is_some_and(|face| recovered.face_ids.contains(&face));
    let mut best: Option<(f64, usize)> = None;
    for (index, _) in recovered.boundary.iter().enumerate() {
        if same_face && Some(recovered.face_ids[index]) != face {
            continue;
        }
        let d2 = distance2(center, centroids[index]);
        let replace = best.is_none_or(|(old, old_index)| {
            d2.total_cmp(&old)
                .then_with(|| index.cmp(&old_index))
                .is_lt()
        });
        if replace {
            best = Some((d2, index));
        }
    }
    best.map(|(_, index)| index)
}

struct SurfaceCache {
    keys: BTreeSet<[u32; 3]>,
    circles: Vec<Option<(Point, f64)>>,
    centroids: Vec<Point>,
    grid: IdMap<[i64; 3], Vec<usize>>,
    large_spheres: Vec<usize>,
    cell_size: f64,
}

impl SurfaceCache {
    fn new(recovered: &Recovered) -> Self {
        let nodes = &recovered.delaunay.nodes;
        let keys = recovered.boundary.iter().copied().map(face_key).collect();
        let circles: Vec<Option<(Point, f64)>> = recovered
            .boundary
            .iter()
            .map(|tri| triangle_circle(tri.map(|node| nodes[node as usize])))
            .collect();
        let centroids = recovered
            .boundary
            .iter()
            .map(|tri| centroid(&tri.map(|node| nodes[node as usize])))
            .collect();
        let mut radii: Vec<_> = circles
            .iter()
            .flatten()
            .filter(|(center, radius2)| {
                center.iter().all(|x| x.is_finite()) && radius2.is_finite() && *radius2 > 0.0
            })
            .map(|(_, radius2)| radius2.sqrt())
            .collect();
        radii.sort_unstable_by(f64::total_cmp);
        let cell_size = radii
            .get(radii.len() / 2)
            .map_or(1.0, |radius| (2.0 * radius).max(f64::MIN_POSITIVE));
        let mut cache = SurfaceCache {
            keys,
            circles,
            centroids,
            grid: IdMap::default(),
            large_spheres: Vec::new(),
            cell_size,
        };
        for index in 0..cache.circles.len() {
            cache.add(index);
        }
        cache.large_spheres.sort_unstable();
        cache
    }

    fn add(&mut self, index: usize) {
        let Some((center, radius2)) = self.circles[index] else {
            return;
        };
        if radius2.is_nan() || radius2 <= 0.0 {
            return;
        }
        let radius = radius2.sqrt();
        if !radius.is_finite() || !center.iter().all(|x| x.is_finite()) {
            self.large_spheres.push(index);
            return;
        }
        let padding = radius + self.cell_size;
        let lo = self.cell(center.map(|x| x - padding));
        let hi = self.cell(center.map(|x| x + padding));
        let count = (0..3).fold(1_u128, |count, k| {
            let width = (i128::from(hi[k]) - i128::from(lo[k]) + 1).max(0) as u128;
            count.saturating_mul(width)
        });
        if count > 512 {
            self.large_spheres.push(index);
            return;
        }
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    self.grid.entry([x, y, z]).or_default().push(index);
                }
            }
        }
    }

    /// Follows `split_recovered_face` of the boundary triangle `t` with the old
    /// triangle `parent`. Grid cells of the parent keep `t`, which only adds tests.
    fn split(&mut self, recovered: &Recovered, t: usize, parent: [u32; 3]) {
        self.keys.remove(&face_key(parent));
        let nodes = &recovered.delaunay.nodes;
        for index in std::iter::once(t).chain(self.circles.len()..recovered.boundary.len()) {
            let tri = recovered.boundary[index];
            self.keys.insert(face_key(tri));
            let points = tri.map(|node| nodes[node as usize]);
            if index == t {
                self.circles[t] = triangle_circle(points);
                self.centroids[t] = centroid(&points);
            } else {
                self.circles.push(triangle_circle(points));
                self.centroids.push(centroid(&points));
            }
            self.add(index);
        }
        self.large_spheres.sort_unstable();
        self.large_spheres.dedup();
    }

    fn cell(&self, center: Point) -> [i64; 3] {
        center.map(|x| (x / self.cell_size).floor() as i64)
    }
}

fn full_inside(delaunay: &Delaunay, surface_keys: &BTreeSet<[u32; 3]>) -> Vec<bool> {
    let mut outside = vec![false; delaunay.tets.len()];
    let mut queue = VecDeque::new();
    for (id, tet) in delaunay.live_tets() {
        if tet
            .nodes
            .iter()
            .any(|&node| Delaunay::is_enclosing_node(node))
        {
            outside[id as usize] = true;
            queue.push_back(id);
        }
    }
    while let Some(id) = queue.pop_front() {
        let tet = delaunay.tets[id as usize];
        for opposite in 0..4 {
            let Some(next) = tet.neighbors[opposite] else {
                continue;
            };
            if outside[next as usize]
                || delaunay.tets[next as usize].removed
                || !delaunay.tets[next as usize].neighbors.contains(&Some(id))
            {
                continue;
            }
            let key = face_key(FACES[opposite].map(|i| tet.nodes[i]));
            if !surface_keys.contains(&key) {
                outside[next as usize] = true;
                queue.push_back(next);
            }
        }
    }
    (0..delaunay.tets.len())
        .map(|id| {
            let tet = &delaunay.tets[id];
            !tet.removed
                && !outside[id]
                && !tet
                    .nodes
                    .iter()
                    .any(|&node| Delaunay::is_enclosing_node(node))
        })
        .collect()
}

fn classify_appended(
    delaunay: &Delaunay,
    inside: &mut Vec<bool>,
    first_new: usize,
    surface_keys: &BTreeSet<[u32; 3]>,
) {
    inside.resize(delaunay.tets.len(), false);
    let mut known = vec![false; delaunay.tets.len() - first_new];
    let (old, new) = inside.split_at_mut(first_new);
    crate::par::for_chunks_mut2(new, &mut known, 1024, |start, new, known| {
        for (id, (inside, known)) in (first_new + start..).zip(new.iter_mut().zip(known)) {
            let tet = delaunay.tets[id];
            for opposite in 0..4 {
                let seed = match tet.neighbors[opposite] {
                    None => Some(false),
                    Some(next)
                        if (next as usize) < first_new && !delaunay.tets[next as usize].removed =>
                    {
                        Some(old[next as usize])
                    }
                    _ => None,
                };
                let key = face_key(FACES[opposite].map(|i| tet.nodes[i]));
                if let Some(seed) = seed.filter(|_| !surface_keys.contains(&key)) {
                    *inside = seed;
                    *known = true;
                    break;
                }
            }
        }
    });
    if !known.contains(&false) {
        return;
    }
    let mut queue: VecDeque<_> = (first_new as u32..delaunay.tets.len() as u32)
        .filter(|&id| known[id as usize - first_new])
        .collect();
    while let Some(id) = queue.pop_front() {
        let tet = delaunay.tets[id as usize];
        for opposite in 0..4 {
            let Some(next) = tet.neighbors[opposite] else {
                continue;
            };
            let next = next as usize;
            let key = face_key(FACES[opposite].map(|i| tet.nodes[i]));
            if next < first_new || known[next - first_new] || surface_keys.contains(&key) {
                continue;
            }
            inside[next] = inside[id as usize];
            known[next - first_new] = true;
            queue.push_back(next as u32);
        }
    }
    if known.contains(&false) {
        *inside = full_inside(delaunay, surface_keys);
    }
}

/// Pushes the bad inside tetrahedra of `ids` as one run in queue order.
fn enqueue(
    queue: &mut Vec<QueueEntry>,
    delaunay: &Delaunay,
    inside: &[bool],
    ids: Range<usize>,
    h: &(impl Fn(Point) -> f64 + Sync),
    b: f64,
) {
    let first = ids.start;
    let mut entries = vec![None; ids.len()];
    crate::par::for_chunks_mut(&mut entries, 1024, |start, entries| {
        for (id, entry) in (first + start..).zip(entries) {
            let tet = delaunay.tets[id];
            if tet.removed
                || !inside[id]
                || tet
                    .nodes
                    .iter()
                    .any(|&node| Delaunay::is_enclosing_node(node))
            {
                continue;
            }
            *entry = tet_metric(&delaunay.nodes, tet.nodes)
                .filter(|metric| is_bad(metric, h, b))
                .map(|metric| QueueEntry {
                    id: id as u32,
                    nodes: tet.nodes,
                    radius: metric.radius,
                });
        }
    });
    let mut entries: Vec<_> = entries.into_iter().flatten().collect();
    entries.sort_unstable_by(|a, b| b.cmp(a));
    queue.extend(entries);
}

enum Step {
    Skip,
    Good,
    Split(usize),
    Serial(Point),
    Insert(Point, Vec<u32>, Vec<u32>),
}

#[allow(clippy::too_many_arguments)]
fn plan(
    entry: &QueueEntry,
    recovered: &Recovered,
    surface: &SurfaceCache,
    h: &impl Fn(Point) -> f64,
    geometry: &Geometry,
    bvh: &Bvh,
    b: f64,
    lo: Point,
    hi: Point,
) -> Step {
    let nodes = &recovered.delaunay.nodes;
    let Some(metric) = tet_metric(nodes, entry.nodes) else {
        return Step::Skip;
    };
    if !is_bad(&metric, h, b) {
        return Step::Good;
    }
    let (a, b_node) = metric.shortest;
    let locked = |node: u32| {
        matches!(
            recovered.locks[node as usize],
            Lock::Corner(_) | Lock::Edge(_) | Lock::Inner
        )
    };
    if locked(a)
        && locked(b_node)
        && metric.shortest_length < h(midpoint(nodes[a as usize], nodes[b_node as usize]))
    {
        return Step::Skip;
    }
    let encroached = encroaching_triangle(surface, metric.center);
    let finite = metric.center.iter().all(|x| x.is_finite());
    let in_bbox = finite && (0..3).all(|k| lo[k] <= metric.center[k] && metric.center[k] <= hi[k]);
    let outside = finite && bvh.winding_number(&geometry.mesh, metric.center) < 0.5;
    if encroached.is_some() || !in_bbox || outside {
        return match encroached.or_else(|| {
            nearest_triangle(recovered, &surface.centroids, geometry, bvh, metric.center)
        }) {
            Some(t) if !inner_triangle(&recovered.locks, recovered.boundary[t]) => Step::Split(t),
            _ => Step::Skip,
        };
    }
    recovered
        .delaunay
        .find_cavity(entry.id, metric.center, CAVITY, |face| {
            !surface.keys.contains(face)
        })
        .map_or(Step::Serial(metric.center), |(cavity, shell)| {
            Step::Insert(metric.center, cavity, shell)
        })
}

/// Refines bad inside tetrahedra without crossing recovered surface triangles.
pub fn refine(
    mut recovered: Recovered,
    h: impl Fn(Point) -> f64 + Sync,
    geometry: &Geometry,
    bvh: &Bvh,
    b: f64,
    max_points: usize,
) -> Refined {
    let initial: BTreeSet<_> = recovered.tets.iter().copied().map(tet_key).collect();
    let mut inside = vec![false; recovered.delaunay.tets.len()];
    for (id, tet) in recovered.delaunay.live_tets() {
        inside[id as usize] = !tet
            .nodes
            .iter()
            .any(|&node| Delaunay::is_enclosing_node(node))
            && initial.contains(&tet_key(tet.nodes));
    }
    let mut surface = SurfaceCache::new(&recovered);
    let mut queue = Vec::new();
    let all = 0..recovered.delaunay.tets.len();
    enqueue(&mut queue, &recovered.delaunay, &inside, all, &h, b);
    let mut skipped = BTreeSet::new();
    let mut interior_inserted = 0;
    let mut surface_inserted = 0;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for &p in recovered.delaunay.nodes.iter().skip(4) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }

    // Each round takes the bad tetrahedra in queue order. It keeps a tetrahedron when
    // it and its neighbors are outside the `CLAIM` rings around the earlier picks.
    // It plans the points in parallel on the same mesh, then inserts them in queue
    // order. A point whose cavity or cavity neighbors changed waits for the next
    // round. Thus the mesh does not depend on the thread count.
    let (mut claims, mut round) = (Vec::new(), 0);
    let mut full = false;
    while !full {
        let tets = &recovered.delaunay.tets;
        queue.sort_by(|a, b| b.cmp(a));
        round += 1;
        claims.resize(tets.len(), 0);
        let mut batch = Vec::new();
        let mut frontier = Vec::new();
        let mut near = vec![[u32::MAX; 5]; queue.len()];
        crate::par::for_chunks_mut(&mut near, 1024, |start, near| {
            for (entry, near) in queue[start..].iter().zip(near) {
                let current = &tets[entry.id as usize];
                if !current.removed
                    && current.nodes == entry.nodes
                    && inside[entry.id as usize]
                    && !skipped.contains(&tet_key(entry.nodes))
                {
                    near[0] = entry.id;
                    for (slot, id) in near[1..].iter_mut().zip(current.neighbors) {
                        *slot = id.unwrap_or(entry.id);
                    }
                }
            }
        });
        let mut near = near.into_iter();
        queue.retain(|entry| {
            let near = near.next().expect("each queue entry has a result");
            if near[0] == u32::MAX {
                return false;
            }
            if near.iter().any(|&id| claims[id as usize] == round) {
                return true;
            }
            frontier.clear();
            frontier.push(entry.id);
            claims[entry.id as usize] = round;
            let mut start = 0;
            for _ in 0..CLAIM {
                let end = frontier.len();
                for k in start..end {
                    for next in tets[frontier[k] as usize].neighbors.into_iter().flatten() {
                        if claims[next as usize] != round {
                            claims[next as usize] = round;
                            frontier.push(next);
                        }
                    }
                }
                start = end;
            }
            batch.push(*entry);
            false
        });
        if batch.is_empty() {
            break;
        }
        let mut steps: Vec<_> = (0..batch.len()).map(|_| Step::Good).collect();
        crate::par::for_chunks_mut(&mut steps, 16, |start, steps| {
            for (entry, step) in batch[start..].iter().zip(steps) {
                *step = plan(entry, &recovered, &surface, &h, geometry, bvh, b, lo, hi);
            }
        });
        let first_new = recovered.delaunay.tets.len();
        let mut steps = batch.iter().zip(steps);
        while let Some((entry, step)) = steps.next() {
            let key = tet_key(entry.nodes);
            match step {
                Step::Good => continue,
                Step::Skip => {
                    skipped.insert(key);
                    continue;
                }
                _ if interior_inserted + surface_inserted >= max_points => {
                    recovered.warnings.push(format!(
                        "Refinement stopped at the maximum of {} inserted points; bad tetrahedra remain.",
                        group(max_points)
                    ));
                    full = true;
                    break;
                }
                Step::Split(t) => {
                    if recovered.delaunay.tets[entry.id as usize].removed {
                        continue;
                    }
                    let remaining = max_points - interior_inserted - surface_inserted;
                    let parent = recovered.boundary[t];
                    let Some(inserted) =
                        split_recovered_face(&mut recovered, t, geometry, &surface.keys, remaining)
                    else {
                        skipped.insert(key);
                        continue;
                    };
                    surface_inserted += inserted;
                    surface.split(&recovered, t, parent);
                    queue.extend(steps.by_ref().map(|(entry, _)| *entry));
                }
                Step::Serial(p) => {
                    if recovered.delaunay.tets[entry.id as usize].removed {
                        continue;
                    }
                    let expected = recovered.delaunay.nodes.len() as u32;
                    recovered.delaunay.walk_from(entry.id);
                    let id = recovered
                        .delaunay
                        .try_insert_with_constraints(p, |face| !surface.keys.contains(face));
                    if id != Some(expected) {
                        skipped.insert(key);
                        continue;
                    }
                    recovered.locks.push(Lock::Free);
                    interior_inserted += 1;
                }
                Step::Insert(p, cavity, shell) => {
                    let tets = &recovered.delaunay.tets;
                    if cavity
                        .iter()
                        .chain(&shell)
                        .any(|&id| tets[id as usize].removed)
                    {
                        queue.push(*entry);
                        continue;
                    }
                    let expected = recovered.delaunay.nodes.len() as u32;
                    if recovered.delaunay.insert_cavity(p, cavity) != Some(expected) {
                        skipped.insert(key);
                        continue;
                    }
                    recovered.locks.push(Lock::Free);
                    interior_inserted += 1;
                }
            }
        }
        classify_appended(&recovered.delaunay, &mut inside, first_new, &surface.keys);
        let new = first_new..recovered.delaunay.tets.len();
        enqueue(&mut queue, &recovered.delaunay, &inside, new, &h, b);
    }

    inside = full_inside(&recovered.delaunay, &surface.keys);
    let mut used = vec![false; recovered.delaunay.nodes.len()];
    for (id, tet) in recovered.delaunay.live_tets() {
        if inside[id as usize]
            && !tet
                .nodes
                .iter()
                .any(|&node| Delaunay::is_enclosing_node(node))
        {
            for node in tet.nodes {
                used[node as usize] = true;
            }
        }
    }
    for tri in &recovered.boundary {
        for &node in tri {
            used[node as usize] = true;
        }
    }
    let mut remap = vec![u32::MAX; used.len()];
    let mut nodes = Vec::new();
    let mut locks = Vec::new();
    for (old, &used) in used.iter().enumerate() {
        if used {
            remap[old] = nodes.len() as u32;
            nodes.push(recovered.delaunay.nodes[old]);
            locks.push(recovered.locks[old]);
        }
    }
    let tets = recovered
        .delaunay
        .live_tets()
        .filter(|(id, tet)| {
            inside[*id as usize]
                && !tet
                    .nodes
                    .iter()
                    .any(|&node| Delaunay::is_enclosing_node(node))
        })
        .map(|(_, tet)| tet.nodes.map(|node| remap[node as usize]))
        .collect();
    let boundary = recovered
        .boundary
        .into_iter()
        .map(|tri| tri.map(|node| remap[node as usize]))
        .collect();
    Refined {
        nodes,
        locks,
        tets,
        boundary,
        face_ids: recovered.face_ids,
        warnings: recovered.warnings,
        interior_inserted,
        surface_inserted,
    }
}

/// Best-effort result of separating non-adjacent geometric features.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeatureSeparationReport {
    pub inserted: usize,
    pub invalid_tets: usize,
    pub invalid_boundary_triangles: usize,
    pub missing_open_edges: usize,
}

type Connector = (u32, u32, Option<u32>);
type MeshEdge = (u32, u32);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct NodeFeatures {
    edges: BTreeSet<u32>,
    faces: BTreeSet<u32>,
}

struct FeatureChecker<'a> {
    geometry: &'a Geometry,
    corner_edges: Vec<BTreeSet<u32>>,
    corner_faces: Vec<BTreeSet<u32>>,
    edge_ends: Vec<[Option<u32>; 2]>,
    face_vertices: Vec<BTreeSet<u32>>,
    /// First infill face id, `u32::MAX` without infill. A part face and an infill face never
    /// conflict, because a wall tetrahedron joins them.
    interface: u32,
    source: Option<&'a Imprint>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct FeatureScan {
    invalid_tets: usize,
    invalid_boundary_triangles: usize,
    missing_open_edges: usize,
    connectors: HashMap<Connector, usize>,
    mesh_edges: HashMap<MeshEdge, usize>,
    boundary_faces: BTreeMap<[u32; 3], BTreeMap<u32, usize>>,
    features: Vec<Option<NodeFeatures>>,
    locks: Vec<Lock>,
    open_edges: BTreeMap<u32, BTreeSet<MeshEdge>>,
}

#[derive(Default)]
struct ElementContribution {
    invalid: bool,
    connectors: HashMap<Connector, usize>,
    mesh_edges: HashMap<MeshEdge, usize>,
}

impl FeatureScan {
    fn residual(&self) -> usize {
        self.invalid_tets + self.invalid_boundary_triangles + self.missing_open_edges
    }

    fn merge(&mut self, other: Self) {
        self.invalid_tets += other.invalid_tets;
        self.invalid_boundary_triangles += other.invalid_boundary_triangles;
        for (connector, count) in other.connectors {
            *self.connectors.entry(connector).or_default() += count;
        }
        for (edge, count) in other.mesh_edges {
            *self.mesh_edges.entry(edge).or_default() += count;
        }
    }

    fn apply_contribution(
        &mut self,
        checker: &FeatureChecker,
        contribution: &ElementContribution,
        add: bool,
    ) {
        for (&connector, &count) in &contribution.connectors {
            change_hash_count(&mut self.connectors, connector, count, add);
        }
        for (&edge, &count) in &contribution.mesh_edges {
            self.apply_mesh_edge(checker, edge, count, add);
        }
    }

    fn apply_tet(
        &mut self,
        checker: &FeatureChecker,
        contribution: &ElementContribution,
        add: bool,
    ) {
        if contribution.invalid {
            if add {
                self.invalid_tets += 1;
            } else {
                self.invalid_tets -= 1;
            }
        }
        self.apply_contribution(checker, contribution, add);
    }

    fn apply_boundary(
        &mut self,
        checker: &FeatureChecker,
        contribution: &ElementContribution,
        add: bool,
    ) {
        if contribution.invalid {
            if add {
                self.invalid_boundary_triangles += 1;
            } else {
                self.invalid_boundary_triangles -= 1;
            }
        }
        self.apply_contribution(checker, contribution, add);
    }

    fn apply_mesh_edge(
        &mut self,
        checker: &FeatureChecker,
        edge: MeshEdge,
        count: usize,
        add: bool,
    ) {
        let previous = self.mesh_edges.get(&edge).copied().unwrap_or(0);
        change_hash_count(&mut self.mesh_edges, edge, count, add);
        if add && previous == 0 {
            for (&target, edges) in &mut self.open_edges {
                if on_target_feature(checker.geometry, &self.locks, edge.0, edge.1, target)
                    && edges.insert(edge)
                {
                    change_hash_count(
                        &mut self.connectors,
                        (edge.0, edge.1, Some(target)),
                        1,
                        true,
                    );
                }
            }
        } else if !add && previous == count {
            for (&target, edges) in &mut self.open_edges {
                if edges.remove(&edge) {
                    change_hash_count(
                        &mut self.connectors,
                        (edge.0, edge.1, Some(target)),
                        1,
                        false,
                    );
                }
            }
        }
    }

    fn satisfy_open_edge(&mut self, target: u32) {
        let Some(edges) = self.open_edges.remove(&target) else {
            return;
        };
        self.missing_open_edges -= 1;
        for (a, b) in edges {
            change_hash_count(&mut self.connectors, (a, b, Some(target)), 1, false);
        }
    }

    fn update(&mut self, checker: &FeatureChecker, change: &FeatureChange) {
        for tet in &change.removed_tets {
            let contribution = checker.tet_contribution(&self.features, tet, &self.boundary_faces);
            self.apply_tet(checker, &contribution, false);
        }
        for &(tri, face) in &change.removed_boundary {
            let contribution = checker.boundary_contribution(&self.features, &tri, face);
            self.apply_boundary(checker, &contribution, false);
        }
        for &(tri, face) in &change.removed_boundary {
            let key = face_key(tri);
            let empty = {
                let faces = self
                    .boundary_faces
                    .get_mut(&key)
                    .expect("missing boundary face contribution");
                change_count(faces, face, 1, false);
                faces.is_empty()
            };
            if empty {
                self.boundary_faces.remove(&key);
            }
        }

        self.features.push(checker.features(change.lock));
        self.locks.push(change.lock);
        for &(tri, face) in &change.added_boundary {
            *self
                .boundary_faces
                .entry(face_key(tri))
                .or_default()
                .entry(face)
                .or_default() += 1;
        }
        for &(tri, face) in &change.added_boundary {
            let contribution = checker.boundary_contribution(&self.features, &tri, face);
            self.apply_boundary(checker, &contribution, true);
        }
        for tet in &change.added_tets {
            let contribution = checker.tet_contribution(&self.features, tet, &self.boundary_faces);
            self.apply_tet(checker, &contribution, true);
        }
        if let Lock::Edge(target) = change.lock
            && self.open_edges.contains_key(&target)
            && checker.strict_interior(
                std::slice::from_ref(&change.point),
                std::slice::from_ref(&change.lock),
                target,
            )
        {
            self.satisfy_open_edge(target);
        }
    }
}

impl<'a> FeatureChecker<'a> {
    fn new(geometry: &'a Geometry) -> Self {
        let corners: BTreeMap<u32, usize> = geometry
            .vertices
            .iter()
            .enumerate()
            .map(|(c, vertex)| (vertex.point, c))
            .collect();
        let mut corner_edges = vec![BTreeSet::new(); geometry.vertices.len()];
        let edge_ends: Vec<_> = geometry
            .edges
            .iter()
            .map(|edge| [edge.points.first().copied(), edge.points.last().copied()])
            .collect();
        for (e, ends) in edge_ends.iter().enumerate() {
            for point in ends.iter().flatten() {
                if let Some(&c) = corners.get(point) {
                    corner_edges[c].insert(e as u32);
                }
            }
        }
        let face_vertices: Vec<_> = geometry
            .faces
            .iter()
            .map(|face| {
                face.triangles
                    .iter()
                    .filter_map(|&t| geometry.mesh.triangles.get(t as usize))
                    .flat_map(|tri| tri.iter().copied())
                    .collect()
            })
            .collect();
        let mut corner_faces = vec![BTreeSet::new(); geometry.vertices.len()];
        for (f, vertices) in face_vertices.iter().enumerate() {
            for vertex in vertices {
                if let Some(&c) = corners.get(vertex) {
                    corner_faces[c].insert(f as u32);
                }
            }
        }
        Self {
            geometry,
            corner_edges,
            corner_faces,
            edge_ends,
            face_vertices,
            interface: u32::MAX,
            source: None,
        }
    }

    /// Checks the features of the source geometry: a zone boundary is a face node of its source face.
    fn with_source(mut self, source: Option<&'a Imprint>) -> Self {
        if let Some(imprint) = source {
            let count = imprint
                .face_root
                .iter()
                .max()
                .map_or(0, |&f| f as usize + 1);
            let mut faces = vec![BTreeSet::new(); count];
            for (f, vertices) in self.face_vertices.iter().enumerate() {
                faces[imprint.face_root[f] as usize].extend(vertices);
            }
            self.face_vertices = faces;
        }
        self.source = source;
        self
    }

    fn shells_differ(&self, a: u32, b: u32) -> bool {
        is_interface(a, self.interface) != is_interface(b, self.interface)
    }

    fn edges_adjacent(&self, a: u32, b: u32) -> bool {
        let shell = |e: u32| {
            self.geometry
                .edges
                .get(e as usize)
                .and_then(|e| e.faces.first())
        };
        a == b
            || shell(a)
                .zip(shell(b))
                .is_some_and(|(&f, &g)| self.shells_differ(f, g))
            || self.source.is_some_and(|imprint| {
                [a, b]
                    .iter()
                    .any(|&e| matches!(imprint.edge_root[e as usize], Lock::Face(_)))
            })
            || self
                .edge_ends
                .get(a as usize)
                .zip(self.edge_ends.get(b as usize))
                .is_some_and(|(a, b)| {
                    a.iter()
                        .flatten()
                        .any(|v| b.iter().flatten().any(|w| v == w))
                })
    }

    fn faces_adjacent(&self, a: u32, b: u32) -> bool {
        let root = |f: u32| {
            self.source
                .map_or(f, |imprint| imprint.face_root[f as usize])
        };
        if self.shells_differ(a, b) {
            return true;
        }
        let (a, b) = (root(a), root(b));
        a == b
            || self
                .face_vertices
                .get(a as usize)
                .zip(self.face_vertices.get(b as usize))
                .is_some_and(|(a, b)| !a.is_disjoint(b))
    }

    fn features(&self, lock: Lock) -> Option<NodeFeatures> {
        match lock {
            Lock::Inner => None,
            Lock::Free => Some(NodeFeatures::default()),
            Lock::Corner(c) => Some(NodeFeatures {
                edges: self.corner_edges.get(c as usize)?.clone(),
                faces: self.corner_faces.get(c as usize)?.clone(),
            }),
            Lock::Edge(e) => {
                let edge = self.geometry.edges.get(e as usize)?;
                Some(NodeFeatures {
                    edges: BTreeSet::from([e]),
                    faces: edge.faces.iter().copied().collect(),
                })
            }
            Lock::Face(f) => Some(NodeFeatures {
                edges: BTreeSet::new(),
                faces: BTreeSet::from([f]),
            }),
        }
    }

    fn conflict(&self, a: &NodeFeatures, b: &NodeFeatures, extra_faces: &BTreeSet<u32>) -> bool {
        a.edges
            .iter()
            .any(|&e| b.edges.iter().any(|&f| !self.edges_adjacent(e, f)))
            || a.faces.union(extra_faces).any(|&f| {
                b.faces
                    .union(extra_faces)
                    .any(|&g| !self.faces_adjacent(f, g))
            })
    }

    fn element_conflicts(
        &self,
        element: &[u32],
        features: &[Option<NodeFeatures>],
        extra_faces: &BTreeSet<u32>,
        connectors: &mut HashMap<Connector, usize>,
    ) -> bool {
        let mut invalid = false;
        for i in 0..element.len() {
            for j in i + 1..element.len() {
                let (a, b) = (element[i], element[j]);
                if a == b {
                    continue;
                }
                let (Some(a_features), Some(b_features)) = (
                    features.get(a as usize).and_then(Option::as_ref),
                    features.get(b as usize).and_then(Option::as_ref),
                ) else {
                    continue;
                };
                if self.conflict(a_features, b_features, extra_faces) {
                    change_hash_count(connectors, (a.min(b), a.max(b), None), 1, true);
                    invalid = true;
                }
            }
        }
        invalid
    }

    fn tet_contribution(
        &self,
        features: &[Option<NodeFeatures>],
        tet: &[u32; 4],
        boundary_faces: &BTreeMap<[u32; 3], BTreeMap<u32, usize>>,
    ) -> ElementContribution {
        let mut contribution = ElementContribution::default();
        for i in 0..4 {
            for j in i + 1..4 {
                if tet[i] != tet[j] {
                    change_hash_count(
                        &mut contribution.mesh_edges,
                        (tet[i].min(tet[j]), tet[i].max(tet[j])),
                        1,
                        true,
                    );
                }
            }
        }
        let mut extra_faces = BTreeSet::new();
        for face in FACES {
            if let Some(faces) = boundary_faces.get(&face_key(face.map(|i| tet[i]))) {
                extra_faces.extend(faces.keys().copied());
            }
        }
        contribution.invalid =
            self.element_conflicts(tet, features, &extra_faces, &mut contribution.connectors);
        contribution
    }

    fn boundary_contribution(
        &self,
        features: &[Option<NodeFeatures>],
        tri: &[u32; 3],
        face: u32,
    ) -> ElementContribution {
        let mut contribution = ElementContribution::default();
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            if a != b {
                change_hash_count(&mut contribution.mesh_edges, (a.min(b), a.max(b)), 1, true);
            }
        }
        contribution.invalid = self.element_conflicts(
            tri,
            features,
            &BTreeSet::from([face]),
            &mut contribution.connectors,
        );
        contribution
    }

    fn strict_interior(&self, nodes: &[Point], locks: &[Lock], edge: u32) -> bool {
        let Some(polyline) = self.geometry.edges.get(edge as usize) else {
            return false;
        };
        nodes.iter().zip(locks).any(|(&p, &lock)| {
            lock == Lock::Edge(edge) && arc_position(polyline, &self.geometry.mesh.vertices, p)
        })
    }

    fn scan(&self, refined: &Refined) -> FeatureScan {
        let features: Vec<_> = refined
            .locks
            .iter()
            .map(|&lock| self.features(lock))
            .collect();
        let mut boundary_faces: BTreeMap<[u32; 3], BTreeMap<u32, usize>> = BTreeMap::new();
        for (tri, &face) in refined.boundary.iter().zip(&refined.face_ids) {
            *boundary_faces
                .entry(face_key(*tri))
                .or_default()
                .entry(face)
                .or_default() += 1;
        }
        let mut scan = crate::par::map_reduce(
            refined.tets.len(),
            4096,
            |range| {
                let mut local = FeatureScan::default();
                for tet in &refined.tets[range] {
                    for i in 0..4 {
                        for j in i + 1..4 {
                            if tet[i] != tet[j] {
                                change_hash_count(
                                    &mut local.mesh_edges,
                                    (tet[i].min(tet[j]), tet[i].max(tet[j])),
                                    1,
                                    true,
                                );
                            }
                        }
                    }
                    let mut extra_faces = BTreeSet::new();
                    for face in FACES {
                        if let Some(faces) = boundary_faces.get(&face_key(face.map(|i| tet[i]))) {
                            extra_faces.extend(faces.keys().copied());
                        }
                    }
                    if self.element_conflicts(tet, &features, &extra_faces, &mut local.connectors) {
                        local.invalid_tets += 1;
                    }
                }
                local
            },
            |mut a, b| {
                a.merge(b);
                a
            },
        )
        .unwrap_or_default();
        scan.features = features;
        scan.locks.clone_from(&refined.locks);
        scan.boundary_faces = boundary_faces;
        for (tri, &face) in refined.boundary.iter().zip(&refined.face_ids) {
            let contribution = self.boundary_contribution(&scan.features, tri, face);
            scan.apply_boundary(self, &contribution, true);
        }
        for (e, edge) in self.geometry.edges.iter().enumerate() {
            let target = e as u32;
            let corners = refined
                .locks
                .iter()
                .filter(|&&lock| match lock {
                    Lock::Corner(corner) => self
                        .corner_edges
                        .get(corner as usize)
                        .is_some_and(|edges| edges.contains(&target)),
                    _ => false,
                })
                .count();
            let present = corners > 1 || refined.locks.contains(&Lock::Edge(target));
            if !present
                || edge.points.first() == edge.points.last()
                || self.strict_interior(&refined.nodes, &refined.locks, target)
            {
                continue;
            }
            scan.missing_open_edges += 1;
            let edges: BTreeSet<_> = scan
                .mesh_edges
                .keys()
                .filter(|&&(a, b)| on_target_feature(self.geometry, &refined.locks, a, b, target))
                .copied()
                .collect();
            for &(a, b) in &edges {
                change_hash_count(&mut scan.connectors, (a, b, Some(target)), 1, true);
            }
            scan.open_edges.insert(target, edges);
        }
        scan
    }
}

fn on_target_feature(geometry: &Geometry, locks: &[Lock], a: u32, b: u32, target: u32) -> bool {
    let (Some(&Lock::Corner(ca)), Some(&Lock::Corner(cb))) =
        (locks.get(a as usize), locks.get(b as usize))
    else {
        return feature_edge(geometry, locks, a, b) == Some(target);
    };
    let (Some(a), Some(b), Some(edge)) = (
        geometry.vertices.get(ca as usize),
        geometry.vertices.get(cb as usize),
        geometry.edges.get(target as usize),
    ) else {
        return false;
    };
    let ends = [edge.points.first(), edge.points.last()];
    ends.contains(&Some(&a.point)) && ends.contains(&Some(&b.point))
}

fn arc_position(edge: &crate::geometry::Edge, vertices: &[Point], p: Point) -> bool {
    let mut best = (f64::INFINITY, 0.0);
    let mut base = 0.0;
    for segment in edge.points.windows(2) {
        let (Some(&a), Some(&b)) = (
            vertices.get(segment[0] as usize),
            vertices.get(segment[1] as usize),
        ) else {
            return false;
        };
        let d = sub(b, a);
        let length2 = dot(d, d);
        if length2 > 0.0 && length2.is_finite() {
            let t = (dot(sub(p, a), d) / length2).clamp(0.0, 1.0);
            let q = [0, 1, 2].map(|k| a[k] + t * d[k]);
            let distance = distance2(p, q);
            if distance.total_cmp(&best.0).is_lt() {
                best = (distance, base + t * length2.sqrt());
            }
            base += length2.sqrt();
        }
    }
    best.0.is_finite() && best.1 > 0.0 && best.1 < base
}

fn valid_child_triangle(parent: [Point; 3], child: [Point; 3]) -> bool {
    let normal = cross(sub(parent[1], parent[0]), sub(parent[2], parent[0]));
    let child_normal = cross(sub(child[1], child[0]), sub(child[2], child[0]));
    dot(normal, normal) > 0.0
        && dot(normal, child_normal).is_finite()
        && dot(normal, child_normal) > 0.0
}

struct FeatureChange {
    point: Point,
    lock: Lock,
    removed_tets: Vec<[u32; 4]>,
    added_tets: Vec<[u32; 4]>,
    removed_boundary: Vec<([u32; 3], u32)>,
    added_boundary: Vec<([u32; 3], u32)>,
}

/// Splits all incident elements, or returns without changing the mesh.
fn bisect_feature_edge(
    refined: &mut Refined,
    geometry: &Geometry,
    a: u32,
    b: u32,
    target: Option<u32>,
) -> Option<FeatureChange> {
    if a == b
        || refined.locks.len() != refined.nodes.len()
        || refined.boundary.len() != refined.face_ids.len()
    {
        return None;
    }
    let (&pa, &pb) = (
        refined.nodes.get(a as usize)?,
        refined.nodes.get(b as usize)?,
    );
    let middle = midpoint(pa, pb);
    let tet_ids: Vec<_> = refined
        .tets
        .iter()
        .enumerate()
        .filter(|(_, tet)| tet.contains(&a) && tet.contains(&b))
        .map(|(i, _)| i)
        .collect();
    let tri_ids: Vec<_> = refined
        .boundary
        .iter()
        .enumerate()
        .filter(|(_, tri)| tri.contains(&a) && tri.contains(&b))
        .map(|(i, _)| i)
        .collect();
    if tri_ids
        .iter()
        .any(|&t| inner_triangle(&refined.locks, refined.boundary[t]))
    {
        return None;
    }
    if tet_ids.is_empty() && tri_ids.is_empty() {
        return None;
    }
    let surface = !tri_ids.is_empty();
    let (point, lock) = if !surface {
        (middle, Lock::Free)
    } else if let Some(edge) = target.or_else(|| feature_edge(geometry, &refined.locks, a, b)) {
        (project_feature(geometry, middle, edge)?, Lock::Edge(edge))
    } else {
        let face = refined.face_ids[tri_ids[0]];
        if tri_ids.iter().any(|&t| refined.face_ids[t] != face) {
            return None;
        }
        (project_face(geometry, middle, face)?, Lock::Face(face))
    };
    if !point.iter().all(|x| x.is_finite())
        || point == pa
        || point == pb
        || refined.nodes.contains(&point)
    {
        return None;
    }
    let m = u32::try_from(refined.nodes.len()).ok()?;
    let position = |node| {
        if node == m {
            Some(point)
        } else {
            refined.nodes.get(node as usize).copied()
        }
    };
    let mut tet_replacements = BTreeMap::new();
    for &id in &tet_ids {
        let tet = refined.tets[id];
        let mut unique = tet.to_vec();
        unique.sort_unstable();
        unique.dedup();
        if unique.len() != 4 {
            return None;
        }
        let i = tet.iter().position(|&v| v == a)?;
        let j = tet.iter().position(|&v| v == b)?;
        let rest: Vec<_> = (0..4).filter(|&k| k != i && k != j).collect();
        let mut order = [i, j, rest[0], rest[1]];
        let inversions = (0..4)
            .flat_map(|i| (i + 1..4).map(move |j| (i, j)))
            .filter(|&(i, j)| order[i] > order[j])
            .count();
        if inversions % 2 == 1 {
            order.swap(2, 3);
        }
        let oriented = order.map(|k| tet[k]);
        let children = [
            [oriented[0], m, oriented[2], oriented[3]],
            [m, oriented[1], oriented[2], oriented[3]],
        ];
        if children.into_iter().any(|child| {
            let points = child.map(|node| position(node).unwrap_or([f64::NAN; 3]));
            let v = volume(points);
            !v.is_finite() || v <= 0.0
        }) {
            return None;
        }
        tet_replacements.insert(id, children);
    }
    let mut tri_replacements = BTreeMap::new();
    for &id in &tri_ids {
        let tri = refined.boundary[id];
        let &c = tri.iter().find(|&&v| v != a && v != b)?;
        if tri.iter().copied().collect::<BTreeSet<_>>().len() != 3 {
            return None;
        }
        let forward = (0..3).any(|k| tri[k] == a && tri[(k + 1) % 3] == b);
        let children = if forward {
            [[a, m, c], [m, b, c]]
        } else {
            [[b, m, c], [m, a, c]]
        };
        let parent = tri.map(|node| position(node).unwrap_or([f64::NAN; 3]));
        if children.into_iter().any(|child| {
            !valid_child_triangle(
                parent,
                child.map(|node| position(node).unwrap_or([f64::NAN; 3])),
            )
        }) {
            return None;
        }
        tri_replacements.insert(id, children);
    }
    let mut change = FeatureChange {
        point,
        lock,
        removed_tets: tet_ids.iter().map(|&id| refined.tets[id]).collect(),
        removed_boundary: tri_ids
            .iter()
            .map(|&id| (refined.boundary[id], refined.face_ids[id]))
            .collect(),
        added_tets: vec![],
        added_boundary: vec![],
    };
    let mut tets = Vec::with_capacity(refined.tets.len() + tet_ids.len());
    for (i, &tet) in refined.tets.iter().enumerate() {
        if let Some(children) = tet_replacements.get(&i) {
            tets.extend_from_slice(children);
            change.added_tets.extend_from_slice(children);
        } else {
            tets.push(tet);
        }
    }
    let mut boundary = Vec::with_capacity(refined.boundary.len() + tri_ids.len());
    let mut face_ids = Vec::with_capacity(refined.face_ids.len() + tri_ids.len());
    for (i, &tri) in refined.boundary.iter().enumerate() {
        if let Some(children) = tri_replacements.get(&i) {
            boundary.extend_from_slice(children);
            face_ids.extend_from_slice(&[refined.face_ids[i]; 2]);
            change
                .added_boundary
                .extend(children.map(|tri| (tri, refined.face_ids[i])));
        } else {
            boundary.push(tri);
            face_ids.push(refined.face_ids[i]);
        }
    }
    refined.nodes.push(point);
    refined.locks.push(lock);
    refined.tets = tets;
    refined.boundary = boundary;
    refined.face_ids = face_ids;
    if surface {
        refined.surface_inserted += 1;
    } else {
        refined.interior_inserted += 1;
    }
    Some(change)
}

/// Splits the longest interior edge of each tet below `theta` with no node that smoothing can
/// move. Returns whether a split was made.
pub(crate) fn split_fixed_slivers(refined: &mut Refined, geometry: &Geometry, theta: f64) -> bool {
    let fixed = |lock: Lock| matches!(lock, Lock::Inner | Lock::Corner(_));
    let on_boundary: BTreeSet<[u32; 2]> = refined
        .boundary
        .iter()
        .flat_map(|t| [0, 1, 2].map(|k| [t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])]))
        .collect();
    let edges: Vec<[u32; 2]> = refined
        .tets
        .iter()
        .filter(|tet| {
            tet.iter().all(|&node| fixed(refined.locks[node as usize]))
                && super::quality::dihedral_angles(tet.map(|node| refined.nodes[node as usize]))
                    .into_iter()
                    .any(|angle| angle < theta)
        })
        .filter_map(|tet| {
            [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]
                .into_iter()
                .map(|[i, j]| [tet[i].min(tet[j]), tet[i].max(tet[j])])
                .filter(|edge| !on_boundary.contains(edge))
                .max_by(|x, y| {
                    let length = |[a, b]: [u32; 2]| {
                        distance2(refined.nodes[a as usize], refined.nodes[b as usize])
                    };
                    length(*x).total_cmp(&length(*y))
                })
        })
        .collect();
    let mut split = false;
    for [a, b] in edges {
        split |= bisect_feature_edge(refined, geometry, a, b, None).is_some();
    }
    split
}

pub(crate) fn edge_conflicts(
    geometry: &Geometry,
    locks: &[Lock],
    edge: [u32; 2],
    face: u32,
) -> bool {
    let checker = FeatureChecker::new(geometry);
    let features = edge.map(|node| checker.features(locks[node as usize]));
    checker.element_conflicts(
        &[0, 1],
        &features,
        &BTreeSet::from([face]),
        &mut HashMap::new(),
    )
}

/// `u32::MAX` is both "no interface" and the id of inner triangles.
pub(super) fn is_interface(id: u32, interface: u32) -> bool {
    interface != u32::MAX && id >= interface
}

/// Separates non-adjacent features by deterministic longest-edge bisection.
/// On a stall or exhausted budget, retains the best-effort mesh and records all residuals.
pub fn separate_features(
    refined: &mut Refined,
    geometry: &Geometry,
    source: Option<&Imprint>,
    interface: u32,
    max_points: usize,
) -> FeatureSeparationReport {
    separate_features_impl(refined, geometry, source, interface, max_points, |_, _| {})
}

fn separate_features_impl(
    refined: &mut Refined,
    geometry: &Geometry,
    source: Option<&Imprint>,
    interface: u32,
    max_points: usize,
    mut after_insertion: impl FnMut(&Refined, &FeatureScan),
) -> FeatureSeparationReport {
    let checker = FeatureChecker {
        interface,
        ..FeatureChecker::new(geometry).with_source(source)
    };
    let mut scan = checker.scan(refined);
    let mut inserted = 0;
    let mut failed = BTreeSet::new();
    let mut stop = None;
    while scan.residual() > 0 {
        if inserted >= max_points {
            stop = Some(format!(
                "insertion budget {} was reached",
                group(max_points)
            ));
            break;
        }
        let mut candidates: Vec<_> = scan.connectors.keys().copied().collect();
        candidates.sort_by(|&(a, b, target), &(c, d, other_target)| {
            let length = |x, y| {
                refined
                    .nodes
                    .get(x as usize)
                    .zip(refined.nodes.get(y as usize))
                    .map_or(f64::INFINITY, |(&p, &q)| distance2(p, q))
            };
            length(c, d)
                .total_cmp(&length(a, b))
                .then_with(|| (a, b, target).cmp(&(c, d, other_target)))
        });
        let mut success = false;
        for (a, b, target) in candidates {
            if failed.contains(&(a, b, target)) {
                continue;
            }
            if let Some(change) = bisect_feature_edge(refined, geometry, a, b, target) {
                inserted += 1;
                failed.clear();
                scan.update(&checker, &change);
                after_insertion(refined, &scan);
                success = true;
                break;
            }
            failed.insert((a, b, target));
        }
        if !success {
            stop = Some("no valid bisection can make progress".to_string());
            break;
        }
    }
    let report = FeatureSeparationReport {
        inserted,
        invalid_tets: scan.invalid_tets,
        invalid_boundary_triangles: scan.invalid_boundary_triangles,
        missing_open_edges: scan.missing_open_edges,
    };
    if let Some(reason) = stop {
        refined.warnings.push(format!(
            "Feature separation stopped because {reason}: {}, {}, {}, {}.",
            plural(report.invalid_tets, "invalid tet"),
            plural(
                report.invalid_boundary_triangles,
                "invalid boundary triangle"
            ),
            plural(report.missing_open_edges, "missing open edge"),
            plural(inserted, "insertion"),
        ));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Edge, Face, Vertex};
    use crate::mesh::boundary_triangles;
    use crate::stl::Mesh;

    fn adjacency_geometry() -> Geometry {
        Geometry {
            mesh: Mesh {
                vertices: (0..8).map(|i| [i as f64, 0.0, 0.0]).collect(),
                triangles: vec![[0, 1, 2], [2, 3, 4], [5, 6, 7]],
            },
            triangle_face: vec![0, 1, 2],
            faces: vec![
                Face { triangles: vec![0] },
                Face { triangles: vec![1] },
                Face { triangles: vec![2] },
            ],
            edges: vec![
                Edge {
                    points: vec![0, 1],
                    faces: vec![0],
                },
                Edge {
                    points: vec![1, 3],
                    faces: vec![1],
                },
                Edge {
                    points: vec![5, 6],
                    faces: vec![2],
                },
            ],
            vertices: vec![Vertex { point: 1 }],
            smoothed_edges: Default::default(),
        }
    }

    #[test]
    fn feature_adjacency_includes_closure_endpoints_and_corner_only_faces() {
        let geometry = adjacency_geometry();
        let checker = FeatureChecker::new(&geometry);
        assert!(checker.edges_adjacent(0, 1));
        assert!(!checker.edges_adjacent(0, 2));
        assert!(checker.faces_adjacent(0, 1));
        assert!(!checker.faces_adjacent(0, 2));
    }

    #[test]
    fn corner_lock_expands_to_all_incident_features() {
        let geometry = adjacency_geometry();
        let checker = FeatureChecker::new(&geometry);
        let features = checker.features(Lock::Corner(0)).unwrap();
        assert_eq!(features.edges, BTreeSet::from([0, 1]));
        assert_eq!(features.faces, BTreeSet::from([0]));
    }

    fn conflict_geometry(surface: bool) -> Geometry {
        let mut vertices = if surface {
            vec![[-10.0, -10.0, 0.0], [10.0, -10.0, 0.0], [0.0, 10.0, 0.0]]
        } else {
            vec![]
        };
        vertices.extend([
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [1.0, 2.0, 0.0],
        ]);
        let first = vertices.len() - 4;
        Geometry {
            mesh: Mesh {
                vertices,
                triangles: if surface { vec![[0, 1, 2]] } else { vec![] },
            },
            triangle_face: if surface { vec![0] } else { vec![] },
            faces: if surface {
                vec![Face { triangles: vec![0] }]
            } else {
                vec![]
            },
            edges: vec![
                Edge {
                    points: vec![first as u32, first as u32 + 1, first as u32],
                    faces: vec![],
                },
                Edge {
                    points: vec![first as u32 + 2, first as u32 + 3, first as u32 + 2],
                    faces: vec![],
                },
            ],
            vertices: vec![],
            smoothed_edges: Default::default(),
        }
    }

    fn one_tet() -> Refined {
        let tets = vec![[0, 1, 2, 3]];
        Refined {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [1.0, 2.0, 0.0],
                [1.0, 0.5, 2.0],
            ],
            locks: vec![Lock::Edge(0), Lock::Edge(1), Lock::Free, Lock::Free],
            boundary: boundary_triangles(&tets),
            tets,
            face_ids: vec![0; 4],
            warnings: vec!["existing warning".to_string()],
            interior_inserted: 0,
            surface_inserted: 0,
        }
    }

    #[test]
    fn one_tet_conflict_is_repaired_atomically() {
        let geometry = conflict_geometry(true);
        let mut refined = one_tet();
        let report = separate_features(&mut refined, &geometry, None, u32::MAX, 1);
        assert_eq!(report.inserted, 1);
        assert_eq!(report.invalid_tets, 0);
        assert_eq!(report.invalid_boundary_triangles, 0);
        assert_eq!(report.missing_open_edges, 0);
        assert_eq!(refined.tets.len(), 2);
        assert_eq!(refined.boundary.len(), 6);
        assert_eq!(refined.face_ids, vec![0; 6]);
        assert_eq!(refined.locks[4], Lock::Face(0));
        assert!(
            refined
                .tets
                .iter()
                .all(|tet| volume(tet.map(|i| refined.nodes[i as usize])) > 0.0)
        );
        assert!(
            refined
                .tets
                .iter()
                .all(|tet| !(tet.contains(&0) && tet.contains(&1)))
        );
        assert_eq!(refined.warnings, ["existing warning"]);
        assert_eq!(refined.surface_inserted, 1);
    }

    #[test]
    fn shared_edge_split_is_conforming_and_conserves_volume() {
        let r = 3.0_f64.sqrt() / 2.0;
        let nodes = vec![
            [0.0, 0.0, 5.0],
            [0.0, 0.0, -5.0],
            [1.0, 0.0, 0.0],
            [-0.5, r, 0.0],
            [-0.5, -r, 0.0],
        ];
        let tets: Vec<_> = (0..3)
            .map(|i| {
                let mut tet = [0, 1, 2 + i, 2 + (i + 1) % 3];
                if volume(tet.map(|i| nodes[i as usize])) < 0.0 {
                    tet.swap(2, 3);
                }
                tet
            })
            .collect();
        let before: f64 = tets
            .iter()
            .map(|tet| volume(tet.map(|i| nodes[i as usize])))
            .sum();
        let mut refined = Refined {
            nodes,
            locks: vec![
                Lock::Edge(0),
                Lock::Edge(1),
                Lock::Free,
                Lock::Free,
                Lock::Free,
            ],
            boundary: boundary_triangles(&tets),
            tets,
            face_ids: vec![0; 6],
            warnings: vec![],
            interior_inserted: 0,
            surface_inserted: 0,
        };
        let geometry = conflict_geometry(false);
        let report = separate_features(&mut refined, &geometry, None, u32::MAX, 1);
        assert_eq!(report.inserted, 1);
        assert_eq!(report.invalid_tets, 0);
        assert_eq!(refined.tets.len(), 6);
        assert_eq!(refined.locks[5], Lock::Free);
        assert!(
            refined
                .tets
                .iter()
                .all(|tet| !(tet.contains(&0) && tet.contains(&1)))
        );
        let after: f64 = refined
            .tets
            .iter()
            .map(|tet| volume(tet.map(|i| refined.nodes[i as usize])))
            .sum();
        assert!((after - before).abs() < 1e-12 * before);
        assert_eq!(refined.boundary, boundary_triangles(&refined.tets));
        assert_eq!(refined.interior_inserted, 1);
    }

    fn open_chain_geometry() -> Geometry {
        Geometry {
            mesh: Mesh {
                vertices: vec![
                    [0.0, 0.0, 0.0],
                    [2.0, 0.0, 0.0],
                    [-1.0, -1.0, 0.0],
                    [1.0, -1.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [2.0, 1.0, 0.0],
                ],
                triangles: vec![[2, 3, 4], [3, 4, 5]],
            },
            triangle_face: vec![0, 1],
            faces: vec![Face { triangles: vec![0] }, Face { triangles: vec![1] }],
            edges: vec![Edge {
                points: vec![0, 1],
                faces: vec![],
            }],
            vertices: vec![Vertex { point: 0 }, Vertex { point: 1 }],
            smoothed_edges: Default::default(),
        }
    }

    #[test]
    fn endpoint_edge_lock_does_not_supply_open_feature_interior() {
        let geometry = open_chain_geometry();
        let mut refined = Refined {
            nodes: vec![[0.0, 0.0, 0.0]],
            locks: vec![Lock::Edge(0)],
            tets: vec![],
            boundary: vec![],
            face_ids: vec![],
            warnings: vec![],
            interior_inserted: 0,
            surface_inserted: 0,
        };
        let report = separate_features(&mut refined, &geometry, None, u32::MAX, 2);
        assert_eq!(report.missing_open_edges, 1);
        assert_eq!(report.inserted, 0);
        refined.nodes[0] = [1.0, 0.0, 0.0];
        refined.warnings.clear();
        assert_eq!(
            separate_features(&mut refined, &geometry, None, u32::MAX, 0).missing_open_edges,
            0
        );
        assert!(refined.warnings.is_empty());
    }

    #[test]
    fn feature_chain_bisection_preserves_locks_and_mixed_face_ids() {
        let geometry = open_chain_geometry();
        let mut refined = one_tet();
        refined.locks = vec![Lock::Corner(0), Lock::Corner(1), Lock::Free, Lock::Free];
        refined.warnings.clear();
        for (i, tri) in refined.boundary.iter().enumerate() {
            if face_key(*tri) == [0, 1, 3] {
                refined.face_ids[i] = 1;
            }
        }
        let scan = FeatureChecker::new(&geometry).scan(&refined);
        assert_eq!(scan.invalid_tets, 0);
        assert_eq!(scan.missing_open_edges, 1);
        let report = separate_features(&mut refined, &geometry, None, u32::MAX, 1);
        assert_eq!(report.inserted, 1);
        assert_eq!(report.missing_open_edges, 0);
        assert_eq!(report.invalid_tets, 0);
        assert_eq!(report.invalid_boundary_triangles, 0);
        assert_eq!(refined.locks[4], Lock::Edge(0));
        assert_eq!(refined.nodes[4], [1.0, 0.0, 0.0]);
        assert_eq!(refined.face_ids.iter().filter(|&&f| f == 0).count(), 4);
        assert_eq!(refined.face_ids.iter().filter(|&&f| f == 1).count(), 2);
        assert_eq!(refined.surface_inserted, 1);
    }

    #[test]
    fn missing_parallel_feature_uses_its_own_target_edge() {
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![
                    [0.0, 0.0, 0.0],
                    [2.0, 0.0, 0.0],
                    [1.0, -1.0, 0.0],
                    [1.0, 1.0, 0.0],
                    [-10.0, -10.0, 0.0],
                    [10.0, -10.0, 0.0],
                    [0.0, 10.0, 0.0],
                ],
                triangles: vec![[4, 5, 6]],
            },
            triangle_face: vec![0],
            faces: vec![Face { triangles: vec![0] }],
            edges: vec![
                Edge {
                    points: vec![0, 2, 1],
                    faces: vec![],
                },
                Edge {
                    points: vec![0, 3, 1],
                    faces: vec![],
                },
            ],
            vertices: vec![Vertex { point: 0 }, Vertex { point: 1 }],
            smoothed_edges: Default::default(),
        };
        let mut refined = one_tet();
        refined.locks = vec![Lock::Corner(0), Lock::Corner(1), Lock::Free, Lock::Free];
        refined.warnings.clear();
        refined.nodes.push([1.0, -1.0, 0.0]);
        refined.locks.push(Lock::Edge(0));
        assert_eq!(feature_edge(&geometry, &refined.locks, 0, 1), Some(0));
        let scan = FeatureChecker::new(&geometry).scan(&refined);
        assert_eq!(scan.missing_open_edges, 1);
        assert!(scan.connectors.contains_key(&(0, 1, Some(1))));

        let report = separate_features(&mut refined, &geometry, None, u32::MAX, 1);
        assert_eq!(report.inserted, 1);
        assert_eq!(report.missing_open_edges, 0);
        assert_eq!(report.invalid_tets, 0);
        assert_eq!(report.invalid_boundary_triangles, 0);
        assert_eq!(refined.locks[5], Lock::Edge(1));
        assert_eq!(refined.nodes[5], [0.5, 0.5, 0.0]);
        assert!(refined.warnings.is_empty());
    }

    #[cfg(feature = "threads")]
    #[test]
    fn parallel_feature_scan_is_identical_with_one_and_four_threads() {
        let geometry = conflict_geometry(false);
        let checker = FeatureChecker::new(&geometry);
        let mut refined = one_tet();
        refined.tets = vec![refined.tets[0]; 20_480];
        refined.boundary.clear();
        refined.face_ids.clear();
        let scan = |threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| checker.scan(&refined))
        };
        assert_eq!(scan(1), scan(4));
    }

    #[test]
    fn incremental_open_edges_match_full_scan_after_every_insertion() {
        let mut refined = one_tet();
        refined.locks = vec![
            Lock::Corner(0),
            Lock::Corner(1),
            Lock::Corner(2),
            Lock::Free,
        ];
        refined.warnings.clear();
        let geometry = Geometry {
            mesh: Mesh {
                vertices: refined.nodes.clone(),
                triangles: vec![[0, 1, 2]],
            },
            triangle_face: vec![0],
            faces: vec![Face { triangles: vec![0] }],
            edges: vec![
                Edge {
                    points: vec![0, 1],
                    faces: vec![0],
                },
                Edge {
                    points: vec![1, 2],
                    faces: vec![0],
                },
            ],
            vertices: (0..3).map(|point| Vertex { point }).collect(),
            smoothed_edges: Default::default(),
        };
        let checker = FeatureChecker::new(&geometry);
        let mut checked = 0;
        let report = separate_features_impl(
            &mut refined,
            &geometry,
            None,
            u32::MAX,
            4,
            |refined, scan| {
                checked += 1;
                assert_eq!(scan, &checker.scan(refined));
            },
        );
        assert_eq!(report.inserted, 2);
        assert_eq!(
            (
                report.invalid_tets,
                report.invalid_boundary_triangles,
                report.missing_open_edges
            ),
            (0, 0, 0)
        );
        assert_eq!(checked, report.inserted);
    }

    #[test]
    fn incremental_feature_scan_matches_full_scan_after_every_insertion() {
        let mut geometry = conflict_geometry(true);
        geometry.edges = (0..4)
            .map(|point| Edge {
                points: vec![point, point],
                faces: vec![],
            })
            .collect();
        let mut refined = one_tet();
        refined.locks = (0..4).map(Lock::Edge).collect();
        refined.warnings.clear();
        let checker = FeatureChecker::new(&geometry);
        let mut checked = 0;
        let report = separate_features_impl(
            &mut refined,
            &geometry,
            None,
            u32::MAX,
            32,
            |refined, scan| {
                checked += 1;
                assert_eq!(scan, &checker.scan(refined));
            },
        );
        assert_eq!(checked, report.inserted);
        assert!(report.inserted >= 3);
    }

    #[test]
    fn budget_warning_reports_residuals_without_changing_mesh() {
        let geometry = conflict_geometry(true);
        let mut refined = one_tet();
        let tets = refined.tets.clone();
        let report = separate_features(&mut refined, &geometry, None, u32::MAX, 0);
        assert_eq!(report.inserted, 0);
        assert_eq!(report.invalid_tets, 1);
        assert_eq!(report.invalid_boundary_triangles, 2);
        assert_eq!(refined.tets, tets);
        assert_eq!(refined.warnings.len(), 2);
        assert!(refined.warnings[1].contains("insertion budget 0"));
        assert!(refined.warnings[1].contains(
            "1 invalid tet, 2 invalid boundary triangles, 0 missing open edges, 0 insertions"
        ));
    }

    #[test]
    fn failed_bisection_stops_with_residual_warning() {
        let mut geometry = conflict_geometry(true);
        geometry.faces.clear();
        let mut refined = one_tet();
        let tets = refined.tets.clone();
        let report = separate_features(&mut refined, &geometry, None, u32::MAX, 2);
        assert_eq!(report.inserted, 0);
        assert_eq!(report.invalid_tets, 1);
        assert_eq!(report.invalid_boundary_triangles, 2);
        assert_eq!(refined.tets, tets);
        assert_eq!(refined.warnings.len(), 2);
        assert!(refined.warnings[1].contains("no valid bisection"));
    }
}
