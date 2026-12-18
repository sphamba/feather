use std::collections::BTreeSet;

use wasm_bindgen::prelude::*;

use super::mesh::VolumeMesh;
use super::{LastSolve, MixedMesh, Part, SolveProgress};
use crate::fem::analysis::contact::ContactSolution;
use crate::fem::analysis::elastic::{INFILL_MODULUS_N, INFILL_STRENGTH_N, Layered};
use crate::fem::analysis::nonlinear::{NonlinearQuadratureState, NonlinearSolution, TangentDevice};
use crate::fem::model::loads::{Load, follower_pressure_vector, load_vector};
use crate::fem::model::supports::{Contact, Displacement, Supports, SurfacePoint};
use crate::fem::post::{Post, post_process_mixed, post_process_nonlinear, von_mises};
use crate::fem::refine::indicator;
use crate::fem::{Faces, solve_linear_contact, solve_linear_contact_mixed_async};
use crate::geometry::Geometry;
use crate::mesh;

/// Reads the "Contact" supports from `[kind, nA, A..., nB, B...]` blocks. The kind of side A is
/// 0 for faces, 1 for edges and 2 for vertices. Side B is faces.
fn solve_contacts(values: &[u32]) -> Result<Vec<Contact>, &'static str> {
    let mut contacts = Vec::new();
    let mut rest = values;
    while let [kind, rest_a @ ..] = rest {
        let (a, rest_b) = take_ids(rest_a)?;
        let (b_faces, next) = take_ids(rest_b)?;
        let a = a.to_vec();
        let mut contact = Contact {
            b_faces: b_faces.to_vec(),
            ..Contact::default()
        };
        match kind {
            0 => contact.faces = a,
            1 => contact.edges = a,
            2 => contact.vertices = a,
            _ => return Err("The contact side A has an unknown entity type."),
        }
        if contact.b_faces.is_empty() {
            return Err("The contact side B has no faces.");
        }
        contacts.push(contact);
        rest = next;
    }
    Ok(contacts)
}

/// Reads the displacements from `[nF, F..., nE, E..., nV, V..., nP, P (x, y, z)..., radius, dx, dy,
/// dz, fixed]` blocks. `fixed` is 1 if all 3 components are set.
fn solve_displacements(values: &[f64]) -> Result<Vec<Displacement>, &'static str> {
    const INVALID: &str = "Invalid displacement data.";
    if values.iter().any(|value| !value.is_finite()) {
        return Err(INVALID);
    }
    let mut items = Vec::new();
    let mut rest = values;
    while !rest.is_empty() {
        let mut take = |width: usize| -> Result<Vec<f64>, &'static str> {
            let (&count, after) = rest.split_first().ok_or(INVALID)?;
            if count < 0.0 || count.fract() != 0.0 || after.len() < width * count as usize {
                return Err(INVALID);
            }
            let (taken, next) = after.split_at(width * count as usize);
            rest = next;
            Ok(taken.to_vec())
        };
        let ids = |values: Vec<f64>| values.into_iter().map(|id| id as u32).collect();
        let faces = ids(take(1)?);
        let edges = ids(take(1)?);
        let vertices = ids(take(1)?);
        let points = take(3)?.as_chunks::<3>().0.to_vec();
        let [radius, dx, dy, dz, fixed, next @ ..] = rest else {
            return Err(INVALID);
        };
        if *radius < 0.0 || [dx, dy, dz].iter().all(|value| **value == 0.0) {
            return Err("A displacement must not be zero and its radius must not be negative.");
        }
        items.push(Displacement {
            faces,
            edges,
            vertices,
            points,
            radius: *radius,
            value: [*dx, *dy, *dz],
            fixed: *fixed != 0.0,
            nodes: Vec::new(),
        });
        rest = next;
    }
    Ok(items)
}

fn take_ids(values: &[u32]) -> Result<(&[u32], &[u32]), &'static str> {
    let [count, rest @ ..] = values else {
        return Err("The contact data is not complete.");
    };
    let count = *count as usize;
    if rest.len() < count {
        return Err("The contact data is not complete.");
    }
    Ok(rest.split_at(count))
}

pub(super) fn solve_material(material: &[f64], plasticity: bool) -> Result<[f64; 7], &'static str> {
    let mut values = [
        0.0,
        0.0,
        0.0,
        1.0e300,
        0.0,
        INFILL_STRENGTH_N,
        INFILL_MODULUS_N,
    ];
    match (material.len(), plasticity) {
        (3, true) => {
            return Err(
                "Plasticity requires 5 material values: E, nu, density, yield and hardening.",
            );
        }
        (3 | 5 | 6 | 7, _) => values[..material.len()].copy_from_slice(material),
        _ => return Err("Material must have 3 values without plasticity, or 5 to 7 values."),
    }
    if !(0.1..=5.0).contains(&values[5]) {
        return Err("The infill strength exponent must be from 0.1 to 5.");
    }
    if !(0.1..=5.0).contains(&values[6]) {
        return Err("The infill stiffness exponent must be from 0.1 to 5.");
    }
    Ok(values)
}

/// `values` are E_z, nu_z, G_xz and the unit print direction in part coordinates.
fn solve_layered(
    values: Option<&[f64]>,
    young: f64,
    poisson: f64,
) -> Result<Option<Layered>, &'static str> {
    let Some(values) = values else {
        return Ok(None);
    };
    let &[young_z, poisson_z, shear_z, x, y, z] = values else {
        return Err(
            "The layered material must have 6 values: E_z, nu_z, G_xz and the print direction.",
        );
    };
    let layered = Layered {
        young_z,
        poisson_z,
        shear_z,
        axis: [x, y, z],
    };
    layered.check(young, poisson)?;
    Ok(Some(layered))
}

/// Reads the loads. The ids of load `i` start at `load_offsets[i]`. The values of each load start
/// with its kind.
fn solve_loads(
    load_ids: &[u32],
    load_offsets: &[u32],
    load_values: &[f64],
) -> Result<Vec<Load>, JsError> {
    if load_offsets.first().is_some_and(|&offset| offset != 0)
        || load_offsets
            .windows(2)
            .any(|offsets| offsets[0] > offsets[1])
        || load_offsets
            .last()
            .is_some_and(|&offset| offset as usize > load_ids.len())
    {
        return Err(JsError::new("Invalid load target offsets."));
    }
    let mut value_offset = 0;
    let loads = load_offsets
        .iter()
        .enumerate()
        .map(|(index, &offset)| {
            let start = offset as usize;
            let end = load_offsets
                .get(index + 1)
                .map_or(load_ids.len(), |&end| end as usize);
            let kind = *load_values
                .get(value_offset)
                .ok_or_else(|| JsError::new("Invalid load array lengths."))?;
            let width = match kind {
                0.0 | 1.0 => 4,
                2.0 | 3.0 => 5,
                4.0 => 8,
                _ => return Err(JsError::new("Load kind must be 0, 1, 2, 3 or 4.")),
            };
            let values = load_values
                .get(value_offset..value_offset + width)
                .ok_or_else(|| JsError::new("Invalid load array lengths."))?;
            value_offset += width;
            let ids = load_ids[start..end].to_vec();
            let force = [values[1], values[2], values[3]];
            match kind {
                0.0 => Ok(Load::Pressure {
                    faces: ids,
                    p: values[1],
                }),
                1.0 => Ok(Load::Force {
                    faces: ids,
                    f: force,
                }),
                _ => {
                    let radius = values[4];
                    if !radius.is_finite() || radius <= 0.0 {
                        return Err(JsError::new("The load radius must be positive."));
                    }
                    if kind == 2.0 {
                        Ok(Load::EdgeForce {
                            edges: ids,
                            f: force,
                            radius,
                        })
                    } else if kind == 4.0 {
                        Ok(Load::PointForce {
                            point: [values[5], values[6], values[7]],
                            f: force,
                            radius,
                        })
                    } else {
                        Ok(Load::VertexForce {
                            vertices: ids,
                            f: force,
                            radius,
                        })
                    }
                }
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    if value_offset != load_values.len() {
        return Err(JsError::new("Invalid load array lengths."));
    }
    Ok(loads)
}

/// Reads the support points from `[x, y, z, nx, ny, nz, radius]` blocks.
fn solve_surface_points(values: Option<Vec<f64>>) -> Result<Vec<SurfacePoint>, JsError> {
    let values = values.unwrap_or_default();
    let (points, rest) = values.as_chunks::<7>();
    if !rest.is_empty()
        || values.iter().any(|value| !value.is_finite())
        || points
            .iter()
            .any(|point| point[6] < 0.0 || point[3..6].iter().all(|&value| value == 0.0))
    {
        return Err(JsError::new("Invalid support points."));
    }
    Ok(points
        .iter()
        .map(|&[x, y, z, nx, ny, nz, radius]| SurfacePoint {
            point: [x, y, z],
            normal: [nx, ny, nz],
            radius,
        })
        .collect())
}

/// The lift faces that lost all contact and the contact faces that touch.
fn open_faces(face_ids: &[u32], active: &[bool], supports: &Supports) -> Vec<u32> {
    supports
        .lift_faces
        .iter()
        .copied()
        .filter(|id| {
            let mut states = face_ids
                .iter()
                .zip(active)
                .filter(|(face_id, _)| *face_id == id)
                .map(|(_, active)| active);
            states.next().is_some_and(|active| !active) && states.all(|active| !active)
        })
        .chain(
            face_ids
                .iter()
                .zip(active)
                .filter(|&(id, &active)| {
                    active
                        && supports.contacts.iter().any(|contact| {
                            contact.faces.contains(id) || contact.b_faces.contains(id)
                        })
                })
                .map(|(&id, _)| id)
                .collect::<BTreeSet<_>>(),
        )
        .collect()
}

/// The 3 values of each surface node in `values`.
fn surface_vectors(values: &[f64], surface_nodes: &[u32]) -> Vec<f32> {
    let mut surface = Vec::with_capacity(3 * surface_nodes.len());
    for &node in surface_nodes {
        let node = node as usize;
        surface.extend(
            values[3 * node..3 * node + 3]
                .iter()
                .map(|&value| value as f32),
        );
    }
    surface
}

fn vector_sum(values: &[f64]) -> [f64; 3] {
    values
        .as_chunks::<3>()
        .0
        .iter()
        .fold([0.0; 3], |sum, value| {
            std::array::from_fn(|axis| sum[axis] + value[axis])
        })
}

fn to_f32<'a>(values: impl IntoIterator<Item = &'a f64>) -> Vec<f32> {
    values.into_iter().map(|&value| value as f32).collect()
}

/// The node fields of the converged load steps, in order.
#[derive(Default)]
struct History {
    /// The load fraction, the maximum deformation, von Mises stress and plastic strain.
    scalars: Vec<f64>,
    displacement: Vec<f32>,
    stress: Vec<f32>,
    stress_components: Vec<f32>,
    core_stress_components: Vec<f32>,
    plastic_strain: Vec<f32>,
    /// The mean displacement of the nodes and the force of each load.
    loads: Vec<f64>,
    reactions: Vec<f64>,
    support_reactions: Vec<f64>,
}

impl History {
    fn steps(&self) -> usize {
        self.scalars.len() / 4
    }

    /// Keeps the steps up to the last step at `load_fraction`, the result.
    fn truncate_to_result(
        &mut self,
        load_fraction: f64,
        loads: usize,
        reactions: usize,
        support_reactions: usize,
    ) {
        let Some(steps) = self
            .scalars
            .iter()
            .step_by(4)
            .rposition(|&fraction| fraction == load_fraction)
            .map(|step| step + 1)
        else {
            return;
        };
        let nodes = self.displacement.len() / 3 / self.steps();
        let core = self.core_stress_components.len() / 6 / self.steps();
        let plastic = self.plastic_strain.len() / self.steps();
        self.scalars.truncate(4 * steps);
        self.displacement.truncate(3 * nodes * steps);
        self.stress.truncate(nodes * steps);
        self.stress_components.truncate(6 * nodes * steps);
        self.core_stress_components.truncate(6 * core * steps);
        self.plastic_strain.truncate(plastic * steps);
        self.loads.truncate(6 * loads * steps);
        self.reactions.truncate(3 * reactions * steps);
        self.support_reactions
            .truncate(3 * support_reactions * steps);
    }
}

/// The nodes of a load and its reference load vector sum.
struct LoadNodes {
    nodes: Vec<usize>,
    force: [f64; 3],
    pressure: bool,
}

enum CompletedSolve {
    Linear(Box<ContactSolution>),
    Nonlinear(Box<NonlinearSolution>),
}

/// The scaled inputs of one solve.
struct SolveInput<'a> {
    fe: &'a MixedMesh,
    nodes: Vec<mesh::Point>,
    geometry: &'a Geometry,
    infill: f64,
    material: [f64; 7],
    layered: Option<Layered>,
    gravity: [f64; 3],
    supports: Supports,
    loads: Vec<Load>,
    large_rotation: bool,
    large_strain: bool,
    plasticity: bool,
    arc_length: bool,
    unload: bool,
    surface_nodes: Vec<u32>,
}

impl SolveInput<'_> {
    fn load_nodes(&self) -> Vec<LoadNodes> {
        self.loads
            .iter()
            .map(|load| {
                let reference = load_vector(
                    &self.nodes,
                    &[],
                    Faces::new(&self.fe.faces, &self.fe.quads),
                    &self.fe.face_ids,
                    &self.fe.locks,
                    Some(self.geometry),
                    1.0,
                    0.0,
                    [0.0; 3],
                    std::slice::from_ref(load),
                );
                let nodes = (0..self.nodes.len())
                    .filter(|&node| reference[3 * node..3 * node + 3].iter().any(|&f| f != 0.0))
                    .collect();
                LoadNodes {
                    nodes,
                    force: vector_sum(&reference),
                    pressure: matches!(load, Load::Pressure { .. }),
                }
            })
            .collect()
    }

    /// Adds a step with its node fields `post` to `history`.
    #[allow(clippy::too_many_arguments)]
    fn record(
        &self,
        history: &mut History,
        load_nodes: &[LoadNodes],
        load_fraction: f64,
        displacement: &[f64],
        reactions: &[mesh::Point],
        support_reactions: &[mesh::Point],
        post: &Post,
    ) {
        history.scalars.extend([
            load_fraction,
            post.max_deformation,
            post.max_von_mises,
            post.plastic_strain.iter().fold(0.0_f64, |a, &b| a.max(b)),
        ]);
        history.displacement.extend(to_f32(displacement));
        history.stress.extend(to_f32(&post.stress));
        history
            .stress_components
            .extend(to_f32(post.stress_components.iter().flatten()));
        history
            .core_stress_components
            .extend(to_f32(post.core_stress_components.iter().flatten()));
        history.plastic_strain.extend(to_f32(&post.plastic_strain));
        let follower = self.large_rotation || self.large_strain;
        let deformed = || -> Vec<mesh::Point> {
            self.nodes
                .iter()
                .enumerate()
                .map(|(node, point)| {
                    std::array::from_fn(|axis| point[axis] + displacement[3 * node + axis])
                })
                .collect()
        };
        for (load, item) in self.loads.iter().zip(load_nodes) {
            let count = item.nodes.len().max(1) as f64;
            history.loads.extend((0..3).map(|axis| {
                item.nodes
                    .iter()
                    .map(|&node| displacement[3 * node + axis])
                    .sum::<f64>()
                    / count
            }));
            let force = if item.pressure && follower {
                vector_sum(&follower_pressure_vector(
                    &deformed(),
                    Faces::new(&self.fe.faces, &self.fe.quads),
                    &self.fe.face_ids,
                    std::slice::from_ref(load),
                    load_fraction,
                ))
            } else {
                item.force.map(|value| load_fraction * value)
            };
            history.loads.extend(force);
        }
        history.reactions.extend(reactions.iter().flatten());
        history
            .support_reactions
            .extend(support_reactions.iter().flatten());
    }

    fn nonlinear_post(&self, solution: &NonlinearSolution) -> Post {
        let fe = self.fe;
        post_process_nonlinear(
            &self.nodes,
            &fe.tets,
            &fe.prisms,
            &fe.pyramids,
            &fe.raw_cells,
            &solution.contact.displacement,
            self.linear_material(),
            self.infill,
            &solution.tet_quadrature,
            &solution.prism_quadrature,
            &solution.pyramid_quadrature,
        )
    }

    fn linear_material(&self) -> [f64; 4] {
        [
            self.material[0],
            self.material[1],
            self.material[2],
            self.material[6],
        ]
    }

    async fn solve(
        &self,
        progress: &mut dyn FnMut(&str, usize, f64, f64) -> bool,
        tangent: TangentDevice,
        history: &mut History,
    ) -> Result<CompletedSolve, String> {
        let fe = self.fe;
        if self.large_rotation || self.large_strain || self.plasticity {
            let load_nodes = self.load_nodes();
            crate::fem::analysis::nonlinear::solve_nonlinear_device(
                &self.nodes,
                &fe.tets,
                &fe.prisms,
                &fe.pyramids,
                &fe.raw_cells,
                Faces::new(&fe.faces, &fe.quads),
                &fe.face_ids,
                &fe.locks,
                Some(self.geometry),
                self.infill,
                self.material,
                self.layered,
                self.gravity,
                &self.supports,
                &self.loads,
                &[],
                self.large_rotation,
                self.large_strain,
                self.plasticity,
                self.arc_length,
                self.unload,
                progress,
                &mut |load_fraction, step, _| {
                    let post = self.nonlinear_post(step);
                    let contact = &step.contact;
                    self.record(
                        history,
                        &load_nodes,
                        load_fraction,
                        &contact.displacement,
                        &contact.reactions,
                        &contact.support_reactions,
                        &post,
                    );
                },
                tangent,
            )
            .await
            .map(|result| CompletedSolve::Nonlinear(Box::new(result)))
        } else if !fe.prisms.is_empty() || !fe.pyramids.is_empty() || self.infill < 1.0 {
            #[cfg(feature = "gpu")]
            crate::gpu::fall_back(Some("cpu"), None, None);
            solve_linear_contact_mixed_async(
                &self.nodes,
                &fe.tets,
                &fe.prisms,
                &fe.pyramids,
                Faces::new(&fe.faces, &fe.quads),
                &fe.face_ids,
                &fe.locks,
                Some(self.geometry),
                &fe.raw_cells,
                self.infill,
                self.linear_material(),
                self.layered,
                self.gravity,
                &self.supports,
                &self.loads,
                &mut |stage, iteration, residual, p| {
                    progress(stage, iteration, residual, p);
                },
                crate::solver::pmg::gpu_solver(),
            )
            .await
            .map(|result| CompletedSolve::Linear(Box::new(result)))
        } else {
            #[cfg(feature = "gpu")]
            crate::gpu::fall_back(Some("cpu"), Some("cpu"), None);
            solve_linear_contact(
                &self.nodes,
                &fe.tets,
                Faces::new(&fe.faces, &fe.quads),
                &fe.face_ids,
                &fe.locks,
                Some(self.geometry),
                [self.material[0], self.material[1], self.material[2]],
                self.layered,
                self.gravity,
                &self.supports,
                &self.loads,
                &mut |stage, iteration, residual, p| {
                    progress(stage, iteration, residual, p);
                },
            )
            .map(|result| CompletedSolve::Linear(Box::new(result)))
        }
    }

    /// Computes the node fields of `solution`. `iterations` is the iteration count of a linear
    /// solve.
    fn post_process(
        &self,
        solution: CompletedSolve,
        iterations: u32,
        history: &mut History,
    ) -> SolveResult {
        let fe = self.fe;
        match solution {
            CompletedSolve::Linear(solution) => {
                let post = crate::util::par::phase("post", || {
                    post_process_mixed(
                        &self.nodes,
                        &fe.tets,
                        &fe.prisms,
                        &fe.pyramids,
                        &fe.raw_cells,
                        &solution.displacement,
                        self.linear_material(),
                        self.layered,
                        self.infill,
                    )
                });
                self.record(
                    history,
                    &self.load_nodes(),
                    1.0,
                    &solution.displacement,
                    &solution.reactions,
                    &solution.support_reactions,
                    &post,
                );
                SolveResult {
                    contact: *solution,
                    post,
                    load_fraction: 1.0,
                    max_strain: 0.0,
                    note: None,
                    tet_quadrature: None,
                    permanent_displacement: None,
                    iterations,
                }
            }
            CompletedSolve::Nonlinear(solution) => {
                let post = crate::util::par::phase("post", || self.nonlinear_post(&solution));
                let reactions = self.supports.displacements.len();
                let support_reactions = solution.contact.support_reactions.len();
                match &solution.permanent_displacement {
                    None => history.truncate_to_result(
                        solution.load_fraction,
                        self.loads.len(),
                        reactions,
                        support_reactions,
                    ),
                    Some(permanent)
                        if history.scalars.iter().step_by(4).next_back() > Some(&0.0) =>
                    {
                        let linear = solution
                            .contact
                            .displacement
                            .iter()
                            .zip(permanent)
                            .map(|(loaded, permanent)| loaded - permanent)
                            .collect::<Vec<_>>();
                        let elastic = post_process_mixed(
                            &self.nodes,
                            &fe.tets,
                            &fe.prisms,
                            &fe.pyramids,
                            &fe.raw_cells,
                            &linear,
                            self.linear_material(),
                            self.layered,
                            self.infill,
                        );
                        let residual = |loaded: &[[f64; 6]], elastic: &[[f64; 6]]| {
                            loaded
                                .iter()
                                .zip(elastic)
                                .map(|(loaded, elastic)| {
                                    std::array::from_fn(|index| loaded[index] - elastic[index])
                                })
                                .collect::<Vec<[f64; 6]>>()
                        };
                        let stress_components =
                            residual(&post.stress_components, &elastic.stress_components);
                        let stress = stress_components
                            .iter()
                            .map(|&components| von_mises(components))
                            .collect::<Vec<_>>();
                        let unloaded = Post {
                            max_deformation: permanent
                                .as_chunks::<3>()
                                .0
                                .iter()
                                .map(|value| value.iter().map(|v| v * v).sum::<f64>().sqrt())
                                .fold(0.0, f64::max),
                            max_von_mises: stress.iter().copied().fold(0.0, f64::max),
                            core_stress_components: residual(
                                &post.core_stress_components,
                                &elastic.core_stress_components,
                            ),
                            stress_components,
                            stress,
                            plastic_strain: post.plastic_strain.clone(),
                            ..elastic
                        };
                        self.record(
                            history,
                            &self.load_nodes(),
                            0.0,
                            permanent,
                            &vec![[0.0; 3]; reactions],
                            &vec![[0.0; 3]; support_reactions],
                            &unloaded,
                        );
                    }
                    Some(_) => {}
                }
                let NonlinearSolution {
                    contact,
                    permanent_displacement,
                    tet_quadrature,
                    prism_quadrature: _,
                    pyramid_quadrature: _,
                    tet_history: _,
                    prism_history: _,
                    pyramid_history: _,
                    load_fraction,
                    max_strain,
                    note,
                    iterations,
                    item_reactions: _,
                } = *solution;
                SolveResult {
                    contact,
                    post,
                    load_fraction,
                    max_strain,
                    note,
                    tet_quadrature: Some(tet_quadrature),
                    permanent_displacement,
                    iterations,
                }
            }
        }
    }
}

/// A solve result with its node fields.
struct SolveResult {
    contact: ContactSolution,
    post: Post,
    load_fraction: f64,
    max_strain: f64,
    note: Option<String>,
    tet_quadrature: Option<Vec<[NonlinearQuadratureState; 4]>>,
    permanent_displacement: Option<Vec<f64>>,
    iterations: u32,
}

impl SolveResult {
    /// The fields at `surface_nodes` and in the volume.
    fn solution(
        &self,
        surface_nodes: Vec<u32>,
        open_faces: Vec<u32>,
        warnings: Vec<String>,
    ) -> Solution {
        let post = &self.post;
        let surface =
            |values: &[f64]| to_f32(surface_nodes.iter().map(|&node| &values[node as usize]));
        let deformation = surface(&post.deformation);
        let stress = surface(&post.stress);
        let plastic_strain = surface(&post.plastic_strain);
        Solution {
            displacement: surface_vectors(&self.contact.displacement, &surface_nodes),
            permanent_displacement: self
                .permanent_displacement
                .as_ref()
                .map(|displacement| surface_vectors(displacement, &surface_nodes)),
            volume_permanent_displacement: self.permanent_displacement.as_ref().map(to_f32),
            volume_displacement: to_f32(&self.contact.displacement),
            deformation,
            stress,
            stress_components: to_f32(post.stress_components.iter().flatten()),
            core_stress_components: to_f32(post.core_stress_components.iter().flatten()),
            node_regions: post.regions.iter().map(|&region| region as u8).collect(),
            surface_nodes,
            max_deformation: post.max_deformation,
            max_deformation_at: post.max_deformation_at.to_vec(),
            max_von_mises: post.max_von_mises,
            max_von_mises_at: post.max_von_mises_at.to_vec(),
            iterations: self.iterations,
            open_faces,
            load_fraction: self.load_fraction,
            max_strain: self.max_strain,
            note: self.note.clone(),
            warnings,
            deformation_gradients: to_f32(post.deformation_gradients.iter().flatten().flatten()),
            core_deformation_gradients: to_f32(
                post.core_deformation_gradients.iter().flatten().flatten(),
            ),
            plastic_strain,
            volume_plastic_strain: to_f32(&post.plastic_strain),
            max_plastic_strain: post
                .plastic_strain
                .iter()
                .fold(0.0_f64, |maximum, &value| maximum.max(value)),
            reactions: self.contact.reactions.iter().flatten().copied().collect(),
            support_reactions: self
                .contact
                .support_reactions
                .iter()
                .flatten()
                .copied()
                .collect(),
            history: History::default(),
        }
    }
}

#[wasm_bindgen]
pub struct Solution {
    displacement: Vec<f32>,
    permanent_displacement: Option<Vec<f32>>,
    volume_permanent_displacement: Option<Vec<f32>>,
    pub(super) volume_displacement: Vec<f32>,
    deformation: Vec<f32>,
    stress: Vec<f32>,
    stress_components: Vec<f32>,
    core_stress_components: Vec<f32>,
    node_regions: Vec<u8>,
    surface_nodes: Vec<u32>,
    max_deformation: f64,
    max_deformation_at: Vec<f64>,
    max_von_mises: f64,
    max_von_mises_at: Vec<f64>,
    iterations: u32,
    open_faces: Vec<u32>,
    load_fraction: f64,
    max_strain: f64,
    note: Option<String>,
    pub(super) warnings: Vec<String>,
    deformation_gradients: Vec<f32>,
    core_deformation_gradients: Vec<f32>,
    plastic_strain: Vec<f32>,
    volume_plastic_strain: Vec<f32>,
    max_plastic_strain: f64,
    reactions: Vec<f64>,
    support_reactions: Vec<f64>,
    history: History,
}

#[wasm_bindgen]
impl Solution {
    /// The load fraction, the maximum deformation, von Mises stress and plastic strain of each
    /// converged load step, 4 values per step. The steps go up to the load fraction of the result.
    /// With plasticity and the unload, the unload steps to zero load follow.
    #[wasm_bindgen(getter, js_name = historyScalars)]
    pub fn history_scalars(&self) -> Vec<f64> {
        self.history.scalars.clone()
    }

    /// The displacement at the nodes of each step.
    #[wasm_bindgen(getter, js_name = historyDisplacement)]
    pub fn history_displacement(&self) -> Vec<f32> {
        self.history.displacement.clone()
    }

    /// The von Mises stress at the nodes of each step.
    #[wasm_bindgen(getter, js_name = historyStress)]
    pub fn history_stress(&self) -> Vec<f32> {
        self.history.stress.clone()
    }

    /// The 6 stress components at the nodes of each step.
    #[wasm_bindgen(getter, js_name = historyStressComponents)]
    pub fn history_stress_components(&self) -> Vec<f32> {
        self.history.stress_components.clone()
    }

    /// The 6 infill stress components at the nodes of each step. Empty without infill.
    #[wasm_bindgen(getter, js_name = historyCoreStressComponents)]
    pub fn history_core_stress_components(&self) -> Vec<f32> {
        self.history.core_stress_components.clone()
    }

    /// The plastic strain at the nodes of each step. Empty without plasticity.
    #[wasm_bindgen(getter, js_name = historyPlasticStrain)]
    pub fn history_plastic_strain(&self) -> Vec<f32> {
        self.history.plastic_strain.clone()
    }

    /// For each step and each load: the mean displacement of the load nodes and the applied force
    /// in N, 6 values.
    #[wasm_bindgen(getter, js_name = historyLoads)]
    pub fn history_loads(&self) -> Vec<f64> {
        self.history.loads.clone()
    }

    /// The reaction force in N on each displacement of each step, 3 values per item.
    #[wasm_bindgen(getter, js_name = historyReactions)]
    pub fn history_reactions(&self) -> Vec<f64> {
        self.history.reactions.clone()
    }

    /// The reaction force in N on each displacement, 3 values per item.
    #[wasm_bindgen(getter)]
    pub fn reactions(&self) -> Vec<f64> {
        self.reactions.clone()
    }

    /// The force in N that each support item applies to the part, 3 values per item, in the
    /// order of the support items of the input.
    #[wasm_bindgen(getter, js_name = supportReactions)]
    pub fn support_reactions(&self) -> Vec<f64> {
        self.support_reactions.clone()
    }

    /// The force of each support item of each step, 3 values per item.
    #[wasm_bindgen(getter, js_name = historySupportReactions)]
    pub fn history_support_reactions(&self) -> Vec<f64> {
        self.history.support_reactions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn displacement(&self) -> Vec<f32> {
        self.displacement.clone()
    }

    #[wasm_bindgen(getter, js_name = permanentDisplacement)]
    pub fn permanent_displacement(&self) -> Option<Vec<f32>> {
        self.permanent_displacement.clone()
    }

    #[wasm_bindgen(getter, js_name = volumePermanentDisplacement)]
    pub fn volume_permanent_displacement(&self) -> Option<Vec<f32>> {
        self.volume_permanent_displacement.clone()
    }

    #[wasm_bindgen(getter, js_name = volumeDisplacement)]
    pub fn volume_displacement(&self) -> Vec<f32> {
        self.volume_displacement.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn deformation(&self) -> Vec<f32> {
        self.deformation.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn stress(&self) -> Vec<f32> {
        self.stress.clone()
    }

    #[wasm_bindgen(getter, js_name = stressComponents)]
    pub fn stress_components(&self) -> Vec<f32> {
        self.stress_components.clone()
    }

    #[wasm_bindgen(getter, js_name = coreStressComponents)]
    pub fn core_stress_components(&self) -> Vec<f32> {
        self.core_stress_components.clone()
    }

    #[wasm_bindgen(getter, js_name = nodeRegions)]
    pub fn node_regions(&self) -> Vec<u8> {
        self.node_regions.clone()
    }

    #[wasm_bindgen(getter, js_name = surfaceNodes)]
    pub fn surface_nodes(&self) -> Vec<u32> {
        self.surface_nodes.clone()
    }

    #[wasm_bindgen(getter, js_name = maxDeformation)]
    pub fn max_deformation(&self) -> f64 {
        self.max_deformation
    }

    #[wasm_bindgen(getter, js_name = maxDeformationAt)]
    pub fn max_deformation_at(&self) -> Vec<f64> {
        self.max_deformation_at.clone()
    }

    #[wasm_bindgen(getter, js_name = maxVonMises)]
    pub fn max_von_mises(&self) -> f64 {
        self.max_von_mises
    }

    #[wasm_bindgen(getter, js_name = maxVonMisesAt)]
    pub fn max_von_mises_at(&self) -> Vec<f64> {
        self.max_von_mises_at.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn iterations(&self) -> u32 {
        self.iterations
    }

    #[wasm_bindgen(getter, js_name = openFaces)]
    pub fn open_faces(&self) -> Vec<u32> {
        self.open_faces.clone()
    }

    #[wasm_bindgen(getter, js_name = loadFraction)]
    pub fn load_fraction(&self) -> f64 {
        self.load_fraction
    }

    #[wasm_bindgen(getter, js_name = maxStrain)]
    pub fn max_strain(&self) -> f64 {
        self.max_strain
    }

    #[wasm_bindgen(getter)]
    pub fn note(&self) -> Option<String> {
        self.note.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }

    #[wasm_bindgen(getter, js_name = deformationGradients)]
    pub fn deformation_gradients(&self) -> Vec<f32> {
        self.deformation_gradients.clone()
    }

    #[wasm_bindgen(getter, js_name = coreDeformationGradients)]
    pub fn core_deformation_gradients(&self) -> Vec<f32> {
        self.core_deformation_gradients.clone()
    }

    #[wasm_bindgen(getter, js_name = plasticStrain)]
    pub fn plastic_strain(&self) -> Vec<f32> {
        self.plastic_strain.clone()
    }

    #[wasm_bindgen(getter, js_name = volumePlasticStrain)]
    pub fn volume_plastic_strain(&self) -> Vec<f32> {
        self.volume_plastic_strain.clone()
    }

    #[wasm_bindgen(getter, js_name = maxPlasticStrain)]
    pub fn max_plastic_strain(&self) -> f64 {
        self.max_plastic_strain
    }
}

#[wasm_bindgen]
impl Part {
    /// Sets the stop criteria of the next static solves: the relative residual of the linear solve
    /// and of the load at each Newton step. 0 gives the default criterion.
    #[wasm_bindgen(js_name = setSolveTolerances)]
    pub fn set_solve_tolerances(&mut self, linear: f64, newton: f64) -> Result<(), JsError> {
        if ![linear, newton]
            .iter()
            .all(|value| *value == 0.0 || (1e-12..=1e-2).contains(value))
        {
            return Err(JsError::new(
                "A solve tolerance must be from 1e-12 to 1e-2, or 0 for the default.",
            ));
        }
        self.solve_tolerances = [linear, newton].map(|value| (value > 0.0).then_some(value));
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn solve(
        &mut self,
        material: Vec<f64>,
        gravity: Vec<f64>,
        scale: f64,
        fixed_faces: Vec<u32>,
        fixed_edges: Vec<u32>,
        fixed_vertices: Vec<u32>,
        rests_on_faces: Vec<u32>,
        lift_faces: Vec<u32>,
        load_ids: Vec<u32>,
        load_offsets: Vec<u32>,
        load_values: Vec<f64>,
        callback: Option<SolveProgress>,
        wall_thickness: Option<f64>,
        infill: Option<f64>,
        large_rotation: Option<bool>,
        large_strain: Option<bool>,
        plasticity: Option<bool>,
        fixed_points: Option<Vec<f64>>,
        fixed_radii: Option<Vec<f64>>,
        rest_points: Option<Vec<f64>>,
        lift_points: Option<Vec<f64>>,
        layered: Option<Vec<f64>>,
        contacts: Option<Vec<u32>>,
        displacements: Option<Vec<f64>>,
        arc_length: Option<bool>,
        unload: Option<bool>,
        support_items: Option<Vec<u32>>,
    ) -> Result<Solution, JsError> {
        crate::util::par::block_on(self.solve_with(
            material,
            gravity,
            scale,
            fixed_faces,
            fixed_edges,
            fixed_vertices,
            rests_on_faces,
            lift_faces,
            load_ids,
            load_offsets,
            load_values,
            callback,
            wall_thickness,
            infill,
            large_rotation,
            large_strain,
            plasticity,
            fixed_points,
            fixed_radii,
            rest_points,
            lift_points,
            layered,
            contacts,
            displacements,
            arc_length,
            unload,
            support_items,
            TangentDevice::Cpu,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn solve_with(
        &mut self,
        material: Vec<f64>,
        gravity: Vec<f64>,
        scale: f64,
        fixed_faces: Vec<u32>,
        fixed_edges: Vec<u32>,
        fixed_vertices: Vec<u32>,
        rests_on_faces: Vec<u32>,
        lift_faces: Vec<u32>,
        load_ids: Vec<u32>,
        load_offsets: Vec<u32>,
        load_values: Vec<f64>,
        callback: Option<SolveProgress>,
        wall_thickness: Option<f64>,
        infill: Option<f64>,
        large_rotation: Option<bool>,
        large_strain: Option<bool>,
        plasticity: Option<bool>,
        fixed_points: Option<Vec<f64>>,
        fixed_radii: Option<Vec<f64>>,
        rest_points: Option<Vec<f64>>,
        lift_points: Option<Vec<f64>>,
        layered: Option<Vec<f64>>,
        contacts: Option<Vec<u32>>,
        displacements: Option<Vec<f64>>,
        arc_length: Option<bool>,
        unload: Option<bool>,
        support_items: Option<Vec<u32>>,
        tangent: TangentDevice,
    ) -> Result<Solution, JsError> {
        #[cfg(feature = "gpu")]
        crate::gpu::start_report(tangent.name());
        let wall_thickness = wall_thickness.unwrap_or(0.0);
        let infill = infill.unwrap_or(1.0);
        let plasticity = plasticity.unwrap_or(false);
        let material = solve_material(&material, plasticity).map_err(JsError::new)?;
        if !wall_thickness.is_finite() || wall_thickness < 0.0 {
            return Err(JsError::new("The wall thickness must not be negative."));
        }
        if !infill.is_finite() || !(0.05..=1.0).contains(&infill) {
            return Err(JsError::new("The infill fraction must be from 0.05 to 1."));
        }
        if gravity.len() != 3 {
            return Err(JsError::new("Gravity must have 3 values."));
        }
        if !scale.is_finite() || scale <= 0.0 {
            return Err(JsError::new("The unit scale must be positive."));
        }
        let loads = solve_loads(&load_ids, &load_offsets, &load_values)?;
        let fixed_points = fixed_points.unwrap_or_default().as_chunks::<3>().0.to_vec();
        let fixed_radii = fixed_radii.unwrap_or_default();
        if (!fixed_radii.is_empty()
            && fixed_radii.len() != fixed_edges.len() + fixed_vertices.len() + fixed_points.len())
            || fixed_radii
                .iter()
                .any(|radius| !radius.is_finite() || *radius < 0.0)
        {
            return Err(JsError::new("Invalid support radii."));
        }
        let rest_points = solve_surface_points(rest_points)?;
        let lift_points = solve_surface_points(lift_points)?;
        let items = support_items.unwrap_or_default();
        let entities = fixed_faces.len()
            + fixed_edges.len()
            + fixed_vertices.len()
            + fixed_points.len()
            + rests_on_faces.len()
            + lift_faces.len()
            + rest_points.len()
            + lift_points.len();
        if !items.is_empty()
            && (items.len() != entities || items.iter().any(|&item| item as usize >= entities))
        {
            return Err(JsError::new("Invalid support items."));
        }
        let supports = Supports {
            fixed_faces,
            fixed_edges,
            fixed_vertices,
            fixed_points,
            rests_on_faces,
            lift_faces,
            fixed_radii,
            rest_points,
            lift_points,
            items,
            contacts: solve_contacts(&contacts.unwrap_or_default()).map_err(JsError::new)?,
            displacements: solve_displacements(&displacements.unwrap_or_default())
                .map_err(JsError::new)?,
            linear_tolerance: self.solve_tolerances[0],
            newton_tolerance: self.solve_tolerances[1],
            ..Supports::default()
        };
        let arc_length = arc_length.unwrap_or(false);
        let large_rotation = large_rotation.unwrap_or(false) || arc_length;
        let large_strain = large_strain.unwrap_or(false);
        // The plastic and neo-Hookean laws are isotropic. They use E_xy and nu_xy.
        let layered = solve_layered(
            layered.as_deref().filter(|_| !plasticity && !large_strain),
            material[0],
            material[1],
        )
        .map_err(JsError::new)?;
        let generated = if self.fe.is_none() {
            Some(self.mesh(
                Some(wall_thickness / scale),
                Some(infill),
                None,
                None,
                None,
                None,
                None,
            )?)
        } else {
            None
        };
        let fe = self.fe.as_ref().expect("the mesh exists after meshing");
        let mut iterations = 0;
        let mut progress = |stage: &str, iteration: usize, residual: f64, p: f64| {
            iterations = iteration as u32;
            callback.as_ref().is_some_and(|callback| {
                callback
                    .report(&JsValue::UNDEFINED, stage, iteration as u32, residual, p)
                    .is_truthy()
            })
        };
        let scaled_geometry = self.scaled_geometry(scale);
        let surface_nodes = generated.map_or_else(
            || VolumeMesh::from_mixed(fe, 0).surface_nodes,
            |mesh| mesh.surface_nodes,
        );
        let input = SolveInput {
            fe,
            nodes: fe
                .nodes
                .iter()
                .map(|position| position.map(|value| scale * value))
                .collect(),
            geometry: scaled_geometry.as_ref().unwrap_or(&self.geometry),
            infill,
            material,
            layered,
            gravity: [gravity[0], gravity[1], gravity[2]],
            supports,
            loads,
            large_rotation,
            large_strain,
            plasticity,
            arc_length,
            unload: unload.unwrap_or(true),
            surface_nodes,
        };
        let mut history = History::default();
        let solution = match input.solve(&mut progress, tangent, &mut history).await {
            Ok(solution) => solution,
            Err(error) => {
                if let Some((previous, h_e, epsilon_e, last_solve)) = self.refine_backup.take() {
                    self.fe = Some(previous);
                    self.h_e = Some(h_e);
                    self.epsilon_e = Some(epsilon_e);
                    self.last_solve = last_solve;
                }
                return Err(JsError::new(&error));
            }
        };
        self.refine_backup = None;
        let result = input.post_process(solution, iterations, &mut history);
        let open_faces = open_faces(&fe.face_ids, &result.contact.active, &input.supports);
        let unscaled = result
            .contact
            .displacement
            .iter()
            .map(|value| value / scale)
            .collect::<Vec<_>>();
        let (h_e, epsilon_e) = indicator(
            fe,
            &unscaled,
            [material[0], material[1], material[2]],
            layered,
            result.tet_quadrature.as_deref(),
        );
        self.h_e = Some(h_e);
        self.epsilon_e = Some(epsilon_e);
        let mut solution =
            result.solution(input.surface_nodes.clone(), open_faces, fe.warnings.clone());
        solution.history = history;
        let ContactSolution {
            displacement,
            matrix,
            projectors,
            ..
        } = result.contact;
        self.last_solve = Some(LastSolve {
            matrix,
            displacement,
            projectors,
            infill,
            material: input.linear_material(),
            layered,
            scale,
            surface_nodes: input.surface_nodes.clone(),
            large_rotation: large_rotation || large_strain,
            supports: input.supports.clone(),
            loads: input.loads.clone(),
            gravity: input.gravity,
        });
        Ok(solution)
    }

    pub(super) fn scaled_geometry(&self, scale: f64) -> Option<Geometry> {
        (scale != 1.0).then(|| {
            let mut geometry = self.geometry.clone();
            for position in &mut geometry.mesh.vertices {
                *position = position.map(|value| scale * value);
            }
            geometry
        })
    }
}
