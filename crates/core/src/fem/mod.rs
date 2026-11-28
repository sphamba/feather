pub mod assembly;
pub mod elastic;
pub mod element;
pub mod loads;
pub mod post;
pub mod quadrature;
pub mod refine;
pub mod shape;
pub mod supports;

use crate::geometry::Geometry;
use crate::mesh::{Lock, Point};
use assembly::assemble;
use elastic::isotropic_d;
use loads::{Load, load_vector};
use supports::{Supports, projectors};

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
    progress: &mut dyn FnMut(usize, f64),
) -> Result<Vec<f64>, String> {
    let matrix = assemble(nodes, tets, &isotropic_d(material[0], material[1]));
    let f = load_vector(nodes, tets, faces, face_ids, material[2], gravity, loads);
    let projectors = projectors(nodes, faces, face_ids, locks, geometry, supports);
    let mut preconditioner = crate::solver::pmg::Multigrid::new(&matrix, tets, &projectors)?;
    crate::solver::pcg::solve(&matrix, &f, &projectors, &mut preconditioner, progress)
}
