use std::sync::OnceLock;

use crate::fem::loads::{
    Target, face_adjacency, region_faces, target_polylines, target_seeds, within,
};
use crate::fem::quadrature::{TRI6_POINTS, TRI6_WEIGHTS};
use crate::fem::shape::{tri6_derivatives, tri6_values};
use crate::geometry::{FACE_ANGLE_DEG, Geometry, cross, dot, sub, unit};
use crate::mesh::{Lock, Point};
use crate::par::for_chunks;

#[derive(Clone, Copy, Default)]
pub struct SurfacePoint {
    pub point: Point,
    pub normal: Point,
    pub radius: f64,
}

#[derive(Clone, Default)]
pub struct Supports {
    pub fixed_faces: Vec<u32>,
    pub fixed_edges: Vec<u32>,
    pub fixed_vertices: Vec<u32>,
    pub fixed_points: Vec<Point>,
    pub rests_on_faces: Vec<u32>,
    pub lift_faces: Vec<u32>,
    /// Radius of the fixed region of each fixed edge, then each fixed vertex, then each fixed
    /// point. A missing value is zero.
    pub fixed_radii: Vec<f64>,
    pub rest_points: Vec<SurfacePoint>,
    pub lift_points: Vec<SurfacePoint>,
    /// Nodes that a fixed region holds. `resolve` sets them.
    pub fixed_nodes: Vec<u32>,
    /// Normal of each one-node face that `resolve` adds for a surface point.
    pub point_normals: Vec<(u32, Point)>,
}

fn nearest_node(nodes: &[Point], faces: &[[u32; 6]], point: Point) -> Option<u32> {
    let distance = |node: u32| {
        let offset = sub(nodes[node as usize], point);
        dot(offset, offset)
    };
    faces
        .iter()
        .flatten()
        .copied()
        .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
}

/// Converts the radii and the surface points to mesh data. A fixed region uses the region rule
/// of a localized force. A resting or lifting point adds faces with a new id: the faces of its
/// mesh face that are fully inside the radius, or one face on the nearest node with the point
/// normal. The returned faces are the input faces followed by the added faces.
pub fn resolve(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> (Supports, Vec<[u32; 6]>, Vec<u32>) {
    let mut resolved = Supports {
        fixed_radii: Vec::new(),
        rest_points: Vec::new(),
        lift_points: Vec::new(),
        ..supports.clone()
    };
    let mut all_faces = faces.to_vec();
    let mut all_ids = face_ids.to_vec();
    if supports.fixed_radii.iter().all(|&radius| radius <= 0.0)
        && supports.rest_points.is_empty()
        && supports.lift_points.is_empty()
    {
        return (resolved, all_faces, all_ids);
    }
    let adjacency = face_adjacency(faces);
    let targets = supports
        .fixed_edges
        .iter()
        .map(|edge| Target::Edges(std::slice::from_ref(edge)))
        .chain(
            supports
                .fixed_vertices
                .iter()
                .map(|&vertex| Target::Vertex(vertex)),
        )
        .chain(
            supports
                .fixed_points
                .iter()
                .map(|&point| Target::Point(point)),
        );
    for (target, &radius) in targets.zip(&supports.fixed_radii) {
        let polylines = target_polylines(geometry, 1.0, target);
        if radius <= 0.0 || polylines.is_empty() || polylines.iter().any(Vec::is_empty) {
            continue;
        }
        let seeds = target_seeds(nodes, faces, locks, geometry, 1.0, target);
        let active = region_faces(
            nodes,
            faces,
            &adjacency,
            &seeds,
            &polylines,
            radius,
            &|_| true,
        );
        for (face, _) in faces.iter().zip(active).filter(|(_, active)| *active) {
            resolved.fixed_nodes.extend(
                face.iter()
                    .filter(|&&node| within(&polylines, radius, nodes[node as usize])),
            );
        }
    }
    let points = supports
        .rest_points
        .iter()
        .map(|point| (point, false))
        .chain(supports.lift_points.iter().map(|point| (point, true)));
    for (index, (point, lift)) in points.enumerate() {
        let id = u32::MAX - 1 - index as u32;
        if lift {
            resolved.lift_faces.push(id);
        } else {
            resolved.rests_on_faces.push(id);
        }
        let target = Target::Point(point.point);
        let polylines = target_polylines(None, 1.0, target);
        let seeds = target_seeds(nodes, faces, locks, None, 1.0, target);
        let Some(seed) = seeds.iter().position(|&seed| seed) else {
            continue;
        };
        let region = if point.radius > 0.0 {
            region_faces(
                nodes,
                faces,
                &adjacency,
                &seeds,
                &polylines,
                point.radius,
                &|index| {
                    face_ids[index] == face_ids[seed]
                        && faces[index]
                            .iter()
                            .all(|&node| within(&polylines, point.radius, nodes[node as usize]))
                },
            )
        } else {
            Vec::new()
        };
        if region.iter().any(|&active| active) {
            for (face, _) in faces.iter().zip(region).filter(|(_, active)| *active) {
                all_faces.push(*face);
                all_ids.push(id);
            }
        } else if let Some(node) = nearest_node(nodes, faces, point.point) {
            all_faces.push([node; 6]);
            all_ids.push(id);
            resolved.point_normals.push((id, unit(point.normal)));
        }
    }
    (resolved, all_faces, all_ids)
}

const TRI6_NATURAL: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [0.5, 0.0],
    [0.5, 0.5],
    [0.0, 0.5],
];

fn support_data(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> (Vec<bool>, Vec<u32>, Vec<Vec<Vec<Point>>>) {
    let mut fixed = vec![false; nodes.len()];
    for (face, &id) in faces.iter().zip(face_ids) {
        if supports.fixed_faces.contains(&id) {
            for &node in face {
                fixed[node as usize] = true;
            }
        }
    }
    for (node, lock) in locks.iter().copied().enumerate() {
        match lock {
            Lock::Edge(edge) if supports.fixed_edges.contains(&edge) => fixed[node] = true,
            Lock::Corner(vertex) => {
                if supports.fixed_vertices.contains(&vertex) {
                    fixed[node] = true;
                }
                if let Some(geometry) = geometry
                    && let Some(point) = geometry
                        .vertices
                        .get(vertex as usize)
                        .map(|vertex| vertex.point)
                {
                    for &edge in &supports.fixed_edges {
                        if let Some(edge) = geometry.edges.get(edge as usize)
                            && (edge.points.first() == Some(&point)
                                || edge.points.last() == Some(&point))
                        {
                            fixed[node] = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for &point in &supports.fixed_points {
        if let Some(node) = nearest_node(nodes, faces, point) {
            fixed[node as usize] = true;
        }
    }
    for &node in &supports.fixed_nodes {
        fixed[node as usize] = true;
    }

    let mut rest_faces = supports.rests_on_faces.clone();
    rest_faces.sort_unstable();
    rest_faces.dedup();
    let mut normals: Vec<Vec<Vec<Point>>> = vec![vec![Vec::new(); rest_faces.len()]; nodes.len()];
    for (face, &id) in faces.iter().zip(face_ids) {
        let Ok(slot) = rest_faces.binary_search(&id) else {
            continue;
        };
        if let Some(&(_, normal)) = supports
            .point_normals
            .iter()
            .find(|(point, _)| *point == id)
        {
            normals[face[0] as usize][slot].push(normal);
            continue;
        }
        let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
        let mut area = 0.0;
        for (&natural, weight) in TRI6_POINTS.iter().zip(TRI6_WEIGHTS) {
            let derivatives = tri6_derivatives(natural[0], natural[1]);
            let mut tangents = [[0.0; 3]; 2];
            for (position, derivative) in positions.iter().zip(derivatives) {
                for coordinate in 0..2 {
                    for component in 0..3 {
                        tangents[coordinate][component] +=
                            position[component] * derivative[coordinate];
                    }
                }
            }
            let normal = cross(tangents[0], tangents[1]);
            area += dot(normal, normal).sqrt() * weight;
        }

        for (local, &node) in face.iter().enumerate() {
            let natural = TRI6_NATURAL[local];
            let derivatives = tri6_derivatives(natural[0], natural[1]);
            let mut tangents = [[0.0; 3]; 2];
            for (position, derivative) in positions.iter().zip(derivatives) {
                for coordinate in 0..2 {
                    for component in 0..3 {
                        tangents[coordinate][component] +=
                            position[component] * derivative[coordinate];
                    }
                }
            }
            let normal = cross(tangents[0], tangents[1]);
            if dot(normal, normal) > 0.0 {
                let normal = unit(normal);
                let groups = &mut normals[node as usize][slot];
                let group = groups
                    .iter()
                    .position(|sum| dot(unit(*sum), normal) >= FACE_ANGLE_DEG.to_radians().cos());
                if let Some(group) = group {
                    for component in 0..3 {
                        groups[group][component] += area * normal[component];
                    }
                } else {
                    groups.push(normal.map(|component| area * component));
                }
            }
        }
    }

    (fixed, rest_faces, normals)
}

fn selected_constraints(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
    active: Option<&[bool]>,
) -> Vec<Vec<Point>> {
    let (fixed, rest_faces, normals) =
        support_data(nodes, faces, face_ids, locks, geometry, supports);
    let mut constraints = Vec::with_capacity(nodes.len());
    for node in 0..nodes.len() {
        if fixed[node] {
            constraints.push(vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
            continue;
        }
        let mut basis: Vec<Point> = Vec::new();
        for (slot, directions) in normals[node].iter().enumerate() {
            if active.is_some_and(|active| !active[node])
                && supports.lift_faces.contains(&rest_faces[slot])
            {
                continue;
            }
            for normal in directions {
                if dot(*normal, *normal) == 0.0 {
                    continue;
                }
                let mut direction = unit(*normal);
                for _ in 0..2 {
                    for other in &basis {
                        let projection = dot(direction, *other);
                        for component in 0..3 {
                            direction[component] -= projection * other[component];
                        }
                    }
                }
                let length = dot(direction, direction).sqrt();
                if length > 1e-10 {
                    basis.push(direction.map(|component| component / length));
                }
            }
        }
        constraints.push(basis);
    }
    constraints
}

pub(crate) fn constraints(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> Vec<Vec<Point>> {
    selected_constraints(nodes, faces, face_ids, locks, geometry, supports, None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn nodal_constraints(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
    active: &[bool],
) -> Vec<Vec<Point>> {
    let mut current = supports.clone();
    current
        .rests_on_faces
        .extend(supports.lift_faces.iter().copied());
    selected_constraints(
        nodes,
        faces,
        face_ids,
        locks,
        geometry,
        &current,
        Some(active),
    )
}

pub(crate) fn project_constraints(constraints: &[Vec<Point>]) -> Vec<[[f64; 3]; 3]> {
    let projectors: Vec<_> = (0..constraints.len()).map(|_| OnceLock::new()).collect();
    for_chunks(constraints.len(), 4096, |range| {
        for node in range {
            let basis = &constraints[node];
            let mut projector = [[0.0; 3]; 3];
            for (i, row) in projector.iter_mut().enumerate() {
                row[i] = 1.0;
            }
            for normal in basis {
                for i in 0..3 {
                    for j in 0..3 {
                        projector[i][j] -= normal[i] * normal[j];
                    }
                }
            }
            projectors[node].set(projector).unwrap();
        }
    });
    projectors
        .into_iter()
        .map(|projector| projector.into_inner().unwrap())
        .collect()
}

pub fn projectors(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> Vec<[[f64; 3]; 3]> {
    project_constraints(&constraints(
        nodes, faces, face_ids, locks, geometry, supports,
    ))
}

pub(crate) fn contact_values(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    supports: &Supports,
    displacement: &[f64],
    reaction: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let lifting = Supports {
        rests_on_faces: supports.lift_faces.clone(),
        point_normals: supports.point_normals.clone(),
        ..Supports::default()
    };
    let (_, lift_ids, normals) = support_data(nodes, faces, face_ids, &[], None, &lifting);
    let values: Vec<_> = (0..faces.len()).map(|_| OnceLock::new()).collect();
    for_chunks(faces.len(), 4096, |range| {
        for index in range {
            let face = &faces[index];
            let id = face_ids[index];
            let mut gap = 0.0;
            let mut force = 0.0;
            if let Ok(slot) = lift_ids.binary_search(&id) {
                let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
                let derivatives = tri6_derivatives(1.0 / 3.0, 1.0 / 3.0);
                let mut tangents = [[0.0; 3]; 2];
                for (position, derivative) in positions.iter().zip(derivatives) {
                    for coordinate in 0..2 {
                        for component in 0..3 {
                            tangents[coordinate][component] +=
                                position[component] * derivative[coordinate];
                        }
                    }
                }
                let normal = supports
                    .point_normals
                    .iter()
                    .find(|(point, _)| *point == id)
                    .map_or_else(|| cross(tangents[0], tangents[1]), |&(_, normal)| normal);
                if dot(normal, normal) != 0.0 {
                    let normal = unit(normal);
                    let shape = tri6_values(1.0 / 3.0, 1.0 / 3.0);
                    let mut center = [0.0; 3];
                    for (local, &node) in face.iter().enumerate() {
                        let node = node as usize;
                        for component in 0..3 {
                            center[component] += shape[local] * displacement[3 * node + component];
                        }
                        let reaction = [
                            reaction[3 * node],
                            reaction[3 * node + 1],
                            reaction[3 * node + 2],
                        ];
                        for normal in &normals[node][slot] {
                            force -= dot(reaction, unit(*normal));
                        }
                    }
                    gap = dot(center, normal);
                }
            }
            values[index].set((gap, force)).unwrap();
        }
    });
    values
        .into_iter()
        .map(|value| value.into_inner().unwrap())
        .unzip()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn nodal_contact_values(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
    displacement: &[f64],
    reaction: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let mut current = supports.clone();
    current
        .rests_on_faces
        .extend(supports.lift_faces.iter().copied());
    let (fixed, rest_faces, normals) =
        support_data(nodes, faces, face_ids, locks, geometry, &current);
    let values: Vec<_> = (0..nodes.len()).map(|_| OnceLock::new()).collect();
    for_chunks(nodes.len(), 4096, |range| {
        for node in range {
            let mut gap = 0.0;
            let mut force = 0.0;
            if !fixed[node] {
                let displacement =
                    std::array::from_fn(|component| displacement[3 * node + component]);
                let reaction = std::array::from_fn(|component| reaction[3 * node + component]);
                let mut contact_normals = normals[node]
                    .iter()
                    .zip(&rest_faces)
                    .filter(|(_, id)| supports.lift_faces.contains(id))
                    .flat_map(|(directions, _)| directions)
                    .peekable();
                if contact_normals.peek().is_some() {
                    gap = f64::NEG_INFINITY;
                    force = f64::INFINITY;
                }
                for normal in contact_normals {
                    let normal = unit(*normal);
                    gap = gap.max(dot(displacement, normal));
                    force = force.min(-dot(reaction, normal));
                }
            }
            values[node].set((gap, force)).unwrap();
        }
    });
    values
        .into_iter()
        .map(|value| value.into_inner().unwrap())
        .unzip()
}

pub(crate) fn rigid_body_held(nodes: &[Point], constraints: &[Vec<Point>]) -> bool {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for point in nodes {
        for component in 0..3 {
            lo[component] = lo[component].min(point[component]);
            hi[component] = hi[component].max(point[component]);
        }
    }
    let center: Point = std::array::from_fn(|component| 0.5 * (lo[component] + hi[component]));
    let diagonal = (0..3)
        .map(|component| (hi[component] - lo[component]).powi(2))
        .sum::<f64>()
        .sqrt();
    let scale = if diagonal.is_finite() && diagonal > 0.0 {
        diagonal
    } else {
        1.0
    };
    let mut matrix = [[0.0; 6]; 6];
    for (point, directions) in nodes.iter().zip(constraints) {
        for &direction in directions {
            let r = [
                point[0] - center[0],
                point[1] - center[1],
                point[2] - center[2],
            ];
            let moment = cross(r, direction);
            let row = [
                direction[0],
                direction[1],
                direction[2],
                moment[0],
                moment[1],
                moment[2],
            ];
            for i in 0..6 {
                for j in 0..6 {
                    matrix[i][j] += row[i] * row[j] / scale.powi(2);
                }
            }
        }
    }
    for _ in 0..100 {
        let size = (0..6).map(|i| matrix[i][i].abs()).fold(0.0, f64::max);
        let mut largest_off_diagonal = 0.0_f64;
        for p in 0..5 {
            for q in p + 1..6 {
                let pq = matrix[p][q];
                largest_off_diagonal = largest_off_diagonal.max(pq.abs());
                if size == 0.0 || pq.abs() <= size * 1e-15 {
                    continue;
                }
                let pp = matrix[p][p];
                let qq = matrix[q][q];
                let tau = (qq - pp) / (2.0 * pq);
                let t =
                    if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + (1.0 + tau * tau).sqrt());
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;
                matrix[p][p] = pp - t * pq;
                matrix[q][q] = qq + t * pq;
                matrix[p][q] = 0.0;
                matrix[q][p] = 0.0;
                for k in 0..6 {
                    if k != p && k != q {
                        let kp = matrix[k][p];
                        let kq = matrix[k][q];
                        matrix[k][p] = c * kp - s * kq;
                        matrix[p][k] = matrix[k][p];
                        matrix[k][q] = s * kp + c * kq;
                        matrix[q][k] = matrix[k][q];
                    }
                }
            }
        }
        if size == 0.0 || largest_off_diagonal <= size * 1e-15 {
            break;
        }
    }
    let largest = (0..6).map(|i| matrix[i][i]).fold(0.0, f64::max);
    let smallest = (0..6).map(|i| matrix[i][i]).fold(f64::INFINITY, f64::min);
    let ratio = if largest > 0.0 {
        smallest / largest
    } else {
        0.0
    };
    ratio.is_finite() && ratio > 1e-10
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: [[f64; 3]; 3], expected: [[f64; 3]; 3]) {
        for i in 0..3 {
            for j in 0..3 {
                assert!(
                    (actual[i][j] - expected[i][j]).abs() < 1e-12,
                    "entry ({i}, {j}): {} != {}",
                    actual[i][j],
                    expected[i][j]
                );
            }
        }
    }

    #[test]
    fn fixed_face_has_zero_projector() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.5, 0.0, 0.0],
            [0.5, 0.5, 0.0],
            [0.0, 0.5, 0.0],
        ];
        let supports = Supports {
            fixed_faces: vec![2],
            ..Supports::default()
        };
        let p = projectors(
            &nodes,
            &[[0, 1, 2, 3, 4, 5]],
            &[2],
            &[Lock::Free; 6],
            None,
            &supports,
        );
        for projector in p {
            close(projector, [[0.0; 3]; 3]);
        }
    }

    fn perpendicular_faces() -> (Vec<Point>, [[u32; 6]; 2]) {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.5, 0.0, 0.0],
            [0.5, 0.5, 0.0],
            [0.0, 0.5, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 0.5],
            [0.5, 0.0, 0.5],
        ];
        (nodes, [[0, 1, 2, 3, 4, 5], [0, 6, 1, 7, 8, 3]])
    }

    #[test]
    fn two_perpendicular_rests_leave_one_direction() {
        let (nodes, faces) = perpendicular_faces();
        let supports = Supports {
            rests_on_faces: vec![0, 1],
            ..Supports::default()
        };
        let p = projectors(&nodes, &faces, &[0, 1], &[Lock::Free; 9], None, &supports);
        close(p[0], [[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
    }

    #[cfg(feature = "threads")]
    #[test]
    fn parallel_contact_and_projectors_are_identical_with_one_four_and_eight_threads() {
        let mut nodes = Vec::new();
        let mut faces = Vec::new();
        for index in 0..20_000 {
            let base = nodes.len() as u32;
            let x = 2.0 * index as f64;
            nodes.extend([
                [x, 0.0, 0.0],
                [x + 1.0, 0.0, 0.0],
                [x, 1.0, 0.0],
                [x + 0.5, 0.0, 0.0],
                [x + 0.5, 0.5, 0.0],
                [x, 0.5, 0.0],
            ]);
            faces.push(std::array::from_fn(|local| base + local as u32));
        }
        let face_ids = vec![0; faces.len()];
        let displacement: Vec<_> = (0..nodes.len())
            .flat_map(|node| {
                [
                    0.0001 * (node % 7) as f64,
                    -0.0002 * (node % 5) as f64,
                    0.0003 * (node % 3) as f64,
                ]
            })
            .collect();
        let reaction: Vec<_> = (0..nodes.len())
            .flat_map(|node| {
                [
                    0.1 * (node % 11) as f64,
                    -0.2 * (node % 13) as f64,
                    0.3 * (node % 17) as f64,
                ]
            })
            .collect();
        let supports = Supports {
            rests_on_faces: vec![0],
            lift_faces: vec![0],
            ..Supports::default()
        };
        let directions = constraints(&nodes, &faces, &face_ids, &[], None, &supports);
        let run = || {
            let contact = contact_values(
                &nodes,
                &faces,
                &face_ids,
                &supports,
                &displacement,
                &reaction,
            );
            (contact, project_constraints(&directions))
        };
        let serial = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap()
            .install(run);
        for threads in [4, 8] {
            let actual = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(run);
            assert_eq!(actual, serial);
        }
    }

    #[test]
    fn fixed_wins_over_rests_on() {
        let (nodes, faces) = perpendicular_faces();
        let supports = Supports {
            fixed_faces: vec![0],
            rests_on_faces: vec![0, 1],
            ..Supports::default()
        };
        let p = projectors(&nodes, &faces, &[0, 1], &[Lock::Free; 9], None, &supports);
        close(p[0], [[0.0; 3]; 3]);
    }
}
