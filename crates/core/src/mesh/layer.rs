use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::quality::{dihedral_angles, project_edge, project_face};
use super::stuff::volume;
use super::tet10::{det_j_samples, edge_key, middle_lock, midpoint};
use super::{Lock, Point, TetMesh, boundary_triangles};
use crate::fem::element::{det3, tet10_det_j};
use crate::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS, TRI6_POINTS, TRI6_WEIGHTS};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, sub, unit};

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerError {
    pub position: Point,
}

impl fmt::Display for LayerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the wall layer cannot reach the minimum thickness at [{}, {}, {}]",
            self.position[0], self.position[1], self.position[2]
        )
    }
}

impl std::error::Error for LayerError {}

fn prism_derivatives(natural: [f64; 3]) -> [[f64; 3]; 15] {
    let [xi, eta, z] = natural;
    let c = [1.0 - xi - eta, xi, eta];
    let dc = [[-1.0, 1.0, 0.0], [-1.0, 0.0, 1.0]];
    let h = [(1.0 - z) / 2.0, (1.0 + z) / 2.0];
    let dh = [-0.5, 0.5];
    let v = 1.0 - z * z;
    let mut derivatives = [[0.0; 3]; 15];
    for side in 0..2 {
        for i in 0..3 {
            let a = c[i] * (2.0 * c[i] - 1.0);
            for q in 0..2 {
                derivatives[3 * side + i][q] = dc[q][i] * ((4.0 * c[i] - 1.0) * h[side] - v / 2.0);
            }
            derivatives[3 * side + i][2] = a * dh[side] + c[i] * z;
        }
        let middle = [4.0 * c[0] * c[1], 4.0 * c[1] * c[2], 4.0 * c[2] * c[0]];
        let dm = [
            [4.0 * (c[0] - c[1]), -4.0 * c[1]],
            [4.0 * c[2], 4.0 * c[1]],
            [-4.0 * c[2], 4.0 * (c[0] - c[2])],
        ];
        for i in 0..3 {
            for q in 0..2 {
                derivatives[6 + 3 * side + i][q] = dm[i][q] * h[side];
            }
            derivatives[6 + 3 * side + i][2] = middle[i] * dh[side];
        }
    }
    for i in 0..3 {
        for q in 0..2 {
            derivatives[12 + i][q] = dc[q][i] * v;
        }
        derivatives[12 + i][2] = -2.0 * c[i] * z;
    }
    derivatives
}

fn prism_det_j(points: &[Point; 15], natural: [f64; 3]) -> f64 {
    let derivatives = prism_derivatives(natural);
    let mut j = [[0.0; 3]; 3];
    for (position, derivative) in points.iter().zip(derivatives) {
        for physical in 0..3 {
            for coordinate in 0..3 {
                j[physical][coordinate] += position[physical] * derivative[coordinate];
            }
        }
    }
    // The outer triangle points out of the part, opposite to the reference extrusion direction.
    -det3(j)
}

fn prism_quadrature() -> [([f64; 3], f64); 9] {
    let z = [-0.7745966692414834, 0.0, 0.7745966692414834];
    let w = [5.0 / 9.0, 8.0 / 9.0, 5.0 / 9.0];
    std::array::from_fn(|i| {
        let (tri, axial) = (i % 3, i / 3);
        (
            [TRI6_POINTS[tri][0], TRI6_POINTS[tri][1], z[axial]],
            TRI6_WEIGHTS[tri] * w[axial],
        )
    })
}

fn prism_det_j_samples(points: &[Point; 15]) -> [f64; 24] {
    std::array::from_fn(|i| {
        if i < 15 {
            prism_det_j(points, PRISM_NATURAL_NODES[i])
        } else {
            prism_det_j(points, prism_quadrature()[i - 15].0)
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

fn incident_normals(mesh: &TetMesh, geometry: &Geometry, bvh: &Bvh, node: u32) -> Vec<Point> {
    let p = mesh.nodes[node as usize];
    let (_, _, closest) = bvh.closest(&geometry.mesh, p);
    if closest == u32::MAX {
        return vec![];
    }
    let mut face_ids = match mesh.locks[node as usize] {
        Lock::Face(id) => vec![id],
        Lock::Edge(id) => geometry.edges[id as usize].faces.clone(),
        Lock::Corner(id) => {
            let vertex = geometry.vertices[id as usize].point;
            geometry
                .mesh
                .triangles
                .iter()
                .enumerate()
                .filter(|(_, triangle)| triangle.contains(&vertex))
                .map(|(i, _)| geometry.triangle_face[i])
                .collect()
        }
        Lock::Free => vec![geometry.triangle_face[closest as usize]],
    };
    face_ids.sort_unstable();
    face_ids.dedup();
    let triangles = face_ids
        .into_iter()
        .map(|id| {
            let face = &geometry.faces[id as usize];
            if face.triangles.contains(&closest) {
                closest
            } else {
                *face
                    .triangles
                    .iter()
                    .min_by(|&&a, &&b| {
                        let distance = |triangle: u32| {
                            let [a, b, c] = geometry.mesh.triangles[triangle as usize]
                                .map(|i| geometry.mesh.vertices[i as usize]);
                            let q = crate::geometry::bvh::closest_on_triangle(p, a, b, c);
                            dot(sub(p, q), sub(p, q))
                        };
                        distance(a).total_cmp(&distance(b))
                    })
                    .unwrap()
            }
        })
        .collect::<Vec<_>>();
    triangles
        .into_iter()
        .filter_map(|triangle| {
            let [a, b, c] = geometry.mesh.triangles[triangle as usize]
                .map(|i| geometry.mesh.vertices[i as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            let length2 = dot(normal, normal);
            (length2 > 0.0).then(|| unit(normal).map(|x| -x))
        })
        .collect()
}

fn directions(mesh: &TetMesh, geometry: &Geometry, bvh: &Bvh, outer: &[u32]) -> Vec<Point> {
    (0..mesh.nodes.len() as u32)
        .map(|node| {
            if outer[node as usize] == u32::MAX {
                return [0.0; 3];
            }
            let normals = incident_normals(mesh, geometry, bvh, node);
            let sum = normals.iter().fold([0.0; 3], |mut sum, normal| {
                for k in 0..3 {
                    sum[k] += normal[k];
                }
                sum
            });
            let mut d = if dot(sum, sum) > 1e-24 {
                unit(sum)
            } else {
                normals.first().copied().unwrap_or([0.0; 3])
            };
            for _ in 0..32 {
                for &normal in &normals {
                    let error = 1.0 - dot(normal, d);
                    if error > 0.0 {
                        for k in 0..3 {
                            d[k] += error * normal[k];
                        }
                    }
                }
            }
            let length = dot(d, d).sqrt();
            if length > 2.0 {
                d = d.map(|x| 2.0 * x / length);
            }
            d
        })
        .collect()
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

fn linear_tet_valid(points: [Point; 4], angle_limit: f64) -> bool {
    if volume(points) <= 0.0 {
        return false;
    }
    dihedral_angles(points)
        .into_iter()
        .all(|angle| angle >= angle_limit && angle <= 180.0 - angle_limit)
}

fn relaxed_nodes(
    base: &[Point],
    original_count: usize,
    outer: &[u32],
    neighbours: &[Vec<u32>],
    directions: &[Point],
    heights: &[f64],
) -> Vec<Point> {
    let mut displacement = vec![[0.0; 3]; original_count];
    for i in 0..original_count {
        if outer[i] != u32::MAX {
            displacement[i] = directions[i].map(|x| heights[i] * x);
        }
    }
    for _ in 0..4 {
        let old = displacement.clone();
        for i in 0..original_count {
            if outer[i] != u32::MAX || neighbours[i].is_empty() {
                continue;
            }
            displacement[i] = [0, 1, 2].map(|k| {
                neighbours[i]
                    .iter()
                    .map(|&j| old[j as usize][k])
                    .sum::<f64>()
                    / neighbours[i].len() as f64
            });
        }
    }
    let mut nodes = base.to_vec();
    for i in 0..original_count {
        nodes[i] = [0, 1, 2].map(|k| base[i][k] + displacement[i][k]);
    }
    nodes
}

/// Inserts one inward prism layer using docs/wall-prisms.md sections 2.2 and 3.1.
pub fn layer(
    mesh: &TetMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    thickness: f64,
) -> Result<LayerMesh, LayerError> {
    assert!(
        thickness > 0.0,
        "the layer step requires a positive thickness"
    );
    let source_faces = boundary_triangles(&mesh.tets);
    assert_eq!(source_faces.len(), mesh.boundary_face_ids.len());
    let original_count = mesh.nodes.len();
    let mut outer = vec![u32::MAX; original_count];
    let mut base = mesh.nodes.clone();
    let mut locks = mesh.locks.clone();
    for face in &source_faces {
        for &node in face {
            if outer[node as usize] == u32::MAX {
                outer[node as usize] = base.len() as u32;
                base.push(mesh.nodes[node as usize]);
                locks.push(mesh.locks[node as usize]);
                locks[node as usize] = Lock::Free;
            }
        }
    }
    let linear_prisms: Vec<[u32; 6]> = source_faces
        .iter()
        .map(|face| {
            let [a, b, c] = *face;
            [
                outer[a as usize],
                outer[b as usize],
                outer[c as usize],
                a,
                b,
                c,
            ]
        })
        .collect();
    let directions = directions(mesh, geometry, bvh, &outer);
    if let Some(i) = (0..original_count)
        .find(|&i| outer[i] != u32::MAX && dot(directions[i], directions[i]) == 0.0)
    {
        return Err(LayerError {
            position: mesh.nodes[i],
        });
    }
    let mut neighbour_sets = vec![BTreeSet::new(); original_count];
    for tet in &mesh.tets {
        for &[a, b] in &TET_EDGES {
            let (a, b) = (tet[a], tet[b]);
            neighbour_sets[a as usize].insert(b);
            neighbour_sets[b as usize].insert(a);
        }
    }
    let neighbours: Vec<Vec<u32>> = neighbour_sets
        .into_iter()
        .map(|nodes| nodes.into_iter().collect())
        .collect();
    let angle_limits: Vec<f64> = mesh
        .tets
        .iter()
        .map(|tet| {
            let angles = dihedral_angles(tet.map(|node| mesh.nodes[node as usize]));
            let low = angles.iter().copied().fold(f64::INFINITY, f64::min);
            let high = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (0.25 * low.min(180.0 - high)).clamp(0.25, 5.0)
        })
        .collect();
    let minimum = thickness / 20.0;
    let mut heights = vec![thickness; original_count];
    let nodes = loop {
        let nodes = relaxed_nodes(
            &base,
            original_count,
            &outer,
            &neighbours,
            &directions,
            &heights,
        );
        let mut reduce = vec![false; original_count];
        let mut failure_position = None;
        for (tet, &angle_limit) in mesh.tets.iter().zip(&angle_limits) {
            if linear_tet_valid(tet.map(|node| nodes[node as usize]), angle_limit) {
                continue;
            }
            failure_position.get_or_insert_with(|| {
                [0, 1, 2]
                    .map(|k| tet.iter().map(|&node| nodes[node as usize][k]).sum::<f64>() / 4.0)
            });
            for &node in tet {
                if outer[node as usize] != u32::MAX {
                    reduce[node as usize] = true;
                }
            }
        }
        for prism in &linear_prisms {
            if valid_prism(&linear_prism_points(&nodes, prism), None) {
                continue;
            }
            failure_position.get_or_insert(nodes[prism[0] as usize]);
            for &node in &prism[3..] {
                reduce[node as usize] = true;
            }
        }
        if !reduce.iter().any(|&reduce| reduce) {
            if failure_position.is_none() {
                break nodes;
            }
            return Err(LayerError {
                position: failure_position.unwrap(),
            });
        }
        for (height, &reduce) in heights.iter_mut().zip(&reduce) {
            if reduce {
                *height *= 0.7;
            }
        }
        if let Some(i) = (0..original_count).find(|&i| outer[i] != u32::MAX && heights[i] < minimum)
        {
            return Err(LayerError {
                position: mesh.nodes[i],
            });
        }
    };

    let raw_tets: Vec<bool> = mesh
        .tets
        .iter()
        .map(|tet| {
            let centroid = [0, 1, 2]
                .map(|k| tet.iter().map(|&node| nodes[node as usize][k]).sum::<f64>() / 4.0);
            bvh.closest(&geometry.mesh, centroid).0 < thickness
        })
        .collect();

    let mut nodes = nodes;
    let mut edge_nodes = BTreeMap::new();
    let tets: Vec<[u32; 10]> = mesh
        .tets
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
        .map(|source| {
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
    for (prism, &id) in linear_prisms.iter().zip(&mesh.boundary_face_ids) {
        for (a, b) in [
            (prism[0], prism[1]),
            (prism[1], prism[2]),
            (prism[2], prism[0]),
        ] {
            boundary_faces.entry(edge_key(a, b)).or_default().insert(id);
        }
    }
    for (&(a, b), &node) in &edge_nodes {
        if a as usize >= original_count && b as usize >= original_count {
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
        .filter(|((a, b), _)| *a as usize >= original_count && *b as usize >= original_count)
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
                    Lock::Free | Lock::Corner(_) => None,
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
        let valid = incident_prisms[node as usize].iter().all(|&i| {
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
    for prism in &prisms {
        for i in 0..3 {
            let inner = prism[9 + i] as usize;
            if !converted_inner.insert(inner) {
                continue;
            }
            let outer_middle = prism[6 + i] as usize;
            let next = (i + 1) % 3;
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

    let mut warnings = mesh.warnings.clone();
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
        wall_volume += prism_quadrature()
            .iter()
            .map(|&(natural, weight)| weight * prism_det_j(&points, natural))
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
    let faces = linear_prisms
        .iter()
        .zip(&prisms)
        .map(|(source, prism)| {
            [
                source[0], source[1], source[2], prism[6], prism[7], prism[8],
            ]
        })
        .collect();
    Ok(LayerMesh {
        nodes,
        locks,
        tets,
        prisms,
        raw_tets,
        faces,
        face_ids: mesh.boundary_face_ids.clone(),
        wall_volume,
        core_volume,
        warnings,
    })
}
