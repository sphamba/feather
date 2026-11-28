pub mod assembly;
pub mod buckling;
pub mod contact;
pub mod elastic;
pub mod element;
pub mod geometric;
pub mod loads;
pub mod membrane;
pub mod nonlinear;
pub mod post;
pub mod quadrature;
pub mod refine;
pub mod shape;
pub mod supports;

use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, unit};
use crate::mesh::{Lock, Point};
use assembly::assemble;
use elastic::isotropic_d;
use loads::{Load, load_vector};
use quadrature::{TRI6_POINTS, TRI6_WEIGHTS};
use shape::{tri6_derivatives, tri6_values};
use supports::Supports;

pub struct SkinRegions {
    pub faces: Vec<usize>,
    pub solid_tets: Vec<bool>,
}

impl SkinRegions {
    pub fn solid(tet_count: usize) -> Self {
        Self {
            faces: vec![],
            solid_tets: vec![true; tet_count],
        }
    }
}

fn face_frame(positions: &[Point; 6]) -> (Point, Point) {
    let derivatives = tri6_derivatives(1.0 / 3.0, 1.0 / 3.0);
    let mut tangents = [[0.0; 3]; 2];
    for (position, derivative) in positions.iter().zip(derivatives) {
        for axis in 0..2 {
            for component in 0..3 {
                tangents[axis][component] += position[component] * derivative[axis];
            }
        }
    }
    let values = tri6_values(1.0 / 3.0, 1.0 / 3.0);
    let center = std::array::from_fn(|component| {
        positions
            .iter()
            .zip(values)
            .map(|(position, value)| value * position[component])
            .sum()
    });
    (center, unit(cross(tangents[0], tangents[1])))
}

pub fn classify_skin(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    geometry: Option<(&Geometry, &Bvh)>,
    wall_thickness: f64,
    infill: f64,
) -> SkinRegions {
    if infill >= 1.0 {
        return SkinRegions::solid(tets.len());
    }
    let thin: Vec<bool> = faces
        .iter()
        .map(|face| {
            let Some((geometry, bvh)) = geometry else {
                return false;
            };
            let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
            let (center, normal) = face_frame(&positions);
            bvh.ray(&geometry.mesh, center, normal.map(|value| -value))
                .is_some_and(|(distance, _)| distance < 2.0 * wall_thickness)
        })
        .collect();
    let solid_tets = if thin.iter().any(|&thin| thin) {
        let boundary = crate::stl::Mesh {
            vertices: nodes.to_vec(),
            triangles: faces
                .iter()
                .map(|face| face[..3].try_into().unwrap())
                .collect(),
        };
        let boundary_bvh = Bvh::new(&boundary);
        tets.iter()
            .map(|tet| {
                let center = std::array::from_fn(|component| {
                    tet[..4]
                        .iter()
                        .map(|&node| nodes[node as usize][component])
                        .sum::<f64>()
                        / 4.0
                });
                let nearest = boundary_bvh.closest(&boundary, center).2 as usize;
                thin[nearest]
            })
            .collect()
    } else {
        vec![false; tets.len()]
    };
    SkinRegions {
        faces: if wall_thickness > 0.0 {
            thin.iter()
                .enumerate()
                .filter_map(|(index, &thin)| (!thin).then_some(index))
                .collect()
        } else {
            vec![]
        },
        solid_tets,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear_contact(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    material: [f64; 3],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<contact::ContactSolution, String> {
    let matrix = assemble(nodes, tets, &isotropic_d(material[0], material[1]));
    let f = load_vector(
        nodes,
        tets,
        faces,
        face_ids,
        locks,
        geometry,
        1.0,
        material[2],
        gravity,
        loads,
    );
    contact::solve(
        nodes, tets, faces, face_ids, locks, geometry, matrix, &f, supports, progress,
    )
}

fn add_skin_weight(
    nodes: &[Point],
    faces: &[[u32; 6]],
    skin_faces: &[usize],
    density: f64,
    wall_thickness: f64,
    gravity: [f64; 3],
    f: &mut [f64],
) {
    if density == 0.0 || gravity == [0.0; 3] {
        return;
    }
    for &index in skin_faces {
        let face = &faces[index];
        let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
        for (&natural, weight) in TRI6_POINTS.iter().zip(TRI6_WEIGHTS) {
            let values = tri6_values(natural[0], natural[1]);
            let derivatives = tri6_derivatives(natural[0], natural[1]);
            let mut tangents = [[0.0; 3]; 2];
            for (position, derivative) in positions.iter().zip(derivatives) {
                for axis in 0..2 {
                    for component in 0..3 {
                        tangents[axis][component] += position[component] * derivative[axis];
                    }
                }
            }
            let normal = cross(tangents[0], tangents[1]);
            let factor = density * wall_thickness * dot(normal, normal).sqrt() * weight;
            for (local, &node) in face.iter().enumerate() {
                for component in 0..3 {
                    f[3 * node as usize + component] += values[local] * factor * gravity[component];
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear_contact_skin(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    regions: &SkinRegions,
    wall_thickness: f64,
    infill: f64,
    material: [f64; 3],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<contact::ContactSolution, String> {
    let matrix = assembly::assemble_skin(
        nodes,
        tets,
        faces,
        &regions.faces,
        &regions.solid_tets,
        &isotropic_d(material[0], material[1]),
        &elastic::core_material(material[0], material[1], infill),
        &elastic::plane_stress(material[0], material[1]),
        wall_thickness,
    );
    let mut f = load_vector(
        nodes,
        tets,
        faces,
        face_ids,
        locks,
        geometry,
        1.0,
        material[2] * infill,
        gravity,
        loads,
    );
    let solid: Vec<_> = tets
        .iter()
        .zip(&regions.solid_tets)
        .filter_map(|(tet, &solid)| solid.then_some(*tet))
        .collect();
    if !solid.is_empty() && infill < 1.0 {
        let extra = load_vector(
            nodes,
            &solid,
            faces,
            face_ids,
            locks,
            geometry,
            1.0,
            material[2] * (1.0 - infill),
            gravity,
            &[],
        );
        for (value, extra) in f.iter_mut().zip(extra) {
            *value += extra;
        }
    }
    add_skin_weight(
        nodes,
        faces,
        &regions.faces,
        material[2],
        wall_thickness,
        gravity,
        &mut f,
    );
    contact::solve(
        nodes, tets, faces, face_ids, locks, geometry, matrix, &f, supports, progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear_skin(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    regions: &SkinRegions,
    wall_thickness: f64,
    infill: f64,
    material: [f64; 3],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    solve_linear_contact_skin(
        nodes,
        tets,
        faces,
        face_ids,
        locks,
        geometry,
        regions,
        wall_thickness,
        infill,
        material,
        gravity,
        supports,
        loads,
        &mut |_, iteration, residual, p| progress(iteration, residual, p),
    )
    .map(|solution| solution.displacement)
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    material: [f64; 3],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    solve_linear_contact(
        nodes,
        tets,
        faces,
        face_ids,
        locks,
        geometry,
        material,
        gravity,
        supports,
        loads,
        &mut |_, iteration, residual, p| progress(iteration, residual, p),
    )
    .map(|solution| solution.displacement)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_weight_resultant_is_density_thickness_area_gravity() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.5, 0.0, 0.0],
            [0.5, 0.5, 0.0],
            [0.0, 0.5, 0.0],
        ];
        let faces = [[0, 1, 2, 3, 4, 5]];
        let density = 1.2e-9;
        let thickness = 0.4;
        let gravity = [10.0, -20.0, 9810.0];
        let mut f = vec![0.0; 18];
        add_skin_weight(&nodes, &faces, &[0], density, thickness, gravity, &mut f);
        for component in 0..3 {
            let resultant = f
                .as_chunks::<3>()
                .0
                .iter()
                .map(|node| node[component])
                .sum::<f64>();
            let expected = density * thickness * 0.5 * gravity[component];
            assert!((resultant - expected).abs() < 1e-20);
        }
    }
}
