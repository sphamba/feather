use std::collections::{BTreeMap, VecDeque};

use crate::fem::element::prism::penta15_self_weight;
use crate::fem::element::pyramid::pyra13_self_weight;
use crate::fem::element::quadrature::{
    TET10_POINTS, TET10_WEIGHTS, face_mass_quadrature, face_quadrature,
};
use crate::fem::element::shape::{face_center, face_shape, tet10_values};
use crate::fem::element::tet10_det_j;
use crate::fem::{Faces, corners};
use crate::geometry::bvh::closest_on_triangle;
use crate::geometry::{Geometry, cross, dot, sub, unit};
use crate::mesh::{Lock, Point};

#[derive(Clone)]
pub enum Load {
    Pressure {
        faces: Vec<u32>,
        p: f64,
    },
    Force {
        faces: Vec<u32>,
        f: [f64; 3],
    },
    Moment {
        faces: Vec<u32>,
        m: [f64; 3],
    },
    EdgeForce {
        edges: Vec<u32>,
        f: [f64; 3],
        radius: f64,
    },
    VertexForce {
        vertices: Vec<u32>,
        f: [f64; 3],
        radius: f64,
    },
    PointForce {
        point: Point,
        f: [f64; 3],
        radius: f64,
    },
}

pub(crate) struct Sample {
    point: Point,
    pub(crate) values: [f64; 8],
    derivatives: [[f64; 2]; 8],
    tangents: [[f64; 3]; 2],
    normal: Point,
    pub(crate) area: f64,
    weight: f64,
}

/// The quadrature samples of a TRI6 face (6 positions) or a QUAD8 face (8 positions).
fn position_samples(positions: &[Point]) -> Vec<Sample> {
    rule_samples(positions, face_quadrature(positions.len()))
}

/// The samples of [`face_mass_quadrature`] on a face.
pub(crate) fn mass_samples(nodes: &[Point], face: &[u32]) -> Vec<Sample> {
    let positions = face_positions(nodes, face);
    rule_samples(&positions, face_mass_quadrature(face.len()))
}

fn rule_samples(positions: &[Point], (points, weights): (&[[f64; 2]], &[f64])) -> Vec<Sample> {
    points
        .iter()
        .zip(weights)
        .map(|(&natural, &weight)| {
            let (values, derivatives) = face_shape(positions.len(), natural);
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
            let point = std::array::from_fn(|component| {
                positions
                    .iter()
                    .zip(values)
                    .map(|(position, value)| value * position[component])
                    .sum()
            });
            Sample {
                point,
                values,
                derivatives,
                tangents,
                normal,
                area: dot(normal, normal).sqrt() * weight,
                weight,
            }
        })
        .collect()
}

fn face_positions(nodes: &[Point], face: &[u32]) -> Vec<Point> {
    face.iter().map(|&node| nodes[node as usize]).collect()
}

fn face_samples(nodes: &[Point], face: &[u32]) -> Vec<Sample> {
    position_samples(&face_positions(nodes, face))
}

/// The nodal forces of a pressure on a TRI6 or QUAD8 face, 3 values for each node.
pub(crate) fn pressure_face_vector(positions: &[Point], p: f64, load_fraction: f64) -> [f64; 24] {
    let mut result = [0.0; 24];
    for sample in position_samples(positions) {
        for local in 0..positions.len() {
            for component in 0..3 {
                result[3 * local + component] += sample.values[local]
                    * p
                    * load_fraction
                    * sample.normal[component]
                    * sample.weight;
            }
        }
    }
    result
}

/// Assemble pressure on deformed positions at the given load fraction.
pub fn follower_pressure_vector(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    loads: &[Load],
    load_fraction: f64,
) -> Vec<f64> {
    let mut result = vec![0.0; 3 * nodes.len()];
    for load in loads {
        let Load::Pressure { faces: selected, p } = load else {
            continue;
        };
        for (face, &id) in faces.iter().zip(face_ids) {
            if !selected.contains(&id) {
                continue;
            }
            let local = pressure_face_vector(&face_positions(nodes, face), *p, load_fraction);
            for (local_node, &node) in face.iter().enumerate() {
                for component in 0..3 {
                    result[3 * node as usize + component] += local[3 * local_node + component];
                }
            }
        }
    }
    result
}

/// Return `d f_external / d u` for one deformed TRI6 or QUAD8 pressure face.
///
/// Rows and columns use local DOF `3 * node + component`. The matrix is
/// generally nonsymmetric. Its symmetric part can be used by a symmetric solver.
pub fn follower_pressure_face_tangent(
    positions: &[Point],
    p: f64,
    load_fraction: f64,
) -> [[f64; 24]; 24] {
    let mut result = [[0.0; 24]; 24];
    let count = positions.len();
    for sample in position_samples(positions) {
        for row_node in 0..count {
            for column_node in 0..count {
                for column_component in 0..3 {
                    let mut delta_tangent0 = [0.0; 3];
                    let mut delta_tangent1 = [0.0; 3];
                    delta_tangent0[column_component] = sample.derivatives[column_node][0];
                    delta_tangent1[column_component] = sample.derivatives[column_node][1];
                    let first = cross(delta_tangent0, sample.tangents[1]);
                    let second = cross(sample.tangents[0], delta_tangent1);
                    for row_component in 0..3 {
                        result[3 * row_node + row_component][3 * column_node + column_component] +=
                            sample.values[row_node]
                                * p
                                * load_fraction
                                * sample.weight
                                * (first[row_component] + second[row_component]);
                    }
                }
            }
        }
    }
    result
}

fn add_force_samples(
    result: &mut [f64],
    faces: Faces<'_>,
    loaded: Vec<(usize, Vec<Sample>)>,
    force: [f64; 3],
) {
    let area: f64 = loaded
        .iter()
        .flat_map(|(_, samples)| samples)
        .map(|sample| sample.area)
        .sum();
    if area == 0.0 {
        return;
    }
    for (index, samples) in loaded {
        for sample in samples {
            for (local, &node) in faces[index].iter().enumerate() {
                for component in 0..3 {
                    result[3 * node as usize + component] +=
                        sample.values[local] * sample.area * force[component] / area;
                }
            }
        }
    }
}

pub(crate) fn face_adjacency(faces: Faces<'_>) -> Vec<Vec<usize>> {
    let mut edges: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (index, face) in faces.iter().enumerate() {
        let corners = corners(face);
        for local in 0..corners.len() {
            let a = corners[local];
            let b = corners[(local + 1) % corners.len()];
            edges.entry((a.min(b), a.max(b))).or_default().push(index);
        }
    }
    let mut adjacency = vec![Vec::new(); faces.len()];
    for incident in edges.into_values() {
        for &a in &incident {
            for &b in &incident {
                if a != b {
                    adjacency[a].push(b);
                }
            }
        }
    }
    adjacency
}

fn geometry_point(geometry: &Geometry, point: u32, scale: f64) -> Option<Point> {
    geometry
        .mesh
        .vertices
        .get(point as usize)
        .map(|point| point.map(|value| scale * value))
}

#[derive(Clone, Copy)]
pub(crate) enum Target<'a> {
    Edges(&'a [u32]),
    Vertex(u32),
    Point(Point),
}

/// The squared distance from `point` to the flat triangles on the corners of `face`.
pub(crate) fn face_distance2(nodes: &[Point], face: &[u32], point: Point) -> f64 {
    let corners = corners(face);
    (1..corners.len() - 1)
        .map(|k| {
            let [a, b, c] = [0, k, k + 1].map(|corner| nodes[corners[corner] as usize]);
            let offset = sub(point, closest_on_triangle(point, a, b, c));
            dot(offset, offset)
        })
        .fold(f64::INFINITY, f64::min)
}

pub(crate) fn nearest_face(nodes: &[Point], faces: Faces<'_>, point: Point) -> Option<usize> {
    faces
        .iter()
        .map(|face| face_distance2(nodes, face, point))
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}

pub(crate) fn target_seeds(
    nodes: &[Point],
    faces: Faces<'_>,
    locks: &[Lock],
    geometry: Option<&Geometry>,
    scale: f64,
    target: Target<'_>,
) -> Vec<bool> {
    if let Target::Point(point) = target {
        let nearest = nearest_face(nodes, faces, point);
        return (0..faces.len())
            .map(|index| Some(index) == nearest)
            .collect();
    }
    let Some(geometry) = geometry else {
        return vec![false; faces.len()];
    };
    let tagged = locks.len() == nodes.len();
    let vertex_point = match target {
        Target::Vertex(vertex) => geometry
            .vertices
            .get(vertex as usize)
            .and_then(|vertex| geometry_point(geometry, vertex.point, scale)),
        Target::Edges(_) | Target::Point(_) => None,
    };
    faces
        .iter()
        .map(|face| {
            face.iter().any(|&node| {
                let index = node as usize;
                match target {
                    Target::Edges(edges) => edges.iter().any(|&edge| {
                        if tagged {
                            if locks[index] == Lock::Edge(edge) {
                                return true;
                            }
                            let Lock::Corner(vertex) = locks[index] else {
                                return false;
                            };
                            geometry
                                .vertices
                                .get(vertex as usize)
                                .is_some_and(|vertex| {
                                    geometry.edges.get(edge as usize).is_some_and(|edge| {
                                        edge.points.first() == Some(&vertex.point)
                                            || edge.points.last() == Some(&vertex.point)
                                    })
                                })
                        } else {
                            geometry.edges.get(edge as usize).is_some_and(|edge| {
                                edge.points.iter().any(|&point| {
                                    geometry_point(geometry, point, scale) == Some(nodes[index])
                                })
                            })
                        }
                    }),
                    Target::Vertex(vertex) => {
                        if tagged {
                            locks[index] == Lock::Corner(vertex)
                        } else {
                            vertex_point == Some(nodes[index])
                        }
                    }
                    Target::Point(_) => false,
                }
            })
        })
        .collect()
}

fn point_segment_distance_squared(point: Point, a: Point, b: Point) -> f64 {
    let direction = sub(b, a);
    let length_squared = dot(direction, direction);
    let offset = sub(point, a);
    let fraction = if length_squared == 0.0 {
        0.0
    } else {
        (dot(offset, direction) / length_squared).clamp(0.0, 1.0)
    };
    let closest = std::array::from_fn(|component| a[component] + fraction * direction[component]);
    dot(sub(point, closest), sub(point, closest))
}

fn polyline_distance_squared(point: Point, polyline: &[Point]) -> f64 {
    if polyline.len() == 1 {
        return dot(sub(point, polyline[0]), sub(point, polyline[0]));
    }
    polyline
        .windows(2)
        .map(|segment| point_segment_distance_squared(point, segment[0], segment[1]))
        .fold(f64::INFINITY, f64::min)
}

pub(crate) fn target_polylines(
    geometry: Option<&Geometry>,
    scale: f64,
    target: Target<'_>,
) -> Vec<Vec<Point>> {
    let geometry = match (target, geometry) {
        (Target::Point(point), _) => return vec![vec![point]],
        (_, Some(geometry)) => geometry,
        (_, None) => return Vec::new(),
    };
    match target {
        Target::Edges(edges) => edges
            .iter()
            .filter_map(|&edge| geometry.edges.get(edge as usize))
            .map(|edge| {
                edge.points
                    .iter()
                    .filter_map(|&point| geometry_point(geometry, point, scale))
                    .collect::<Vec<_>>()
            })
            .collect(),
        Target::Vertex(vertex) => geometry
            .vertices
            .get(vertex as usize)
            .and_then(|vertex| geometry_point(geometry, vertex.point, scale))
            .map(|point| vec![vec![point]])
            .unwrap_or_default(),
        Target::Point(_) => Vec::new(),
    }
}

pub(crate) fn within(polylines: &[Vec<Point>], radius: f64, point: Point) -> bool {
    polylines
        .iter()
        .any(|polyline| polyline_distance_squared(point, polyline) <= radius * radius)
}

/// True if the face corners are within the radius of the target, with a small tolerance for
/// mesh nodes on the zone boundary.
pub(crate) fn face_within(
    nodes: &[Point],
    face: &[u32],
    polylines: &[Vec<Point>],
    radius: f64,
) -> bool {
    corners(face)
        .iter()
        .all(|&node| within(polylines, radius * (1.0 + 1e-6), nodes[node as usize]))
}

/// Faces reached from the seed faces through allowed faces with all corners or a quadrature
/// point within the radius of the target.
#[allow(clippy::too_many_arguments)]
pub(crate) fn region_faces(
    nodes: &[Point],
    faces: Faces<'_>,
    adjacency: &[Vec<usize>],
    seeds: &[bool],
    polylines: &[Vec<Point>],
    radius: f64,
    allowed: &dyn Fn(usize) -> bool,
) -> Vec<bool> {
    let eligible: Vec<_> = faces
        .iter()
        .enumerate()
        .map(|(index, face)| {
            allowed(index)
                && (face_within(nodes, face, polylines, radius)
                    || face_samples(nodes, face)
                        .iter()
                        .any(|sample| within(polylines, radius, sample.point)))
        })
        .collect();
    let mut active = vec![false; faces.len()];
    let mut visited = seeds.to_vec();
    let mut queue: VecDeque<_> = (0..faces.len()).filter(|&index| seeds[index]).collect();
    while let Some(index) = queue.pop_front() {
        if eligible[index] {
            active[index] = true;
        }
        for &next in &adjacency[index] {
            if eligible[next] && !visited[next] {
                visited[next] = true;
                queue.push_back(next);
            }
        }
    }
    active
}

#[allow(clippy::too_many_arguments)]
fn add_localized_force(
    result: &mut [f64],
    nodes: &[Point],
    faces: Faces<'_>,
    adjacency: &[Vec<usize>],
    locks: &[Lock],
    geometry: &Geometry,
    scale: f64,
    target: Target<'_>,
    radius: f64,
    force: [f64; 3],
) {
    let polylines = target_polylines(Some(geometry), scale, target);
    if polylines.is_empty() || polylines.iter().any(Vec::is_empty) || radius <= 0.0 {
        return;
    }
    let seeds = target_seeds(nodes, faces, locks, Some(geometry), scale, target);
    let mut active = region_faces(nodes, faces, adjacency, &seeds, &polylines, radius, &|_| {
        true
    });
    let fallback = !active.iter().any(|&active| active);
    if fallback {
        active = seeds;
    }
    let loaded = faces
        .iter()
        .zip(active)
        .enumerate()
        .filter(|(_, (_, active))| *active)
        .map(|(index, (face, _))| {
            (
                index,
                face_samples(nodes, face)
                    .into_iter()
                    .filter(|sample| {
                        fallback
                            || face_within(nodes, face, &polylines, radius)
                            || within(&polylines, radius, sample.point)
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    add_force_samples(result, faces, loaded, force);
}

#[allow(clippy::too_many_arguments)]
/// Assemble gravity and non-pressure loads on reference positions.
pub fn dead_load_vector(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    scale: f64,
    density: f64,
    gravity: [f64; 3],
    loads: &[Load],
) -> Vec<f64> {
    let mut result = vec![0.0; 3 * nodes.len()];

    for tet in tets {
        let positions: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
        for (&natural, weight) in TET10_POINTS.iter().zip(TET10_WEIGHTS) {
            let values = tet10_values(natural[0], natural[1], natural[2]);
            let factor = density * tet10_det_j(&positions, natural) * weight;
            for (local, &node) in tet.iter().enumerate() {
                for component in 0..3 {
                    result[3 * node as usize + component] +=
                        values[local] * factor * gravity[component];
                }
            }
        }
    }

    let adjacency = loads
        .iter()
        .any(|load| {
            matches!(
                load,
                Load::EdgeForce { .. } | Load::VertexForce { .. } | Load::PointForce { .. }
            )
        })
        .then(|| face_adjacency(faces));
    for load in loads {
        match load {
            Load::Pressure { .. } | Load::Moment { .. } => {}
            Load::Force { faces: selected, f } => {
                let loaded = faces
                    .iter()
                    .zip(face_ids)
                    .enumerate()
                    .filter(|(_, (_, id))| selected.contains(id))
                    .map(|(index, (face, _))| (index, face_samples(nodes, face)))
                    .collect();
                add_force_samples(&mut result, faces, loaded, *f);
            }
            Load::EdgeForce { edges, f, radius } => {
                if let (Some(geometry), Some(adjacency)) = (geometry, adjacency.as_deref()) {
                    add_localized_force(
                        &mut result,
                        nodes,
                        faces,
                        adjacency,
                        locks,
                        geometry,
                        scale,
                        Target::Edges(edges),
                        *radius,
                        *f,
                    );
                }
            }
            Load::VertexForce {
                vertices,
                f,
                radius,
            } => {
                if let (Some(geometry), Some(adjacency)) = (geometry, adjacency.as_deref()) {
                    for &vertex in vertices {
                        add_localized_force(
                            &mut result,
                            nodes,
                            faces,
                            adjacency,
                            locks,
                            geometry,
                            scale,
                            Target::Vertex(vertex),
                            *radius,
                            f.map(|force| force / vertices.len() as f64),
                        );
                    }
                }
            }
            Load::PointForce { point, f, radius } => {
                if let (Some(geometry), Some(adjacency)) = (geometry, adjacency.as_deref()) {
                    add_localized_force(
                        &mut result,
                        nodes,
                        faces,
                        adjacency,
                        locks,
                        geometry,
                        scale,
                        Target::Point(*point),
                        *radius,
                        *f,
                    );
                }
            }
        }
    }
    result
}

/// The area and the unit normal of a TRI6 or QUAD8 face from its center.
fn face_area_normal(positions: &[Point]) -> (f64, Point) {
    let area = if positions.len() == 8 { 4.0 } else { 0.5 };
    let (_, derivatives) = face_shape(positions.len(), face_center(positions.len()));
    let mut tangents = [[0.0; 3]; 2];
    for (position, derivative) in positions.iter().zip(derivatives) {
        for axis in 0..2 {
            for component in 0..3 {
                tangents[axis][component] += position[component] * derivative[axis];
            }
        }
    }
    let normal = cross(tangents[0], tangents[1]);
    (area * dot(normal, normal).sqrt(), unit(normal))
}

fn orthogonal_rotation(covariance: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut eigenvectors = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut symmetric: [[f64; 3]; 3] = std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            (0..3)
                .map(|k| covariance[k][row] * covariance[k][column])
                .sum()
        })
    });
    for _ in 0..30 {
        let (p, q) = (0..3)
            .flat_map(|row| (row + 1..3).map(move |column| (row, column)))
            .max_by(|&(a, b), &(c, d)| symmetric[a][b].abs().total_cmp(&symmetric[c][d].abs()))
            .expect("a 3 by 3 matrix has off-diagonal terms");
        let scale = symmetric
            .iter()
            .flatten()
            .fold(0.0_f64, |a, b| a.max(b.abs()));
        if symmetric[p][q].abs() <= 1e-14 * scale.max(1.0) {
            break;
        }
        let tau = (symmetric[q][q] - symmetric[p][p]) / (2.0 * symmetric[p][q]);
        let t = if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + (1.0 + tau * tau).sqrt());
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;
        for values in &mut symmetric {
            let kp = values[p];
            let kq = values[q];
            values[p] = c * kp - s * kq;
            values[q] = s * kp + c * kq;
        }
        for k in 0..3 {
            let pk = symmetric[p][k];
            let qk = symmetric[q][k];
            symmetric[p][k] = c * pk - s * qk;
            symmetric[q][k] = s * pk + c * qk;
            let vp = eigenvectors[k][p];
            let vq = eigenvectors[k][q];
            eigenvectors[k][p] = c * vp - s * vq;
            eigenvectors[k][q] = s * vp + c * vq;
        }
    }
    let mut rotation = [[0.0; 3]; 3];
    for source in 0..3 {
        let axis = std::array::from_fn(|row| {
            (0..3)
                .map(|column| covariance[row][column] * eigenvectors[column][source])
                .sum::<f64>()
        });
        let length = dot(axis, axis).sqrt().max(f64::MIN_POSITIVE);
        for row in 0..3 {
            for column in 0..3 {
                rotation[row][column] += axis[row] / length * eigenvectors[column][source];
            }
        }
    }
    rotation
}

fn area_center(samples: &[Sample], weights: &[Sample]) -> Point {
    let area: f64 = weights.iter().map(|sample| sample.area).sum();
    samples
        .iter()
        .zip(weights)
        .fold([0.0; 3], |center, (sample, weight)| {
            std::array::from_fn(|i| center[i] + weight.area * sample.point[i] / area)
        })
}

/// Best-fit rotation of the current faces to the reference faces: the polar part of the area
/// covariance about the area centroids, plus a normal term that keeps a planar selection regular.
fn best_fit_rotation(reference: &[Vec<Point>], current: &[Vec<Point>]) -> [[f64; 3]; 3] {
    let samples: Vec<Sample> = reference.iter().flat_map(|p| position_samples(p)).collect();
    let current_samples: Vec<Sample> = current.iter().flat_map(|p| position_samples(p)).collect();
    let center = area_center(&samples, &samples);
    let current_center = area_center(&current_samples, &samples);
    let mut covariance = [[0.0; 3]; 3];
    let mut second_moment = 0.0;
    for (sample, current_sample) in samples.iter().zip(&current_samples) {
        let r = sub(sample.point, center);
        let current_r = sub(current_sample.point, current_center);
        second_moment += sample.area * dot(r, r);
        for row in 0..3 {
            for column in 0..3 {
                covariance[row][column] += sample.area * current_r[row] * r[column];
            }
        }
    }
    let normals: Vec<(f64, Point, Point)> = reference
        .iter()
        .zip(current)
        .map(|(reference, current)| {
            let (area, reference_normal) = face_area_normal(reference);
            (area, face_area_normal(current).1, reference_normal)
        })
        .collect();
    let area: f64 = normals.iter().map(|(area, ..)| area).sum();
    for (face_area, current_normal, reference_normal) in normals {
        for row in 0..3 {
            for column in 0..3 {
                covariance[row][column] += second_moment * face_area / area
                    * current_normal[row]
                    * reference_normal[column];
            }
        }
    }
    orthogonal_rotation(covariance)
}

/// Nodal forces of one moment `m` on the selected faces, one array for each face in the order of
/// `faces`. The traction is `t = (I⁻¹ m) × r` on the reference faces, with `r` from the area
/// centroid and `I` the area inertia tensor of the whole selection. The best-fit rotation of the
/// whole selection turns it (docs/design/0013-large-rotation.md).
pub fn moment_face_forces(
    reference_nodes: &[Point],
    current_nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    selected: &[u32],
    moment: [f64; 3],
    load_fraction: f64,
) -> Vec<(usize, [f64; 24])> {
    let indices: Vec<usize> = (0..faces.len())
        .filter(|&index| selected.contains(&face_ids[index]))
        .collect();
    let positions = |nodes: &[Point]| -> Vec<Vec<Point>> {
        indices
            .iter()
            .map(|&index| face_positions(nodes, &faces[index]))
            .collect()
    };
    let (reference, current) = (positions(reference_nodes), positions(current_nodes));
    let samples: Vec<Sample> = reference.iter().flat_map(|p| position_samples(p)).collect();
    let center = area_center(&samples, &samples);
    let mut inertia = [[0.0; 3]; 3];
    for sample in &samples {
        let r = sub(sample.point, center);
        let length_squared = dot(r, r);
        for row in 0..3 {
            for column in 0..3 {
                inertia[row][column] += sample.area
                    * (if row == column { length_squared } else { 0.0 } - r[row] * r[column]);
            }
        }
    }
    let inverse = crate::fem::element::inv3(inertia);
    let axis_vector: Point = std::array::from_fn(|row| {
        (0..3)
            .map(|column| inverse[row][column] * moment[column])
            .sum()
    });
    let rotation = best_fit_rotation(&reference, &current);
    let mut rest = &samples[..];
    indices
        .into_iter()
        .map(|index| {
            let (samples, tail) = rest.split_at(face_quadrature(faces[index].len()).1.len());
            rest = tail;
            let mut force = [0.0; 24];
            for sample in samples {
                let traction = cross(axis_vector, sub(sample.point, center));
                for node in 0..faces[index].len() {
                    for row in 0..3 {
                        for column in 0..3 {
                            force[3 * node + row] += load_fraction
                                * sample.values[node]
                                * sample.area
                                * rotation[row][column]
                                * traction[column];
                        }
                    }
                }
            }
            (index, force)
        })
        .collect()
}

pub fn follower_moment_vector(
    reference_nodes: &[Point],
    current_nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    loads: &[Load],
    load_fraction: f64,
) -> Vec<f64> {
    let mut result = vec![0.0; 3 * reference_nodes.len()];
    for load in loads {
        let Load::Moment { faces: selected, m } = load else {
            continue;
        };
        let forces = moment_face_forces(
            reference_nodes,
            current_nodes,
            faces,
            face_ids,
            selected,
            *m,
            load_fraction,
        );
        for (index, local) in forces {
            for (local_node, &node) in faces[index].iter().enumerate() {
                for component in 0..3 {
                    result[3 * node as usize + component] += local[3 * local_node + component];
                }
            }
        }
    }
    result
}

pub fn moment_vector(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    loads: &[Load],
    load_fraction: f64,
) -> Vec<f64> {
    follower_moment_vector(nodes, nodes, faces, face_ids, loads, load_fraction)
}

/// Load stiffness of one face of a moment selection. It turns the current face force `force` with
/// the best-fit rotation of this face. This is exact for a rigid rotation of the selection, and it
/// keeps the matrix pattern of the face.
pub fn moment_face_tangent(
    reference: &[Point],
    current: &[Point],
    force: &[f64; 24],
) -> [[f64; 24]; 24] {
    let step = 1e-6;
    let reference = [reference.to_vec()];
    let rotation = |current: Vec<Point>| best_fit_rotation(&reference, &[current]);
    let base = rotation(current.to_vec());
    let local: [f64; 24] = std::array::from_fn(|index| {
        let node = index / 3;
        (0..3)
            .map(|k| base[k][index % 3] * force[3 * node + k])
            .sum()
    });
    let mut tangent = [[0.0; 24]; 24];
    for column in 0..3 * current.len() {
        let mut plus = current.to_vec();
        let mut minus = current.to_vec();
        plus[column / 3][column % 3] += step;
        minus[column / 3][column % 3] -= step;
        let (r_plus, r_minus) = (rotation(plus), rotation(minus));
        for node in 0..current.len() {
            for row in 0..3 {
                tangent[3 * node + row][column] = (0..3)
                    .map(|k| (r_plus[row][k] - r_minus[row][k]) * local[3 * node + k])
                    .sum::<f64>()
                    / (2.0 * step);
            }
        }
    }
    tangent
}

#[allow(clippy::too_many_arguments)]
pub fn load_vector(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    scale: f64,
    density: f64,
    gravity: [f64; 3],
    loads: &[Load],
) -> Vec<f64> {
    let mut result = dead_load_vector(
        nodes, tets, faces, face_ids, locks, geometry, scale, density, gravity, loads,
    );
    let pressure = follower_pressure_vector(nodes, faces, face_ids, loads, 1.0);
    for (value, pressure) in result.iter_mut().zip(pressure) {
        *value += pressure;
    }
    let moment = moment_vector(nodes, faces, face_ids, loads, 1.0);
    for (value, moment) in result.iter_mut().zip(moment) {
        *value += moment;
    }
    result
}

#[allow(clippy::too_many_arguments)]
pub fn mixed_dead_load_vector(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    scale: f64,
    density: f64,
    infill: f64,
    gravity: [f64; 3],
    loads: &[Load],
) -> Vec<f64> {
    let density = |cell: usize| {
        density
            * if crate::fem::is_raw(raw_cells, cell) {
                1.0
            } else {
                infill
            }
    };
    let mut result = dead_load_vector(
        nodes, tets, faces, face_ids, locks, geometry, scale, 0.0, gravity, loads,
    );
    for (index, tet) in tets.iter().enumerate() {
        let positions = tet.map(|node| nodes[node as usize]);
        let density = density(index);
        for (&natural, weight) in TET10_POINTS.iter().zip(TET10_WEIGHTS) {
            let values = tet10_values(natural[0], natural[1], natural[2]);
            let factor = density * tet10_det_j(&positions, natural) * weight;
            for (local, &node) in tet.iter().enumerate() {
                for component in 0..3 {
                    result[3 * node as usize + component] +=
                        values[local] * factor * gravity[component];
                }
            }
        }
    }
    for (index, prism) in prisms.iter().enumerate() {
        let positions = prism.map(|node| nodes[node as usize]);
        let force = penta15_self_weight(&positions, density(tets.len() + index), gravity);
        for (local, &node) in prism.iter().enumerate() {
            for component in 0..3 {
                result[3 * node as usize + component] += force[3 * local + component];
            }
        }
    }
    for (index, pyramid) in pyramids.iter().enumerate() {
        let positions = pyramid.map(|node| nodes[node as usize]);
        let cell = tets.len() + prisms.len() + index;
        let force = pyra13_self_weight(&positions, density(cell), gravity);
        for (local, &node) in pyramid.iter().enumerate() {
            for component in 0..3 {
                result[3 * node as usize + component] += force[3 * local + component];
            }
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
pub fn mixed_load_vector(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    scale: f64,
    density: f64,
    infill: f64,
    gravity: [f64; 3],
    loads: &[Load],
) -> Vec<f64> {
    let mut result = mixed_dead_load_vector(
        nodes, tets, prisms, pyramids, raw_cells, faces, face_ids, locks, geometry, scale, density,
        infill, gravity, loads,
    );
    for ((value, pressure), moment) in result
        .iter_mut()
        .zip(follower_pressure_vector(nodes, faces, face_ids, loads, 1.0))
        .zip(moment_vector(nodes, faces, face_ids, loads, 1.0))
    {
        *value += pressure + moment;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infill_prism_weight_scales_with_infill() {
        let corners = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        let level = |z: f64| corners.map(|[x, y, _]| [x, y, z]);
        let mut nodes = [level(0.0), level(2.0)].concat();
        for face in 0..2 {
            for i in 0..3 {
                let [a, b] = [3 * face + i, 3 * face + (i + 1) % 3].map(|k| nodes[k]);
                nodes.push(std::array::from_fn(|k| 0.5 * (a[k] + b[k])));
            }
        }
        for i in 0..3 {
            nodes.push(std::array::from_fn(|k| {
                0.5 * (nodes[i][k] + nodes[i + 3][k])
            }));
        }
        let prism = [std::array::from_fn(|i| i as u32)];
        let weight = |raw_cells: &[bool]| {
            let f = mixed_dead_load_vector(
                &nodes,
                &[],
                &prism,
                &[],
                raw_cells,
                Faces::default(),
                &[],
                &[],
                None,
                1.0,
                1.0,
                0.25,
                [0.0, 0.0, -1.0],
                &[],
            );
            f.iter().skip(2).step_by(3).sum::<f64>()
        };
        assert!((weight(&[]) + 1.0).abs() < 1e-12);
        assert!((weight(&[false]) + 0.25).abs() < 1e-12);
    }

    #[allow(clippy::type_complexity)]
    fn one_tet() -> (Vec<Point>, [[u32; 10]; 1], [[u32; 6]; 1], [u32; 1]) {
        let nodes = vec![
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
        (
            nodes,
            [[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]],
            [[0, 2, 1, 6, 5, 4]],
            [7],
        )
    }

    fn resultant(f: &[f64]) -> [f64; 3] {
        let (nodes, _) = f.as_chunks::<3>();
        std::array::from_fn(|component| nodes.iter().map(|node| node[component]).sum())
    }

    fn close(actual: [f64; 3], expected: [f64; 3]) {
        for component in 0..3 {
            assert!(
                (actual[component] - expected[component]).abs() < 1e-12,
                "component {component}: {} != {}",
                actual[component],
                expected[component]
            );
        }
    }

    #[test]
    fn self_weight_resultant_is_density_gravity_volume() {
        let (nodes, tets, faces, face_ids) = one_tet();
        let density = 1.2e-9;
        let gravity = [10.0, -20.0, 9810.0];
        let f = load_vector(
            &nodes,
            &tets,
            Faces::tri6(&faces),
            &face_ids,
            &[],
            None,
            1.0,
            density,
            gravity,
            &[],
        );
        close(resultant(&f), gravity.map(|g| density * g / 6.0));
    }

    #[test]
    fn force_resultant_is_total_force() {
        let (nodes, tets, faces, face_ids) = one_tet();
        let force = [3.0, -4.0, 12.0];
        let loads = [Load::Force {
            faces: vec![7],
            f: force,
        }];
        let f = load_vector(
            &nodes,
            &tets,
            Faces::tri6(&faces),
            &face_ids,
            &[],
            None,
            1.0,
            0.0,
            [0.0; 3],
            &loads,
        );
        close(resultant(&f), force);
    }

    #[test]
    fn pressure_resultant_is_pressure_integral_of_normal_area() {
        let (nodes, tets, faces, face_ids) = one_tet();
        let p = -2.5;
        let loads = [Load::Pressure { faces: vec![7], p }];
        let f = load_vector(
            &nodes,
            &tets,
            Faces::tri6(&faces),
            &face_ids,
            &[],
            None,
            1.0,
            0.0,
            [0.0; 3],
            &loads,
        );
        close(resultant(&f), [0.0, 0.0, -p * 0.5]);
    }

    #[test]
    fn follower_pressure_rotates_and_its_tangent_matches_finite_differences() {
        let (nodes, _, faces, face_ids) = one_tet();
        let nodes: Vec<_> = nodes
            .into_iter()
            .map(|point| [point[0], -point[2], point[1]])
            .collect();
        let p = -2.5;
        let load_fraction = 0.4;
        let loads = [Load::Pressure { faces: vec![7], p }];
        let f = follower_pressure_vector(
            &nodes,
            Faces::tri6(&faces),
            &face_ids,
            &loads,
            load_fraction,
        );
        close(resultant(&f), [0.0, p * load_fraction * 0.5, 0.0]);

        let positions: [Point; 6] = std::array::from_fn(|i| nodes[faces[0][i] as usize]);
        let tangent = follower_pressure_face_tangent(&positions, p, load_fraction);
        let step = 1e-6;
        for column in 0..18 {
            let mut plus = positions;
            let mut minus = positions;
            plus[column / 3][column % 3] += step;
            minus[column / 3][column % 3] -= step;
            let f_plus = pressure_face_vector(&plus, p, load_fraction);
            let f_minus = pressure_face_vector(&minus, p, load_fraction);
            for row in 0..18 {
                let expected = (f_plus[row] - f_minus[row]) / (2.0 * step);
                assert!(
                    (tangent[row][column] - expected).abs() < 1e-8,
                    "entry ({row}, {column}): {} != {expected}",
                    tangent[row][column]
                );
            }
        }
    }

    #[test]
    fn moment_follows_an_exact_rigid_rotation() {
        let (nodes, _, faces, face_ids) = one_tet();
        let current: Vec<Point> = nodes.iter().map(|p| [-p[1], p[0], p[2]]).collect();
        let force = follower_moment_vector(
            &nodes,
            &current,
            Faces::tri6(&faces),
            &face_ids,
            &[Load::Moment {
                faces: vec![7],
                m: [0.0, 0.0, 3.0],
            }],
            1.0,
        );
        close(resultant(&force), [0.0, 0.0, 0.0]);
        let center = faces[0].iter().fold([0.0; 3], |sum, &node| {
            std::array::from_fn(|i| sum[i] + current[node as usize][i] / 6.0)
        });
        let mut actual = [0.0; 3];
        for (node, f) in current.iter().zip(force.as_chunks::<3>().0) {
            let contribution = cross(sub(*node, center), *f);
            for i in 0..3 {
                actual[i] += contribution[i];
            }
        }
        close(actual, [0.0, 0.0, 3.0]);
    }

    /// The square `[1, 3] × [−1, 1]` at `z = 5` in `2n²` TRI6 faces, with 2 face ids.
    fn split_square(n: usize) -> (Vec<Point>, Vec<[u32; 6]>, Vec<u32>) {
        let side = 2 * n + 1;
        let nodes = (0..side * side)
            .map(|k| {
                let step = 1.0 / n as f64;
                [
                    1.0 + step * (k % side) as f64,
                    -1.0 + step * (k / side) as f64,
                    5.0,
                ]
            })
            .collect();
        let id = |i: usize, j: usize| (j * side + i) as u32;
        let mut faces = Vec::new();
        for j in (0..2 * n).step_by(2) {
            for i in (0..2 * n).step_by(2) {
                let [a, b, c, d] = [id(i, j), id(i + 2, j), id(i + 2, j + 2), id(i, j + 2)];
                let middle = id(i + 1, j + 1);
                faces.push([a, b, c, id(i + 1, j), id(i + 2, j + 1), middle]);
                faces.push([a, c, d, middle, id(i + 1, j + 2), id(i, j + 1)]);
            }
        }
        let face_ids = (0..faces.len()).map(|index| (index % 2) as u32).collect();
        (nodes, faces, face_ids)
    }

    /// The square of [`split_square`] in `n²` QUAD8 faces, with 2 face ids.
    fn quad_square(n: usize) -> (Vec<Point>, Vec<[u32; 8]>, Vec<u32>) {
        let (nodes, _, _) = split_square(n);
        let side = 2 * n + 1;
        let id = |i: usize, j: usize| (j * side + i) as u32;
        let mut quads = Vec::new();
        for j in (0..2 * n).step_by(2) {
            for i in (0..2 * n).step_by(2) {
                quads.push([
                    id(i, j),
                    id(i + 2, j),
                    id(i + 2, j + 2),
                    id(i, j + 2),
                    id(i + 1, j),
                    id(i + 2, j + 1),
                    id(i + 1, j + 2),
                    id(i, j + 1),
                ]);
            }
        }
        let face_ids = (0..quads.len()).map(|index| (index % 2) as u32).collect();
        (nodes, quads, face_ids)
    }

    #[test]
    fn uniform_pressure_on_a_quad8_face_gives_the_exact_nodal_forces() {
        let (nodes, quads, _) = quad_square(1);
        let p = 1.5;
        let loads = [Load::Pressure { faces: vec![4], p }];
        let f = follower_pressure_vector(&nodes, Faces::new(&[], &quads), &[4], &loads, 1.0);
        // The area is 4: the corners take -1/12 and the mid-edge nodes 1/3 of the force.
        close(resultant(&f), [0.0, 0.0, 4.0 * p]);
        for (local, &node) in quads[0].iter().enumerate() {
            let share = if local < 4 { -1.0 / 12.0 } else { 1.0 / 3.0 };
            close(
                f[3 * node as usize..][..3].try_into().unwrap(),
                [0.0, 0.0, 4.0 * p * share],
            );
        }
        let force = [1.0, -2.0, 3.0];
        let loads = [Load::Force {
            faces: vec![4],
            f: force,
        }];
        let f = load_vector(
            &nodes,
            &[],
            Faces::new(&[], &quads),
            &[4],
            &[],
            None,
            1.0,
            0.0,
            [0.0; 3],
            &loads,
        );
        close(resultant(&f), force);
    }

    #[test]
    fn follower_pressure_tangent_of_a_quad8_face_matches_finite_differences() {
        let (nodes, quads, _) = quad_square(1);
        let mut positions: Vec<Point> = quads[0].iter().map(|&n| nodes[n as usize]).collect();
        positions[5][2] += 0.3;
        positions[2][0] += 0.2;
        let (p, load_fraction) = (-2.5, 0.4);
        let tangent = follower_pressure_face_tangent(&positions, p, load_fraction);
        let step = 1e-6;
        for column in 0..24 {
            let (mut plus, mut minus) = (positions.clone(), positions.clone());
            plus[column / 3][column % 3] += step;
            minus[column / 3][column % 3] -= step;
            let f_plus = pressure_face_vector(&plus, p, load_fraction);
            let f_minus = pressure_face_vector(&minus, p, load_fraction);
            for row in 0..24 {
                let expected = (f_plus[row] - f_minus[row]) / (2.0 * step);
                assert!((tangent[row][column] - expected).abs() < 1e-8);
            }
        }
    }

    #[test]
    fn moment_is_one_linear_traction_on_the_whole_selection() {
        let loads = [Load::Moment {
            faces: vec![0, 1],
            m: [1.0, 2.0, 3.0],
        }];
        let expected = [[0.0, -1.5, 0.0], [1.5, 0.0, 0.0], [-2.0, 1.0, 0.0]];
        let cases = [1, 3].into_iter().flat_map(|n| {
            let (nodes, faces, face_ids) = split_square(n);
            let (_, quads, quad_ids) = quad_square(n);
            [
                (nodes.clone(), faces, vec![], face_ids),
                (nodes, vec![], quads, quad_ids),
            ]
        });
        for (nodes, faces, quads, face_ids) in cases {
            let faces = Faces::new(&faces, &quads);
            let force = moment_vector(&nodes, faces, &face_ids, &loads, 1.0);
            close(resultant(&force), [0.0; 3]);
            for (row, expected) in expected.iter().enumerate() {
                let actual = std::array::from_fn(|column| {
                    nodes
                        .iter()
                        .zip(force.as_chunks::<3>().0)
                        .map(|(x, f)| f[row] * x[column])
                        .sum()
                });
                close(actual, *expected);
            }
            let current: Vec<Point> = nodes.iter().map(|x| [x[0], -x[2], x[1]]).collect();
            let turned = follower_moment_vector(&nodes, &current, faces, &face_ids, &loads, 1.0);
            for (f, turned) in force
                .as_chunks::<3>()
                .0
                .iter()
                .zip(turned.as_chunks::<3>().0)
            {
                close(*turned, [f[0], -f[2], f[1]]);
            }
        }
    }
}
