use crate::fem::analysis::elastic::{Layered, core_material, part_d};
use crate::fem::analysis::geometric::assemble_geometric;
use crate::fem::assembly::BsrMatrix;
use crate::fem::element::prism::penta15_stresses;
use crate::fem::element::pyramid::pyra13_stresses;
use crate::fem::element::tet10_stresses;
use crate::mesh::Point;
use crate::solver::lobpcg;
use crate::solver::pmg::Multigrid;

pub struct Buckling {
    pub factors: Vec<f64>,
    pub modes: Vec<Vec<f64>>,
}

fn positive_semidefinite(stress: [f64; 6]) -> bool {
    let mut tensor = [
        [stress[0], stress[5], stress[4]],
        [stress[5], stress[1], stress[3]],
        [stress[4], stress[3], stress[2]],
    ];
    let scale = tensor
        .iter()
        .flatten()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt();
    if scale == 0.0 {
        return true;
    }
    for _ in 0..20 {
        let (p, q) = [(0, 1), (0, 2), (1, 2)]
            .into_iter()
            .max_by(|&a, &b| tensor[a.0][a.1].abs().total_cmp(&tensor[b.0][b.1].abs()))
            .expect("a 3 by 3 matrix has off-diagonal terms");
        if tensor[p][q].abs() <= f64::EPSILON * scale {
            break;
        }
        let tau = (tensor[q][q] - tensor[p][p]) / (2.0 * tensor[p][q]);
        let t = tau.signum() / (tau.abs() + (1.0 + tau * tau).sqrt());
        let cosine = 1.0 / (1.0 + t * t).sqrt();
        let sine = t * cosine;
        let app = tensor[p][p];
        let aqq = tensor[q][q];
        let apq = tensor[p][q];
        tensor[p][p] = app - t * apq;
        tensor[q][q] = aqq + t * apq;
        tensor[p][q] = 0.0;
        tensor[q][p] = 0.0;
        for k in 0..3 {
            if k != p && k != q {
                let akp = cosine * tensor[k][p] - sine * tensor[k][q];
                let akq = sine * tensor[k][p] + cosine * tensor[k][q];
                tensor[k][p] = akp;
                tensor[p][k] = akp;
                tensor[k][q] = akq;
                tensor[q][k] = akq;
            }
        }
    }
    tensor
        .iter()
        .enumerate()
        .all(|(i, row)| row[i] >= -64.0 * f64::EPSILON * scale)
}

#[allow(clippy::too_many_arguments)]
pub fn check(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    infill: f64,
    material: [f64; 4],
    layered: Option<Layered>,
    stiffness: &BsrMatrix,
    displacement: &[f64],
    projectors: &[[[f64; 3]; 3]],
    mode_count: usize,
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<Buckling, String> {
    progress("Assembly", 0, f64::NAN, 0.0);
    let core = core_material(material[0], material[1], infill, material[3], layered);
    let raw = part_d(material[0], material[1], layered);
    let d = |cell: usize| {
        if crate::fem::is_raw(raw_cells, cell) {
            &raw
        } else {
            &core
        }
    };
    let tet_stresses: Vec<_> = tets
        .iter()
        .enumerate()
        .map(|(index, tet)| {
            let positions = tet.map(|node| nodes[node as usize]);
            let local_displacement: [f64; 30] =
                std::array::from_fn(|i| displacement[3 * tet[i / 3] as usize + i % 3]);
            tet10_stresses(&positions, d(index), &local_displacement)
        })
        .collect();
    let prism_stresses: Vec<_> = prisms
        .iter()
        .enumerate()
        .map(|(index, prism)| {
            let positions = prism.map(|node| nodes[node as usize]);
            let local_displacement: [f64; 45] =
                std::array::from_fn(|i| displacement[3 * prism[i / 3] as usize + i % 3]);
            penta15_stresses(&positions, d(tets.len() + index), &local_displacement)
        })
        .collect();
    let pyramid_stresses: Vec<_> = pyramids
        .iter()
        .enumerate()
        .map(|(index, pyramid)| {
            let positions = pyramid.map(|node| nodes[node as usize]);
            let local_displacement: [f64; 39] =
                std::array::from_fn(|i| displacement[3 * pyramid[i / 3] as usize + i % 3]);
            pyra13_stresses(
                &positions,
                d(tets.len() + prisms.len() + index),
                &local_displacement,
            )
        })
        .collect();
    if tet_stresses
        .iter()
        .flatten()
        .chain(prism_stresses.iter().flatten())
        .chain(pyramid_stresses.iter().flatten())
        .all(|&stress| positive_semidefinite(stress))
    {
        return Ok(Buckling {
            factors: Vec::new(),
            modes: Vec::new(),
        });
    }
    let mut a = assemble_geometric(
        nodes,
        tets,
        &tet_stresses,
        prisms,
        &prism_stresses,
        pyramids,
        &pyramid_stresses,
    );
    for block in &mut a.values {
        for row in block {
            for value in row {
                *value = -*value;
            }
        }
    }
    let mut preconditioner = Multigrid::new_mixed(stiffness, tets, prisms, pyramids, projectors)?;
    let stage = format!("Mode {mode_count} of {mode_count}");
    let result = lobpcg::solve(
        &a,
        stiffness,
        mode_count,
        projectors,
        &mut preconditioner,
        1e-4,
        400,
        &mut |iteration, residual, p| progress(&stage, iteration, residual, p),
    )?;
    if !result.converged {
        return Err("The buckling check did not converge.".to_string());
    }
    let mut buckling: Vec<_> = result
        .eigenvalues
        .into_iter()
        .zip(result.eigenvectors)
        .filter(|(theta, _)| *theta > 0.0)
        .filter_map(|(theta, mut mode)| normalize(&mut mode).then(|| (1.0 / theta, mode)))
        .collect();
    buckling.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(Buckling {
        factors: buckling.iter().map(|(factor, _)| *factor).collect(),
        modes: buckling.into_iter().map(|(_, mode)| mode).collect(),
    })
}

/// Scales `mode` to a largest nodal displacement of 1. Returns false for a zero mode.
pub(crate) fn normalize(mode: &mut [f64]) -> bool {
    let scale = mode
        .as_chunks::<3>()
        .0
        .iter()
        .map(|u| u.iter().map(|value| value * value).sum::<f64>())
        .fold(0.0, f64::max)
        .sqrt();
    if scale > 0.0 {
        mode.iter_mut().for_each(|value| *value /= scale);
    }
    scale > 0.0
}

pub fn surface_modes(modes: &[Vec<f64>], surface_nodes: &[u32]) -> Vec<f32> {
    let mut surface = Vec::with_capacity(modes.len() * 3 * surface_nodes.len());
    for mode in modes {
        for &node in surface_nodes {
            surface.extend(
                mode[3 * node as usize..3 * node as usize + 3]
                    .iter()
                    .map(|&x| x as f32),
            );
        }
    }
    surface
}
