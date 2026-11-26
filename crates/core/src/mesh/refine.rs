//! Delaunay refinement with surface encroachment handling.

use std::cmp::Ordering;
use std::collections::{BTreeSet, BinaryHeap, HashMap, VecDeque};

use super::delaunay::Delaunay;
use super::recover::{Recovered, split_recovered_face};
use super::{Lock, Point};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, sub};

const FACES: [[usize; 3]; 4] = [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]];

/// A positively oriented inside mesh with compact node ids.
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
    let mut candidates = surface.large_spheres.clone();
    if center.iter().all(|x| x.is_finite())
        && let Some(indices) = surface.grid.get(&surface.cell(center))
    {
        candidates.extend(indices);
    }
    candidates.sort_unstable();
    let mut best: Option<(f64, usize)> = None;
    for index in candidates {
        let Some((circle_center, radius2)) = surface.circles[index] else {
            continue;
        };
        let d2 = distance2(center, circle_center);
        if radius2 > 0.0 && d2 < radius2 {
            let strength = 1.0 - d2 / radius2;
            if best.is_none_or(|(old, _)| strength.total_cmp(&old).is_gt()) {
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
    grid: HashMap<[i64; 3], Vec<usize>>,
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
        let mut grid = HashMap::new();
        let mut large_spheres = Vec::new();
        for (index, circle) in circles.iter().enumerate() {
            let Some((center, radius2)) = *circle else {
                continue;
            };
            if radius2.is_nan() || radius2 <= 0.0 {
                continue;
            }
            let radius = radius2.sqrt();
            if !radius.is_finite() || !center.iter().all(|x| x.is_finite()) {
                large_spheres.push(index);
                continue;
            }
            let padding = radius + cell_size;
            let cell = |point: Point| point.map(|x| (x / cell_size).floor() as i64);
            let lo = cell(center.map(|x| x - padding));
            let hi = cell(center.map(|x| x + padding));
            let count = (0..3).fold(1_u128, |count, k| {
                let width = (i128::from(hi[k]) - i128::from(lo[k]) + 1).max(0) as u128;
                count.saturating_mul(width)
            });
            if count > 64 {
                large_spheres.push(index);
                continue;
            }
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        grid.entry([x, y, z]).or_insert_with(Vec::new).push(index);
                    }
                }
            }
        }
        large_spheres.sort_unstable();
        SurfaceCache {
            keys,
            circles,
            centroids,
            grid,
            large_spheres,
            cell_size,
        }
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
    let mut queue = VecDeque::new();
    for id in first_new..delaunay.tets.len() {
        let tet = delaunay.tets[id];
        for opposite in 0..4 {
            let seed = match tet.neighbors[opposite] {
                None => Some(false),
                Some(next)
                    if (next as usize) < first_new && !delaunay.tets[next as usize].removed =>
                {
                    Some(inside[next as usize])
                }
                _ => None,
            };
            if let Some(seed) = seed {
                let key = face_key(FACES[opposite].map(|i| tet.nodes[i]));
                inside[id] = seed != surface_keys.contains(&key);
                known[id - first_new] = true;
                queue.push_back(id as u32);
                break;
            }
        }
    }
    while let Some(id) = queue.pop_front() {
        let tet = delaunay.tets[id as usize];
        for opposite in 0..4 {
            let Some(next) = tet.neighbors[opposite] else {
                continue;
            };
            let next = next as usize;
            if next < first_new || known[next - first_new] {
                continue;
            }
            let key = face_key(FACES[opposite].map(|i| tet.nodes[i]));
            inside[next] = inside[id as usize] != surface_keys.contains(&key);
            known[next - first_new] = true;
            queue.push_back(next as u32);
        }
    }
    if known.contains(&false) {
        *inside = full_inside(delaunay, surface_keys);
    }
}

fn enqueue(
    queue: &mut BinaryHeap<QueueEntry>,
    delaunay: &Delaunay,
    inside: &[bool],
    id: u32,
    h: &impl Fn(Point) -> f64,
    b: f64,
) {
    let tet = delaunay.tets[id as usize];
    if tet.removed
        || !inside[id as usize]
        || tet
            .nodes
            .iter()
            .any(|&node| Delaunay::is_enclosing_node(node))
    {
        return;
    }
    if let Some(metric) = tet_metric(&delaunay.nodes, tet.nodes)
        && is_bad(&metric, h, b)
    {
        queue.push(QueueEntry {
            id,
            nodes: tet.nodes,
            radius: metric.radius,
        });
    }
}

/// Refines bad inside tetrahedra without crossing recovered surface triangles.
pub fn refine(
    mut recovered: Recovered,
    h: impl Fn(Point) -> f64,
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
    let mut queue = BinaryHeap::new();
    for (id, _) in recovered.delaunay.live_tets() {
        enqueue(&mut queue, &recovered.delaunay, &inside, id, &h, b);
    }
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

    while let Some(entry) = queue.pop() {
        let current = &recovered.delaunay.tets[entry.id as usize];
        if current.removed || current.nodes != entry.nodes || !inside[entry.id as usize] {
            continue;
        }
        let nodes = current.nodes;
        let key = tet_key(nodes);
        if skipped.contains(&key) {
            continue;
        }
        let Some(metric) = tet_metric(&recovered.delaunay.nodes, nodes) else {
            skipped.insert(key);
            continue;
        };
        if !is_bad(&metric, &h, b) {
            continue;
        }
        let (a, b_node) = metric.shortest;
        let locked = |node: u32| {
            matches!(
                recovered.locks[node as usize],
                Lock::Corner(_) | Lock::Edge(_)
            )
        };
        if locked(a)
            && locked(b_node)
            && metric.shortest_length
                < h(midpoint(
                    recovered.delaunay.nodes[a as usize],
                    recovered.delaunay.nodes[b_node as usize],
                ))
        {
            skipped.insert(key);
            continue;
        }
        if interior_inserted + surface_inserted >= max_points {
            recovered.warnings.push(format!(
                "Refinement stopped at the maximum of {max_points} inserted points; bad tetrahedra remain."
            ));
            break;
        }

        let first_new = recovered.delaunay.tets.len();
        let encroached = encroaching_triangle(&surface, metric.center);
        let finite = metric.center.iter().all(|x| x.is_finite());
        let in_bbox =
            finite && (0..3).all(|k| lo[k] <= metric.center[k] && metric.center[k] <= hi[k]);
        let outside = finite && bvh.winding_number(&geometry.mesh, metric.center) < 0.5;
        let must_split = encroached.is_some() || !in_bbox || outside;
        if must_split {
            let Some(t) = encroached.or_else(|| {
                nearest_triangle(&recovered, &surface.centroids, geometry, bvh, metric.center)
            }) else {
                skipped.insert(key);
                continue;
            };
            let remaining = max_points - interior_inserted - surface_inserted;
            let Some(inserted) = split_recovered_face(&mut recovered, t, geometry, remaining)
            else {
                skipped.insert(key);
                continue;
            };
            surface_inserted += inserted;
            surface = SurfaceCache::new(&recovered);
            classify_appended(&recovered.delaunay, &mut inside, first_new, &surface.keys);
        } else {
            let expected = recovered.delaunay.nodes.len() as u32;
            let id = recovered
                .delaunay
                .insert_with_constraints(metric.center, |face| !surface.keys.contains(face));
            if id != expected {
                skipped.insert(key);
                continue;
            }
            recovered.locks.push(Lock::Free);
            interior_inserted += 1;
            classify_appended(&recovered.delaunay, &mut inside, first_new, &surface.keys);
        }
        for id in first_new as u32..recovered.delaunay.tets.len() as u32 {
            enqueue(&mut queue, &recovered.delaunay, &inside, id, &h, b);
        }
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
