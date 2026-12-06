use crate::fem::assembly::BsrMatrix;
use crate::fem::supports::{
    Supports, constraints, contact_slots, contact_values, nodal_constraints, nodal_contact_values,
    project_constraints, resolve, rigid_body_held,
};
use crate::geometry::Geometry;
use crate::mesh::{Lock, Point};
use crate::solver::log_progress;
use crate::solver::pcg;
use crate::solver::pmg::Multigrid;

pub(crate) const MAX_ACTIVE_SET_STEPS: usize = 50;

pub struct ContactSolution {
    pub displacement: Vec<f64>,
    pub active: Vec<bool>,
    pub gaps: Vec<f64>,
    pub forces: Vec<f64>,
    pub matrix: BsrMatrix,
    pub projectors: Vec<[[f64; 3]; 3]>,
}

fn active_supports(supports: &Supports, face_ids: &[u32], active: &[bool]) -> (Supports, Vec<u32>) {
    let mut current = supports.clone();
    current
        .rests_on_faces
        .extend(supports.lift_faces.iter().copied());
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

pub(crate) enum ActiveSetUpdate {
    Converged {
        active: Vec<bool>,
        gaps: Vec<f64>,
        forces: Vec<f64>,
    },
    Continue {
        changed: usize,
    },
}

pub(crate) struct ActiveSet {
    active: Vec<bool>,
    history: Vec<Vec<bool>>,
    nodal_active: Option<Vec<Vec<bool>>>,
}

impl ActiveSet {
    pub(crate) fn new(face_ids: &[u32], supports: &Supports) -> Self {
        let active: Vec<bool> = face_ids
            .iter()
            .map(|id| supports.lift_faces.contains(id))
            .collect();
        Self::resume(active)
    }

    pub(crate) fn resume(active: Vec<bool>) -> Self {
        Self {
            history: vec![active.clone()],
            active,
            nodal_active: None,
        }
    }

    pub(crate) fn directions(
        &self,
        nodes: &[Point],
        faces: &[[u32; 6]],
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
    ) -> Vec<Vec<Point>> {
        if let Some(nodal_active) = &self.nodal_active {
            nodal_constraints(
                nodes,
                faces,
                face_ids,
                locks,
                geometry,
                supports,
                nodal_active,
            )
        } else {
            let (current, active_face_ids) = active_supports(supports, face_ids, &self.active);
            constraints(nodes, faces, &active_face_ids, locks, geometry, &current)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update(
        &mut self,
        nodes: &[Point],
        faces: &[[u32; 6]],
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
        displacement: &[f64],
        reaction: &[f64],
    ) -> Result<ActiveSetUpdate, String> {
        let (gaps, forces) =
            contact_values(nodes, faces, face_ids, supports, displacement, reaction);
        let slots = contact_slots(supports);
        let lift: Vec<bool> = slots
            .iter()
            .map(|id| supports.lift_faces.contains(id))
            .collect();
        if let Some(current) = &mut self.nodal_active {
            let (nodal_gaps, nodal_forces) = nodal_contact_values(
                nodes,
                faces,
                face_ids,
                locks,
                geometry,
                supports,
                displacement,
                reaction,
                current,
            );
            let next: Vec<Vec<bool>> = current
                .iter()
                .zip(&nodal_gaps)
                .zip(&nodal_forces)
                .map(|((active, gaps), forces)| {
                    active
                        .iter()
                        .zip(gaps)
                        .zip(forces)
                        .zip(&lift)
                        .map(|(((&active, &gap), &force), &lift)| {
                            lift && if active { force > 0.0 } else { gap > 0.0 }
                        })
                        .collect()
                })
                .collect();
            if next == *current {
                let mut gaps = gaps;
                let mut forces = forces;
                let active = faces
                    .iter()
                    .zip(face_ids)
                    .zip(gaps.iter_mut())
                    .zip(forces.iter_mut())
                    .map(|(((face, id), gap), force)| {
                        let Ok(slot) = slots.binary_search(id) else {
                            return false;
                        };
                        if !lift[slot] {
                            return false;
                        }
                        *gap = face
                            .iter()
                            .map(|node| nodal_gaps[*node as usize][slot])
                            .fold(f64::NEG_INFINITY, f64::max);
                        *force = face
                            .iter()
                            .filter(|node| current[**node as usize][slot])
                            .map(|node| nodal_forces[*node as usize][slot])
                            .sum();
                        face.iter().any(|node| current[*node as usize][slot])
                    })
                    .collect();
                return Ok(ActiveSetUpdate::Converged {
                    active,
                    gaps,
                    forces,
                });
            }
            let directions =
                nodal_constraints(nodes, faces, face_ids, locks, geometry, supports, &next);
            if !rigid_body_held(nodes, &directions) {
                return Err("The part lifts off. Add a support or change the loads.".to_string());
            }
            let changed = current
                .iter()
                .zip(&next)
                .map(|(active, next)| active.iter().zip(next).filter(|(a, b)| a != b).count())
                .sum();
            *current = next;
            return Ok(ActiveSetUpdate::Continue { changed });
        }
        let next: Vec<bool> = self
            .active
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
        let mut nodes_active = vec![vec![false; slots.len()]; nodes.len()];
        for ((face, id), &active) in faces.iter().zip(face_ids).zip(&self.active) {
            if active && supports.lift_faces.contains(id) {
                let slot = slots.binary_search(id).unwrap();
                for node in face {
                    nodes_active[*node as usize][slot] = true;
                }
            }
        }
        if next == self.active {
            let (nodal_gaps, nodal_forces) = nodal_contact_values(
                nodes,
                faces,
                face_ids,
                locks,
                geometry,
                supports,
                displacement,
                reaction,
                &nodes_active,
            );
            if nodes_active
                .iter()
                .flatten()
                .zip(nodal_gaps.iter().flatten())
                .zip(nodal_forces.iter().flatten())
                .zip(lift.iter().cycle())
                .all(|(((&active, &gap), &force), &lift)| {
                    !lift || if active { force >= 0.0 } else { gap <= 0.0 }
                })
            {
                return Ok(ActiveSetUpdate::Converged {
                    active: next,
                    gaps,
                    forces,
                });
            }
            self.nodal_active = Some(nodes_active);
            return self.update(
                nodes,
                faces,
                face_ids,
                locks,
                geometry,
                supports,
                displacement,
                reaction,
            );
        }
        let changed = self
            .active
            .iter()
            .zip(&next)
            .filter(|(active, next)| active != next)
            .count();
        if self.history.contains(&next) {
            self.nodal_active = Some(nodes_active);
            return Ok(ActiveSetUpdate::Continue { changed });
        }
        let (following, active_face_ids) = active_supports(supports, face_ids, &next);
        let directions = constraints(nodes, faces, &active_face_ids, locks, geometry, &following);
        if !rigid_body_held(nodes, &directions) {
            return Err("The part lifts off. Add a support or change the loads.".to_string());
        }
        self.active = next;
        self.history.push(self.active.clone());
        Ok(ActiveSetUpdate::Continue { changed })
    }
}

#[allow(clippy::too_many_arguments)]
pub fn solve(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    matrix: BsrMatrix,
    f: &[f64],
    supports: &Supports,
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<ContactSolution, String> {
    solve_mixed(
        nodes,
        tets,
        &[],
        &[],
        faces,
        face_ids,
        locks,
        geometry,
        matrix,
        f,
        supports,
        progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn solve_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    faces: &[[u32; 6]],
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    matrix: BsrMatrix,
    f: &[f64],
    supports: &Supports,
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<ContactSolution, String> {
    let (supports, faces, face_ids) = resolve(nodes, faces, face_ids, locks, geometry, supports);
    let (supports, faces, face_ids) = (&supports, &faces[..], &face_ids[..]);
    let contact = !supports.lift_faces.is_empty();
    let mut active_set = ActiveSet::new(face_ids, supports);
    let mut displacement = vec![0.0; 3 * nodes.len()];
    let mut initial_changes = None;
    let mut previous_p = 0.0;
    let mut current_p = 0.0;
    let mut last_iteration = 0;

    for step in 1..=MAX_ACTIVE_SET_STEPS {
        let directions = active_set.directions(nodes, faces, face_ids, locks, geometry, supports);
        let projectors = project_constraints(&directions);
        pcg::project_in_place(&mut displacement, &projectors);
        let mut preconditioner =
            Multigrid::new_mixed(&matrix, tets, prisms, pyramids, &projectors)?;
        let stage = if contact {
            format!("Contact {step}")
        } else {
            "Solve".to_string()
        };
        if contact && step == 1 {
            progress(&stage, 0, f64::NAN, previous_p);
        }
        displacement = pcg::solve_from_with_tolerance(
            &matrix,
            f,
            &projectors,
            &displacement,
            if contact { 1e-8 } else { 1e-4 },
            &mut preconditioner,
            &mut |iteration, residual, p| {
                let p = if contact {
                    previous_p + (current_p - previous_p) * p
                } else {
                    p
                };
                last_iteration = iteration;
                progress(&stage, iteration, residual, p);
            },
        )?;

        let mut reaction = matrix.mat_vec(&displacement);
        for (value, load) in reaction.iter_mut().zip(f) {
            *value -= load;
        }
        match active_set.update(
            nodes,
            faces,
            face_ids,
            locks,
            geometry,
            supports,
            &displacement,
            &reaction,
        )? {
            ActiveSetUpdate::Converged {
                active,
                gaps,
                forces,
            } => {
                if contact {
                    progress(&stage, last_iteration, f64::NAN, 1.0);
                }
                drop(preconditioner);
                return Ok(ContactSolution {
                    displacement,
                    active,
                    gaps,
                    forces,
                    matrix,
                    projectors,
                });
            }
            ActiveSetUpdate::Continue { changed } => {
                if let Some(initial) = initial_changes {
                    previous_p = current_p;
                    current_p = log_progress(initial as f64 + 1.0, changed as f64 + 1.0, 1.0);
                } else {
                    initial_changes = Some(changed);
                }
            }
        }
    }
    Err("The contact did not converge.".to_string())
}
