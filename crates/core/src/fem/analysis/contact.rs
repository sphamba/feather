use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::fem::Faces;
use crate::fem::assembly::BsrMatrix;
use crate::fem::element::shape::{face_natural, face_shape};
use crate::fem::model::loads::mass_samples;
use crate::fem::model::supports::{
    SupportData, Supports, contact_data, contact_slots, contact_values, nodal_contact_values,
    project_constraints, resolve, rigid_body_held, selected_constraints, support_data,
};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, unit};
use crate::io::stl::{Mesh, barycentric};
use crate::mesh::{Lock, Point};
use crate::solver::log_progress;
use crate::solver::pcg::{self, Couplings};
use crate::solver::pmg::Multigrid;

pub(crate) const MAX_ACTIVE_SET_STEPS: usize = 50;

pub struct ContactSolution {
    pub displacement: Vec<f64>,
    pub active: Vec<bool>,
    pub gaps: Vec<f64>,
    pub forces: Vec<f64>,
    pub matrix: BsrMatrix,
    pub projectors: Vec<[[f64; 3]; 3]>,
    pub pairs: Vec<ContactPair>,
    /// The reaction force on the nodes of each displacement, see [`Supports::reactions`].
    pub reactions: Vec<Point>,
    /// The reaction force of each support item, see [`Supports::reactions`].
    pub support_reactions: Vec<Point>,
}

fn active_face_ids(supports: &Supports, face_ids: &[u32], active: &[bool]) -> Vec<u32> {
    face_ids
        .iter()
        .zip(active)
        .map(|(&id, &active)| {
            if active || !supports.lift_faces.contains(&id) {
                id
            } else {
                u32::MAX
            }
        })
        .collect()
}

/// A node of one side of a "Contact" and the nearest point of a face of the other side. The gap is
/// `g = n · (x - Σ Nᵢ xᵢ)` on the positions `x = X + u`, with the normal `n` into the face and
/// the TRI6 or QUAD8 shape values `Nᵢ` at the nearest point. `g > 0` is a penetration.
#[derive(Clone, Debug)]
pub struct ContactPair {
    pub node: u32,
    /// `2 c` for a node of side A of contact `c` on side B, `2 c + 1` for a node of side B on side A.
    pub side: usize,
    /// Index of the face in the support faces.
    pub target: usize,
    pub face: Vec<u32>,
    pub shape: Vec<f64>,
    pub normal: Point,
    pub gap: f64,
    /// Push of the face on the node along `-n`, equal and opposite on the face nodes.
    pub force: f64,
    pub active: bool,
}

impl ContactPair {
    fn row(&self) -> Vec<(u32, Point)> {
        std::iter::once((self.node, self.normal))
            .chain(
                self.face
                    .iter()
                    .zip(&self.shape)
                    .map(|(&node, &shape)| (node, self.normal.map(|value| -shape * value))),
            )
            .collect()
    }

    fn gap_at(&self, nodes: &[Point], displacement: &[f64]) -> f64 {
        self.row()
            .iter()
            .map(|&(node, c)| {
                (0..3)
                    .map(|axis| {
                        c[axis]
                            * (nodes[node as usize][axis]
                                + displacement.get(3 * node as usize + axis).unwrap_or(&0.0))
                    })
                    .sum::<f64>()
            })
            .sum()
    }
}

/// The pairs of all "Contact" supports, on the deformed positions if `supports.deformed` is set.
/// A node is not paired with a face that uses it.
pub(crate) fn contact_pairs(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> Vec<ContactPair> {
    let positions = if supports.deformed.is_empty() {
        nodes
    } else {
        &supports.deformed
    };
    let mut pairs = Vec::new();
    for (index, contact) in supports.contacts.iter().enumerate() {
        let side_a = Supports {
            fixed_faces: contact.faces.clone(),
            fixed_edges: contact.edges.clone(),
            fixed_vertices: contact.vertices.clone(),
            ..Supports::default()
        };
        let (a_nodes, _, _) = support_data(nodes, faces, face_ids, locks, geometry, &side_a);
        let mut sides = vec![(a_nodes, &contact.b_faces)];
        if !contact.faces.is_empty() {
            let mut b_nodes = vec![false; nodes.len()];
            for (face, id) in faces.iter().zip(face_ids) {
                if contact.b_faces.contains(id) {
                    for &node in face {
                        b_nodes[node as usize] = true;
                    }
                }
            }
            sides.push((b_nodes, &contact.faces));
        }
        for (side, (slaves, targets)) in sides.into_iter().enumerate() {
            // The flat corner triangles (0, k, k + 1) of the target faces.
            let fans: Vec<(usize, [usize; 3])> = faces
                .iter()
                .zip(face_ids)
                .enumerate()
                .filter(|(_, (_, id))| targets.contains(id))
                .flat_map(|(target, (face, _))| {
                    (1..face.len() / 2 - 1).map(move |k| (target, [0, k, k + 1]))
                })
                .collect();
            let triangles: Vec<[u32; 3]> = fans
                .iter()
                .map(|&(target, corners)| corners.map(|corner| faces[target][corner]))
                .collect();
            if triangles.is_empty() {
                continue;
            }
            let surface = Mesh {
                vertices: positions.to_vec(),
                triangles,
            };
            let bvh = Bvh::new(&surface);
            for node in (0..nodes.len()).filter(|&node| slaves[node]) {
                let (_, nearest, triangle) = bvh.closest(&surface, positions[node]);
                let (target, corners) = fans[triangle as usize];
                let face = &faces[target];
                let corners = corners.map(|corner| face_natural(face.len(), corner));
                if face.contains(&(node as u32)) {
                    continue;
                }
                let weights = barycentric(
                    &surface.vertices,
                    surface.triangles[triangle as usize],
                    nearest,
                );
                let natural =
                    std::array::from_fn(|axis| (0..3).map(|k| weights[k] * corners[k][axis]).sum());
                let (shape, derivatives) = face_shape(face.len(), natural);
                let mut tangents = [[0.0; 3]; 2];
                for (&vertex, derivative) in face.iter().zip(derivatives) {
                    for coordinate in 0..2 {
                        for component in 0..3 {
                            tangents[coordinate][component] +=
                                positions[vertex as usize][component] * derivative[coordinate];
                        }
                    }
                }
                let normal = cross(tangents[0], tangents[1]);
                if dot(normal, normal) == 0.0 {
                    continue;
                }
                let pair = ContactPair {
                    node: node as u32,
                    side: 2 * index + side,
                    target,
                    face: face.to_vec(),
                    shape: shape[..face.len()].to_vec(),
                    normal: unit(normal).map(|value| -value),
                    gap: 0.0,
                    force: 0.0,
                    active: false,
                };
                if side == 0 || !pairs.iter().any(|other| same_row(other, &pair)) {
                    pairs.push(pair);
                }
            }
        }
    }
    pairs
}

/// True if the 2 pairs hold the same tie: a node of side B on a node of side A of a matching mesh.
fn same_row(a: &ContactPair, b: &ContactPair) -> bool {
    if a.side + 1 != b.side || !a.face.contains(&b.node) || !b.face.contains(&a.node) {
        return false;
    }
    let mut difference = BTreeMap::<u32, Point>::new();
    for (sign, pair) in [(1.0, a), (-1.0, b)] {
        for (node, c) in pair.row() {
            let sum = difference.entry(node).or_default();
            *sum = std::array::from_fn(|axis| sum[axis] + sign * c[axis]);
        }
    }
    difference
        .values()
        .all(|value| dot(*value, *value) <= 1e-12)
}

fn diagonal(nodes: &[Point]) -> f64 {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for node in nodes {
        for axis in 0..3 {
            low[axis] = low[axis].min(node[axis]);
            high[axis] = high[axis].max(node[axis]);
        }
    }
    (0..3)
        .map(|axis| (high[axis] - low[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The next state of a contact: an active state stays active while its push (see [`pushes`]) is
/// positive, an open state closes when it goes through by more than `tolerance`. Without the
/// tolerance, a node with zero push can open on a small negative push and close again on a rounding
/// error of its gap.
fn next_state(active: bool, gap: f64, push: f64, tolerance: f64) -> bool {
    if active { push > 0.0 } else { gap > tolerance }
}

/// The push of each node on each slot of [`ActiveSet`]. The consistent forces of a positive
/// pressure are negative at the QUAD8 corners, so the push of a node on a QUAD8 face is the larger
/// of its force and its contact pressure. The pressure is the coefficient `p` of the traction
/// `Σ pⱼ Nⱼ` on the faces of the slot, from `M p = f` on the active nodes with the face mass matrix
/// `M = ∫ Nᵢ Nⱼ dA`: a uniform pressure has the same `p` at each node. At the edge of a contact
/// zone `p` can be negative where the force pushes, so the force also keeps a node active. The
/// push of the other nodes is their force: the consistent forces of a positive pressure on a TRI6
/// face are not negative.
fn pushes(
    positions: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    supports: &Supports,
    forces: &[Vec<f64>],
    active: &[Vec<bool>],
) -> Vec<Vec<f64>> {
    let walls = contact_slots(supports);
    let mut pushes = forces.to_vec();
    for slot in 0..walls.len() + 2 * supports.contacts.len() {
        let on_slot = |id: &u32| match slot.checked_sub(walls.len()) {
            None => *id == walls[slot] && supports.lift_faces.contains(id),
            Some(side) => {
                let contact = &supports.contacts[side / 2];
                [&contact.faces, &contact.b_faces][side % 2].contains(id)
            }
        };
        let quad8: BTreeSet<u32> = faces
            .iter()
            .zip(face_ids)
            .filter(|(face, id)| face.len() == 8 && on_slot(id))
            .flat_map(|(face, _)| face.iter().copied())
            .filter(|&node| active[node as usize][slot])
            .collect();
        if quad8.is_empty() {
            continue;
        }
        let mut index = BTreeMap::<u32, usize>::new();
        let mut entries = BTreeMap::<(usize, usize), f64>::new();
        for (face, _) in faces.iter().zip(face_ids).filter(|(_, id)| on_slot(id)) {
            let samples = mass_samples(positions, face);
            if samples.iter().all(|sample| sample.area == 0.0) {
                continue;
            }
            let local: Vec<Option<usize>> = face
                .iter()
                .map(|&node| {
                    active[node as usize][slot].then(|| {
                        let next = index.len();
                        *index.entry(node).or_insert(next)
                    })
                })
                .collect();
            for sample in &samples {
                for (a, i) in local.iter().enumerate() {
                    for (b, j) in local.iter().enumerate() {
                        if let (Some(i), Some(j)) = (i, j) {
                            *entries.entry((*i, *j)).or_default() +=
                                sample.area * sample.values[a] * sample.values[b];
                        }
                    }
                }
            }
        }
        let mut rows = vec![Vec::new(); index.len()];
        for ((i, j), value) in entries {
            rows[i].push((j, value));
        }
        let mut b = vec![0.0; index.len()];
        for (&node, &k) in &index {
            b[k] = forces[node as usize][slot];
        }
        let p = conjugate_gradients(&rows, &b);
        for node in quad8 {
            if let Some(&k) = index.get(&node) {
                pushes[node as usize][slot] = p[k].max(b[k]);
            }
        }
    }
    pushes
}

/// Jacobi-preconditioned conjugate gradients on a sparse symmetric positive definite matrix with
/// rows of `(column, value)` and a positive diagonal.
fn conjugate_gradients(rows: &[Vec<(usize, f64)>], b: &[f64]) -> Vec<f64> {
    let product = |x: &[f64]| -> Vec<f64> {
        rows.iter()
            .map(|row| row.iter().map(|&(j, value)| value * x[j]).sum())
            .collect()
    };
    let inverse: Vec<f64> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| 1.0 / row.iter().find(|(j, _)| *j == i).map_or(1.0, |e| e.1))
        .collect();
    let mut x = vec![0.0; b.len()];
    let mut r = b.to_vec();
    let mut z: Vec<f64> = r.iter().zip(&inverse).map(|(r, d)| r * d).collect();
    let mut d = z.clone();
    let mut rz: f64 = r.iter().zip(&z).map(|(r, z)| r * z).sum();
    let limit = 1e-24 * rz;
    for _ in 0..10 * b.len() + 10 {
        if rz <= limit || rz == 0.0 {
            break;
        }
        let q = product(&d);
        let curvature: f64 = d.iter().zip(&q).map(|(d, q)| d * q).sum();
        if curvature <= 0.0 {
            break;
        }
        let alpha = rz / curvature;
        for k in 0..b.len() {
            x[k] += alpha * d[k];
            r[k] -= alpha * q[k];
            z[k] = r[k] * inverse[k];
        }
        let next: f64 = r.iter().zip(&z).map(|(r, z)| r * z).sum();
        for k in 0..b.len() {
            d[k] = z[k] + next / rz * d[k];
        }
        rz = next;
    }
    x
}

pub(crate) enum ActiveSetUpdate {
    Converged {
        active: Vec<bool>,
        /// The contact state of each node and each slot of [`ActiveSet`].
        nodal: Vec<Vec<bool>>,
        /// The support data of the slots of [`ActiveSet`].
        data: Rc<SupportData>,
        gaps: Vec<f64>,
        forces: Vec<f64>,
        pairs: Vec<ContactPair>,
    },
    Continue {
        changed: usize,
    },
}

/// The contact state of "Resting (can lift)" and "Contact". The state is one value for each node
/// and each slot: the slots of [`contact_slots`] (the rigid walls), then 2 slots for each
/// "Contact" (the nodes of side A on side B, then the nodes of side B on side A). Lift faces
/// start with one state for each face.
pub(crate) struct ActiveSet {
    active: Vec<bool>,
    history: Vec<Vec<bool>>,
    nodal_active: Option<Vec<Vec<bool>>>,
    pairs: Vec<ContactPair>,
    data: RefCell<Vec<CachedData>>,
}

/// A result of [`contact_data`] with its face ids and deformed positions.
type CachedData = (Vec<u32>, Vec<Point>, Rc<SupportData>);

impl ActiveSet {
    pub(crate) fn new(face_ids: &[u32], supports: &Supports) -> Self {
        let active: Vec<bool> = face_ids
            .iter()
            .map(|id| supports.lift_faces.contains(id))
            .collect();
        Self::resume(active, Vec::new())
    }

    pub(crate) fn resume(active: Vec<bool>, pairs: Vec<ContactPair>) -> Self {
        Self {
            history: vec![active.clone()],
            active,
            nodal_active: None,
            pairs,
            data: RefCell::default(),
        }
    }

    /// [`contact_data`] of `face_ids`. Only the deformed positions of `supports` and the face ids
    /// change during the life of the set. A contact step uses the same data many times.
    fn data(
        &self,
        nodes: &[Point],
        faces: Faces<'_>,
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
    ) -> Rc<SupportData> {
        let mut cache = self.data.borrow_mut();
        if let Some((_, _, data)) = cache
            .iter()
            .find(|(ids, deformed, _)| ids[..] == *face_ids && *deformed == supports.deformed)
        {
            return data.clone();
        }
        let data = Rc::new(contact_data(
            nodes, faces, face_ids, locks, geometry, supports,
        ));
        if cache.len() == 2 {
            cache.remove(0);
        }
        cache.push((face_ids.to_vec(), supports.deformed.clone(), data.clone()));
        data
    }

    fn face_states(
        &self,
        count: usize,
        faces: Faces<'_>,
        face_ids: &[u32],
        supports: &Supports,
    ) -> Vec<Vec<bool>> {
        let walls = contact_slots(supports);
        let mut states = vec![vec![false; walls.len() + 2 * supports.contacts.len()]; count];
        for ((face, id), &active) in faces.iter().zip(face_ids).zip(&self.active) {
            if active && supports.lift_faces.contains(id) {
                let slot = walls
                    .binary_search(id)
                    .expect("each lift face has a contact slot");
                for node in face {
                    states[*node as usize][slot] = true;
                }
            }
        }
        for pair in self.pairs.iter().filter(|pair| pair.active) {
            states[pair.node as usize][walls.len() + pair.side] = true;
        }
        states
    }

    fn directions(
        &self,
        nodes: &[Point],
        faces: Faces<'_>,
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
    ) -> Vec<Vec<Point>> {
        let ids = match &self.nodal_active {
            Some(_) => face_ids.to_vec(),
            None => active_face_ids(supports, face_ids, &self.active),
        };
        let data = self.data(nodes, faces, &ids, locks, geometry, supports);
        selected_constraints(nodes, supports, &data, self.nodal_active.as_deref())
    }

    /// The "Contact" pairs on the current positions, with their state.
    fn current_pairs(
        &self,
        nodes: &[Point],
        faces: Faces<'_>,
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
    ) -> Vec<ContactPair> {
        let walls = contact_slots(supports).len();
        let mut pairs = contact_pairs(nodes, faces, face_ids, locks, geometry, supports);
        for pair in &mut pairs {
            pair.active = self
                .nodal_active
                .as_ref()
                .is_some_and(|states| states[pair.node as usize][walls + pair.side]);
        }
        pairs
    }

    /// The node projectors of the walls and the ties of the active "Contact" pairs. The pairs come
    /// from the current positions.
    pub(crate) fn constraints(
        &mut self,
        nodes: &[Point],
        faces: Faces<'_>,
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
    ) -> (Vec<[[f64; 3]; 3]>, Couplings) {
        if self.nodal_active.is_none() && !supports.contacts.is_empty() {
            self.nodal_active = Some(self.face_states(nodes.len(), faces, face_ids, supports));
        }
        let projectors = project_constraints(
            &self.directions(nodes, faces, face_ids, locks, geometry, supports),
        );
        self.pairs = self.current_pairs(nodes, faces, face_ids, locks, geometry, supports);
        let tied: Vec<&ContactPair> = self.pairs.iter().filter(|pair| pair.active).collect();
        let couplings = Couplings::new(
            tied.iter().map(|pair| pair.row()).collect(),
            tied.iter().map(|pair| pair.gap_at(nodes, &[])).collect(),
            &projectors,
        );
        (projectors, couplings)
    }

    /// Gap and force of each node on each slot.
    #[allow(clippy::too_many_arguments)]
    fn values(
        &self,
        nodes: &[Point],
        faces: Faces<'_>,
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
        pairs: &[ContactPair],
        displacement: &[f64],
        reaction: &[f64],
        active: &[Vec<bool>],
    ) -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
        let walls = contact_slots(supports).len();
        let slots = walls + 2 * supports.contacts.len();
        let data = self.data(nodes, faces, face_ids, locks, geometry, supports);
        let (mut gaps, mut forces) =
            nodal_contact_values(nodes, supports, &data, displacement, reaction, active);
        for (gaps, forces) in gaps.iter_mut().zip(&mut forces) {
            gaps.resize(slots, 0.0);
            forces.resize(slots, 0.0);
        }
        for pair in pairs {
            gaps[pair.node as usize][walls + pair.side] = pair.gap;
            forces[pair.node as usize][walls + pair.side] = pair.force;
        }
        (gaps, forces)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update(
        &mut self,
        nodes: &[Point],
        faces: Faces<'_>,
        face_ids: &[u32],
        locks: &[Lock],
        geometry: Option<&Geometry>,
        supports: &Supports,
        couplings: &Couplings,
        displacement: &[f64],
        reaction: &[f64],
    ) -> Result<ActiveSetUpdate, String> {
        let multipliers = couplings.multipliers(reaction);
        let mut wall_reaction = reaction.to_vec();
        couplings.remove(&multipliers, &mut wall_reaction);
        let forces: BTreeMap<(u32, usize), f64> = self
            .pairs
            .iter()
            .filter(|pair| pair.active)
            .zip(multipliers)
            .map(|(pair, force)| ((pair.node, pair.side), force))
            .collect();
        let mut pairs = self.current_pairs(nodes, faces, face_ids, locks, geometry, supports);
        for pair in &mut pairs {
            pair.gap = pair.gap_at(nodes, displacement);
            pair.force = forces.get(&(pair.node, pair.side)).copied().unwrap_or(0.0);
        }
        let data = self.data(nodes, faces, face_ids, locks, geometry, supports);
        let (gaps, forces) = contact_values(
            nodes,
            faces,
            face_ids,
            supports,
            &data,
            displacement,
            &wall_reaction,
        );
        let slots = contact_slots(supports);
        let lift: Vec<bool> = slots
            .iter()
            .map(|id| supports.lift_faces.contains(id))
            .chain(std::iter::repeat_n(true, 2 * supports.contacts.len()))
            .collect();
        let tolerance = 1e-10 * diagonal(nodes);
        let positions = if supports.deformed.is_empty() {
            nodes
        } else {
            &supports.deformed
        };
        if let Some(current) = self.nodal_active.clone() {
            let (nodal_gaps, nodal_forces) = self.values(
                nodes,
                faces,
                face_ids,
                locks,
                geometry,
                supports,
                &pairs,
                displacement,
                &wall_reaction,
                &current,
            );
            let nodal_pushes = pushes(
                positions,
                faces,
                face_ids,
                supports,
                &nodal_forces,
                &current,
            );
            let next: Vec<Vec<bool>> = current
                .iter()
                .zip(&nodal_gaps)
                .zip(&nodal_pushes)
                .map(|((active, gaps), pushes)| {
                    active
                        .iter()
                        .zip(gaps)
                        .zip(pushes)
                        .zip(&lift)
                        .map(|(((&active, &gap), &push), &lift)| {
                            lift && next_state(active, gap, push, tolerance)
                        })
                        .collect()
                })
                .collect();
            let settled = current
                .iter()
                .flatten()
                .zip(nodal_gaps.iter().flatten())
                .zip(lift.iter().cycle())
                .all(|((&active, &gap), &lift)| !lift || !active || gap <= tolerance);
            if next == current && settled {
                let mut gaps = gaps;
                let mut forces = forces;
                let mut active: Vec<bool> = faces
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
                for pair in pairs.iter().filter(|pair| pair.active) {
                    active[pair.target] = true;
                }
                for ((face, id), active) in faces.iter().zip(face_ids).zip(&mut active) {
                    for (index, contact) in supports.contacts.iter().enumerate() {
                        for (side, side_faces) in
                            [&contact.faces, &contact.b_faces].iter().enumerate()
                        {
                            if side_faces.contains(id)
                                && face.iter().any(|node| {
                                    current[*node as usize][slots.len() + 2 * index + side]
                                })
                            {
                                *active = true;
                            }
                        }
                    }
                }
                return Ok(ActiveSetUpdate::Converged {
                    active,
                    nodal: current,
                    data,
                    gaps,
                    forces,
                    pairs,
                });
            }
            let directions = selected_constraints(nodes, supports, &data, Some(&next));
            if !rigid_body_held(nodes, &directions) {
                return Err("The part lifts off. Add a support or change the loads.".to_string());
            }
            let changed = current
                .iter()
                .zip(&next)
                .map(|(active, next)| active.iter().zip(next).filter(|(a, b)| a != b).count())
                .sum();
            self.nodal_active = Some(next);
            return Ok(ActiveSetUpdate::Continue { changed });
        }
        let next: Vec<bool> = self
            .active
            .iter()
            .zip(&gaps)
            .zip(&forces)
            .map(|((&active, &gap), &force)| next_state(active, gap, force, tolerance))
            .zip(face_ids)
            .map(|(contact, id)| contact && supports.lift_faces.contains(id))
            .collect();
        let nodes_active = self.face_states(nodes.len(), faces, face_ids, supports);
        if next == self.active {
            let (nodal_gaps, nodal_forces) = self.values(
                nodes,
                faces,
                face_ids,
                locks,
                geometry,
                supports,
                &pairs,
                displacement,
                &wall_reaction,
                &nodes_active,
            );
            let nodal_pushes = pushes(
                positions,
                faces,
                face_ids,
                supports,
                &nodal_forces,
                &nodes_active,
            );
            if nodes_active
                .iter()
                .flatten()
                .zip(nodal_gaps.iter().flatten())
                .zip(nodal_pushes.iter().flatten())
                .zip(lift.iter().cycle())
                .all(|(((&active, &gap), &push), &lift)| {
                    !lift
                        || if active {
                            push >= 0.0
                        } else {
                            gap <= tolerance
                        }
                })
            {
                return Ok(ActiveSetUpdate::Converged {
                    active: next,
                    nodal: nodes_active,
                    data,
                    gaps,
                    forces,
                    pairs,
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
                couplings,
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
        let ids = active_face_ids(supports, face_ids, &next);
        let data = self.data(nodes, faces, &ids, locks, geometry, supports);
        let directions = selected_constraints(nodes, supports, &data, None);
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
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    matrix: BsrMatrix,
    f: &[f64],
    supports: &Supports,
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<ContactSolution, String> {
    crate::util::par::block_on(solve_mixed(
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
        false,
        None,
    ))
}

/// With `gpu`, the V-cycle runs on the GPU in f32 (see [`Multigrid::new_async`]). After a GPU
/// failure, the CPU solves the step again. `initial` is the displacement that the first linear
/// solve starts from.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(feature = "gpu"), allow(clippy::never_loop))]
pub async fn solve_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    matrix: BsrMatrix,
    f: &[f64],
    supports: &Supports,
    progress: &mut dyn FnMut(&str, usize, f64, f64),
    gpu: bool,
    initial: Option<&[f64]>,
) -> Result<ContactSolution, String> {
    #[cfg(feature = "gpu")]
    let mut gpu = gpu;
    let (supports, tri6, quad8, face_ids) =
        resolve(nodes, faces, face_ids, locks, geometry, supports);
    let (supports, faces, face_ids) = (&supports, Faces::new(&tri6, &quad8), &face_ids[..]);
    let contact = supports.unilateral();
    let mut active_set = ActiveSet::new(face_ids, supports);
    let prescribed = supports.prescribed(nodes.len(), 1.0);
    let mut displacement = initial.map_or_else(
        || vec![0.0; 3 * nodes.len()],
        |u| u.iter().zip(&prescribed).map(|(u, p)| u - p).collect(),
    );
    let mut shifted = matrix.mat_vec(&prescribed);
    for (value, load) in shifted.iter_mut().zip(f) {
        *value = load - *value;
    }
    let mut initial_changes = None;
    let mut previous_p = 0.0;
    let mut current_p = 0.0;
    let mut last_iteration = 0;

    for step in 1..=MAX_ACTIVE_SET_STEPS {
        let (projectors, couplings) =
            active_set.constraints(nodes, faces, face_ids, locks, geometry, supports);
        pcg::project_in_place(&mut displacement, &projectors);
        couplings.enforce(&mut displacement);
        let stage = if contact {
            format!("Contact {step}")
        } else {
            "Solve".to_string()
        };
        if contact && step == 1 {
            progress(&stage, 0, f64::NAN, previous_p);
        }
        displacement = loop {
            #[cfg(feature = "gpu")]
            let scope = {
                crate::gpu::take_failure();
                crate::gpu::scope(gpu)
            };
            let solved = async {
                let mut preconditioner = crate::util::par::phase_async(
                    "preconditioner",
                    Multigrid::new_async(&matrix, tets, prisms, pyramids, &projectors, gpu),
                )
                .await?;
                crate::util::par::phase_async(
                    "pcg",
                    pcg::solve_from_with_tolerance_async(
                        &matrix,
                        &shifted,
                        &projectors,
                        &couplings,
                        &displacement,
                        supports.linear_tolerance.unwrap_or(
                            if contact || !supports.displacements.is_empty() {
                                1e-8
                            } else {
                                1e-4
                            },
                        ),
                        supports.linear_iterations,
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
                    ),
                )
                .await
            }
            .await;
            #[cfg(feature = "gpu")]
            {
                let checked = scope.check().await;
                if gpu && crate::gpu::take_failure() {
                    gpu = crate::gpu::degrade(false);
                    continue;
                }
                checked?;
            }
            break solved?;
        };
        for (value, set) in displacement.iter_mut().zip(&prescribed) {
            *value += set;
        }
        couplings.enforce(&mut displacement);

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
            &couplings,
            &displacement,
            &reaction,
        )? {
            ActiveSetUpdate::Converged {
                active,
                nodal,
                data,
                gaps,
                forces,
                pairs,
            } => {
                if contact {
                    progress(&stage, last_iteration, f64::NAN, 1.0);
                }
                let (reactions, support_reactions) =
                    supports.reactions(faces, face_ids, &nodal, &data.2, &reaction, &projectors);
                return Ok(ContactSolution {
                    reactions,
                    support_reactions,
                    displacement,
                    active,
                    gaps,
                    forces,
                    matrix,
                    projectors,
                    pairs,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::model::supports::Contact;

    /// The nodes of a TRI6 face above a flat QUAD8 face pair with their projection on the QUAD8.
    #[test]
    fn a_node_above_a_quad8_face_pairs_with_its_projection() {
        let mut nodes = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
            .map(|[x, y]| [x, y, 0.0])
            .to_vec();
        for k in 0..4 {
            let [a, b] = [nodes[k], nodes[(k + 1) % 4]];
            nodes.push(std::array::from_fn(|axis| 0.5 * (a[axis] + b[axis])));
        }
        let corners = [[0.3, 0.6, 0.1], [0.7, 0.2, 0.1], [0.8, 0.9, 0.1]];
        nodes.extend(corners);
        for k in 0..3 {
            let [a, b] = [corners[k], corners[(k + 1) % 3]];
            nodes.push(std::array::from_fn(|axis| 0.5 * (a[axis] + b[axis])));
        }
        let tri6 = [[8, 9, 10, 11, 12, 13]];
        let quad8 = [[0, 1, 2, 3, 4, 5, 6, 7]];
        let supports = Supports {
            contacts: vec![Contact {
                faces: vec![0],
                b_faces: vec![1],
                ..Contact::default()
            }],
            ..Supports::default()
        };
        let pairs = contact_pairs(
            &nodes,
            Faces::new(&tri6, &quad8),
            &[0, 1],
            &vec![Lock::Free; nodes.len()],
            None,
            &supports,
        );
        assert_eq!(pairs.iter().filter(|pair| pair.side == 0).count(), 6);
        for pair in pairs.iter().filter(|pair| pair.side == 0) {
            assert_eq!((pair.target, &pair.face[..]), (1, &quad8[0][..]));
            assert!((pair.shape.iter().sum::<f64>() - 1.0).abs() < 1e-12);
            let point: Point = std::array::from_fn(|axis| {
                (pair.face.iter().zip(&pair.shape))
                    .map(|(&node, shape)| shape * nodes[node as usize][axis])
                    .sum()
            });
            let [x, y, _] = nodes[pair.node as usize];
            for (actual, expected) in point.iter().zip([x, y, 0.0]) {
                assert!((actual - expected).abs() < 1e-12);
            }
            assert!((pair.normal[2].abs() - 1.0).abs() < 1e-12);
        }
    }

    /// A uniform pressure on a QUAD8 face and a TRI6 face gives negative forces at the QUAD8
    /// corners, but the same positive pressure at each node, so each QUAD8 node stays active.
    #[test]
    fn a_uniform_pressure_keeps_each_quad8_node_active() {
        let mut nodes = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [0.0, 1.0], [3.0, 0.0]]
            .map(|[x, y]| [x, y, 0.0])
            .to_vec();
        for [a, b] in [[0, 1], [1, 2], [2, 3], [3, 0], [1, 4], [4, 2]] {
            let [a, b] = [nodes[a], nodes[b]];
            nodes.push(std::array::from_fn(|axis| 0.5 * (a[axis] + b[axis])));
        }
        let quad8 = [[0, 1, 2, 3, 5, 6, 7, 8]];
        let tri6 = [[1, 4, 2, 9, 10, 6]];
        let mut forces = vec![vec![0.0; 2]; nodes.len()];
        for face in [&quad8[0][..], &tri6[0][..]] {
            let positions: Vec<Point> = face.iter().map(|&node| nodes[node as usize]).collect();
            let vector = crate::fem::model::loads::pressure_face_vector(&positions, 3.0, 1.0);
            for (local, &node) in face.iter().enumerate() {
                forces[node as usize][0] += vector[3 * local + 2];
            }
        }
        assert!(forces[0][0] < 0.0 && forces[1][0] < 0.0);
        let supports = Supports {
            contacts: vec![Contact {
                faces: vec![0],
                ..Contact::default()
            }],
            ..Supports::default()
        };
        let pushes = pushes(
            &nodes,
            Faces::new(&tri6, &quad8),
            &[0, 0],
            &supports,
            &forces,
            &vec![vec![true, false]; nodes.len()],
        );
        for node in quad8[0] {
            let push = pushes[node as usize][0];
            assert!((push - 3.0).abs() < 1e-9, "{push}");
            assert!(next_state(true, 0.0, push, 1e-10));
        }
    }

    /// A TRI6 corner node on 2 flat faces that touch has zero contact force. The values come from
    /// 2 bars of 100.5 mm that close a gap: the node opens on a negative force of noise size, and
    /// it must not close again on a gap of one rounding error.
    #[test]
    fn a_node_with_zero_force_does_not_cycle() {
        let tolerance = 1e-10 * 100.5;
        let (gap, force) = (7.105427357601002e-15, -3.375347417787199e-8);
        let opened = next_state(true, gap, force, tolerance);
        assert!(!opened);
        assert!(!next_state(opened, gap, 0.0, tolerance));
        assert!(next_state(false, 2.0 * tolerance, 0.0, tolerance));
    }
}
