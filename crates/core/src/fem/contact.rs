use crate::fem::assembly::BsrMatrix;
use crate::fem::supports::{
    Supports, constraints, contact_values, project_constraints, rigid_body_held,
};
use crate::geometry::Geometry;
use crate::mesh::{Lock, Point};
use crate::solver::pcg;
use crate::solver::pmg::Multigrid;

pub struct ContactSolution {
    pub displacement: Vec<f64>,
    pub active: Vec<bool>,
    pub gaps: Vec<f64>,
    pub forces: Vec<f64>,
}

fn active_supports(supports: &Supports, face_ids: &[u32], active: &[bool]) -> (Supports, Vec<u32>) {
    let mut current = supports.clone();
    current
        .rests_on_faces
        .extend(supports.lift_faces.iter().copied());
    current.lift_faces.clear();
    let active_face_ids = face_ids
        .iter()
        .zip(active)
        .map(|(&id, &active)| {
            if active || !supports.lift_faces.contains(&id) {
                id
            } else {
                u32::MAX
            }
        })
        .collect();
    (current, active_face_ids)
}

#[allow(clippy::too_many_arguments)]
pub fn solve(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    matrix: &BsrMatrix,
    f: &[f64],
    supports: &Supports,
    progress: &mut dyn FnMut(&str, usize, f64),
) -> Result<ContactSolution, String> {
    let contact = !supports.lift_faces.is_empty();
    let mut active: Vec<bool> = face_ids
        .iter()
        .map(|id| supports.lift_faces.contains(id))
        .collect();
    let mut displacement = vec![0.0; 3 * nodes.len()];

    for step in 1..=20 {
        let (current, active_face_ids) = active_supports(supports, face_ids, &active);
        let directions = constraints(nodes, faces, &active_face_ids, locks, geometry, &current);
        let projectors = project_constraints(&directions);
        let mut preconditioner = Multigrid::new(matrix, tets, &projectors)?;
        let stage = if contact {
            format!("Contact {step}")
        } else {
            "Solve".to_string()
        };
        if contact && step == 1 {
            progress(&stage, 0, f64::NAN);
        }
        displacement = pcg::solve_from(
            matrix,
            f,
            &projectors,
            &displacement,
            &mut preconditioner,
            &mut |iteration, residual| progress(&stage, iteration, residual),
        )?;

        let mut reaction = matrix.mat_vec(&displacement);
        for (value, load) in reaction.iter_mut().zip(f) {
            *value -= load;
        }
        let (gaps, forces) = contact_values(
            nodes,
            faces,
            face_ids,
            &supports.lift_faces,
            &displacement,
            &reaction,
        );
        let next: Vec<bool> = active
            .iter()
            .zip(&gaps)
            .zip(&forces)
            .map(
                |((&active, &gap), &force)| {
                    if active { force > 0.0 } else { gap > 0.0 }
                },
            )
            .zip(face_ids)
            .map(|(contact, id)| contact && supports.lift_faces.contains(id))
            .collect();
        if next == active {
            return Ok(ContactSolution {
                displacement,
                active,
                gaps,
                forces,
            });
        }
        let (following, active_face_ids) = active_supports(supports, face_ids, &next);
        let directions = constraints(nodes, faces, &active_face_ids, locks, geometry, &following);
        if !rigid_body_held(nodes, &directions) {
            return Err("The part lifts off. Add a support or change the loads.".to_string());
        }
        active = next;
    }
    Err("The contact did not converge.".to_string())
}
