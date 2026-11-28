use std::collections::{BTreeMap, VecDeque};

use crate::fem::element::tet10_det_j;
use crate::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS, TRI6_POINTS, TRI6_WEIGHTS};
use crate::fem::shape::{tet10_values, tri6_derivatives, tri6_values};
use crate::geometry::{Geometry, cross, dot, sub};
use crate::mesh::{Lock, Point};

pub enum Load {
    Pressure {
        faces: Vec<u32>,
        p: f64,
    },
    Force {
        faces: Vec<u32>,
        f: [f64; 3],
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
}

struct Sample {
    point: Point,
    values: [f64; 6],
    area: f64,
}

fn face_samples(nodes: &[Point], face: &[u32; 6]) -> Vec<Sample> {
    let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
    TRI6_POINTS
        .iter()
        .zip(TRI6_WEIGHTS)
        .map(|(&natural, weight)| {
            let values = tri6_values(natural[0], natural[1]);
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
                area: dot(normal, normal).sqrt() * weight,
            }
        })
        .collect()
}

fn add_force_samples(
    result: &mut [f64],
    faces: &[[u32; 6]],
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

fn face_adjacency(faces: &[[u32; 6]]) -> Vec<Vec<usize>> {
    let mut edges: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (index, face) in faces.iter().enumerate() {
        for local in 0..3 {
            let a = face[local];
            let b = face[(local + 1) % 3];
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
enum Target<'a> {
    Edges(&'a [u32]),
    Vertex(u32),
}

fn target_seeds(
    nodes: &[Point],
    faces: &[[u32; 6]],
    locks: &[Lock],
    geometry: &Geometry,
    scale: f64,
    target: Target<'_>,
) -> Vec<bool> {
    let tagged = locks.len() == nodes.len();
    let vertex_point = match target {
        Target::Vertex(vertex) => geometry
            .vertices
            .get(vertex as usize)
            .and_then(|vertex| geometry_point(geometry, vertex.point, scale)),
        Target::Edges(_) => None,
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

#[allow(clippy::too_many_arguments)]
fn add_localized_force(
    result: &mut [f64],
    nodes: &[Point],
    faces: &[[u32; 6]],
    adjacency: &[Vec<usize>],
    locks: &[Lock],
    geometry: &Geometry,
    scale: f64,
    target: Target<'_>,
    radius: f64,
    force: [f64; 3],
) {
    let radius_squared = radius * radius;
    let polylines = match target {
        Target::Edges(edges) => edges
            .iter()
            .filter_map(|&edge| geometry.edges.get(edge as usize))
            .map(|edge| {
                edge.points
                    .iter()
                    .filter_map(|&point| geometry_point(geometry, point, scale))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>(),
        Target::Vertex(vertex) => geometry
            .vertices
            .get(vertex as usize)
            .and_then(|vertex| geometry_point(geometry, vertex.point, scale))
            .map(|point| vec![vec![point]])
            .unwrap_or_default(),
    };
    if polylines.is_empty() || polylines.iter().any(Vec::is_empty) || radius <= 0.0 {
        return;
    }
    let inside = |point: Point| {
        polylines
            .iter()
            .any(|polyline| polyline_distance_squared(point, polyline) <= radius_squared)
    };
    let samples: Vec<_> = faces.iter().map(|face| face_samples(nodes, face)).collect();
    let eligible: Vec<_> = samples
        .iter()
        .map(|samples| samples.iter().any(|sample| inside(sample.point)))
        .collect();
    let seeds = target_seeds(nodes, faces, locks, geometry, scale, target);
    let mut active = vec![false; faces.len()];
    let mut visited = vec![false; faces.len()];
    let mut queue = VecDeque::new();
    for (index, &seed) in seeds.iter().enumerate() {
        if seed {
            visited[index] = true;
            queue.push_back(index);
        }
    }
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
    let fallback = !active.iter().any(|&active| active);
    if fallback {
        active.clone_from(&seeds);
    }
    let loaded = samples
        .into_iter()
        .zip(active)
        .enumerate()
        .filter_map(|(index, (samples, active))| {
            active.then(|| {
                (
                    index,
                    samples
                        .into_iter()
                        .filter(|sample| fallback || inside(sample.point))
                        .collect::<Vec<_>>(),
                )
            })
        })
        .collect();
    add_force_samples(result, faces, loaded, force);
}

#[allow(clippy::too_many_arguments)]
pub fn load_vector(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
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
        .any(|load| matches!(load, Load::EdgeForce { .. } | Load::VertexForce { .. }))
        .then(|| face_adjacency(faces));
    for load in loads {
        match load {
            Load::Pressure { faces: selected, p } => {
                for (face, &id) in faces.iter().zip(face_ids) {
                    if !selected.contains(&id) {
                        continue;
                    }
                    let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
                    for (&natural, weight) in TRI6_POINTS.iter().zip(TRI6_WEIGHTS) {
                        let values = tri6_values(natural[0], natural[1]);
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
                        for (local, &node) in face.iter().enumerate() {
                            for component in 0..3 {
                                result[3 * node as usize + component] +=
                                    values[local] * p * normal[component] * weight;
                            }
                        }
                    }
                }
            }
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
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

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
            &faces,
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
            &faces,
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
            &faces,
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
}
