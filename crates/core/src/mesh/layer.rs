use std::collections::{BTreeMap, BTreeSet};

use super::features::{FeatureError, check, delaunay_feature_nodes};
use super::quality::{project_edge, project_face};
use super::size::SizeField;
use super::surface::SurfaceMesh;
use super::tet10::{det_j_samples, edge_key, middle_lock, midpoint};
use super::{Lock, Params, Point, boundary_triangles, delaunay_mesher, recover, surface, volume};
use crate::fem::element::tet10_det_j;
use crate::fem::prism::penta15_det_j;
use crate::fem::quadrature::{PENTA15_POINTS, PENTA15_WEIGHTS, TET10_POINTS, TET10_WEIGHTS};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, edge_triangles, sub, unit};
use crate::stl::Mesh;

const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const PRISM_EDGES: [[usize; 2]; 9] = [
    [0, 1],
    [1, 2],
    [2, 0],
    [3, 4],
    [4, 5],
    [5, 3],
    [0, 3],
    [1, 4],
    [2, 5],
];
const PRISM_NATURAL_NODES: [[f64; 3]; 15] = [
    [0.0, 0.0, -1.0],
    [1.0, 0.0, -1.0],
    [0.0, 1.0, -1.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [0.5, 0.0, -1.0],
    [0.5, 0.5, -1.0],
    [0.0, 0.5, -1.0],
    [0.5, 0.0, 1.0],
    [0.5, 0.5, 1.0],
    [0.0, 0.5, 1.0],
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
];

pub struct LayerMesh {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 10]>,
    pub prisms: Vec<[u32; 15]>,
    pub raw_tets: Vec<bool>,
    pub faces: Vec<[u32; 6]>,
    /// STL face ids, aligned with `faces`.
    pub face_ids: Vec<u32>,
    pub wall_volume: f64,
    pub core_volume: f64,
    pub warnings: Vec<String>,
}

fn prism_det_j_samples(points: &[Point; 15]) -> [f64; 24] {
    std::array::from_fn(|i| {
        if i < 15 {
            penta15_det_j(points, PRISM_NATURAL_NODES[i])
        } else {
            penta15_det_j(points, PENTA15_POINTS[i - 15])
        }
    })
}

fn prism_points(nodes: &[Point], prism: &[u32; 15]) -> [Point; 15] {
    prism.map(|node| nodes[node as usize])
}

fn valid_prism(points: &[Point; 15], reference: Option<&[f64; 24]>) -> bool {
    prism_det_j_samples(points)
        .iter()
        .enumerate()
        .all(|(i, &value)| {
            value > 0.0 && reference.is_none_or(|straight| value >= 0.1 * straight[i])
        })
}

fn valid_tet(points: &[Point; 10], reference: Option<&[f64; 14]>) -> bool {
    det_j_samples(points).iter().enumerate().all(|(i, &value)| {
        value > 0.0 && reference.is_none_or(|straight| value >= 0.1 * straight[i])
    })
}

fn surface_neighbours(surface: &SurfaceMesh) -> Vec<Vec<u32>> {
    let mut sets = vec![BTreeSet::new(); surface.nodes.len()];
    for triangle in &surface.triangles {
        for i in 0..3 {
            let (a, b) = (triangle[i], triangle[(i + 1) % 3]);
            sets[a as usize].insert(b);
            sets[b as usize].insert(a);
        }
    }
    sets.into_iter()
        .map(|nodes| nodes.into_iter().collect())
        .collect()
}

fn surface_directions(surface: &SurfaceMesh, neighbours: &[Vec<u32>]) -> Vec<Point> {
    let mut incident = vec![Vec::new(); surface.nodes.len()];
    let mut sums = vec![[0.0; 3]; surface.nodes.len()];
    for triangle in &surface.triangles {
        let points = triangle.map(|node| surface.nodes[node as usize]);
        let cross_normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
        if dot(cross_normal, cross_normal) == 0.0 {
            continue;
        }
        let normal = unit(cross_normal).map(|value| -value);
        for corner in 0..3 {
            let node = triangle[corner] as usize;
            let a = sub(points[(corner + 1) % 3], points[corner]);
            let b = sub(points[(corner + 2) % 3], points[corner]);
            let angle = if dot(a, a) == 0.0 || dot(b, b) == 0.0 {
                0.0
            } else {
                dot(unit(a), unit(b)).clamp(-1.0, 1.0).acos()
            };
            for axis in 0..3 {
                sums[node][axis] += angle * normal[axis];
            }
            incident[node].push(normal);
        }
    }
    let mut averaged: Vec<_> = sums
        .into_iter()
        .map(|sum| {
            if dot(sum, sum) > 1e-24 {
                unit(sum)
            } else {
                [0.0; 3]
            }
        })
        .collect();
    for _ in 0..3 {
        let old = averaged.clone();
        for node in 0..surface.nodes.len() {
            let compatible = |other: u32| match (surface.locks[node], surface.locks[other as usize])
            {
                (Lock::Face(a), Lock::Face(b)) => a == b,
                (Lock::Edge(a), Lock::Edge(b)) => a == b,
                _ => false,
            };
            let mut sum = old[node];
            for &other in &neighbours[node] {
                if compatible(other) {
                    for axis in 0..3 {
                        sum[axis] += old[other as usize][axis];
                    }
                }
            }
            if dot(sum, sum) > 1e-24 {
                averaged[node] = unit(sum);
            }
        }
    }
    (0..surface.nodes.len())
        .map(|node| {
            let normals = &incident[node];
            let mut d = averaged[node];
            if dot(d, d) == 0.0 {
                d = normals.first().copied().unwrap_or([0.0; 3]);
            }
            for _ in 0..32 {
                for &normal in normals {
                    let error = 1.0 - dot(normal, d);
                    if error > 0.0 {
                        for axis in 0..3 {
                            d[axis] += error * normal[axis];
                        }
                    }
                }
            }
            if normals.iter().any(|normal| dot(*normal, d) <= 0.0) {
                return [0.0; 3];
            }
            let length = dot(d, d).sqrt();
            if length > 2.0 {
                d = d.map(|value| 2.0 * value / length);
            }
            d
        })
        .collect()
}

fn reduce_smooth(heights: &mut [f64], neighbours: &[Vec<u32>]) {
    for _ in 0..3 {
        let old = heights.to_vec();
        for (node, adjacent) in neighbours.iter().enumerate() {
            if adjacent.is_empty() {
                continue;
            }
            let mean = adjacent
                .iter()
                .map(|&other| old[other as usize])
                .sum::<f64>()
                / adjacent.len() as f64;
            heights[node] = heights[node].min(mean);
        }
    }
}

fn initial_heights(
    surface: &SurfaceMesh,
    neighbours: &[Vec<u32>],
    directions: &[Point],
    thickness: f64,
) -> Vec<f64> {
    let mesh = Mesh {
        vertices: surface.nodes.clone(),
        triangles: surface.triangles.clone(),
    };
    let clearance = crate::geometry::bvh::local_thickness(&mesh, &Bvh::new(&mesh));
    let mut heights: Vec<_> = clearance
        .into_iter()
        .enumerate()
        .map(|(node, clearance)| {
            if dot(directions[node], directions[node]) == 0.0 {
                0.0
            } else {
                thickness.min(0.45 * clearance)
            }
        })
        .collect();
    reduce_smooth(&mut heights, neighbours);
    heights
}

struct OffsetField {
    mesh: Mesh,
    bvh: Bvh,
    directions: Vec<Point>,
    heights: Vec<f64>,
}

impl OffsetField {
    fn new(surface: &SurfaceMesh, thickness: f64) -> Self {
        let adjacent = surface_neighbours(surface);
        let directions = surface_directions(surface, &adjacent);
        let heights = initial_heights(surface, &adjacent, &directions, thickness);
        let mesh = Mesh {
            vertices: surface.nodes.clone(),
            triangles: surface.triangles.clone(),
        };
        let bvh = Bvh::new(&mesh);
        Self {
            mesh,
            bvh,
            directions,
            heights,
        }
    }

    fn inner(&self, point: Point) -> Point {
        let (_, closest, triangle) = self.bvh.closest(&self.mesh, point);
        if triangle == u32::MAX {
            return point;
        }
        let nodes = self.mesh.triangles[triangle as usize];
        let [a, b, c] = nodes.map(|node| self.mesh.vertices[node as usize]);
        let normal = cross(sub(b, a), sub(c, a));
        let denominator = dot(normal, normal);
        if denominator == 0.0 {
            return point;
        }
        let weight_b = dot(normal, cross(sub(closest, a), sub(c, a))) / denominator;
        let weight_c = dot(normal, cross(sub(b, a), sub(closest, a))) / denominator;
        let weights = [
            (1.0 - weight_b - weight_c).max(0.0),
            weight_b.max(0.0),
            weight_c.max(0.0),
        ];
        let sum = weights.iter().sum::<f64>();
        [0, 1, 2].map(|axis| {
            point[axis]
                + nodes
                    .iter()
                    .zip(weights)
                    .map(|(&node, weight)| {
                        weight / sum
                            * self.heights[node as usize]
                            * self.directions[node as usize][axis]
                    })
                    .sum::<f64>()
        })
    }
}

fn edge_node(
    a: u32,
    b: u32,
    nodes: &mut Vec<Point>,
    locks: &mut Vec<Lock>,
    edge_nodes: &mut BTreeMap<(u32, u32), u32>,
) -> u32 {
    let key = edge_key(a, b);
    let next = nodes.len() as u32;
    *edge_nodes.entry(key).or_insert_with(|| {
        nodes.push(midpoint(nodes[a as usize], nodes[b as usize]));
        locks.push(Lock::Free);
        next
    })
}

fn linear_prism_points(nodes: &[Point], prism: &[u32; 6]) -> [Point; 15] {
    let mut points = [[0.0; 3]; 15];
    for i in 0..6 {
        points[i] = nodes[prism[i] as usize];
    }
    for (i, &[a, b]) in PRISM_EDGES.iter().enumerate() {
        points[6 + i] = midpoint(points[a], points[b]);
    }
    points
}

/// Splits a prism with the matching face diagonals of docs/wall-prisms.md section 3.3.
fn split_prism(nodes: &[Point], prism: &[u32; 6]) -> Vec<[u32; 4]> {
    let mut allowed = [[false; 6]; 6];
    for &[a, b] in &PRISM_EDGES {
        allowed[a][b] = true;
        allowed[b][a] = true;
    }
    for i in 0..3 {
        let next = (i + 1) % 3;
        let quad = [i, next, 3 + next, 3 + i];
        let smallest = (0..4).min_by_key(|&corner| prism[quad[corner]]).unwrap();
        let (a, b) = (quad[smallest], quad[(smallest + 2) % 4]);
        allowed[a][b] = true;
        allowed[b][a] = true;
    }
    let points = |tet: [usize; 4]| tet.map(|i| nodes[prism[i] as usize]);
    let mut candidates = Vec::new();
    for a in 0..3 {
        for b in a + 1..4 {
            for c in b + 1..5 {
                for d in c + 1..6 {
                    let local = [a, b, c, d];
                    if ![[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]]
                        .into_iter()
                        .all(|[i, j]| allowed[local[i]][local[j]])
                    {
                        continue;
                    }
                    let mut tet = local.map(|i| prism[i]);
                    let mut tet_volume = volume(points(local));
                    if (0..4).any(|i| (i + 1..4).any(|j| tet[i] == tet[j])) {
                        tet_volume = 0.0;
                    }
                    if tet_volume < 0.0 {
                        tet.swap(1, 2);
                        tet_volume = -tet_volume;
                    }
                    candidates.push((tet, tet_volume));
                }
            }
        }
    }
    if candidates.len() != 3 {
        return Vec::new();
    }
    candidates
        .into_iter()
        .filter(|(_, volume)| *volume > 0.0)
        .map(|(tet, _)| tet)
        .collect()
}

fn segment_triangle_hit(a: Point, b: Point, triangle: [Point; 3], epsilon: f64) -> bool {
    let direction = sub(b, a);
    let e1 = sub(triangle[1], triangle[0]);
    let e2 = sub(triangle[2], triangle[0]);
    let p = cross(direction, e2);
    let determinant = dot(e1, p);
    if determinant.abs() <= epsilon {
        return false;
    }
    let inverse = 1.0 / determinant;
    let s = sub(a, triangle[0]);
    let u = dot(s, p) * inverse;
    let q = cross(s, e1);
    let v = dot(direction, q) * inverse;
    let t = dot(e2, q) * inverse;
    u >= -epsilon && v >= -epsilon && u + v <= 1.0 + epsilon && t >= -epsilon && t <= 1.0 + epsilon
}

fn orient2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn segments2_intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2], epsilon: f64) -> bool {
    let ab_c = orient2(a, b, c);
    let ab_d = orient2(a, b, d);
    let cd_a = orient2(c, d, a);
    let cd_b = orient2(c, d, b);
    if (ab_c > epsilon && ab_d < -epsilon || ab_c < -epsilon && ab_d > epsilon)
        && (cd_a > epsilon && cd_b < -epsilon || cd_a < -epsilon && cd_b > epsilon)
    {
        return true;
    }
    let on = |p: [f64; 2], a: [f64; 2], b: [f64; 2], value: f64| {
        value.abs() <= epsilon
            && (0..2).all(|axis| {
                p[axis] >= a[axis].min(b[axis]) - epsilon
                    && p[axis] <= a[axis].max(b[axis]) + epsilon
            })
    };
    on(c, a, b, ab_c) || on(d, a, b, ab_d) || on(a, c, d, cd_a) || on(b, c, d, cd_b)
}

fn triangles_intersect(a: [Point; 3], b: [Point; 3], epsilon: f64) -> bool {
    let na = cross(sub(a[1], a[0]), sub(a[2], a[0]));
    let nb = cross(sub(b[1], b[0]), sub(b[2], b[0]));
    if dot(na, na) <= epsilon || dot(nb, nb) <= epsilon {
        return false;
    }
    let coplanar = dot(cross(na, nb), cross(na, nb)) <= epsilon * dot(na, na) * dot(nb, nb)
        && dot(unit(na), sub(b[0], a[0])).abs() <= epsilon;
    if coplanar {
        let axis = (0..3)
            .max_by(|&i, &j| na[i].abs().total_cmp(&na[j].abs()))
            .unwrap();
        let project = |point: Point| {
            let axes: Vec<_> = (0..3).filter(|&other| other != axis).collect();
            [point[axes[0]], point[axes[1]]]
        };
        let aa = a.map(project);
        let bb = b.map(project);
        for i in 0..3 {
            if segments2_intersect(aa[i], aa[(i + 1) % 3], bb[i], bb[(i + 1) % 3], epsilon) {
                return true;
            }
        }
        let inside = |p, triangle: [[f64; 2]; 3]| {
            let signs = [0, 1, 2].map(|i| orient2(triangle[i], triangle[(i + 1) % 3], p));
            signs.iter().all(|&value| value >= -epsilon)
                || signs.iter().all(|&value| value <= epsilon)
        };
        return inside(aa[0], bb) || inside(bb[0], aa);
    }
    (0..3).any(|i| {
        segment_triangle_hit(a[i], a[(i + 1) % 3], b, epsilon)
            || segment_triangle_hit(b[i], b[(i + 1) % 3], a, epsilon)
    })
}

fn envelope_failures(
    nodes: &[Point],
    outer_count: usize,
    prisms: &[[u32; 6]],
    face_components: &[usize],
    fallback_components: &[bool],
    geometry: &Geometry,
    bvh: &Bvh,
) -> Vec<bool> {
    let mut reduce = vec![false; outer_count];
    for (face, prism) in prisms.iter().enumerate() {
        if !fallback_components[face_components[face]]
            && !valid_prism(&linear_prism_points(nodes, prism), None)
        {
            for &node in &prism[3..] {
                reduce[(node as usize) % outer_count] = true;
            }
        }
    }
    let inner = Mesh {
        vertices: nodes.to_vec(),
        triangles: prisms
            .iter()
            .map(|prism| [prism[3], prism[4], prism[5]])
            .collect(),
    };
    let inner_bvh = Bvh::new(&inner);
    let diag = nodes
        .iter()
        .flat_map(|a| nodes.iter().map(move |b| dot(sub(*a, *b), sub(*a, *b))))
        .fold(0.0_f64, f64::max)
        .sqrt();
    let epsilon = 1e-10 * diag.max(1.0);
    for (index, triangle) in inner.triangles.iter().enumerate() {
        let points = triangle.map(|node| inner.vertices[node as usize]);
        if dot(
            cross(sub(points[1], points[0]), sub(points[2], points[0])),
            cross(sub(points[1], points[0]), sub(points[2], points[0])),
        ) <= epsilon
        {
            continue;
        }
        for other in inner_bvh.overlap_candidates(&inner, index as u32) {
            if other as usize <= index {
                continue;
            }
            let other_triangle = inner.triangles[other as usize];
            if triangle.iter().any(|node| other_triangle.contains(node)) {
                continue;
            }
            let other_points = other_triangle.map(|node| inner.vertices[node as usize]);
            if triangles_intersect(points, other_points, epsilon) {
                for triangle in [triangle, &other_triangle] {
                    for &node in triangle {
                        reduce[node as usize - outer_count] = true;
                    }
                }
            }
        }
    }
    for prism in prisms {
        for i in 0..3 {
            let (outer, inner_node) = (prism[i], prism[3 + i]);
            if heights_are_equal(nodes[outer as usize], nodes[inner_node as usize], epsilon) {
                continue;
            }
            let outer_point = nodes[outer as usize];
            let inner_point = nodes[inner_node as usize];
            let original_hit = bvh
                .segment_hits(&geometry.mesh, outer_point, inner_point)
                .into_iter()
                .any(|(t, triangle)| {
                    let triangle_points = geometry.mesh.triangles[triangle as usize]
                        .map(|node| geometry.mesh.vertices[node as usize]);
                    let incident = triangle_points.iter().any(|&point| {
                        dot(sub(point, outer_point), sub(point, outer_point)) <= epsilon
                    }) || {
                        let closest = crate::geometry::bvh::closest_on_triangle(
                            outer_point,
                            triangle_points[0],
                            triangle_points[1],
                            triangle_points[2],
                        );
                        dot(sub(closest, outer_point), sub(closest, outer_point)) <= epsilon
                    };
                    t > 1e-9 && t < 1.0 - 1e-9 && !incident
                });
            let inner_hit = inner_bvh
                .segment_hits(&inner, outer_point, inner_point)
                .into_iter()
                .any(|(t, triangle)| {
                    t > 1e-9
                        && t < 1.0 - 1e-9
                        && !inner.triangles[triangle as usize].contains(&inner_node)
                });
            if original_hit || inner_hit {
                reduce[outer as usize] = true;
            }
        }
    }
    reduce
}

fn heights_are_equal(a: Point, b: Point, epsilon: f64) -> bool {
    dot(sub(a, b), sub(a, b)) <= epsilon
}

fn face_components(prisms: &[[u32; 6]], outer_count: usize) -> (Vec<usize>, usize, Vec<Vec<u32>>) {
    let mut vertex_faces = vec![Vec::new(); outer_count];
    for (face, prism) in prisms.iter().enumerate() {
        for &node in &prism[..3] {
            vertex_faces[node as usize].push(face as u32);
        }
    }
    let mut components = vec![usize::MAX; prisms.len()];
    let mut component = 0;
    for start in 0..prisms.len() {
        if components[start] != usize::MAX {
            continue;
        }
        let mut stack = vec![start];
        components[start] = component;
        while let Some(face) = stack.pop() {
            for &node in &prisms[face][..3] {
                for &next in &vertex_faces[node as usize] {
                    if components[next as usize] == usize::MAX {
                        components[next as usize] = component;
                        stack.push(next as usize);
                    }
                }
            }
        }
        component += 1;
    }
    (components, component, vertex_faces)
}

fn residual_boundary(
    nodes: &[Point],
    locks: &[Lock],
    prisms: &[[u32; 6]],
    topology_tets: &[[u32; 4]],
) -> (SurfaceMesh, Vec<u32>, BTreeSet<[u32; 3]>) {
    let mut outer_triangles = BTreeMap::new();
    for prism in prisms {
        let mut key = [prism[0], prism[1], prism[2]];
        key.sort_unstable();
        outer_triangles.insert(key, [prism[0], prism[1], prism[2]]);
    }
    let mut triangles = Vec::new();
    let mut covered_outer = BTreeSet::new();
    for mut triangle in boundary_triangles(topology_tets) {
        let mut key = triangle;
        key.sort_unstable();
        if outer_triangles.contains_key(&key) {
            covered_outer.insert(key);
            continue;
        }
        triangle.swap(1, 2);
        triangles.push(triangle);
    }
    let residual_outer: BTreeSet<_> = outer_triangles
        .keys()
        .filter(|key| !covered_outer.contains(*key))
        .copied()
        .collect();
    let outer_only: BTreeSet<u32> = residual_outer.iter().flatten().copied().collect();
    let inner_nodes: BTreeSet<u32> = triangles.iter().flatten().copied().collect();
    for (key, triangle) in outer_triangles {
        if residual_outer.contains(&key) {
            triangles.push(triangle);
        }
    }
    let used: BTreeSet<u32> = triangles.iter().flatten().copied().collect();
    let mut remap = BTreeMap::new();
    let mut surface_nodes = Vec::new();
    let mut surface_locks = Vec::new();
    let mut combined_ids = Vec::new();
    for old in used {
        remap.insert(old, surface_nodes.len() as u32);
        surface_nodes.push(nodes[old as usize]);
        surface_locks.push(
            if outer_only.contains(&old) && !inner_nodes.contains(&old) {
                locks[old as usize]
            } else {
                Lock::Inner
            },
        );
        combined_ids.push(old);
    }
    let triangles = triangles
        .into_iter()
        .map(|triangle| triangle.map(|node| remap[&node]))
        .collect::<Vec<_>>();
    (
        SurfaceMesh {
            locks: surface_locks,
            nodes: surface_nodes,
            face_ids: vec![u32::MAX; triangles.len()],
            triangles,
        },
        combined_ids,
        residual_outer,
    )
}

/// Builds a layer directly from the feature-preserving Delaunay surface remesh.
pub fn layered_mesh(
    geometry: &Geometry,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    thickness: f64,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<LayerMesh, FeatureError> {
    check(geometry)?;
    let bvh = Bvh::new(&geometry.mesh);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in &geometry.mesh.vertices {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(point[axis]);
            hi[axis] = hi[axis].max(point[axis]);
        }
    }
    let extent = [0, 1, 2].map(|axis| hi[axis] - lo[axis]);
    let h_global = if params.h_global > 0.0 {
        params.h_global
    } else {
        extent.iter().map(|value| value * value).sum::<f64>().sqrt() / 4.0
    };
    let size = SizeField::new(geometry, &bvh, h_global, params.k_curv, params.g, results);
    progress("size field", 0);
    let mut remesh_retry = 0;
    let mut scale = 1.0;
    loop {
        let target = |point| scale * size.at(point);
        let (feature_nodes, feature_segments) =
            delaunay_feature_nodes(geometry, target, params.delaunay_theta_max.to_radians());
        progress("feature nodes", remesh_retry);
        let first = surface::remesh(
            geometry,
            &bvh,
            target,
            &feature_nodes,
            &feature_segments,
            params.remesh_rounds,
        );
        let offset = OffsetField::new(&first, thickness);
        let outer = surface::remesh(
            geometry,
            &bvh,
            |point| target(point).min(target(offset.inner(point))),
            &feature_nodes,
            &feature_segments,
            params.remesh_rounds,
        );
        progress("surface remeshing", remesh_retry + 1);
        match build_layer(
            outer,
            geometry,
            &bvh,
            &target,
            params,
            thickness,
            Vec::new(),
        ) {
            Ok(mesh) => {
                progress("wall layer and frozen core", remesh_retry + 1);
                return Ok(mesh);
            }
            Err(FeatureError::UnrecoveredInner { .. } | FeatureError::NoElements { .. })
                if remesh_retry < 4 =>
            {
                remesh_retry += 1;
                scale *= 0.875;
            }
            Err(error) => return Err(error),
        }
    }
}

fn split_surface_components(surface: &SurfaceMesh) -> Vec<SurfaceMesh> {
    let mut vertex_triangles = vec![Vec::new(); surface.nodes.len()];
    for (index, triangle) in surface.triangles.iter().enumerate() {
        for &node in triangle {
            vertex_triangles[node as usize].push(index as u32);
        }
    }
    let mut visited = vec![false; surface.triangles.len()];
    let mut result = Vec::new();
    for start in 0..surface.triangles.len() {
        if visited[start] {
            continue;
        }
        let mut triangles = Vec::new();
        let mut stack = vec![start as u32];
        visited[start] = true;
        while let Some(index) = stack.pop() {
            triangles.push(index);
            for &node in &surface.triangles[index as usize] {
                for &next in &vertex_triangles[node as usize] {
                    if !visited[next as usize] {
                        visited[next as usize] = true;
                        stack.push(next);
                    }
                }
            }
        }
        triangles.sort_unstable();
        let used: BTreeSet<u32> = triangles
            .iter()
            .flat_map(|&index| surface.triangles[index as usize])
            .collect();
        let mut remap = BTreeMap::new();
        let mut nodes = Vec::new();
        let mut locks = Vec::new();
        for old in used {
            remap.insert(old, nodes.len() as u32);
            nodes.push(surface.nodes[old as usize]);
            locks.push(surface.locks[old as usize]);
        }
        result.push(SurfaceMesh {
            nodes,
            locks,
            triangles: triangles
                .iter()
                .map(|&index| surface.triangles[index as usize].map(|node| remap[&node]))
                .collect(),
            face_ids: triangles
                .iter()
                .map(|&index| surface.face_ids[index as usize])
                .collect(),
        });
    }
    result
}

fn missing_frozen_nodes(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    max_steiner: usize,
) -> (BTreeSet<[[u64; 3]; 3]>, FeatureError) {
    let recovered = recover::recover(surface, geometry, bvh, max_steiner);
    let mut present = BTreeSet::new();
    for (_, tet) in recovered.delaunay.live_tets() {
        for face in [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]] {
            let mut key = face.map(|index| tet.nodes[index]);
            key.sort_unstable();
            present.insert(key);
        }
    }
    let mut missing = BTreeSet::new();
    for triangle in &recovered.boundary {
        let mut key = *triangle;
        key.sort_unstable();
        if !present.contains(&key) {
            let mut points =
                triangle.map(|node| recovered.delaunay.nodes[node as usize].map(f64::to_bits));
            points.sort_unstable();
            missing.insert(points);
        }
    }
    (
        missing,
        FeatureError::UnrecoveredInner {
            missing_edges: recovered.missing_edges,
            missing_faces: recovered.missing_faces,
        },
    )
}

fn geometric_triangle_key(surface: &SurfaceMesh, triangle: [u32; 3]) -> [[u64; 3]; 3] {
    let mut key = triangle.map(|node| surface.nodes[node as usize].map(f64::to_bits));
    key.sort_unstable();
    key
}

fn flip_outer_triangle(
    surface: &mut SurfaceMesh,
    nodes: &[Point],
    missing: &[[u64; 3]; 3],
) -> bool {
    let Some(source_face) = surface
        .triangles
        .iter()
        .position(|&triangle| geometric_triangle_key(surface, triangle) == *missing)
    else {
        return false;
    };
    let edges = edge_triangles(&surface.triangles);
    for (&edge, incident) in &edges {
        if incident.len() != 2 || !incident.contains(&(source_face as u32)) {
            continue;
        }
        let other = if incident[0] as usize == source_face {
            incident[1] as usize
        } else {
            incident[0] as usize
        };
        if surface.face_ids[source_face] != surface.face_ids[other] {
            continue;
        }
        let mut first = source_face;
        let mut a = edge.0;
        let mut b = edge.1;
        let oriented = |triangle: [u32; 3], a, b| {
            (0..3).any(|index| triangle[index] == a && triangle[(index + 1) % 3] == b)
        };
        if !oriented(surface.triangles[first], a, b) {
            std::mem::swap(&mut a, &mut b);
        }
        if !oriented(surface.triangles[first], a, b) || !oriented(surface.triangles[other], b, a) {
            first = other;
            if !oriented(surface.triangles[first], a, b) {
                continue;
            }
        }
        let third = |triangle: [u32; 3], a, b| {
            *triangle
                .iter()
                .find(|&&node| node != a && node != b)
                .unwrap()
        };
        let first_triangle = surface.triangles[first];
        let other_triangle = if first == source_face {
            surface.triangles[other]
        } else {
            surface.triangles[source_face]
        };
        let c = third(first_triangle, a, b);
        let d = third(other_triangle, a, b);
        if edges.contains_key(&(c.min(d), c.max(d))) {
            continue;
        }
        let replacement = [[a, d, c], [b, c, d]];
        let old_normal = cross(
            sub(surface.nodes[b as usize], surface.nodes[a as usize]),
            sub(surface.nodes[c as usize], surface.nodes[a as usize]),
        );
        if replacement.iter().any(|triangle| {
            let points = triangle.map(|node| surface.nodes[node as usize]);
            let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
            dot(normal, old_normal) <= 0.0
        }) {
            continue;
        }
        if replacement.iter().any(|triangle| {
            let [a, b, c] = *triangle;
            let count = surface.nodes.len() as u32;
            !valid_prism(
                &linear_prism_points(nodes, &[a, b, c, a + count, b + count, c + count]),
                None,
            )
        }) {
            continue;
        }
        surface.triangles[first] = replacement[0];
        if first == source_face {
            surface.triangles[other] = replacement[1];
        } else {
            surface.triangles[source_face] = replacement[1];
        }
        return true;
    }
    false
}

fn build_layer(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    h: &dyn Fn(Point) -> f64,
    params: &Params,
    thickness: f64,
    warnings: Vec<String>,
) -> Result<LayerMesh, FeatureError> {
    let reductions = vec![1.0; surface.nodes.len()];
    build_layer_retry(
        surface, geometry, bvh, h, params, thickness, warnings, reductions, 0, None,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_layer_retry(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    h: &dyn Fn(Point) -> f64,
    params: &Params,
    thickness: f64,
    mut warnings: Vec<String>,
    recovery_reductions: Vec<f64>,
    recovery_retry: u32,
    previous_triangles: Option<Vec<[u32; 3]>>,
) -> Result<LayerMesh, FeatureError> {
    assert!(
        thickness > 0.0,
        "the layer step requires a positive thickness"
    );
    let outer_count = surface.nodes.len();
    let adjacent = surface_neighbours(&surface);
    let directions = surface_directions(&surface, &adjacent);
    let mut heights = initial_heights(&surface, &adjacent, &directions, thickness);
    for (node, height) in heights.iter_mut().enumerate() {
        *height *= recovery_reductions[node];
    }
    let mut nodes = surface.nodes.clone();
    nodes.extend_from_slice(&surface.nodes);
    let mut locks = surface.locks.clone();
    locks.extend(vec![Lock::Inner; outer_count]);
    let mut linear_prisms: Vec<[u32; 6]> = surface
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            [
                a,
                b,
                c,
                a + outer_count as u32,
                b + outer_count as u32,
                c + outer_count as u32,
            ]
        })
        .collect();
    let (face_components, component_count, vertex_faces) =
        face_components(&linear_prisms, outer_count);
    let mut fallback_components = vec![false; component_count];
    let minimum = thickness / 20.0;
    let update_offsets = |nodes: &mut [Point], heights: &[f64]| {
        for node in 0..outer_count {
            nodes[node + outer_count] =
                [0, 1, 2].map(|axis| nodes[node][axis] + heights[node] * directions[node][axis]);
        }
    };
    let mark_fallback = |heights: &mut [f64], fallback: &mut [bool]| {
        for node in 0..outer_count {
            if heights[node] < minimum {
                heights[node] = 0.0;
                for &face in &vertex_faces[node] {
                    fallback[face_components[face as usize]] = true;
                }
            }
        }
    };
    mark_fallback(&mut heights, &mut fallback_components);
    for pass in 0..=20 {
        update_offsets(&mut nodes, &heights);
        let reduce = envelope_failures(
            &nodes,
            outer_count,
            &linear_prisms,
            &face_components,
            &fallback_components,
            geometry,
            bvh,
        );
        if !reduce.iter().any(|&value| value) {
            break;
        }
        for node in 0..outer_count {
            if reduce[node] {
                heights[node] = if pass == 20 { 0.0 } else { 0.9 * heights[node] };
            }
        }
        reduce_smooth(&mut heights, &adjacent);
        mark_fallback(&mut heights, &mut fallback_components);
    }
    update_offsets(&mut nodes, &heights);
    for (face, prism) in linear_prisms.iter_mut().enumerate() {
        if fallback_components[face_components[face]] {
            for corner in 0..3 {
                if heights[prism[corner] as usize] == 0.0 {
                    prism[3 + corner] = prism[corner];
                }
            }
        }
    }
    let mut output_face_ids = surface.face_ids.clone();

    let split: Vec<Vec<[u32; 4]>> = linear_prisms
        .iter()
        .map(|prism| split_prism(&nodes, prism))
        .collect();
    let topology_tets: Vec<_> = split.iter().flatten().copied().collect();
    let fully_collapsed = recovery_reductions.iter().all(|&value| value == 0.0);
    let (residual, residual_combined, residual_outer) = if fully_collapsed {
        let residual = surface.clone();
        let residual_outer = linear_prisms
            .iter()
            .map(|prism| {
                let mut key = [prism[0], prism[1], prism[2]];
                key.sort_unstable();
                key
            })
            .collect();
        (residual, (0..outer_count as u32).collect(), residual_outer)
    } else {
        residual_boundary(&nodes, &locks, &linear_prisms, &topology_tets)
    };
    let mut prism_fallback: Vec<bool> = face_components
        .iter()
        .map(|&component| fallback_components[component])
        .collect();
    let mut linear_tets = Vec::new();
    if !residual.triangles.is_empty() {
        let mut inner_position = BTreeMap::new();
        for (&combined, &point) in residual_combined.iter().zip(&residual.nodes) {
            inner_position.insert(point.map(f64::to_bits), combined);
        }
        let recovery_surface = residual.clone();
        let mut outer_core_faces = Vec::new();
        for component in split_surface_components(&residual) {
            let component_params = Params {
                max_steiner_factor: params
                    .max_steiner_factor
                    .saturating_mul(residual.nodes.len() / component.nodes.len().max(1)),
                ..params.clone()
            };
            let core_result =
                match delaunay_mesher::core(component.clone(), geometry, bvh, h, &component_params)
                {
                    Err(FeatureError::UnrecoveredInner { .. }) => {
                        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                        for point in &component.nodes {
                            for axis in 0..3 {
                                lo[axis] = lo[axis].min(point[axis]);
                                hi[axis] = hi[axis].max(point[axis]);
                            }
                        }
                        let mut seeded = component;
                        let mesh = Mesh {
                            vertices: seeded.nodes.clone(),
                            triangles: seeded.triangles.clone(),
                        };
                        let seed_bvh = Bvh::new(&mesh);
                        for i in 1..4 {
                            for j in 1..4 {
                                for k in 1..4 {
                                    let fractions = [i, j, k].map(|value| value as f64 / 4.0);
                                    let point = [0, 1, 2].map(|axis| {
                                        lo[axis] + fractions[axis] * (hi[axis] - lo[axis])
                                    });
                                    if seed_bvh.winding_number(&mesh, point) > 0.5
                                        && !seeded.nodes.contains(&point)
                                    {
                                        seeded.nodes.push(point);
                                        seeded.locks.push(Lock::Free);
                                    }
                                }
                            }
                        }
                        delaunay_mesher::core(seeded, geometry, bvh, h, &component_params)
                    }
                    result => result,
                };
            let core = match core_result {
                Ok(core) => core,
                Err(FeatureError::UnrecoveredInner { .. }) if recovery_retry < 20 => {
                    let (missing, error) = missing_frozen_nodes(
                        recovery_surface.clone(),
                        geometry,
                        bvh,
                        params.max_steiner_factor.saturating_mul(outer_count),
                    );
                    let mut repair_surface = surface.clone();
                    let mut flipped = false;
                    for triangle in &missing {
                        flipped |= flip_outer_triangle(&mut repair_surface, &nodes, triangle);
                    }
                    if flipped && previous_triangles.as_ref() != Some(&repair_surface.triangles) {
                        return build_layer_retry(
                            repair_surface,
                            geometry,
                            bvh,
                            h,
                            params,
                            thickness,
                            warnings,
                            recovery_reductions,
                            recovery_retry + 1,
                            Some(surface.triangles.clone()),
                        );
                    }
                    let residual_ids: BTreeMap<_, _> = residual_combined
                        .iter()
                        .enumerate()
                        .map(|(index, &combined)| {
                            (recovery_surface.nodes[index].map(f64::to_bits), combined)
                        })
                        .collect();
                    let mut reductions = recovery_reductions;
                    let mut changed = false;
                    for point in missing.into_iter().flatten() {
                        if let Some(&combined) = residual_ids.get(&point) {
                            reductions[combined as usize % outer_count] *= 0.9;
                            changed = true;
                        }
                    }
                    if !changed {
                        return Err(error);
                    }
                    return build_layer_retry(
                        surface,
                        geometry,
                        bvh,
                        h,
                        params,
                        thickness,
                        warnings,
                        reductions,
                        recovery_retry + 1,
                        previous_triangles,
                    );
                }
                Err(error) => return Err(error),
            };
            let core_boundary = boundary_triangles(&core.tets);
            warnings.extend(core.warnings);
            let mut core_map = vec![u32::MAX; core.nodes.len()];
            for (node, (&point, &lock)) in core.nodes.iter().zip(&core.locks).enumerate() {
                if let Some(&combined) = inner_position.get(&point.map(f64::to_bits)) {
                    core_map[node] = combined;
                } else {
                    core_map[node] = nodes.len() as u32;
                    nodes.push(point);
                    locks.push(lock);
                }
            }
            for (triangle, &id) in core_boundary.iter().zip(&core.boundary_face_ids) {
                if id != u32::MAX {
                    outer_core_faces.push((triangle.map(|node| core_map[node as usize]), id));
                }
            }
            linear_tets.extend(
                core.tets
                    .into_iter()
                    .map(|tet| tet.map(|node| core_map[node as usize])),
            );
        }
        if !residual_outer.is_empty() {
            let old_prisms = std::mem::take(&mut linear_prisms);
            let old_ids = std::mem::take(&mut output_face_ids);
            let old_fallback = std::mem::take(&mut prism_fallback);
            for (face, prism) in old_prisms.into_iter().enumerate() {
                let mut key = [prism[0], prism[1], prism[2]];
                key.sort_unstable();
                if !residual_outer.contains(&key) {
                    linear_prisms.push(prism);
                    output_face_ids.push(old_ids[face]);
                    prism_fallback.push(old_fallback[face]);
                }
            }
            for ([a, b, c], id) in outer_core_faces {
                linear_prisms.push([a, b, c, a, b, c]);
                output_face_ids.push(id);
                prism_fallback.push(true);
            }
        }
    }
    for (face, prism) in linear_prisms.iter().enumerate() {
        assert!(
            prism_fallback[face] || valid_prism(&linear_prism_points(&nodes, prism), None),
            "the layered mesh has a non-positive linear prism"
        );
    }
    let split: Vec<Vec<[u32; 4]>> = linear_prisms
        .iter()
        .map(|prism| split_prism(&nodes, prism))
        .collect();
    let mut raw_tets: Vec<bool> = linear_tets
        .iter()
        .map(|tet| {
            let centroid = [0, 1, 2].map(|axis| {
                tet.iter()
                    .map(|&node| nodes[node as usize][axis])
                    .sum::<f64>()
                    / 4.0
            });
            bvh.closest(&geometry.mesh, centroid).0 < thickness
        })
        .collect();
    for face in 0..linear_prisms.len() {
        if prism_fallback[face] {
            raw_tets.extend(split[face].iter().map(|_| true));
            linear_tets.extend(split[face].iter().copied());
        }
    }
    assert!(raw_tets.len() == linear_tets.len());
    let mut positive_tets = Vec::with_capacity(linear_tets.len());
    let mut positive_raw = Vec::with_capacity(raw_tets.len());
    for (tet, raw) in linear_tets.into_iter().zip(raw_tets) {
        let points = tet.map(|node| nodes[node as usize]);
        let scale = TET_EDGES
            .iter()
            .map(|&[a, b]| dot(sub(points[a], points[b]), sub(points[a], points[b])))
            .fold(0.0_f64, f64::max)
            .sqrt();
        let cell_volume = volume(points);
        if cell_volume < -1e-12 * scale.powi(3) {
            return Err(FeatureError::UnrecoveredInner {
                missing_edges: 0,
                missing_faces: 0,
            });
        }
        if cell_volume > 1e-12 * scale.powi(3) {
            positive_tets.push(tet);
            positive_raw.push(raw);
        }
    }
    let linear_tets = positive_tets;
    let raw_tets = positive_raw;

    let mut edge_nodes = BTreeMap::new();
    let tets: Vec<[u32; 10]> = linear_tets
        .iter()
        .map(|source| {
            let mut tet = [0; 10];
            tet[..4].copy_from_slice(source);
            for (local, &[a, b]) in TET_EDGES.iter().enumerate() {
                tet[4 + local] = edge_node(
                    source[a],
                    source[b],
                    &mut nodes,
                    &mut locks,
                    &mut edge_nodes,
                );
            }
            tet
        })
        .collect();
    let prisms: Vec<[u32; 15]> = linear_prisms
        .iter()
        .enumerate()
        .filter(|(face, _)| !prism_fallback[*face])
        .map(|(_, source)| {
            let mut prism = [0; 15];
            prism[..6].copy_from_slice(source);
            for (local, &[a, b]) in PRISM_EDGES.iter().enumerate() {
                prism[6 + local] = edge_node(
                    source[a],
                    source[b],
                    &mut nodes,
                    &mut locks,
                    &mut edge_nodes,
                );
            }
            prism
        })
        .collect();
    let mut boundary_faces: BTreeMap<(u32, u32), BTreeSet<u32>> = BTreeMap::new();
    for (prism, &id) in linear_prisms.iter().zip(&output_face_ids) {
        for (a, b) in [
            (prism[0], prism[1]),
            (prism[1], prism[2]),
            (prism[2], prism[0]),
        ] {
            boundary_faces.entry(edge_key(a, b)).or_default().insert(id);
        }
    }
    for (&(a, b), &node) in &edge_nodes {
        if boundary_faces.contains_key(&(a, b)) {
            locks[node as usize] = middle_lock(&locks, geometry, &boundary_faces, a, b);
        }
    }

    let tet_references: Vec<[f64; 14]> = tets
        .iter()
        .map(|tet| det_j_samples(&tet.map(|node| nodes[node as usize])))
        .collect();
    let prism_references: Vec<[f64; 24]> = prisms
        .iter()
        .map(|prism| prism_det_j_samples(&prism_points(&nodes, prism)))
        .collect();
    let mut incident_tets = vec![Vec::new(); nodes.len()];
    let mut incident_prisms = vec![Vec::new(); nodes.len()];
    for (i, tet) in tets.iter().enumerate() {
        for &node in tet {
            incident_tets[node as usize].push(i);
        }
    }
    for (i, prism) in prisms.iter().enumerate() {
        for &node in prism {
            incident_prisms[node as usize].push(i);
        }
    }
    let straight = nodes.clone();
    let outer_middle: Vec<u32> = edge_nodes
        .iter()
        .filter(|(edge, _)| boundary_faces.contains_key(*edge))
        .map(|(_, &node)| node)
        .collect();
    let candidates = crate::par::map_reduce(
        outer_middle.len(),
        4096,
        |range| {
            outer_middle[range]
                .iter()
                .map(|&node| match locks[node as usize] {
                    Lock::Face(id) => project_face(geometry, bvh, id, straight[node as usize])
                        .map(|(point, _)| point),
                    Lock::Edge(id) => {
                        project_edge(geometry, id, straight[node as usize]).map(|(point, _)| point)
                    }
                    Lock::Free | Lock::Inner | Lock::Corner(_) => None,
                })
                .collect::<Vec<_>>()
        },
        |mut a, mut b| {
            a.append(&mut b);
            a
        },
    )
    .unwrap_or_default();
    let mut rejected = 0;
    for (node, candidate) in outer_middle.into_iter().zip(candidates) {
        let Some(candidate) = candidate else {
            continue;
        };
        nodes[node as usize] = candidate;
        let valid = incident_tets[node as usize].iter().all(|&i| {
            valid_tet(
                &tets[i].map(|node| nodes[node as usize]),
                Some(&tet_references[i]),
            )
        }) && incident_prisms[node as usize].iter().all(|&i| {
            valid_prism(
                &prism_points(&nodes, &prisms[i]),
                Some(&prism_references[i]),
            )
        });
        if !valid {
            nodes[node as usize] = straight[node as usize];
            rejected += 1;
        }
    }
    let mut converted_inner = BTreeSet::new();
    for (face, prism) in linear_prisms.iter().enumerate() {
        if prism_fallback[face] {
            continue;
        }
        for i in 0..3 {
            let next = (i + 1) % 3;
            let inner = edge_nodes[&edge_key(prism[3 + i], prism[3 + next])] as usize;
            if !converted_inner.insert(inner) {
                continue;
            }
            let outer_middle = edge_nodes[&edge_key(prism[i], prism[next])] as usize;
            let offset_a = sub(nodes[prism[3 + i] as usize], nodes[prism[i] as usize]);
            let offset_b = sub(nodes[prism[3 + next] as usize], nodes[prism[next] as usize]);
            let candidate =
                [0, 1, 2].map(|k| nodes[outer_middle][k] + 0.5 * (offset_a[k] + offset_b[k]));
            let old = nodes[inner];
            nodes[inner] = candidate;
            let valid = incident_tets[inner].iter().all(|&cell| {
                valid_tet(
                    &tets[cell].map(|node| nodes[node as usize]),
                    Some(&tet_references[cell]),
                )
            }) && incident_prisms[inner].iter().all(|&cell| {
                valid_prism(
                    &prism_points(&nodes, &prisms[cell]),
                    Some(&prism_references[cell]),
                )
            });
            if !valid {
                nodes[inner] = old;
                rejected += 1;
            }
        }
    }

    for _ in 0..24 {
        let mut changed = false;
        for tet in &tets {
            if valid_tet(&tet.map(|node| nodes[node as usize]), None) {
                continue;
            }
            for &node in &tet[4..] {
                nodes[node as usize] = straight[node as usize];
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    if tets
        .iter()
        .any(|tet| !valid_tet(&tet.map(|node| nodes[node as usize]), None))
    {
        return Err(FeatureError::UnrecoveredInner {
            missing_edges: 0,
            missing_faces: 0,
        });
    }
    for prism in &prisms {
        assert!(
            valid_prism(&prism_points(&nodes, prism), None),
            "the layered mesh has a non-positive quadratic prism"
        );
    }
    for (component, &fallback) in fallback_components.iter().enumerate() {
        if fallback {
            warnings.push(format!(
                "Surface component {} uses the tet layer fallback because the prism layer cannot reach the minimum thickness.",
                component + 1
            ));
        }
    }
    if rejected * 100 > edge_nodes.len() {
        warnings.push(format!(
            "{rejected} of {} mid-edge nodes stayed straight. The wall surface can be inaccurate.",
            edge_nodes.len()
        ));
    }
    let mut wall_volume = 0.0;
    let mut core_volume = 0.0;
    for prism in &prisms {
        let points = prism_points(&nodes, prism);
        wall_volume += PENTA15_POINTS
            .iter()
            .zip(PENTA15_WEIGHTS)
            .map(|(&natural, weight)| weight * penta15_det_j(&points, natural))
            .sum::<f64>();
    }
    for (tet, &raw) in tets.iter().zip(&raw_tets) {
        let points = tet.map(|node| nodes[node as usize]);
        let cell_volume = TET10_POINTS
            .iter()
            .zip(TET10_WEIGHTS)
            .map(|(&natural, weight)| weight * tet10_det_j(&points, natural))
            .sum::<f64>();
        if raw {
            wall_volume += cell_volume;
        } else {
            core_volume += cell_volume;
        }
    }
    let faces: Vec<[u32; 6]> = linear_prisms
        .iter()
        .map(|source| {
            [
                source[0],
                source[1],
                source[2],
                edge_nodes[&edge_key(source[0], source[1])],
                edge_nodes[&edge_key(source[1], source[2])],
                edge_nodes[&edge_key(source[2], source[0])],
            ]
        })
        .collect();
    let mut used = vec![false; nodes.len()];
    for tet in &tets {
        for &node in tet {
            used[node as usize] = true;
        }
    }
    for prism in &prisms {
        for &node in prism {
            used[node as usize] = true;
        }
    }
    for face in &faces {
        for &node in face {
            used[node as usize] = true;
        }
    }
    for lock in &mut locks {
        if *lock == Lock::Inner {
            *lock = Lock::Free;
        }
    }
    let mut remap = vec![u32::MAX; nodes.len()];
    let mut compact_nodes = Vec::with_capacity(nodes.len());
    let mut compact_locks = Vec::with_capacity(locks.len());
    for (old, (&point, &lock)) in nodes.iter().zip(&locks).enumerate() {
        if used[old] {
            remap[old] = compact_nodes.len() as u32;
            compact_nodes.push(point);
            compact_locks.push(lock);
        }
    }
    let tets: Vec<[u32; 10]> = tets
        .into_iter()
        .map(|tet| tet.map(|node| remap[node as usize]))
        .collect();
    let prisms: Vec<[u32; 15]> = prisms
        .into_iter()
        .map(|prism| prism.map(|node| remap[node as usize]))
        .collect();
    let faces: Vec<[u32; 6]> = faces
        .into_iter()
        .map(|face| face.map(|node| remap[node as usize]))
        .collect();
    Ok(LayerMesh {
        nodes: compact_nodes,
        locks: compact_locks,
        tets,
        prisms,
        raw_tets,
        faces,
        face_ids: output_face_ids,
        wall_volume,
        core_volume,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::{face_components, split_prism, volume};

    #[test]
    fn prism_split_preserves_volume_and_drops_collapsed_tets() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, -1.0],
            [0.0, 1.0, -1.0],
        ];
        let tets = split_prism(&nodes, &[5, 4, 3, 2, 1, 0]);
        assert_eq!(tets.len(), 3, "{tets:?}");
        let split_volume = tets
            .into_iter()
            .map(|tet| volume(tet.map(|node| nodes[node as usize])))
            .sum::<f64>();
        assert!((split_volume - 3.0).abs() < 1e-12);

        let collapsed = split_prism(&nodes, &[2, 4, 3, 2, 1, 0]);
        assert_eq!(collapsed.len(), 2);
        for tet in collapsed {
            for i in 0..4 {
                assert!((i + 1..4).all(|j| tet[i] != tet[j]));
            }
        }
        assert_eq!(split_prism(&nodes, &[2, 4, 3, 2, 4, 0]).len(), 1);
        assert!(split_prism(&nodes, &[2, 4, 3, 2, 4, 3]).is_empty());
    }

    #[test]
    fn fallback_uses_only_the_connected_surface_component() {
        let mut nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, -1.0],
            [0.0, 1.0, -1.0],
        ];
        nodes.extend(
            nodes
                .clone()
                .into_iter()
                .map(|point| [point[0] + 3.0, point[1], point[2]]),
        );
        let prisms = [[5, 4, 3, 2, 1, 0], [11, 10, 9, 8, 7, 6]];
        let (components, count, vertex_faces) = face_components(&prisms, nodes.len());
        assert_eq!(count, 2);
        let mut fallback = vec![false; count];
        let heights = [0.135; 6].into_iter().chain([0.9; 6]).collect::<Vec<_>>();
        for (node, &height) in heights.iter().enumerate() {
            if height < 4.0 / 20.0 {
                for &face in &vertex_faces[node] {
                    fallback[components[face as usize]] = true;
                }
            }
        }
        assert_eq!(fallback, [true, false]);
        assert_eq!(split_prism(&nodes, &prisms[1]).len(), 3);
    }
}
