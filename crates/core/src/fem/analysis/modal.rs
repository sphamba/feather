use std::f64::consts::PI;

use crate::fem::Faces;
use crate::fem::analysis::buckling::normalize;
use crate::fem::analysis::elastic::Layered;
use crate::fem::assembly::{BsrMatrix, add_computed_elements, assemble_mixed};
use crate::fem::element::prism::{penta15_gradients, penta15_values};
use crate::fem::element::pyramid::{pyra13_gradients, pyra13_values};
use crate::fem::element::quadrature::{
    PENTA15_MASS_POINTS, PENTA15_MASS_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_MASS_POINTS,
    TET10_MASS_WEIGHTS,
};
use crate::fem::element::shape::tet10_values;
use crate::fem::element::{solid_mass, tet10_gradients};
use crate::fem::model::supports::{
    Supports, contact_data, project_constraints, resolve, rigid_body_held, selected_constraints,
};
use crate::geometry::Geometry;
use crate::mesh::{Lock, Point};
use crate::solver::lobpcg;
use crate::solver::pcg::MOVEMENT_ERROR;
use crate::solver::pmg::Multigrid;

pub const RIGID_BODY_ERROR: &str =
    "The part can move freely (rigid body modes). Add a Fixed or Resting support.";

pub struct Modal {
    pub frequencies: Vec<f64>,
    pub modes: Vec<Vec<f64>>,
}

/// Consistent mass matrix. Walls (prisms, pyramids and raw tets) use `density`. Core tets use
/// `density * infill`.
pub fn mass_matrix(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    infill: f64,
    density: f64,
) -> BsrMatrix {
    let density = |cell: usize| {
        density
            * if crate::fem::is_raw(raw_cells, cell) {
                1.0
            } else {
                infill
            }
    };
    let mut matrix = BsrMatrix::mixed_pattern(nodes.len(), tets, prisms, pyramids);
    add_computed_elements(&mut matrix, tets, |index| {
        let positions = tets[index].map(|node| nodes[node as usize]);
        solid_mass::<10, 36, 30>(
            &positions,
            density(index),
            &TET10_MASS_POINTS,
            &TET10_MASS_WEIGHTS,
            tet10_values,
            tet10_gradients,
        )
    });
    add_computed_elements(&mut matrix, prisms, |index| {
        let positions = prisms[index].map(|node| nodes[node as usize]);
        solid_mass::<15, 27, 45>(
            &positions,
            density(tets.len() + index),
            &PENTA15_MASS_POINTS,
            &PENTA15_MASS_WEIGHTS,
            penta15_values,
            penta15_gradients,
        )
    });
    add_computed_elements(&mut matrix, pyramids, |index| {
        let positions = pyramids[index].map(|node| nodes[node as usize]);
        solid_mass::<13, 36, 39>(
            &positions,
            density(tets.len() + prisms.len() + index),
            &PYRA13_POINTS,
            &PYRA13_WEIGHTS,
            pyra13_values,
            pyra13_gradients,
        )
    });
    matrix
}

/// The lowest `mode_count` natural frequencies (Hz) of K φ = ω² M φ. LOBPCG finds the largest θ
/// of M φ = θ K φ, so ω² = 1 / θ. Resting supports hold the normal in both directions. Contacts
/// and loads have no effect.
#[allow(clippy::too_many_arguments)]
pub fn check(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
    infill: f64,
    material: [f64; 4],
    layered: Option<Layered>,
    mode_count: usize,
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<Modal, String> {
    if !(material[2].is_finite() && material[2] > 0.0) {
        return Err("The vibration check needs a density more than 0.".to_string());
    }
    progress("Assembly", 0, f64::NAN, 0.0);
    let (supports, tri6, quad8, face_ids) =
        resolve(nodes, faces, face_ids, locks, geometry, supports);
    let data = contact_data(
        nodes,
        Faces::new(&tri6, &quad8),
        &face_ids,
        locks,
        geometry,
        &supports,
    );
    let constraints = selected_constraints(nodes, &supports, &data, None);
    if !rigid_body_held(nodes, &constraints) {
        return Err(RIGID_BODY_ERROR.to_string());
    }
    let projectors = project_constraints(&constraints);
    let stiffness = assemble_mixed(
        nodes, tets, prisms, pyramids, raw_cells, infill, material, layered,
    );
    let mass = mass_matrix(
        nodes,
        tets,
        prisms,
        pyramids,
        raw_cells,
        infill,
        material[2],
    );
    let rigid = |error: String| {
        if error == MOVEMENT_ERROR || error.contains("positive definite") {
            RIGID_BODY_ERROR.to_string()
        } else {
            error
        }
    };
    let mut preconditioner =
        Multigrid::new_mixed(&stiffness, tets, prisms, pyramids, &projectors).map_err(rigid)?;
    let stage = format!("Mode {mode_count} of {mode_count}");
    let result = lobpcg::solve(
        &mass,
        &stiffness,
        mode_count,
        &projectors,
        &mut preconditioner,
        1e-4,
        400,
        &mut |iteration, residual, p| progress(&stage, iteration, residual, p),
    )
    .map_err(rigid)?;
    if !result.converged {
        return Err("The vibration check did not converge.".to_string());
    }
    let mut modes: Vec<_> = result
        .eigenvalues
        .into_iter()
        .zip(result.eigenvectors)
        .filter(|(theta, _)| *theta > 0.0)
        .filter_map(|(theta, mut mode)| {
            normalize(&mut mode).then(|| (1.0 / (2.0 * PI * theta.sqrt()), mode))
        })
        .collect();
    modes.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(Modal {
        frequencies: modes.iter().map(|(frequency, _)| *frequency).collect(),
        modes: modes.into_iter().map(|(_, mode)| mode).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(matrix: &BsrMatrix) -> f64 {
        let ones = vec![1.0; 3 * matrix.n_nodes()];
        matrix.mat_vec(&ones).iter().sum::<f64>() / 3.0
    }

    fn quadratic<const N: usize, const C: usize>(
        corners: [Point; C],
        edges: &[[usize; 2]],
    ) -> Vec<Point> {
        let mut nodes = corners.to_vec();
        for &[a, b] in edges {
            nodes.push(std::array::from_fn(|i| {
                0.5 * (corners[a][i] + corners[b][i])
            }));
        }
        assert_eq!(nodes.len(), N);
        nodes
    }

    #[test]
    fn tet10_mass_sums_to_the_part_mass() {
        let nodes = quadratic::<10, 4>(
            [
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [0.0, 3.0, 0.0],
                [0.0, 0.0, 4.0],
            ],
            &[[0, 1], [1, 2], [0, 2], [0, 3], [1, 3], [2, 3]],
        );
        let tet = [std::array::from_fn(|i| i as u32)];
        let raw = mass_matrix(&nodes, &tet, &[], &[], &[true], 0.2, 1.5);
        let core = mass_matrix(&nodes, &tet, &[], &[], &[false], 0.2, 1.5);
        assert!((total(&raw) - 1.5 * 4.0).abs() < 1e-12);
        assert!((total(&core) - 0.2 * 1.5 * 4.0).abs() < 1e-12);
    }

    #[test]
    fn penta15_and_pyra13_mass_sum_to_the_part_mass() {
        let prism = quadratic::<15, 6>(
            [
                [0.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, -3.0],
                [2.0, 0.0, -3.0],
                [0.0, 1.0, -3.0],
            ],
            &[
                [0, 1],
                [1, 2],
                [2, 0],
                [3, 4],
                [4, 5],
                [5, 3],
                [0, 3],
                [1, 4],
                [2, 5],
            ],
        );
        let cell = [std::array::from_fn(|i| i as u32)];
        let mass = mass_matrix(&prism, &[], &cell, &[], &[], 0.2, 2.0);
        assert!((total(&mass) - 2.0 * 3.0).abs() < 1e-12);

        let pyramid = quadratic::<13, 5>(
            [
                [-1.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
                [1.0, 1.0, 0.0],
                [-1.0, 1.0, 0.0],
                [0.0, 0.0, 3.0],
            ],
            &[
                [0, 1],
                [1, 2],
                [2, 3],
                [3, 0],
                [0, 4],
                [1, 4],
                [2, 4],
                [3, 4],
            ],
        );
        let cell = [std::array::from_fn(|i| i as u32)];
        let mass = mass_matrix(&pyramid, &[], &[], &cell, &[], 0.2, 2.0);
        assert!((total(&mass) - 2.0 * 4.0).abs() < 1e-10);
    }
}
