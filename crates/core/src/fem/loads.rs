use crate::fem::element::tet10_det_j;
use crate::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS, TRI6_POINTS, TRI6_WEIGHTS};
use crate::fem::shape::{tet10_values, tri6_derivatives, tri6_values};
use crate::geometry::{cross, dot};
use crate::mesh::Point;

pub enum Load {
    Pressure { faces: Vec<u32>, p: f64 },
    Force { faces: Vec<u32>, f: [f64; 3] },
}

pub fn load_vector(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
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

    for load in loads {
        let (selected, pressure, force) = match load {
            Load::Pressure { faces, p } => (faces, Some(*p), None),
            Load::Force { faces, f } => (faces, None, Some(*f)),
        };

        let mut area = 0.0;
        if force.is_some() {
            for (face, &id) in faces.iter().zip(face_ids) {
                if !selected.contains(&id) {
                    continue;
                }
                let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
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
            }
        }
        if force.is_some() && area == 0.0 {
            continue;
        }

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
                        let traction = match (pressure, force) {
                            (Some(p), None) => p * normal[component],
                            (None, Some(f)) => f[component] * dot(normal, normal).sqrt() / area,
                            _ => unreachable!(),
                        };
                        result[3 * node as usize + component] += values[local] * traction * weight;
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
        let f = load_vector(&nodes, &tets, &faces, &face_ids, density, gravity, &[]);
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
        let f = load_vector(&nodes, &tets, &faces, &face_ids, 0.0, [0.0; 3], &loads);
        close(resultant(&f), force);
    }

    #[test]
    fn pressure_resultant_is_pressure_integral_of_normal_area() {
        let (nodes, tets, faces, face_ids) = one_tet();
        let p = -2.5;
        let loads = [Load::Pressure { faces: vec![7], p }];
        let f = load_vector(&nodes, &tets, &faces, &face_ids, 0.0, [0.0; 3], &loads);
        close(resultant(&f), [0.0, 0.0, -p * 0.5]);
    }
}
