use crate::fem::quadrature::{TRI6_POINTS, TRI6_WEIGHTS};
use crate::fem::shape::tri6_derivatives;
use crate::geometry::{FACE_ANGLE_DEG, Geometry, cross, dot, unit};
use crate::mesh::{Lock, Point};

#[derive(Default)]
pub struct Supports {
    pub fixed_faces: Vec<u32>,
    pub fixed_edges: Vec<u32>,
    pub fixed_vertices: Vec<u32>,
    pub rests_on_faces: Vec<u32>,
}

const TRI6_NATURAL: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [1.0, 0.0],
    [0.0, 1.0],
    [0.5, 0.0],
    [0.5, 0.5],
    [0.0, 0.5],
];

pub fn projectors(
    nodes: &[Point],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> Vec<[[f64; 3]; 3]> {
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

    let mut rest_faces = supports.rests_on_faces.clone();
    rest_faces.sort_unstable();
    rest_faces.dedup();
    let mut normals: Vec<Vec<Vec<Point>>> = vec![vec![Vec::new(); rest_faces.len()]; nodes.len()];
    for (face, &id) in faces.iter().zip(face_ids) {
        let Ok(slot) = rest_faces.binary_search(&id) else {
            continue;
        };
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

    let mut projectors = Vec::with_capacity(nodes.len());
    for node in 0..nodes.len() {
        if fixed[node] {
            projectors.push([[0.0; 3]; 3]);
            continue;
        }
        let mut basis: Vec<Point> = Vec::new();
        for normal in normals[node].iter().flatten() {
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
        projectors.push(projector);
    }
    projectors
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
