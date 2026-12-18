use std::collections::{BTreeMap, BTreeSet};

use wasm_bindgen::prelude::*;

use crate::fem::assembly::BsrMatrix;
use crate::fem::contact::ContactSolution;
use crate::fem::elastic::{INFILL_MODULUS_N, INFILL_STRENGTH_N, Layered};
use crate::fem::loads::{Load, Target, follower_pressure_vector, load_vector, target_polylines};
use crate::fem::nonlinear::{NonlinearQuadratureState, NonlinearSolution, TangentDevice};
use crate::fem::optimize::{CellMesh, Design, Plane, Settings};
use crate::fem::post::{Post, post_process_mixed, post_process_nonlinear, von_mises};
use crate::fem::refine::{indicator, refine_layer_mesh, refine_mesh};
use crate::fem::supports::{Contact, Displacement, Supports, SurfacePoint};
use crate::fem::{Faces, solve_linear_contact, solve_linear_contact_mixed_async};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Edge, Face, Geometry, RenderMesh, Vertex, edge_triangles, render_surface};
use crate::mesh::layer::{LayerMesh, layered_mesh};
use crate::mesh::tet10::{Tet10Mesh, tet10};
use crate::mesh::{self, Lock};
use crate::stl::Mesh;

#[cfg(all(feature = "threads", target_arch = "wasm32"))]
pub use wasm_bindgen_rayon::init_thread_pool;

#[cfg(all(feature = "threads", target_arch = "wasm32"))]
static PANIC_CHANNEL: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[cfg(all(feature = "threads", target_arch = "wasm32"))]
#[wasm_bindgen]
extern "C" {
    type BroadcastChannel;

    #[wasm_bindgen(constructor)]
    fn new(name: &str) -> BroadcastChannel;

    #[wasm_bindgen(method, js_name = postMessage)]
    fn post_message(this: &BroadcastChannel, message: &str);

    #[wasm_bindgen(method)]
    fn close(this: &BroadcastChannel);
}

/// Sets the `BroadcastChannel` name that gets the panics of the pool threads. The caller of a
/// parallel operation waits for each pool thread, so a pool thread panic does not reach it.
#[cfg(all(feature = "threads", target_arch = "wasm32"))]
#[wasm_bindgen(js_name = setPanicChannel)]
pub fn set_panic_channel(name: String) {
    let _ = PANIC_CHANNEL.set(name);
}

/// Throws a panic as a JS string, so that the caller can show it and start a new core.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    std::panic::set_hook(Box::new(|info| {
        let message = format!(
            "The core stopped because of an internal error ({})",
            info.to_string().replace('\n', " ")
        );
        #[cfg(feature = "threads")]
        if rayon::current_thread_index().is_some()
            && let Some(name) = PANIC_CHANNEL.get()
        {
            let channel = BroadcastChannel::new(name);
            channel.post_message(&message);
            channel.close();
        }
        wasm_bindgen::throw_val(JsValue::from_str(&message))
    }));
}

#[wasm_bindgen]
extern "C" {
    pub type MeshProgress;

    #[wasm_bindgen(method, structural, js_name = call)]
    fn call(this: &MeshProgress, this_arg: &JsValue, stage: &str, pass: u32);

    pub type SolveProgress;

    pub type OptimizeProgress;

    pub type OptimizePreview;

    #[wasm_bindgen(method, structural, js_name = call)]
    fn show(this: &OptimizePreview, this_arg: &JsValue, positions: Vec<f32>);

    #[wasm_bindgen(method, structural, js_name = call)]
    fn report(
        this: &OptimizeProgress,
        this_arg: &JsValue,
        iteration: u32,
        mass_fraction: f64,
        compliance: f64,
    ) -> JsValue;

    #[wasm_bindgen(method, structural, js_name = call)]
    fn report(
        this: &SolveProgress,
        this_arg: &JsValue,
        stage: &str,
        iteration: u32,
        residual: f64,
        p: f64,
    ) -> JsValue;
}

type RefineBackup = (MixedMesh, Vec<f64>, Vec<f64>, Option<LastSolve>);

struct MixedMesh {
    solid: Tet10Mesh,
    prisms: Vec<[u32; 15]>,
    pyramids: Vec<[u32; 13]>,
    /// The wall flag of each cell: tetrahedra, then prisms, then pyramids.
    raw_cells: Vec<bool>,
    wall_volume: f64,
    core_volume: f64,
}

impl std::ops::Deref for MixedMesh {
    type Target = Tet10Mesh;

    fn deref(&self) -> &Self::Target {
        &self.solid
    }
}

impl MixedMesh {
    fn from_solid(solid: Tet10Mesh, raw: bool) -> Self {
        let volume = solid
            .tets
            .iter()
            .map(|tet| {
                let positions = tet.map(|node| solid.nodes[node as usize]);
                crate::fem::quadrature::TET10_POINTS
                    .iter()
                    .zip(crate::fem::quadrature::TET10_WEIGHTS)
                    .map(|(&natural, weight)| {
                        weight * crate::fem::element::tet10_det_j(&positions, natural)
                    })
                    .sum::<f64>()
            })
            .sum();
        Self {
            raw_cells: vec![raw; solid.tets.len()],
            prisms: vec![],
            pyramids: vec![],
            wall_volume: if raw { volume } else { 0.0 },
            core_volume: if raw { 0.0 } else { volume },
            solid,
        }
    }

    fn from_layer(mesh: LayerMesh) -> Self {
        Self {
            solid: Tet10Mesh {
                nodes: mesh.nodes,
                locks: mesh.locks,
                tets: mesh.tets,
                faces: mesh.faces,
                quads: mesh.quads,
                face_ids: mesh.face_ids,
                warnings: mesh.warnings,
            },
            prisms: mesh.prisms,
            pyramids: mesh.pyramids,
            raw_cells: mesh
                .raw_tets
                .into_iter()
                .chain(mesh.raw_prisms)
                .chain(mesh.raw_pyramids)
                .collect(),
            wall_volume: mesh.wall_volume,
            core_volume: mesh.core_volume,
        }
    }
}

/// The infill fraction of a mesh without an infill solid: walls without infill are solid.
pub fn solid_fraction(wall_thickness: f64, infill: f64) -> f64 {
    if wall_thickness > 0.0 { 1.0 } else { infill }
}

/// The column mesh of a swept thin part, or `None` for the other parts. Without an infill solid,
/// the cells are wall if `fraction` is 1. A part that the column mesh fails on uses the other
/// routes.
// Ceiling: parts with mesh constraints (load points, zones) use the other routes, and result-driven
// refinement remeshes with tets. Upgrade: imprint the constraints on the swept surface and give
// the swept size field the result sizes.
fn swept_mesh(
    geometry: &Geometry,
    solid: Option<&Geometry>,
    params: &mesh::Params,
    wall_thickness: f64,
    fraction: f64,
) -> Option<MixedMesh> {
    let constraints = &params.constraints;
    if !(constraints.points.is_empty()
        && constraints.zones.is_empty()
        && constraints.edges.is_empty())
    {
        return None;
    }
    let mut fe = MixedMesh::from_layer(
        mesh::sweep::swept_mesh(
            geometry,
            solid,
            params,
            solid.map_or(0.0, |_| wall_thickness),
        )
        .ok()??,
    );
    if solid.is_none() {
        let raw = fraction >= 1.0;
        let volume = fe.wall_volume + fe.core_volume;
        fe.raw_cells.fill(raw);
        (fe.wall_volume, fe.core_volume) = if raw { (volume, 0.0) } else { (0.0, volume) };
    }
    Some(fe)
}

fn quadratic_mesh(
    linear: &crate::mesh::TetMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    infill: f64,
) -> MixedMesh {
    MixedMesh::from_solid(tet10(linear, geometry, bvh), infill >= 1.0)
}

/// The infill made in the Material step, keyed by the bits of the wall thickness and the line width.
pub type InfillCache = Option<([u64; 2], crate::geometry::infill::Infill)>;

/// The infill of `geometry` for `thickness` and `line_width`, made once per key.
fn cached_infill<'a>(
    cache: &'a mut InfillCache,
    geometry: &Geometry,
    thickness: f64,
    line_width: f64,
) -> Result<&'a crate::geometry::infill::Infill, String> {
    let key = [thickness.to_bits(), line_width.to_bits()];
    if cache.as_ref().is_none_or(|(cached, _)| *cached != key) {
        let infill = crate::geometry::infill::infill(geometry, thickness, line_width)?;
        *cache = Some((key, infill));
    }
    Ok(&cache.as_ref().expect("the infill is cached").1)
}

/// The infill solid inside walls of `wall_thickness`, or `None` without walls, at 100 % infill
/// or if the part is too thin for infill. The line width defaults to the wall thickness.
pub fn infill_solid<'a>(
    cache: &'a mut InfillCache,
    geometry: &Geometry,
    wall_thickness: f64,
    infill: f64,
    line_width: Option<f64>,
) -> Result<Option<&'a Geometry>, String> {
    if wall_thickness == 0.0 || infill >= 1.0 {
        return Ok(None);
    }
    let line_width = line_width.unwrap_or(wall_thickness);
    if !(line_width > 0.0 && line_width.is_finite()) {
        return Err("The line width must be more than 0.".into());
    }
    Ok(cached_infill(cache, geometry, wall_thickness, line_width)?
        .geometry
        .as_ref())
}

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

fn solve_material(material: &[f64], plasticity: bool) -> Result<[f64; 7], &'static str> {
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
            crate::fem::nonlinear::solve_nonlinear_device(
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
                let post = crate::par::phase("post", || {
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
                let post = crate::par::phase("post", || self.nonlinear_post(&solution));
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

struct LastSolve {
    matrix: BsrMatrix,
    displacement: Vec<f64>,
    projectors: Vec<[[f64; 3]; 3]>,
    infill: f64,
    material: [f64; 4],
    layered: Option<Layered>,
    scale: f64,
    surface_nodes: Vec<u32>,
    large_rotation: bool,
    supports: Supports,
    loads: Vec<Load>,
    gravity: [f64; 3],
}

#[wasm_bindgen]
pub struct Part {
    original: Geometry,
    geometry: Geometry,
    render: RenderMesh,
    bvh: Option<Bvh>,
    fe: Option<MixedMesh>,
    h_e: Option<Vec<f64>>,
    epsilon_e: Option<Vec<f64>>,
    refine_backup: Option<RefineBackup>,
    last_solve: Option<LastSolve>,
    /// Repairs made at load.
    warnings: Vec<String>,
    /// Notes about the STL repairs made at load, see `stl::load`.
    repairs: Vec<String>,
    /// `mesh::Params::h_global`.
    mesh_size: f64,
    /// `Supports::linear_tolerance` and `Supports::newton_tolerance` of the next solves.
    solve_tolerances: [Option<f64>; 2],
    infill: InfillCache,
    /// `mesh::Params::coarse_faces`: the new surface of the shape optimization, which has no
    /// curvature finer than the design mesh.
    coarse_faces: Vec<u32>,
}

#[wasm_bindgen]
pub struct VolumeMesh {
    nodes: Vec<f64>,
    positions: Vec<f32>,
    surface_positions: Vec<f32>,
    surface_normals: Vec<f32>,
    surface_indices: Vec<u32>,
    /// Volume mesh node for each render surface vertex.
    surface_nodes: Vec<u32>,
    tets: Vec<u32>,
    prisms: Vec<u32>,
    pyramids: Vec<u32>,
    /// 1 for a wall cell, 0 for an infill cell: tetrahedra, then prisms, then pyramids.
    raw_cells: Vec<u8>,
    wall_volume: f64,
    core_volume: f64,
    boundary_triangles: Vec<u32>,
    /// The QUAD8 boundary faces, 8 nodes each. `boundary_face_ids` has 4 values for each
    /// boundary triangle, then 6 values for each QUAD8 face.
    boundary_quads: Vec<u32>,
    boundary_edges: Vec<u32>,
    /// Lock-kind and entity-id pairs, two values per node.
    node_tags: Vec<u32>,
    boundary_face_ids: Vec<u32>,
    warnings: Vec<String>,
    passes: u32,
}

impl VolumeMesh {
    #[cfg(test)]
    fn from_tet10(mesh: &Tet10Mesh, passes: u32) -> Self {
        let volume = mesh
            .tets
            .iter()
            .map(|tet| {
                let positions = tet.map(|node| mesh.nodes[node as usize]);
                crate::fem::quadrature::TET10_POINTS
                    .iter()
                    .zip(crate::fem::quadrature::TET10_WEIGHTS)
                    .map(|(&natural, weight)| {
                        weight * crate::fem::element::tet10_det_j(&positions, natural)
                    })
                    .sum::<f64>()
            })
            .sum();
        Self::from_cells(mesh, &[], &[], &[], volume, 0.0, passes)
    }

    fn from_mixed(mesh: &MixedMesh, passes: u32) -> Self {
        Self::from_cells(
            &mesh.solid,
            &mesh.prisms,
            &mesh.pyramids,
            &mesh.raw_cells,
            mesh.wall_volume,
            mesh.core_volume,
            passes,
        )
    }

    fn from_cells(
        mesh: &Tet10Mesh,
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        raw_cells: &[bool],
        wall_volume: f64,
        core_volume: f64,
        passes: u32,
    ) -> Self {
        let mut surface_triangles = Vec::with_capacity(4 * mesh.faces.len() + 6 * mesh.quads.len());
        let mut surface_face_ids = Vec::with_capacity(surface_triangles.capacity());
        for (&[a, b, c, ab, bc, ca], &id) in mesh.faces.iter().zip(&mesh.face_ids) {
            surface_triangles.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            surface_face_ids.extend([id; 4]);
        }
        let quad_ids = &mesh.face_ids[mesh.faces.len()..];
        for (&[a, b, c, d, ab, bc, cd, da], &id) in mesh.quads.iter().zip(quad_ids) {
            surface_triangles.extend([
                [a, ab, da],
                [ab, b, bc],
                [bc, c, cd],
                [cd, d, da],
                [ab, bc, cd],
                [ab, cd, da],
            ]);
            surface_face_ids.extend([id; 6]);
        }
        let surface = render_surface(&mesh.nodes, &surface_triangles, &surface_face_ids);
        let node_by_position: BTreeMap<_, _> = mesh
            .nodes
            .iter()
            .enumerate()
            .map(|(node, position)| {
                (
                    position.map(|value| value as f32).map(f32::to_bits),
                    node as u32,
                )
            })
            .collect();
        let surface_nodes = surface
            .positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|position| node_by_position[&position.map(f32::to_bits)])
            .collect();
        let mut edges = BTreeSet::new();
        let faces = (mesh.faces.iter().map(|face| &face[..]))
            .chain(mesh.quads.iter().map(|quad| &quad[..]));
        for face in faces {
            let corners = face.len() / 2;
            for k in 0..corners {
                let (u, m, v) = (face[k], face[corners + k], face[(k + 1) % corners]);
                edges.extend([[u.min(m), u.max(m)], [m.min(v), m.max(v)]]);
            }
        }
        Self {
            nodes: mesh.nodes.iter().flatten().copied().collect(),
            positions: mesh.nodes.iter().flatten().map(|&x| x as f32).collect(),
            surface_positions: surface.positions,
            surface_normals: surface.normals,
            surface_indices: surface.indices,
            surface_nodes,
            tets: mesh.tets.iter().flatten().copied().collect(),
            prisms: prisms.iter().flatten().copied().collect(),
            pyramids: pyramids.iter().flatten().copied().collect(),
            raw_cells: (0..mesh.tets.len() + prisms.len() + pyramids.len())
                .map(|cell| u8::from(crate::fem::is_raw(raw_cells, cell)))
                .collect(),
            wall_volume,
            core_volume,
            boundary_triangles: mesh.faces.iter().flatten().copied().collect(),
            boundary_quads: mesh.quads.iter().flatten().copied().collect(),
            boundary_edges: edges.into_iter().flatten().collect(),
            node_tags: mesh
                .locks
                .iter()
                .flat_map(|lock| match *lock {
                    Lock::Free => [0, u32::MAX],
                    Lock::Inner => [4, u32::MAX],
                    Lock::Corner(id) => [1, id],
                    Lock::Edge(id) => [2, id],
                    Lock::Face(id) => [3, id],
                })
                .collect(),
            boundary_face_ids: surface_face_ids,
            warnings: mesh.warnings.clone(),
            passes,
        }
    }
}

#[wasm_bindgen]
impl VolumeMesh {
    #[wasm_bindgen(getter)]
    pub fn nodes(&self) -> Vec<f64> {
        self.nodes.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.positions.clone()
    }

    #[wasm_bindgen(getter, js_name = surfacePositions)]
    pub fn surface_positions(&self) -> Vec<f32> {
        self.surface_positions.clone()
    }

    #[wasm_bindgen(getter, js_name = surfaceNormals)]
    pub fn surface_normals(&self) -> Vec<f32> {
        self.surface_normals.clone()
    }

    #[wasm_bindgen(getter, js_name = surfaceIndices)]
    pub fn surface_indices(&self) -> Vec<u32> {
        self.surface_indices.clone()
    }

    #[wasm_bindgen(getter, js_name = surfaceNodes)]
    pub fn surface_nodes(&self) -> Vec<u32> {
        self.surface_nodes.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn tets(&self) -> Vec<u32> {
        self.tets.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn prisms(&self) -> Vec<u32> {
        self.prisms.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn pyramids(&self) -> Vec<u32> {
        self.pyramids.clone()
    }

    #[wasm_bindgen(getter, js_name = rawCells)]
    pub fn raw_cells(&self) -> Vec<u8> {
        self.raw_cells.clone()
    }

    #[wasm_bindgen(getter, js_name = wallVolume)]
    pub fn wall_volume(&self) -> f64 {
        self.wall_volume
    }

    #[wasm_bindgen(getter, js_name = coreVolume)]
    pub fn core_volume(&self) -> f64 {
        self.core_volume
    }

    #[wasm_bindgen(getter, js_name = boundaryTriangles)]
    pub fn boundary_triangles(&self) -> Vec<u32> {
        self.boundary_triangles.clone()
    }

    #[wasm_bindgen(getter, js_name = boundaryQuads)]
    pub fn boundary_quads(&self) -> Vec<u32> {
        self.boundary_quads.clone()
    }

    #[wasm_bindgen(getter, js_name = boundaryEdges)]
    pub fn boundary_edges(&self) -> Vec<u32> {
        self.boundary_edges.clone()
    }

    #[wasm_bindgen(getter, js_name = nodeTags)]
    pub fn node_tags(&self) -> Vec<u32> {
        self.node_tags.clone()
    }

    #[wasm_bindgen(getter, js_name = boundaryFaceIds)]
    pub fn boundary_face_ids(&self) -> Vec<u32> {
        self.boundary_face_ids.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn passes(&self) -> u32 {
        self.passes
    }

    #[wasm_bindgen(getter, js_name = nodeCount)]
    pub fn node_count(&self) -> u32 {
        (self.positions.len() / 3) as u32
    }

    #[wasm_bindgen(getter, js_name = tetCount)]
    pub fn tet_count(&self) -> u32 {
        (self.tets.len() / 10) as u32
    }

    #[wasm_bindgen(getter, js_name = prismCount)]
    pub fn prism_count(&self) -> u32 {
        (self.prisms.len() / 15) as u32
    }

    #[wasm_bindgen(getter, js_name = pyramidCount)]
    pub fn pyramid_count(&self) -> u32 {
        (self.pyramids.len() / 13) as u32
    }
}

const MAX_MODES: u32 = 10;

#[wasm_bindgen]
pub struct ModalResult {
    frequencies: Vec<f64>,
    modes: Vec<f32>,
}

#[wasm_bindgen]
impl ModalResult {
    #[wasm_bindgen(getter)]
    pub fn frequencies(&self) -> Vec<f64> {
        self.frequencies.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn modes(&self) -> Vec<f32> {
        self.modes.clone()
    }
}

#[wasm_bindgen]
pub struct BucklingResult {
    factors: Vec<f64>,
    modes: Vec<f32>,
}

#[wasm_bindgen]
impl BucklingResult {
    #[wasm_bindgen(getter)]
    pub fn factors(&self) -> Vec<f64> {
        self.factors.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn modes(&self) -> Vec<f32> {
        self.modes.clone()
    }
}

/// The part and the result of [`Part::solve_async`].
#[cfg(feature = "gpu")]
#[wasm_bindgen]
pub struct SolveOutput {
    part: Option<Part>,
    solution: Option<Result<Solution, JsError>>,
    report: String,
}

#[cfg(feature = "gpu")]
#[wasm_bindgen]
impl SolveOutput {
    #[wasm_bindgen(js_name = takePart)]
    pub fn take_part(&mut self) -> Option<Part> {
        self.part.take()
    }

    #[wasm_bindgen(js_name = takeSolution)]
    pub fn take_solution(&mut self) -> Result<Solution, JsError> {
        self.solution
            .take()
            .unwrap_or_else(|| Err(JsError::new("The solution was taken.")))
    }

    /// The variants that ran after the fallbacks, as JSON:
    /// `{"tangent": "...", "solver": "...", "fallback": null | "<reason>"}`.
    #[wasm_bindgen(js_name = gpuReport)]
    pub fn gpu_report(&self) -> String {
        self.report.clone()
    }
}

/// Opens the GPU for the calling thread, compiles all pipelines and returns the adapter name.
#[cfg(feature = "gpu")]
#[wasm_bindgen(js_name = initGpu)]
pub async fn init_gpu() -> Result<String, JsError> {
    crate::gpu::init()
        .await
        .map_err(|error| JsError::new(&error))
}

#[wasm_bindgen]
pub struct Solution {
    displacement: Vec<f32>,
    permanent_displacement: Option<Vec<f32>>,
    volume_permanent_displacement: Option<Vec<f32>>,
    volume_displacement: Vec<f32>,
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
    warnings: Vec<String>,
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

impl Part {
    /// `points`: x, y, z per point. `zones`: kind (0 edges, 1 vertex, 2 point, 3 tangent edges
    /// that stay mesh edges), clip (0 or 1), radius and count per zone, then `count` edge ids, one
    /// vertex id or x, y, z.
    fn mesh_params(
        &self,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
    ) -> Result<mesh::Params, JsError> {
        let invalid = || JsError::new("The support and load zones for the mesh are not valid.");
        let points = points.unwrap_or_default();
        let zones = zones.unwrap_or_default();
        if !points.len().is_multiple_of(3)
            || !points.iter().chain(&zones).all(|value| value.is_finite())
        {
            return Err(invalid());
        }
        let mut constraints = mesh::Constraints {
            points: points.chunks(3).map(|p| [p[0], p[1], p[2]]).collect(),
            zones: Vec::new(),
            edges: Vec::new(),
        };
        let mut rest = &zones[..];
        while let [kind, clip, radius, count, tail @ ..] = rest {
            let count = *count as usize;
            if (*radius <= 0.0 && *kind != 3.0) || tail.len() < count {
                return Err(invalid());
            }
            let (values, next) = tail.split_at(count);
            let ids: Vec<u32> = values.iter().map(|&value| value as u32).collect();
            rest = next;
            if *kind == 3.0 {
                if !ids
                    .iter()
                    .all(|&id| (id as usize) < self.geometry.edges.len())
                {
                    return Err(invalid());
                }
                constraints.edges.extend(ids);
                continue;
            }
            let target = match (*kind as u32, values) {
                (0, _) => Target::Edges(&ids),
                (1, [_]) => Target::Vertex(ids[0]),
                (2, &[x, y, z]) => Target::Point([x, y, z]),
                _ => return Err(invalid()),
            };
            constraints.zones.push(mesh::Zone {
                polylines: target_polylines(Some(&self.geometry), 1.0, target),
                radius: *radius,
                clip: *clip != 0.0,
            });
        }
        if !rest.is_empty() {
            return Err(invalid());
        }
        Ok(mesh::Params {
            constraints,
            h_global: self.mesh_size,
            coarse_faces: self.coarse_faces.clone(),
            ..mesh::Params::default()
        })
    }

    fn replace_geometry(&mut self, geometry: Geometry) {
        self.render = geometry.render();
        self.geometry = geometry;
        self.bvh = None;
        self.fe = None;
        self.h_e = None;
        self.epsilon_e = None;
        self.refine_backup = None;
        self.last_solve = None;
        self.infill = None;
        self.coarse_faces.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn optimize_start_with(
        &mut self,
        volume_fraction: f64,
        wall_thickness: f64,
        line_width: Option<f64>,
        frozen: [Vec<u32>; 3],
        constraints: mesh::Constraints,
        plane: Option<&[f64]>,
        detail_size: Option<f64>,
        progress: &mut dyn FnMut(usize, f64, f64) -> bool,
        preview: Option<&mut dyn FnMut(Vec<f32>)>,
        regrow: bool,
    ) -> Result<f64, String> {
        if !(volume_fraction > 0.0 && volume_fraction < 1.0) {
            return Err("The volume to keep must be more than 0 and less than 1.".into());
        }
        let arguments = (line_width, frozen.clone(), constraints.clone(), plane);
        let line_width = line_width.unwrap_or(wall_thickness);
        if !(wall_thickness.is_finite() && wall_thickness >= 0.0 && line_width.is_finite()) {
            return Err("The wall thickness must not be negative.".into());
        }
        if detail_size.is_some_and(|size| !(size > 0.0 && size.is_finite())) {
            return Err("The detail size must be more than 0.".into());
        }
        let plane = match plane {
            None => None,
            Some(&[x, y, z, nx, ny, nz]) => {
                let length = (nx * nx + ny * ny + nz * nz).sqrt();
                if !(length > 0.0 && length.is_finite() && [x, y, z].iter().all(|v| v.is_finite()))
                {
                    return Err("The normal of the symmetry plane must not be zero.".into());
                }
                Some(Plane {
                    point: [x, y, z],
                    normal: [nx, ny, nz].map(|value| value / length),
                })
            }
            Some(_) => {
                return Err("The symmetry plane must have 6 values: a point and a normal.".into());
            }
        };
        let (Some(fe), Some(state)) = (self.fe.as_ref(), self.last_solve.as_ref()) else {
            return Err("Solve before optimizing the shape.".into());
        };
        let solved_volume = fe.wall_volume + fe.core_volume;
        let original = &self.original;
        // The design domain is the original part, so that the run can put material back where an
        // earlier run removed it. The study keeps its ids: an optimized part keeps the ids of the
        // original faces, edges and vertices.
        let regrow = regrow
            && (self.geometry.mesh.vertices != original.mesh.vertices
                || self.geometry.mesh.triangles != original.mesh.triangles);
        let base = if regrow { original } else { &self.geometry };
        let size = if self.mesh_size > 0.0 {
            self.mesh_size
        } else {
            mesh::default_size(&self.geometry.mesh.vertices)
        };
        let min_radius = 2.0 * wall_thickness + line_width;
        // The cells of the wall layers are thin and make the solves slow, thus the design mesh is
        // a solid mesh. A set detail size always gives a solid mesh of that size, and the original
        // part as the design domain always gives a solid mesh.
        let solid;
        let solid_solve = fe.prisms.is_empty() && fe.pyramids.is_empty();
        let fe = if !regrow && detail_size.is_none() && solid_solve {
            fe
        } else {
            // The default design mesh resolves members of about the smallest size that the walls
            // permit, with at most about 1000 cubes of its size in the part volume, so that a
            // large part stays fast to solve. With no walls, it has the size of the solve mesh.
            let coarsest = solved_volume.cbrt() / 10.0;
            let default = if solid_solve {
                size
            } else {
                size.min((2.0 * min_radius).max(coarsest))
            };
            let params = mesh::Params {
                constraints: constraints.clone(),
                h_global: detail_size.unwrap_or(default),
                coarse_faces: self.coarse_faces.clone(),
                ..mesh::Params::default()
            };
            let linear = mesh::mesh(base, &params, None, &mut |_, _| {})
                .map_err(|error| error.to_string())?;
            solid = quadratic_mesh(&linear, base, &Bvh::new(&base.mesh), 1.0);
            &solid
        };
        let scale = state.scale;
        let supports = &state.supports;
        let mut kept_edges: Vec<u32> = supports
            .fixed_edges
            .iter()
            .chain(supports.contacts.iter().flat_map(|contact| &contact.edges))
            .chain(supports.displacements.iter().flat_map(|item| &item.edges))
            .chain(&frozen[1])
            .copied()
            .collect();
        let mut kept_vertices: Vec<u32> = supports
            .fixed_vertices
            .iter()
            .chain(
                supports
                    .contacts
                    .iter()
                    .flat_map(|contact| &contact.vertices),
            )
            .chain(
                supports
                    .displacements
                    .iter()
                    .flat_map(|item| &item.vertices),
            )
            .chain(&frozen[2])
            .copied()
            .collect();
        let mut kept_points: Vec<mesh::Point> = supports
            .fixed_points
            .iter()
            .chain(
                supports
                    .rest_points
                    .iter()
                    .chain(&supports.lift_points)
                    .map(|point| &point.point),
            )
            .chain(supports.displacements.iter().flat_map(|item| &item.points))
            .copied()
            .collect();
        for load in &state.loads {
            match load {
                Load::EdgeForce { edges, .. } => kept_edges.extend(edges),
                Load::VertexForce { vertices, .. } => kept_vertices.extend(vertices),
                Load::PointForce { point, .. } => kept_points.push(*point),
                _ => {}
            }
        }
        if regrow {
            let mut faces = supports
                .fixed_faces
                .iter()
                .chain(&supports.rests_on_faces)
                .chain(&supports.lift_faces)
                .chain(
                    supports
                        .contacts
                        .iter()
                        .flat_map(|contact| contact.faces.iter().chain(&contact.b_faces)),
                )
                .chain(supports.displacements.iter().flat_map(|item| &item.faces))
                .chain(state.loads.iter().flat_map(|load| match load {
                    Load::Pressure { faces, .. }
                    | Load::Force { faces, .. }
                    | Load::Moment { faces, .. } => &faces[..],
                    _ => &[],
                }))
                .chain(&frozen[0]);
            if faces.any(|&id| id as usize >= original.faces.len())
                || kept_edges
                    .iter()
                    .any(|&id| id as usize >= original.edges.len())
                || kept_vertices
                    .iter()
                    .any(|&id| id as usize >= original.vertices.len())
            {
                return Err("A support, a load or a frozen feature is on a surface that an earlier optimization made. Optimize only inside the current part, or move it to a surface of the original part.".into());
            }
        }
        let mut geometry = base.clone();
        for position in &mut geometry.mesh.vertices {
            *position = position.map(|value| scale * value);
        }
        let nodes: Vec<mesh::Point> = fe
            .nodes
            .iter()
            .map(|position| position.map(|value| scale * value))
            .collect();
        let load = crate::fem::loads::mixed_load_vector(
            &nodes,
            &fe.tets,
            &fe.prisms,
            &fe.pyramids,
            &fe.raw_cells,
            Faces::new(&fe.faces, &fe.quads),
            &fe.face_ids,
            &fe.locks,
            Some(&geometry),
            1.0,
            state.material[2],
            state.infill,
            state.gravity,
            &state.loads,
        );
        let zones = constraints.zones.clone();
        let mut design = Design::new(
            CellMesh {
                nodes: fe.nodes.clone(),
                locks: fe.locks.clone(),
                tets: fe.tets.clone(),
                faces: fe.faces.clone(),
                face_ids: fe.face_ids.clone(),
            },
            scale,
            geometry,
            state.supports.clone(),
            &state.loads,
            load,
            crate::fem::elastic::part_d(state.material[0], state.material[1], state.layered),
            Settings {
                volume_fraction,
                min_radius,
                wall: wall_thickness,
                frozen,
                plane,
                constraints,
            },
            base.faces.len(),
        );
        if regrow {
            // The distance to the new surfaces of the current part: its other surfaces are on the
            // boundary of the design mesh.
            let current = &self.geometry.mesh;
            let new = Mesh {
                vertices: current.vertices.clone(),
                triangles: (current.triangles.iter())
                    .zip(&self.geometry.triangle_face)
                    .filter(|&(_, &face)| face as usize >= original.faces.len())
                    .map(|(triangle, _)| *triangle)
                    .collect(),
            };
            let (bvh, new_bvh) = (Bvh::new(current), Bvh::new(&new));
            let tolerance = 1e-6 * crate::geometry::simplify::diagonal(current);
            design.start(
                |p| {
                    let distance = new_bvh.closest(&new, p).0;
                    if bvh.closest(current, p).0 < tolerance || bvh.winding_number(current, p) > 0.5
                    {
                        distance
                    } else {
                        -distance
                    }
                },
                solved_volume,
            );
            // A member of the current part thinner than the smallest member of the design mesh
            // goes away in the start shape. Then a body has no load path, thus the run is on the
            // current part.
            let shells = |mesh: &Mesh| {
                crate::geometry::bodies(&mesh.vertices, &mesh.triangles)
                    .into_iter()
                    .max()
                    .map_or(0, |body| body + 1)
            };
            if shells(&design.geometry(original.faces.len() as u32)?.mesh) > shells(current) {
                let (line_width, frozen, constraints, plane) = arguments;
                return self.optimize_start_with(
                    volume_fraction,
                    wall_thickness,
                    line_width,
                    frozen,
                    constraints,
                    plane,
                    detail_size,
                    progress,
                    preview,
                    false,
                );
            }
        }
        let fraction = design.run(progress, preview)?;
        let mut geometry = crate::fem::optimize::keep_ids(
            base,
            design.geometry(
                self.coarse_faces
                    .first()
                    .copied()
                    .unwrap_or(base.faces.len() as u32),
            )?,
            [&kept_edges, &kept_vertices],
        )?;
        crate::fem::optimize::snap_to_zones(&mut geometry, &zones);
        // The points come from the solve, in the solve units.
        let (old_bvh, new_bvh) = (Bvh::new(&base.mesh), Bvh::new(&geometry.mesh));
        let tolerance = 1e-6 * crate::geometry::simplify::diagonal(&base.mesh);
        for point in kept_points {
            let point = point.map(|value| value / scale);
            if new_bvh.closest(&geometry.mesh, point).0
                > old_bvh.closest(&base.mesh, point).0 + tolerance
            {
                let [x, y, z] = point;
                return Err(format!(
                    "The optimized shape does not keep the point ({x:.3}, {y:.3}, {z:.3}) of a support or a load."
                ));
            }
        }
        self.replace_geometry(geometry);
        self.coarse_faces = vec![self.geometry.faces.len() as u32 - 1];
        Ok(fraction)
    }

    fn from_geometry(original: Geometry) -> Self {
        let geometry = original.clone();
        let render = geometry.render();
        Self {
            original,
            geometry,
            render,
            bvh: None,
            fe: None,
            h_e: None,
            epsilon_e: None,
            refine_backup: None,
            last_solve: None,
            warnings: Vec::new(),
            repairs: Vec::new(),
            mesh_size: 0.0,
            solve_tolerances: [None; 2],
            infill: None,
            coarse_faces: Vec::new(),
        }
    }
}

#[wasm_bindgen]
pub fn load_stl(bytes: &[u8]) -> Result<Part, JsError> {
    let (mut mesh, repairs) = crate::stl::load(bytes)?;
    let fused = crate::stl::fuse_gaps(&mut mesh);
    let mut part = Part::from_geometry(Geometry::from_mesh(mesh));
    part.repairs = repairs;
    part.warnings.extend(fused.map(|(gap, [x, y, z])| {
        format!("The part had a gap of {gap:.4} near ({x:.3}, {y:.3}, {z:.3}). This gap is narrower than the smallest element size, so the mesh joins the two sides. Make the gap wider in the CAD model if the two sides must stay apart.")
    }));
    Ok(part)
}

// Ceiling: each getter copies the array into JS. Upgrade: a zero-copy view or a transfer from the Web Worker.
#[wasm_bindgen]
impl Part {
    #[wasm_bindgen(getter)]
    pub fn repairs(&self) -> Vec<String> {
        self.repairs.clone()
    }

    /// The size of each face, see `geometry::simplify::face_sizes`.
    #[wasm_bindgen(js_name = faceSizes)]
    pub fn face_sizes(&self) -> Vec<f64> {
        crate::geometry::simplify::face_sizes(&self.geometry)
    }

    /// The global element size of a mesh with no set size.
    #[wasm_bindgen(getter, js_name = defaultMeshSize)]
    pub fn default_mesh_size(&self) -> f64 {
        mesh::default_size(&self.geometry.mesh.vertices)
    }

    /// Sets the global element size of the next meshes. 0 gives the default size.
    #[wasm_bindgen(js_name = setMeshSize)]
    pub fn set_mesh_size(&mut self, size: f64) -> Result<(), JsError> {
        if !size.is_finite() || size < 0.0 {
            return Err(JsError::new("The mesh size must not be negative."));
        }
        self.mesh_size = size;
        Ok(())
    }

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

    #[wasm_bindgen(js_name = deleteFaces)]
    pub fn delete_faces(&mut self, faces: Vec<u32>) -> Result<(), JsError> {
        let geometry = crate::geometry::simplify::delete_faces(&self.geometry, &faces)
            .map_err(|error| JsError::new(&error))?;
        self.replace_geometry(geometry);
        Ok(())
    }

    #[wasm_bindgen(js_name = restoreOriginal)]
    pub fn restore_original(&mut self) {
        self.replace_geometry(self.original.clone());
    }

    /// Restores the processed part of a study file. `edge_offsets`: start of each edge in `edge_points`.
    #[wasm_bindgen(js_name = setGeometry)]
    pub fn set_geometry(
        &mut self,
        vertices: Vec<f64>,
        triangles: Vec<u32>,
        triangle_face: Vec<u32>,
        edge_points: Vec<u32>,
        edge_offsets: Vec<u32>,
        corners: Vec<u32>,
    ) -> Result<(), JsError> {
        let invalid = || JsError::new("The part in the study file is not valid.");
        let count = vertices.len() / 3;
        if !vertices.len().is_multiple_of(3)
            || !vertices.iter().all(|value| value.is_finite())
            || triangle_face.len() * 3 != triangles.len()
            || triangles
                .iter()
                .chain(&edge_points)
                .chain(corners.iter().filter(|&&point| point != Vertex::REMOVED))
                .any(|&point| point as usize >= count)
            || edge_offsets.first().is_some_and(|&offset| offset != 0)
            || edge_offsets.windows(2).any(|pair| pair[0] > pair[1])
            || edge_offsets
                .last()
                .is_some_and(|&offset| offset as usize > edge_points.len())
            || triangles
                .as_chunks::<3>()
                .0
                .iter()
                .any(|&[a, b, c]| a == b || b == c || c == a)
        {
            return Err(invalid());
        }
        let mesh = Mesh {
            vertices: vertices.as_chunks::<3>().0.to_vec(),
            triangles: triangles.as_chunks::<3>().0.to_vec(),
        };
        let face_count = triangle_face
            .iter()
            .max()
            .map_or(0, |&face| face as usize + 1);
        let mut faces = vec![Face { triangles: vec![] }; face_count];
        for (triangle, &face) in triangle_face.iter().enumerate() {
            faces[face as usize].triangles.push(triangle as u32);
        }
        let adjacent = edge_triangles(&mesh.triangles);
        if adjacent.values().any(|t| t.len() != 2) {
            return Err(invalid());
        }
        let edges = edge_offsets
            .iter()
            .enumerate()
            .map(|(index, &start)| {
                let end = edge_offsets
                    .get(index + 1)
                    .map_or(edge_points.len(), |&end| end as usize);
                let points = edge_points[start as usize..end].to_vec();
                if points.is_empty() {
                    return Ok(Edge {
                        points,
                        faces: vec![],
                    });
                }
                let &[a, b, ..] = &points[..] else {
                    return Err(invalid());
                };
                if !points.windows(2).all(|pair| {
                    adjacent.contains_key(&(pair[0].min(pair[1]), pair[0].max(pair[1])))
                }) {
                    return Err(invalid());
                }
                let mut faces: Vec<u32> = adjacent
                    .get(&(a.min(b), a.max(b)))
                    .ok_or_else(invalid)?
                    .iter()
                    .map(|&triangle| triangle_face[triangle as usize])
                    .collect();
                faces.sort_unstable();
                Ok(Edge { points, faces })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.replace_geometry(Geometry {
            mesh,
            triangle_face,
            faces,
            edges,
            vertices: corners.into_iter().map(|point| Vertex { point }).collect(),
            smoothed_edges: BTreeSet::new(),
        });
        Ok(())
    }

    /// Restores the mesh of a study file. `node_tags` and `raw_cells` as in `VolumeMesh`.
    #[wasm_bindgen(js_name = setMesh)]
    #[allow(clippy::too_many_arguments)]
    pub fn set_mesh(
        &mut self,
        nodes: Vec<f64>,
        tets: Vec<u32>,
        prisms: Vec<u32>,
        pyramids: Vec<u32>,
        raw_cells: Vec<u8>,
        node_tags: Vec<u32>,
        faces: Vec<u32>,
        quads: Vec<u32>,
        face_ids: Vec<u32>,
        wall_volume: f64,
        core_volume: f64,
        warnings: Vec<String>,
        passes: u32,
    ) -> Result<VolumeMesh, JsError> {
        let invalid = || JsError::new("The mesh in the study file is not valid.");
        let count = nodes.len() / 3;
        let geometry = &self.geometry;
        if !nodes.len().is_multiple_of(3)
            || !nodes.iter().all(|value| value.is_finite())
            || !tets.len().is_multiple_of(10)
            || !prisms.len().is_multiple_of(15)
            || !pyramids.len().is_multiple_of(13)
            || ![
                tets.len() / 10,
                tets.len() / 10 + prisms.len() / 15 + pyramids.len() / 13,
            ]
            .contains(&raw_cells.len())
            || node_tags.len() != 2 * count
            || !faces.len().is_multiple_of(6)
            || !quads.len().is_multiple_of(8)
            || face_ids.len() != faces.len() / 6 + quads.len() / 8
            || face_ids
                .iter()
                .any(|&face| face as usize >= geometry.faces.len())
            || tets
                .iter()
                .chain(&prisms)
                .chain(&pyramids)
                .chain(&faces)
                .chain(&quads)
                .any(|&node| node as usize >= count)
        {
            return Err(invalid());
        }
        let locks = node_tags
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[kind, id]| match kind {
                0 => Ok(Lock::Free),
                1 if (id as usize) < geometry.vertices.len() => Ok(Lock::Corner(id)),
                2 if (id as usize) < geometry.edges.len() => Ok(Lock::Edge(id)),
                3 if (id as usize) < geometry.faces.len() => Ok(Lock::Face(id)),
                4 => Ok(Lock::Inner),
                _ => Err(invalid()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let fe = MixedMesh {
            solid: Tet10Mesh {
                nodes: nodes.as_chunks::<3>().0.to_vec(),
                locks,
                tets: tets.as_chunks::<10>().0.to_vec(),
                faces: faces.as_chunks::<6>().0.to_vec(),
                quads: quads.as_chunks::<8>().0.to_vec(),
                face_ids,
                warnings,
            },
            prisms: prisms.as_chunks::<15>().0.to_vec(),
            pyramids: pyramids.as_chunks::<13>().0.to_vec(),
            raw_cells: raw_cells.iter().map(|&raw| raw != 0).collect(),
            wall_volume,
            core_volume,
        };
        let result = VolumeMesh::from_mixed(&fe, passes);
        self.fe = Some(fe);
        self.h_e = None;
        self.epsilon_e = None;
        self.refine_backup = None;
        self.last_solve = None;
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mesh(
        &mut self,
        wall_thickness: Option<f64>,
        infill: Option<f64>,
        callback: Option<MeshProgress>,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
        follow_curvature: Option<bool>,
        line_width: Option<f64>,
    ) -> Result<VolumeMesh, JsError> {
        let params = mesh::Params {
            follow_curvature: follow_curvature.unwrap_or(false),
            ..self.mesh_params(points, zones)?
        };
        let wall_thickness = wall_thickness.unwrap_or(0.0);
        let infill = infill.unwrap_or(1.0);
        if !wall_thickness.is_finite() || wall_thickness < 0.0 {
            return Err(JsError::new("The wall thickness must not be negative."));
        }
        if !infill.is_finite() || !(0.05..=1.0).contains(&infill) {
            return Err(JsError::new("The infill fraction must be from 0.05 to 1."));
        }
        // Cancellation is not available yet; upgrade the progress callback to return a stop flag.
        let mut progress = |stage: &str, pass: u32| {
            if let Some(callback) = &callback {
                callback.call(&JsValue::UNDEFINED, stage, pass);
            }
        };
        let solid = infill_solid(
            &mut self.infill,
            &self.geometry,
            wall_thickness,
            infill,
            line_width,
        )
        .map_err(|error| JsError::new(&error))?;
        let swept = swept_mesh(
            &self.geometry,
            solid,
            &params,
            wall_thickness,
            solid_fraction(wall_thickness, infill),
        );
        let (fe, passes) = if let Some(fe) = swept {
            (fe, 1)
        } else if let Some(solid) = solid {
            let mesh = layered_mesh(
                &self.geometry,
                solid,
                &params,
                None,
                wall_thickness,
                &mut progress,
            )
            .map_err(|error| JsError::new(&error.to_string()))?;
            (MixedMesh::from_layer(mesh), 1)
        } else {
            let linear = mesh::mesh(&self.geometry, &params, None, &mut progress)
                .map_err(|error| JsError::new(&error.to_string()))?;
            let bvh = self
                .bvh
                .get_or_insert_with(|| Bvh::new(&self.geometry.mesh));
            (
                quadratic_mesh(
                    &linear,
                    &self.geometry,
                    bvh,
                    solid_fraction(wall_thickness, infill),
                ),
                linear.passes,
            )
        };
        let mut fe = fe;
        fe.solid
            .warnings
            .splice(0..0, self.warnings.iter().cloned());
        let result = VolumeMesh::from_mixed(&fe, passes);
        self.fe = Some(fe);
        self.h_e = None;
        self.epsilon_e = None;
        self.refine_backup = None;
        self.last_solve = None;
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn refine(
        &mut self,
        wall_thickness: Option<f64>,
        infill: Option<f64>,
        callback: Option<MeshProgress>,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
        follow_curvature: Option<bool>,
        line_width: Option<f64>,
    ) -> Result<VolumeMesh, JsError> {
        let params = mesh::Params {
            follow_curvature: follow_curvature.unwrap_or(false),
            ..self.mesh_params(points, zones)?
        };
        let wall_thickness = wall_thickness.unwrap_or(0.0);
        let infill = infill.unwrap_or(1.0);
        if !wall_thickness.is_finite() || wall_thickness < 0.0 {
            return Err(JsError::new("The wall thickness must not be negative."));
        }
        if !infill.is_finite() || !(0.05..=1.0).contains(&infill) {
            return Err(JsError::new("The infill fraction must be from 0.05 to 1."));
        }
        if self.refine_backup.is_some() {
            return Err(JsError::new("Solve before refining again."));
        }
        let fe = self
            .fe
            .as_ref()
            .ok_or_else(|| JsError::new("Make a mesh and solve before refining."))?;
        let (Some(h_e), Some(epsilon_e)) = (self.h_e.as_ref(), self.epsilon_e.as_ref()) else {
            return Err(JsError::new("Solve before refining."));
        };
        let mut progress = |stage: &str, pass: u32| {
            if let Some(callback) = &callback {
                callback.call(&JsValue::UNDEFINED, stage, pass);
            }
        };
        let solid = infill_solid(
            &mut self.infill,
            &self.geometry,
            wall_thickness,
            infill,
            line_width,
        )
        .map_err(|error| JsError::new(&error))?;
        let (refined, limited, passes) = if let Some(solid) = solid {
            let (refined, limited) = refine_layer_mesh(
                &self.geometry,
                solid,
                fe,
                h_e,
                epsilon_e,
                wall_thickness,
                &params,
                &mut progress,
            )
            .map_err(|error| JsError::new(&error.to_string()))?;
            (MixedMesh::from_layer(refined), limited, 1)
        } else {
            let (linear, limited) =
                refine_mesh(&self.geometry, fe, h_e, epsilon_e, &params, &mut progress)
                    .map_err(|error| JsError::new(&error.to_string()))?;
            let bvh = self
                .bvh
                .get_or_insert_with(|| Bvh::new(&self.geometry.mesh));
            (
                quadratic_mesh(
                    &linear,
                    &self.geometry,
                    bvh,
                    solid_fraction(wall_thickness, infill),
                ),
                limited,
                linear.passes,
            )
        };
        let mut result = VolumeMesh::from_mixed(&refined, passes);
        if limited {
            result
                .warnings
                .push("The mesh is at the size limit.".into());
        }
        self.refine_backup = Some((
            self.fe.replace(refined).expect("refine checked the mesh"),
            self.h_e.take().expect("refine checked the element sizes"),
            self.epsilon_e
                .take()
                .expect("refine checked the element errors"),
            self.last_solve.take(),
        ));
        Ok(result)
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
        crate::par::block_on(self.solve_with(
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

    /// `solve` with the element tangents of the nonlinear assembly on `tangent`: "cpu", "f32" or
    /// "mixed", and the linear solves on `solver`: "cpu", "mixed" (the f32 V-cycle on the GPU) or
    /// "f32" (the whole linear solve on the GPU, only with the "f32" tangent, else "mixed"). After a
    /// GPU failure the solve continues on the next variant. An async export cannot borrow the part,
    /// so the output gives the part back.
    #[cfg(feature = "gpu")]
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = solveAsync)]
    pub async fn solve_async(
        mut self,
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
        tangent: String,
        solver: String,
    ) -> SolveOutput {
        let device = tangent
            .parse()
            .and_then(|device| crate::gpu::select(&solver).map(|()| device));
        let solution = match device {
            Ok(device) => {
                self.solve_with(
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
                    device,
                )
                .await
            }
            Err(error) => Err(JsError::new(&error)),
        };
        let _ = crate::gpu::select("cpu");
        SolveOutput {
            part: Some(self),
            solution: Some(solution),
            report: crate::gpu::report_json(),
        }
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

    fn scaled_geometry(&self, scale: f64) -> Option<Geometry> {
        (scale != 1.0).then(|| {
            let mut geometry = self.geometry.clone();
            for position in &mut geometry.mesh.vertices {
                *position = position.map(|value| scale * value);
            }
            geometry
        })
    }

    /// Optimizes the shape of the part as a solid on the mesh of the last solve and replaces the
    /// geometry. The wall thickness and the line width (default: the wall thickness) are in part
    /// units and set the smallest member. The material near the faces `frozenFaces`, the edges
    /// `frozenEdges` and the vertices `frozenVertices` stays, and near the supports, the loads and
    /// the contacts too. `plane`: `[x, y, z, nx, ny, nz]`, a point and a normal of a symmetry
    /// plane in part units. `callback(iteration, volumeFraction, compliance)` returns true to
    /// stop. `detailSize`: the element size of the solid design mesh in part units, which sets the
    /// level of detail; absent gives the default size. `preview(positions)` gets the raw surface of
    /// the design at each iteration, 9 coordinates in part units per triangle. `points` and
    /// `zones`: those of the mesh of the last solve, as in `mesh`. `regrow` (default true): if the
    /// geometry is not the original part (an optimized part), the design domain is the original
    /// part and the run starts from the current shape, so that material can come back. The edges
    /// and the vertices keep their ids. Returns the volume fraction.
    #[wasm_bindgen(js_name = optimizeStart)]
    #[allow(clippy::too_many_arguments)]
    pub fn optimize_start(
        &mut self,
        volume_fraction: f64,
        wall_thickness: f64,
        line_width: Option<f64>,
        frozen_faces: Vec<u32>,
        frozen_edges: Vec<u32>,
        frozen_vertices: Vec<u32>,
        plane: Option<Vec<f64>>,
        callback: Option<OptimizeProgress>,
        detail_size: Option<f64>,
        preview: Option<OptimizePreview>,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
        regrow: Option<bool>,
    ) -> Result<f64, JsError> {
        let constraints = self.mesh_params(points, zones)?.constraints;
        let mut progress = |iteration: usize, fraction: f64, compliance: f64| {
            callback.as_ref().is_some_and(|callback| {
                callback
                    .report(&JsValue::UNDEFINED, iteration as u32, fraction, compliance)
                    .is_truthy()
            })
        };
        let mut show = |positions| {
            if let Some(preview) = &preview {
                preview.show(&JsValue::UNDEFINED, positions);
            }
        };
        self.optimize_start_with(
            volume_fraction,
            wall_thickness,
            line_width,
            [frozen_faces, frozen_edges, frozen_vertices],
            constraints,
            plane.as_deref(),
            detail_size,
            &mut progress,
            preview
                .is_some()
                .then_some(&mut show as &mut dyn FnMut(Vec<f32>)),
            regrow.unwrap_or(true),
        )
        .map_err(|error| JsError::new(&error))
    }

    /// The binary STL file of the current geometry, in part units.
    pub fn stl(&self) -> Vec<u8> {
        crate::stl::binary(&self.geometry.mesh)
    }

    #[wasm_bindgen(js_name = checkBuckling)]
    pub fn check_buckling(
        &self,
        modes: u32,
        callback: Option<SolveProgress>,
    ) -> Result<BucklingResult, JsError> {
        if !(1..=MAX_MODES).contains(&modes) {
            return Err(JsError::new(
                "The number of buckling modes must be from 1 to 10.",
            ));
        }
        let fe = self
            .fe
            .as_ref()
            .ok_or_else(|| JsError::new("Solve before checking buckling."))?;
        let state = self
            .last_solve
            .as_ref()
            .ok_or_else(|| JsError::new("Solve before checking buckling."))?;
        if state.large_rotation {
            return Err(JsError::new(
                "The linear buckling check is not available for a large-rotation result.",
            ));
        }
        let nodes = fe
            .nodes
            .iter()
            .map(|position| position.map(|value| state.scale * value))
            .collect::<Vec<_>>();
        let mut progress = |stage: &str, iteration: usize, residual: f64, p: f64| {
            if let Some(callback) = &callback {
                callback.report(&JsValue::UNDEFINED, stage, iteration as u32, residual, p);
            }
        };
        let result = crate::fem::buckling::check(
            &nodes,
            &fe.tets,
            &fe.prisms,
            &fe.pyramids,
            &fe.raw_cells,
            state.infill,
            state.material,
            state.layered,
            &state.matrix,
            &state.displacement,
            &state.projectors,
            modes as usize,
            &mut progress,
        )
        .map_err(|error| JsError::new(&error))?;
        Ok(BucklingResult {
            factors: result.factors,
            modes: crate::fem::buckling::surface_modes(&result.modes, &state.surface_nodes),
        })
    }

    /// The natural frequencies of the last solved mesh and supports. Loads have no effect.
    #[wasm_bindgen(js_name = checkModal)]
    pub fn check_modal(
        &self,
        modes: u32,
        callback: Option<SolveProgress>,
    ) -> Result<ModalResult, JsError> {
        if !(1..=MAX_MODES).contains(&modes) {
            return Err(JsError::new(
                "The number of vibration modes must be from 1 to 10.",
            ));
        }
        let (Some(fe), Some(state)) = (self.fe.as_ref(), self.last_solve.as_ref()) else {
            return Err(JsError::new("Solve before checking vibration."));
        };
        let nodes = fe
            .nodes
            .iter()
            .map(|position| position.map(|value| state.scale * value))
            .collect::<Vec<_>>();
        let scaled_geometry = self.scaled_geometry(state.scale);
        let mut progress = |stage: &str, iteration: usize, residual: f64, p: f64| {
            if let Some(callback) = &callback {
                callback.report(&JsValue::UNDEFINED, stage, iteration as u32, residual, p);
            }
        };
        let result = crate::fem::modal::check(
            &nodes,
            &fe.tets,
            &fe.prisms,
            &fe.pyramids,
            &fe.raw_cells,
            Faces::new(&fe.faces, &fe.quads),
            &fe.face_ids,
            &fe.locks,
            Some(scaled_geometry.as_ref().unwrap_or(&self.geometry)),
            &state.supports,
            state.infill,
            state.material,
            state.layered,
            modes as usize,
            &mut progress,
        )
        .map_err(|error| JsError::new(&error))?;
        Ok(ModalResult {
            frequencies: result.frequencies,
            modes: crate::fem::buckling::surface_modes(&result.modes, &state.surface_nodes),
        })
    }

    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.render.positions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn normals(&self) -> Vec<f32> {
        self.render.normals.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn indices(&self) -> Vec<u32> {
        self.render.indices.clone()
    }

    #[wasm_bindgen(getter, js_name = faceIds)]
    pub fn face_ids(&self) -> Vec<u32> {
        self.render.face_ids.clone()
    }

    #[wasm_bindgen(getter, js_name = edgePositions)]
    pub fn edge_positions(&self) -> Vec<f32> {
        self.render.edge_positions.clone()
    }

    /// Feature edges of the infill solid for the wall thickness and the line width, in part units:
    /// 6 values (2 end points) per segment. Empty if there is no infill.
    #[wasm_bindgen(js_name = infillEdges)]
    pub fn infill_edges(&mut self, thickness: f64, line_width: f64) -> Result<Vec<f32>, JsError> {
        if !(thickness > 0.0 && thickness.is_finite() && line_width > 0.0 && line_width.is_finite())
        {
            return Err(JsError::new(
                "The wall thickness and the line width must be more than 0.",
            ));
        }
        Ok(
            cached_infill(&mut self.infill, &self.geometry, thickness, line_width)
                .map_err(|error| JsError::new(&error))?
                .edge_positions(),
        )
    }

    #[wasm_bindgen(getter, js_name = edgeIds)]
    pub fn edge_ids(&self) -> Vec<u32> {
        self.render.edge_ids.clone()
    }

    #[wasm_bindgen(getter, js_name = triangleFace)]
    pub fn triangle_face(&self) -> Vec<u32> {
        self.geometry.triangle_face.clone()
    }

    /// 3 coordinates per vertex, NaN for a removed vertex.
    #[wasm_bindgen(getter, js_name = vertexPositions)]
    pub fn vertex_positions(&self) -> Vec<f32> {
        self.geometry
            .vertices
            .iter()
            .flat_map(|vertex| {
                self.geometry
                    .mesh
                    .vertices
                    .get(vertex.point as usize)
                    .map_or([f32::NAN; 3], |point| point.map(|x| x as f32))
            })
            .collect()
    }

    #[wasm_bindgen(getter, js_name = faceCount)]
    pub fn face_count(&self) -> u32 {
        self.geometry.faces.len() as u32
    }

    #[wasm_bindgen(getter, js_name = edgeCount)]
    pub fn edge_count(&self) -> u32 {
        self.geometry.edges.len() as u32
    }

    /// Edge id, its two face ids and its two end vertex ids (`u32::MAX` if none) per tangent edge.
    #[wasm_bindgen(getter, js_name = tangentEdges)]
    pub fn tangent_edges(&self) -> Vec<u32> {
        let vertex = |point: &u32| {
            self.geometry
                .vertices
                .iter()
                .position(|vertex| vertex.point == *point)
                .map_or(u32::MAX, |id| id as u32)
        };
        let geometry = &self.geometry;
        geometry
            .edges
            .iter()
            .zip(geometry.tangent_edges())
            .enumerate()
            .filter(|(_, (_, tangent))| *tangent)
            .flat_map(|(id, (edge, _))| {
                let ends =
                    [edge.points.first(), edge.points.last()].map(|p| p.map_or(u32::MAX, vertex));
                [id as u32, edge.faces[0], edge.faces[1], ends[0], ends[1]]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Vertex, cross, dot, sub};
    use crate::mesh::TetMesh;
    use crate::stl::Mesh;

    fn fixture(nodes: Vec<[f64; 3]>, tets: Vec<[u32; 4]>) -> TetMesh {
        let node_count = nodes.len();
        TetMesh {
            nodes,
            locks: vec![Lock::Free; node_count],
            boundary_face_ids: vec![0; mesh::boundary_triangles(&tets).len()],
            tets,
            warnings: vec!["test warning".into()],
            passes: 3,
            conflict_counts: Default::default(),
        }
    }

    fn convert(source: &TetMesh) -> VolumeMesh {
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![],
                triangles: vec![],
            },
            triangle_face: vec![],
            faces: vec![],
            edges: vec![],
            vertices: vec![],
            smoothed_edges: Default::default(),
        };
        let converted = tet10(source, &geometry, &Bvh::new(&geometry.mesh));
        VolumeMesh::from_tet10(&converted, source.passes)
    }

    fn assert_outward(source: &TetMesh, converted: &VolumeMesh) {
        for face in converted.boundary_triangles.as_chunks::<6>().0 {
            let ids: [u32; 3] = face[..3].try_into().unwrap();
            let opposite = source
                .tets
                .iter()
                .find_map(|tet| {
                    if ids.iter().all(|id| tet.contains(id)) {
                        tet.iter().find(|id| !ids.contains(id)).copied()
                    } else {
                        None
                    }
                })
                .expect("boundary face belongs to a tet");
            let [a, b, c] = ids.map(|id| source.nodes[id as usize]);
            let opposite = source.nodes[opposite as usize];
            let normal = cross(sub(b, a), sub(c, a));
            assert!(dot(normal, sub(opposite, a)) < 0.0);
        }
    }

    #[test]
    fn part_vertex_positions_follow_geometry_vertex_ids() {
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
                triangles: vec![],
            },
            triangle_face: vec![],
            faces: vec![],
            edges: vec![],
            vertices: vec![Vertex { point: 1 }, Vertex { point: 0 }],
            smoothed_edges: Default::default(),
        };
        let part = Part {
            original: geometry.clone(),
            render: geometry.render(),
            geometry,
            bvh: None,
            fe: None,
            h_e: None,
            epsilon_e: None,
            refine_backup: None,
            last_solve: None,
            warnings: Vec::new(),
            repairs: Vec::new(),
            mesh_size: 0.0,
            solve_tolerances: [None; 2],
            infill: None,
            coarse_faces: Vec::new(),
        };

        assert_eq!(part.vertex_positions(), vec![4.0, 5.0, 6.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn single_positive_tet_conversion() {
        let source = fixture(
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            vec![[0, 1, 2, 3]],
        );
        let mesh = convert(&source);

        assert_eq!(
            mesh.positions,
            vec![
                0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.0, 0.5,
                0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.5, 0.0, 0.5, 0.5,
            ]
        );
        assert_eq!(mesh.tets, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(
            mesh.boundary_triangles,
            vec![
                0, 2, 1, 6, 5, 4, 0, 1, 3, 4, 8, 7, 0, 3, 2, 7, 9, 6, 1, 2, 3, 5, 9, 8,
            ]
        );
        assert_eq!(
            mesh.boundary_edges,
            vec![
                0, 4, 0, 6, 0, 7, 1, 4, 1, 5, 1, 8, 2, 5, 2, 6, 2, 9, 3, 7, 3, 8, 3, 9,
            ]
        );
        assert!(
            mesh.node_tags[..8]
                .as_chunks::<2>()
                .0
                .iter()
                .all(|tag| tag == &[0, u32::MAX])
        );
        assert!(
            mesh.node_tags[8..]
                .as_chunks::<2>()
                .0
                .iter()
                .all(|tag| tag == &[3, 0])
        );
        assert_eq!(mesh.node_tags.len(), 2 * mesh.node_count() as usize);
        assert_eq!(mesh.boundary_face_ids, vec![0; 16]);
        assert_eq!(mesh.surface_indices.len(), 4 * 3 * 4);
        let volume_positions = mesh.positions.as_chunks::<3>().0;
        for (&node, position) in mesh
            .surface_nodes
            .iter()
            .zip(mesh.surface_positions.as_chunks::<3>().0)
        {
            assert_eq!(position, &volume_positions[node as usize]);
        }
        assert_eq!(mesh.warnings, ["test warning"]);
        assert_eq!(mesh.passes, 3);
        assert_eq!(mesh.node_count(), 10);
        assert_eq!(mesh.tet_count(), 1);
        assert_outward(&source, &mesh);
    }

    #[test]
    fn scaled_part_solve_returns_surface_fields() {
        let mut large_strain_alone = None;
        let mut large_strain_and_rotation = None;
        for (large_rotation, large_strain) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut source = fixture(
                vec![
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [0.0, 0.0, 1.0],
                ],
                vec![[0, 1, 2, 3]],
            );
            source.boundary_face_ids = vec![0, 1, 2, 3];
            let geometry = Geometry {
                mesh: Mesh {
                    vertices: vec![],
                    triangles: vec![],
                },
                triangle_face: vec![],
                faces: vec![],
                edges: vec![],
                vertices: vec![],
                smoothed_edges: Default::default(),
            };
            let fe = tet10(&source, &geometry, &Bvh::new(&geometry.mesh));
            let tet_count = fe.tets.len();
            let surface_count = VolumeMesh::from_tet10(&fe, 0).surface_positions.len() / 3;
            let render = geometry.render();
            let mut part = Part {
                original: geometry.clone(),
                geometry,
                render,
                bvh: None,
                fe: Some(MixedMesh::from_solid(fe, false)),
                h_e: None,
                epsilon_e: None,
                refine_backup: None,
                last_solve: None,
                warnings: Vec::new(),
                repairs: Vec::new(),
                mesh_size: 0.0,
                solve_tolerances: [None; 2],
                infill: None,
                coarse_faces: Vec::new(),
            };
            let solution = part
                .solve(
                    vec![2000.0, 0.3, 0.0],
                    vec![0.0; 3],
                    10.0,
                    vec![0],
                    vec![],
                    vec![],
                    vec![],
                    vec![],
                    vec![3],
                    vec![0],
                    vec![1.0, 0.0, 0.0, 1.0],
                    None,
                    Some(0.2),
                    Some(0.5),
                    Some(large_rotation),
                    Some(large_strain),
                    Some(false),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
            assert_eq!(solution.warnings, part.fe.as_ref().unwrap().warnings);
            assert_eq!(solution.warnings[0], "test warning");
            assert_eq!(solution.deformation().len(), surface_count);
            assert_eq!(solution.core_stress_components().len(), 60);
            assert_eq!(solution.stress().len(), surface_count);
            assert_eq!(solution.displacement().len(), 3 * surface_count);
            assert_eq!(solution.volume_displacement().len(), 3 * 10);
            assert_eq!(solution.plastic_strain().len(), surface_count);
            assert_eq!(solution.volume_plastic_strain().len(), 10);
            assert!(solution.plastic_strain().iter().all(|&value| value == 0.0));
            assert!(
                solution
                    .volume_plastic_strain()
                    .iter()
                    .all(|&value| value == 0.0)
            );
            assert_eq!(solution.max_plastic_strain(), 0.0);
            assert!(solution.displacement().iter().all(|v| v.is_finite()));
            assert!(solution.stress().iter().all(|v| v.is_finite()));
            assert!(part.h_e.is_some() && part.epsilon_e.is_some());
            let h_e = part.h_e.as_ref().unwrap();
            let epsilon_e = part.epsilon_e.as_ref().unwrap();
            assert_eq!(h_e.len(), tet_count);
            assert_eq!(epsilon_e.len(), tet_count);
            assert!(h_e.iter().all(|value| value.is_finite()));
            assert!(epsilon_e.iter().all(|value| value.is_finite()));
            assert!(solution.max_deformation() > 0.0);
            assert!(
                solution
                    .max_deformation_at()
                    .iter()
                    .all(|&value| { value.abs() < 1e-10 || (value.abs() - 10.0).abs() < 1e-10 })
            );
            assert_eq!(
                part.last_solve.as_ref().unwrap().large_rotation,
                large_rotation || large_strain
            );
            if large_strain && !large_rotation {
                large_strain_alone = Some(solution.volume_displacement());
            }
            if large_strain && large_rotation {
                large_strain_and_rotation = Some(solution.volume_displacement());
            }
        }
        let alone = large_strain_alone.unwrap();
        let combined = large_strain_and_rotation.unwrap();
        let difference = alone
            .iter()
            .zip(&combined)
            .fold(0.0_f32, |maximum, (a, b)| maximum.max((a - b).abs()));
        eprintln!("LS 5: largeStrain flag combination maximum difference {difference}");
        assert_eq!(alone, combined);
    }

    #[test]
    fn implicit_mesh_solve_returns_mesh_warnings_and_none_for_a_flat_cube() {
        let mut part = load_stl(include_bytes!("../tests/data/cube_ascii.stl")).unwrap();
        assert!(part.fe.is_none());

        let solution = part
            .solve(
                vec![2000.0, 0.3, 0.0],
                vec![0.0; 3],
                1.0,
                vec![0],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![1],
                vec![0],
                vec![1.0, 0.0, 0.0, 1.0],
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();

        assert!(solution.warnings.is_empty(), "{:?}", solution.warnings);
        assert_eq!(solution.warnings, part.fe.as_ref().unwrap().warnings);
    }

    #[test]
    fn stored_geometry_and_mesh_solve_like_the_original() {
        let cube = include_bytes!("../tests/data/cube_ascii.stl");
        let plate = include_bytes!("../../../assets/thin_plate.stl");
        for (stl, wall, infill) in [(&cube[..], Some(1.0), Some(0.2)), (&plate[..], None, None)] {
            stored_mesh_solves_like_the_original(stl, wall, infill);
        }
    }

    fn stored_mesh_solves_like_the_original(stl: &[u8], wall: Option<f64>, infill: Option<f64>) {
        let solve = |part: &mut Part| {
            part.solve(
                vec![2000.0, 0.3, 0.0],
                vec![0.0; 3],
                1.0,
                vec![0],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![1],
                vec![0],
                vec![1.0, 0.0, 0.0, 1.0],
                None,
                Some(1.0),
                Some(0.2),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap()
            .volume_displacement
        };
        let mut original = load_stl(stl).unwrap();
        let meshed = original
            .mesh(wall, infill, None, None, None, None, None)
            .unwrap();
        assert_eq!(meshed.boundary_quads.is_empty(), wall.is_some());
        let expected = solve(&mut original);

        let geometry = &original.geometry;
        let mut offsets = vec![];
        let mut points = vec![];
        for edge in &geometry.edges {
            offsets.push(points.len() as u32);
            points.extend(&edge.points);
        }
        let mut restored = load_stl(stl).unwrap();
        restored
            .set_geometry(
                geometry.mesh.vertices.iter().flatten().copied().collect(),
                geometry.mesh.triangles.iter().flatten().copied().collect(),
                geometry.triangle_face.clone(),
                points,
                offsets,
                geometry
                    .vertices
                    .iter()
                    .map(|vertex| vertex.point)
                    .collect(),
            )
            .unwrap();
        for (edge, stored) in geometry.edges.iter().zip(&restored.geometry.edges) {
            assert_eq!(edge.faces.first(), stored.faces.first());
            assert_eq!(edge.faces.last(), stored.faces.last());
        }
        let mesh = restored
            .set_mesh(
                original
                    .fe
                    .as_ref()
                    .unwrap()
                    .nodes
                    .iter()
                    .flatten()
                    .copied()
                    .collect(),
                meshed.tets(),
                meshed.prisms(),
                meshed.pyramids(),
                meshed.raw_cells(),
                meshed.node_tags(),
                meshed.boundary_triangles(),
                meshed.boundary_quads(),
                original.fe.as_ref().unwrap().face_ids.clone(),
                meshed.wall_volume(),
                meshed.core_volume(),
                meshed.warnings(),
                meshed.passes(),
            )
            .unwrap();
        assert_eq!(mesh.node_tags, meshed.node_tags);
        assert_eq!(mesh.surface_nodes, meshed.surface_nodes);
        assert_eq!(mesh.boundary_face_ids, meshed.boundary_face_ids);
        assert_eq!(solve(&mut restored), expected);
    }

    #[test]
    fn study_geometry_refuses_faces_and_edges_that_do_not_match_the_mesh() {
        let stl = include_bytes!("../tests/data/cube_ascii.stl");
        let tetrahedron = |faces: [u32; 4], first: u32, edge: Vec<u32>| {
            let mut part = load_stl(stl).unwrap();
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                part.set_geometry(
                    vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                    vec![first, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
                    faces.to_vec(),
                    edge,
                    vec![0],
                    vec![0],
                )
                .is_ok()
            }))
            .map_err(|panic| *panic.downcast::<&str>().unwrap())
        };
        let refused = Err("cannot call wasm-bindgen imported functions on non-wasm targets");
        assert_eq!(tetrahedron([0, 1, 2, 3], 0, vec![0, 1]), Ok(true));
        // An empty face is valid: the shape optimization keeps the ids of the removed faces.
        assert_eq!(tetrahedron([0, 1, 2, 4], 0, vec![0, 1]), Ok(true));
        assert_eq!(tetrahedron([0, 1, 2, 3], 1, vec![0, 1]), refused);
        assert_eq!(tetrahedron([0, 1, 2, 3], 0, vec![0, 1, 1]), refused);
    }

    #[test]
    fn load_history_keeps_each_step_with_its_forces_and_reactions() {
        let mut part = load_stl(include_bytes!("../tests/data/cube_ascii.stl")).unwrap();
        let geometry = &part.geometry;
        let top = geometry
            .mesh
            .triangles
            .iter()
            .zip(&geometry.triangle_face)
            .find(|(triangle, _)| {
                triangle
                    .iter()
                    .all(|&vertex| geometry.mesh.vertices[vertex as usize][2] > 0.5)
            })
            .map(|(_, &face)| face)
            .unwrap();
        let mut solve = |force: f64, large_rotation: bool, plasticity: bool, unload: bool| {
            part.solve(
                vec![2000.0, 0.3, 0.0, 30.0, 200.0],
                vec![0.0; 3],
                1.0,
                vec![0],
                vec![],
                vec![],
                vec![],
                vec![],
                if force > 0.0 { vec![top] } else { vec![] },
                if force > 0.0 { vec![0] } else { vec![] },
                if force > 0.0 {
                    vec![1.0, 0.0, 0.0, force]
                } else {
                    vec![]
                },
                None,
                None,
                None,
                Some(large_rotation),
                None,
                Some(plasticity),
                None,
                None,
                None,
                None,
                None,
                None,
                (force == 0.0)
                    .then(|| vec![1.0, top as f64, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.2, 0.0]),
                None,
                Some(unload),
                None,
            )
            .unwrap()
        };

        let at_surface = |solution: &Solution, values: &[f32]| -> Vec<f32> {
            solution
                .surface_nodes()
                .iter()
                .map(|&node| values[node as usize])
                .collect()
        };
        let linear = solve(40.0, false, false, true);
        let nodes = linear.node_regions().len();
        assert_eq!(linear.history_scalars()[0], 1.0);
        assert_eq!(linear.history_scalars()[1], linear.max_deformation());
        assert_eq!(linear.history_displacement(), linear.volume_displacement());
        assert_eq!(
            at_surface(&linear, &linear.history_stress()),
            linear.stress()
        );
        assert_eq!(
            linear.history_stress_components(),
            linear.stress_components()
        );
        let [mean, force] = [0, 3].map(|start| linear.history_loads()[start..start + 3].to_vec());
        assert!(mean[2] > 0.0, "{mean:?}");
        assert!(
            (force[2] - 40.0).abs() < 1e-9 && force[0].abs() < 1e-9,
            "{force:?}"
        );
        assert!(linear.history_reactions().is_empty());

        // The unload releases the displacement items, thus their reaction at zero load is zero.
        for (force, large_rotation) in [(0.0, false), (0.0, true), (200.0, true)] {
            let plastic = solve(force, large_rotation, true, true);
            let scalars = plastic.history_scalars();
            let fractions = scalars.iter().step_by(4).copied().collect::<Vec<_>>();
            let steps = fractions.len();
            let peak = fractions.iter().position(|&value| value == 1.0).unwrap();
            assert!(peak > 0 && steps > peak + 1, "{fractions:?}");
            assert!(fractions[..=peak].windows(2).all(|pair| pair[0] < pair[1]));
            assert!(fractions[peak..].windows(2).all(|pair| pair[0] > pair[1]));
            assert_eq!(fractions.last(), Some(&0.0));
            assert!(scalars[4 * peak + 3] > 0.0);
            let reactions = plastic.history_reactions();
            assert_eq!(reactions.len(), plastic.reactions().len() * steps);
            if force == 0.0 {
                assert_eq!(reactions[3 * peak..3 * peak + 3], plastic.reactions());
                assert!(reactions[2].abs() < reactions[3 * peak + 2].abs());
                assert_eq!(reactions[3 * (steps - 1)..], [0.0; 3]);
                let hardened = 30.0 + 200.0 * scalars[4 * (steps - 1) + 3];
                assert!(
                    scalars[4 * (steps - 1) + 2] < 1.05 * hardened,
                    "{scalars:?}"
                );
                let permanent = plastic.permanent_displacement().unwrap();
                let lift = permanent
                    .iter()
                    .skip(2)
                    .step_by(3)
                    .fold(0.0, |a: f32, &b| a.max(b));
                assert!(lift > 0.0 && lift < 0.2, "{lift}");
            } else {
                let loads = plastic.history_loads();
                assert_eq!(loads.len(), 6 * steps);
                assert!((loads[6 * peak + 5] - force).abs() < 0.05 * force);
                assert!(loads[6 * (steps - 1) + 5].abs() < 1e-9);
            }
            let displacement = plastic.history_displacement();
            assert_eq!(displacement.len(), 3 * nodes * steps);
            assert_eq!(
                displacement[3 * nodes * peak..][..3 * nodes],
                plastic.volume_displacement()
            );
            assert_eq!(
                plastic.history_stress_components()[6 * nodes * peak..][..6 * nodes],
                plastic.stress_components()
            );
            assert_eq!(
                at_surface(&plastic, &plastic.history_stress()[nodes * peak..]),
                plastic.stress()
            );
            assert_eq!(
                plastic.history_plastic_strain()[nodes * peak..][..nodes],
                plastic.volume_plastic_strain()
            );
            let permanent = plastic.volume_permanent_displacement().unwrap();
            let last = &displacement[displacement.len() - permanent.len()..];
            for (step, permanent) in last.iter().zip(&permanent) {
                assert!((step - permanent).abs() < 1e-6, "{step} {permanent}");
            }
        }

        for large_rotation in [false, true] {
            let loaded = solve(0.0, large_rotation, true, false);
            let fractions = loaded
                .history_scalars()
                .iter()
                .step_by(4)
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(fractions.last(), Some(&1.0), "{fractions:?}");
            assert!(fractions.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(loaded.max_plastic_strain() > 0.0);
            assert!(loaded.permanent_displacement().is_none());
            assert!(loaded.volume_permanent_displacement().is_none());
            assert_eq!(loaded.note(), None);
        }
    }

    #[test]
    fn support_reactions_balance_the_loads_and_split_the_shared_nodes() {
        let mut part = load_stl(include_bytes!("../tests/data/cube_ascii.stl")).unwrap();
        part.solve_tolerances = [Some(1e-10), Some(1e-10)];
        let geometry = &part.geometry;
        let face_at = |axis: usize, value: f64| {
            geometry
                .mesh
                .triangles
                .iter()
                .zip(&geometry.triangle_face)
                .find(|(triangle, _)| {
                    triangle.iter().all(|&vertex| {
                        (geometry.mesh.vertices[vertex as usize][axis] - value).abs() < 1e-9
                    })
                })
                .map(|(_, &face)| face)
                .unwrap()
        };
        let [bottom, side, top] =
            [(2, -1.0), (0, -1.0), (2, 1.0)].map(|(axis, value)| face_at(axis, value));
        let force = [5.0, 0.0, -10.0];
        let mut solve = |fixed: Vec<u32>,
                         rests: Vec<u32>,
                         lift: Vec<u32>,
                         items: Vec<u32>,
                         large_rotation: bool,
                         displacements: Option<Vec<f64>>| {
            part.solve(
                vec![2000.0, 0.3, 0.0],
                vec![0.0; 3],
                1.0,
                fixed,
                vec![],
                vec![],
                rests,
                lift,
                vec![top],
                vec![0],
                vec![1.0, force[0], force[1], force[2]],
                None,
                None,
                None,
                Some(large_rotation),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                displacements,
                None,
                None,
                (!items.is_empty()).then_some(items),
            )
            .unwrap()
        };
        let sum = |values: &[f64]| -> [f64; 3] {
            std::array::from_fn(|axis| values.iter().skip(axis).step_by(3).sum())
        };
        let size = |vector: [f64; 3]| vector.iter().map(|value| value * value).sum::<f64>().sqrt();

        for (fixed, lift, items, large_rotation) in [
            (vec![bottom], vec![], vec![0], false),
            (vec![bottom], vec![], vec![0], true),
            (vec![side], vec![bottom], vec![0, 1], false),
        ] {
            let solution = solve(fixed, vec![], lift, items, large_rotation, None);
            let reactions = solution.support_reactions();
            let total = sum(&reactions);
            let balance = std::array::from_fn(|axis| total[axis] + force[axis]);
            assert!(size(balance) < 1e-6 * size(force), "{reactions:?}");
            assert_eq!(
                solution.history_support_reactions().len(),
                reactions.len() * solution.history_scalars().len() / 4
            );
        }

        let split =
            solve(vec![bottom, side], vec![], vec![], vec![0, 1], false, None).support_reactions();
        let whole =
            solve(vec![bottom, side], vec![], vec![], vec![0, 0], false, None).support_reactions();
        assert_eq!(split.len(), 6);
        assert!(size(sum(&split[..3])) > 0.0 && size(sum(&split[3..])) > 0.0);
        let difference: [f64; 3] = std::array::from_fn(|axis| sum(&split)[axis] - whole[axis]);
        assert!(size(difference) < 1e-9 * size(force), "{split:?} {whole:?}");

        let rested = solve(vec![side], vec![bottom], vec![], vec![0, 1], false, None);
        let rested = rested.support_reactions();
        let total = sum(&rested);
        let balance: [f64; 3] = std::array::from_fn(|axis| total[axis] + force[axis]);
        assert!(size(balance) < 1e-6 * size(force), "{rested:?}");
        assert!(
            rested[3].abs() + rested[4].abs() < 1e-9 * size(force),
            "{rested:?}"
        );
        assert!(rested[5] > 0.0, "{rested:?}");

        let lifted = Some(vec![
            1.0, top as f64, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.0,
        ]);
        let alone = solve(vec![bottom], vec![], vec![], vec![], false, lifted.clone());
        let with_items = solve(vec![bottom], vec![], vec![], vec![0], false, lifted);
        assert_eq!(alone.reactions(), with_items.reactions());
        assert!(alone.support_reactions().is_empty());
        let total = sum(&with_items.support_reactions());
        let balance: [f64; 3] =
            std::array::from_fn(|axis| total[axis] + with_items.reactions()[axis] + force[axis]);
        assert!(size(balance) < 1e-6 * size(total), "{balance:?}");
    }

    #[test]
    fn plasticity_requires_five_material_values() {
        let error = solve_material(&[2000.0, 0.3, 0.0], true).unwrap_err();
        let nonplastic = solve_material(&[2000.0, 0.3, 0.0], false).unwrap();
        assert_eq!(&nonplastic[..3], &[2000.0, 0.3, 0.0]);
        assert_eq!(nonplastic[5..], [INFILL_STRENGTH_N, INFILL_MODULUS_N]);
        assert!(solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 0.0], true).is_err());
        assert_eq!(
            solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 1.0], true).unwrap()[5],
            1.0
        );
        assert!(solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 1.0, 9.0], true).is_err());
        assert_eq!(
            solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 1.0, 2.0], true).unwrap()[5..],
            [1.0, 2.0]
        );
        assert!(error.contains("Plasticity requires 5 material values"));
    }

    #[test]
    fn two_positive_tets_sharing_face_conversion() {
        let source = fixture(
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, -1.0],
            ],
            vec![[0, 1, 2, 3], [0, 2, 1, 4]],
        );
        let mesh = convert(&source);

        assert_eq!(
            mesh.tets,
            vec![
                0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 0, 2, 1, 4, 7, 6, 5, 11, 12, 13
            ]
        );
        assert_eq!(
            mesh.boundary_triangles,
            vec![
                0, 1, 3, 5, 9, 8, 0, 4, 1, 11, 13, 5, 0, 3, 2, 8, 10, 7, 0, 2, 4, 7, 12, 11, 1, 2,
                3, 6, 10, 9, 2, 1, 4, 6, 13, 12,
            ]
        );
        assert_eq!(
            mesh.boundary_edges,
            vec![
                0, 5, 0, 7, 0, 8, 0, 11, 1, 5, 1, 6, 1, 9, 1, 13, 2, 6, 2, 7, 2, 10, 2, 12, 3, 8,
                3, 9, 3, 10, 4, 11, 4, 12, 4, 13,
            ]
        );
        assert!(mesh.boundary_edges.as_chunks::<2>().0.iter().all(|edge| {
            let [a, b] = *edge;
            (a < 5) != (b < 5)
        }));
        assert_eq!(mesh.boundary_face_ids, vec![0; 24]);
        assert_eq!(mesh.surface_indices.len(), 6 * 4 * 3);
        assert_eq!(mesh.surface_nodes.len() * 3, mesh.surface_positions.len());
        assert_eq!(mesh.node_count(), 14);
        assert_eq!(mesh.tet_count(), 2);
        assert_outward(&source, &mesh);
    }
}

#[cfg(test)]
#[path = "api_optimize_tests.rs"]
mod optimize_tests;
