use std::collections::{BTreeMap, BTreeSet};

use super::quality::{project_edge, project_face};
use super::{Lock, Point, TetMesh, boundary_triangles, group};
use crate::fem::element::quadrature::TET10_POINTS;
use crate::fem::element::tet10_det_j;
use crate::geometry::Geometry;
use crate::geometry::bvh::Bvh;

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const NATURAL_NODES: [[f64; 3]; 10] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.5, 0.0, 0.0],
    [0.5, 0.5, 0.0],
    [0.0, 0.5, 0.0],
    [0.0, 0.0, 0.5],
    [0.5, 0.0, 0.5],
    [0.0, 0.5, 0.5],
];

pub struct Tet10Mesh {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 10]>,
    pub faces: Vec<[u32; 6]>,
    pub quads: Vec<[u32; 8]>,
    /// STL face ids, aligned with `faces` and then `quads`.
    pub face_ids: Vec<u32>,
    pub warnings: Vec<String>,
}

pub(crate) fn midpoint(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|k| 0.5 * (a[k] + b[k]))
}

pub(crate) fn edge_key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn on_edge(geometry: &Geometry, lock: Lock, edge: u32) -> bool {
    if lock == Lock::Edge(edge) {
        return true;
    }
    let Lock::Corner(corner) = lock else {
        return false;
    };
    let Some(point) = geometry
        .vertices
        .get(corner as usize)
        .map(|vertex| vertex.point)
    else {
        return false;
    };
    let points = &geometry.edges[edge as usize].points;
    points.first() == Some(&point) || points.last() == Some(&point)
}

pub(crate) fn middle_lock(
    locks: &[Lock],
    geometry: &Geometry,
    boundary_faces: &BTreeMap<(u32, u32), BTreeSet<u32>>,
    a: u32,
    b: u32,
) -> Lock {
    let (la, lb) = (locks[a as usize], locks[b as usize]);
    if la == Lock::Inner || lb == Lock::Inner {
        return if la == Lock::Inner && lb == Lock::Inner {
            Lock::Inner
        } else {
            Lock::Free
        };
    }
    if let (Lock::Face(f), Lock::Face(g)) = (la, lb)
        && f == g
    {
        return Lock::Face(f);
    }
    if let Some(ids) = boundary_faces.get(&edge_key(a, b))
        && ids.len() == 1
    {
        return Lock::Face(*ids.iter().next().expect("the set has 1 face"));
    }
    for edge in 0..geometry.edges.len() as u32 {
        if on_edge(geometry, la, edge) && on_edge(geometry, lb, edge) {
            return Lock::Edge(edge);
        }
    }
    Lock::Free
}

pub(crate) fn det_j_samples(points: &[Point; 10]) -> [f64; 14] {
    let mut values = [0.0; 14];
    for (value, &natural) in values[..4].iter_mut().zip(&TET10_POINTS) {
        *value = tet10_det_j(points, natural);
    }
    for (value, &natural) in values[4..].iter_mut().zip(&NATURAL_NODES) {
        *value = tet10_det_j(points, natural);
    }
    values
}

/// Converts a positively oriented TET4 mesh using docs/design/0003-fem-linear.md section 5.
pub fn tet10(mesh: &TetMesh, geometry: &Geometry, bvh: &Bvh) -> Tet10Mesh {
    let mut nodes = mesh.nodes.clone();
    let mut locks = mesh.locks.clone();
    let mut edge_nodes = BTreeMap::new();
    let mut tets = Vec::with_capacity(mesh.tets.len());
    for &source in &mesh.tets {
        let mut tet = [0; 10];
        tet[..4].copy_from_slice(&source);
        for (local, [a, b]) in EDGES.iter().enumerate() {
            let (a, b) = (source[*a], source[*b]);
            let key = edge_key(a, b);
            let next = nodes.len() as u32;
            let id = *edge_nodes.entry(key).or_insert_with(|| {
                nodes.push(midpoint(mesh.nodes[a as usize], mesh.nodes[b as usize]));
                locks.push(Lock::Free);
                next
            });
            tet[local + 4] = id;
        }
        tets.push(tet);
    }

    let source_faces = boundary_triangles(&mesh.tets);
    let faces: Vec<_> = source_faces
        .iter()
        .map(|&[a, b, c]| {
            [
                a,
                b,
                c,
                edge_nodes[&edge_key(a, b)],
                edge_nodes[&edge_key(b, c)],
                edge_nodes[&edge_key(c, a)],
            ]
        })
        .collect();
    let mut boundary_faces: BTreeMap<(u32, u32), BTreeSet<u32>> = BTreeMap::new();
    for (&[a, b, c], &id) in source_faces.iter().zip(&mesh.boundary_face_ids) {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            boundary_faces.entry(edge_key(u, v)).or_default().insert(id);
        }
    }
    for (&(a, b), &node) in &edge_nodes {
        locks[node as usize] = middle_lock(&mesh.locks, geometry, &boundary_faces, a, b);
    }

    let mut incident = vec![Vec::new(); nodes.len()];
    for (i, tet) in tets.iter().enumerate() {
        for &node in tet {
            incident[node as usize].push(i);
        }
    }
    let middle_nodes = nodes.clone();
    let straight: Vec<_> = tets
        .iter()
        .map(|tet| det_j_samples(&tet.map(|node| nodes[node as usize])))
        .collect();
    let middle_ids: Vec<_> = edge_nodes.values().copied().collect();
    let candidates = crate::util::par::map_reduce(
        middle_ids.len(),
        4096,
        |range| {
            middle_ids[range]
                .iter()
                .map(|&node| match locks[node as usize] {
                    Lock::Face(id) => project_face(geometry, bvh, id, middle_nodes[node as usize])
                        .map(|(point, _)| point),
                    Lock::Edge(id) => project_edge(geometry, id, middle_nodes[node as usize])
                        .map(|(point, _)| point),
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
    let mut rejected = vec![false; nodes.len()];
    for (node, candidate) in middle_ids.into_iter().zip(candidates) {
        let Some(candidate) = candidate else {
            continue;
        };
        nodes[node as usize] = candidate;
        let valid = incident[node as usize].iter().all(|&i| {
            let moved = det_j_samples(&tets[i].map(|id| nodes[id as usize]));
            moved
                .iter()
                .zip(&straight[i])
                .all(|(&value, &reference)| value > 0.0 && value >= 0.1 * reference)
        });
        if !valid {
            nodes[node as usize] = middle_nodes[node as usize];
            rejected[node as usize] = true;
        }
    }

    let boundary_middle: BTreeSet<_> = boundary_faces
        .keys()
        .map(|&edge| edge_nodes[&edge])
        .collect();
    let straight_count = boundary_middle
        .iter()
        .filter(|&&node| rejected[node as usize])
        .count();
    let mut warnings = mesh.warnings.clone();
    if straight_count * 100 > boundary_middle.len() {
        warnings.push(format!(
            "{} of {} boundary mid-edge nodes stayed straight. The curved surface can be inaccurate.",
            group(straight_count),
            group(boundary_middle.len())
        ));
    }
    Tet10Mesh {
        nodes,
        locks,
        tets,
        faces,
        quads: Vec::new(),
        face_ids: mesh.boundary_face_ids.clone(),
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Face;
    use crate::io::stl::Mesh;

    fn source() -> TetMesh {
        let tets = vec![[0, 1, 2, 3]];
        TetMesh {
            nodes: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            locks: vec![Lock::Free; 4],
            tets,
            boundary_face_ids: vec![0; 4],
            warnings: vec!["test warning".into()],
            passes: 0,
            conflict_counts: BTreeMap::new(),
        }
    }

    fn plane(z: f64) -> (Geometry, Bvh) {
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![[-100.0, -100.0, z], [100.0, -100.0, z], [0.0, 100.0, z]],
                triangles: vec![[0, 1, 2]],
            },
            triangle_face: vec![0],
            faces: vec![Face { triangles: vec![0] }],
            edges: vec![],
            vertices: vec![],
            smoothed_edges: Default::default(),
        };
        let bvh = Bvh::new(&geometry.mesh);
        (geometry, bvh)
    }

    #[test]
    fn accepts_valid_projection_and_rejects_bad_determinants() {
        let source = source();
        let (geometry, bvh) = plane(0.5);
        let projected = tet10(&source, &geometry, &bvh);
        let straight = {
            let mut geometry = geometry;
            geometry.faces.clear();
            tet10(&source, &geometry, &bvh)
        };
        assert!(projected.nodes[4..] != straight.nodes[4..]);

        let (geometry, bvh) = plane(100.0);
        let rejected = tet10(&source, &geometry, &bvh);
        assert_eq!(rejected.nodes[4], straight.nodes[4]);
        assert_eq!(rejected.warnings[0], "test warning");
        assert_eq!(rejected.warnings.len(), 2);
    }
}
