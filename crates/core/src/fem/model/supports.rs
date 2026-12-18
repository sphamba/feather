use std::sync::OnceLock;

use crate::fem::element::quadrature::face_quadrature;
use crate::fem::element::shape::{face_center, face_natural, face_shape};
use crate::fem::model::loads::{
    Target, face_adjacency, face_within, region_faces, target_polylines, target_seeds, within,
};
use crate::fem::{Faces, corners};
use crate::geometry::bvh::Bvh;
use crate::geometry::{FACE_ANGLE_DEG, Geometry, cross, dot, sub, unit};
use crate::io::stl::{Mesh, barycentric};
use crate::mesh::{Lock, Point};
use crate::util::par::for_chunks;

#[derive(Clone, Copy, Default)]
pub struct SurfacePoint {
    pub point: Point,
    pub normal: Point,
    pub radius: f64,
}

/// Frictionless contact between 2 regions of the part. Side A is faces, edges or vertices. Side B
/// is faces.
#[derive(Clone, Default)]
pub struct Contact {
    pub faces: Vec<u32>,
    pub edges: Vec<u32>,
    pub vertices: Vec<u32>,
    pub b_faces: Vec<u32>,
}

/// A set displacement of faces, edges, vertices and points. The region rule of a fixed support
/// gives the nodes. With `fixed`, all 3 components are set, else only the component along
/// `value`.
#[derive(Clone, Default)]
pub struct Displacement {
    pub faces: Vec<u32>,
    pub edges: Vec<u32>,
    pub vertices: Vec<u32>,
    pub points: Vec<Point>,
    pub radius: f64,
    pub value: Point,
    pub fixed: bool,
    /// The nodes that the item holds, without the fixed nodes and the nodes of the items before
    /// it. `resolve` sets them.
    pub nodes: Vec<u32>,
}

#[derive(Clone, Default)]
pub struct Supports {
    pub fixed_faces: Vec<u32>,
    pub fixed_edges: Vec<u32>,
    pub fixed_vertices: Vec<u32>,
    pub fixed_points: Vec<Point>,
    pub rests_on_faces: Vec<u32>,
    pub lift_faces: Vec<u32>,
    /// Radius of the fixed region of each fixed edge, then each fixed vertex, then each fixed
    /// point. A missing value is zero.
    pub fixed_radii: Vec<f64>,
    pub rest_points: Vec<SurfacePoint>,
    pub lift_points: Vec<SurfacePoint>,
    /// Nodes that a fixed region holds. `resolve` sets them.
    pub fixed_nodes: Vec<u32>,
    /// Normal of each one-node face that `resolve` adds for a surface point.
    pub point_normals: Vec<(u32, Point)>,
    /// Deformed node positions. When set, the normal of a node on a lift face is the normal of
    /// the undeformed lift face at the point nearest to the deformed node.
    pub deformed: Vec<Point>,
    pub contacts: Vec<Contact>,
    pub displacements: Vec<Displacement>,
    /// The support item of each fixed face, edge, vertex and point, then of each rest face, lift
    /// face, rest point and lift point. Empty gives no support reactions.
    pub items: Vec<u32>,
    /// The nodes that each support item fixes and the ids of its rest and lift faces. `resolve`
    /// sets them.
    pub item_supports: Vec<(Vec<u32>, Vec<u32>)>,
    /// Relative residual of the linear static solve. None gives the default of `contact::solve_mixed`.
    pub linear_tolerance: Option<f64>,
    /// The iteration limit of each linear static solve. None gives the limit of the PCG solve.
    pub linear_iterations: Option<usize>,
    /// Relative residual of the load at each Newton step. None gives the default of the nonlinear
    /// solve.
    pub newton_tolerance: Option<f64>,
}

impl Supports {
    /// The set displacement of each node, scaled by `fraction`.
    pub(crate) fn prescribed(&self, node_count: usize, fraction: f64) -> Vec<f64> {
        let mut values = vec![0.0; 3 * node_count];
        for item in &self.displacements {
            for &node in &item.nodes {
                for component in 0..3 {
                    values[3 * node as usize + component] = fraction * item.value[component];
                }
            }
        }
        values
    }

    /// The constrained part `r - P r` of `reaction` on each node of the displacements, in the item
    /// and node order.
    pub(crate) fn node_reactions(
        &self,
        reaction: &[f64],
        projectors: &[[[f64; 3]; 3]],
    ) -> Vec<Point> {
        self.displacements
            .iter()
            .flat_map(|item| &item.nodes)
            .map(|&node| {
                let node = node as usize;
                let r: Point = std::array::from_fn(|i| reaction[3 * node + i]);
                std::array::from_fn(|i| r[i] - dot(projectors[node][i], r))
            })
            .collect()
    }

    /// The reaction of each displacement and of each support item: the sum of the constrained part
    /// `r - P r` of `reaction` on the nodes that the item holds. A displacement keeps all of its
    /// nodes. At a node that fixed and resting items hold, each resting item gets the part of `r`
    /// on its normals `normals` (the slots of [`contact_slots`]) and the fixed items get equal parts
    /// of the remainder. Each other node gives an equal part to each support item that holds it. A
    /// lift face holds only the nodes that touch in the contact state `nodal` of its slot.
    pub(crate) fn reactions(
        &self,
        faces: Faces<'_>,
        face_ids: &[u32],
        nodal: &[Vec<bool>],
        normals: &[Vec<Vec<Point>>],
        reaction: &[f64],
        projectors: &[[[f64; 3]; 3]],
    ) -> (Vec<Point>, Vec<Point>) {
        let sum = |nodes: &mut dyn Iterator<Item = (Point, f64)>| {
            nodes.fold([0.0; 3], |sum, (r, share)| {
                std::array::from_fn(|i| sum[i] + share * r[i])
            })
        };
        let mut nodes = self.node_reactions(reaction, projectors).into_iter();
        let displacements = self
            .displacements
            .iter()
            .map(|item| sum(&mut nodes.by_ref().take(item.nodes.len()).map(|r| (r, 1.0))))
            .collect();
        let mut taken = vec![false; projectors.len()];
        for item in &self.displacements {
            for &node in &item.nodes {
                taken[node as usize] = true;
            }
        }
        let slots = contact_slots(self);
        let held: Vec<Vec<u32>> = self
            .item_supports
            .iter()
            .map(|(fixed, ids)| {
                let mut nodes: Vec<u32> = faces
                    .iter()
                    .zip(face_ids)
                    .filter(|(_, id)| ids.contains(id))
                    .flat_map(|(face, id)| {
                        let slot = self
                            .lift_faces
                            .contains(id)
                            .then(|| slots.binary_search(id).ok());
                        face.iter().copied().filter(move |&node| {
                            slot.is_none_or(|slot| {
                                slot.is_some_and(|slot| nodal[node as usize][slot])
                            })
                        })
                    })
                    .chain(fixed.iter().copied())
                    .filter(|&node| !taken[node as usize])
                    .collect();
                nodes.sort_unstable();
                nodes.dedup();
                nodes
            })
            .collect();
        let resting = |item: usize| !self.item_supports[item].1.is_empty();
        let mut counts = vec![[0u32; 2]; projectors.len()];
        for (item, nodes) in held.iter().enumerate() {
            for &node in nodes {
                counts[node as usize][usize::from(resting(item))] += 1;
            }
        }
        let owners: Vec<Option<usize>> = slots
            .iter()
            .map(|id| {
                self.item_supports
                    .iter()
                    .position(|(_, ids)| ids.contains(id))
            })
            .collect();
        let share = |item: usize, node: u32| -> (Point, f64) {
            let node = node as usize;
            let r: Point = std::array::from_fn(|i| reaction[3 * node + i]);
            let r: Point = std::array::from_fn(|i| r[i] - dot(projectors[node][i], r));
            let [fixed, rests] = counts[node];
            if fixed == 0 || rests == 0 {
                return (r, 1.0 / f64::from(fixed + rests));
            }
            let (owner, directions): (Vec<usize>, Vec<Point>) = normals[node]
                .iter()
                .enumerate()
                .filter(|(slot, _)| !self.lift_faces.contains(&slots[*slot]) || nodal[node][*slot])
                .filter_map(|(slot, directions)| owners[slot].map(|owner| (owner, directions)))
                .flat_map(|(owner, directions)| {
                    directions
                        .iter()
                        .filter(|normal| dot(**normal, **normal) > 0.0)
                        .map(move |normal| (owner, unit(*normal)))
                })
                .unzip();
            let (mut own, mut normal) = ([0.0; 3], [0.0; 3]);
            for ((&owner, direction), lambda) in owner
                .iter()
                .zip(&directions)
                .zip(multipliers(&directions, r))
            {
                for i in 0..3 {
                    normal[i] -= lambda * direction[i];
                    if owner == item {
                        own[i] -= lambda * direction[i];
                    }
                }
            }
            if resting(item) {
                (own, 1.0)
            } else {
                (sub(r, normal), 1.0 / f64::from(fixed))
            }
        };
        let supports = held
            .iter()
            .enumerate()
            .map(|(item, nodes)| sum(&mut nodes.iter().map(|&node| share(item, node))))
            .collect();
        (displacements, supports)
    }

    /// True if a support can open: "Resting (can lift)" or "Contact".
    pub(crate) fn unilateral(&self) -> bool {
        !self.lift_faces.is_empty() || !self.contacts.is_empty()
    }
}

fn nearest_node(nodes: &[Point], faces: Faces<'_>, point: Point) -> Option<u32> {
    let distance = |node: u32| {
        let offset = sub(nodes[node as usize], point);
        dot(offset, offset)
    };
    faces
        .iter()
        .flatten()
        .copied()
        .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
}

/// The nodes that each item of `supports.items` fixes, from the fixed node mask `fixed` of its
/// fixed entities, and the ids of its rest and lift faces. A rest or lift point has the face id
/// that [`resolve`] gives it.
fn item_supports(
    supports: &Supports,
    fixed: &dyn Fn(&Supports) -> Vec<bool>,
) -> Vec<(Vec<u32>, Vec<u32>)> {
    let faces = supports.fixed_faces.len();
    let lines = faces + supports.fixed_edges.len();
    let corners = lines + supports.fixed_vertices.len();
    let points = corners + supports.fixed_points.len();
    let surface_points = (supports.rest_points.len() + supports.lift_points.len()) as u32;
    let mut ids = supports
        .rests_on_faces
        .iter()
        .chain(&supports.lift_faces)
        .copied()
        .chain((0..surface_points).map(|index| u32::MAX - 1 - index));
    let mut items = vec![
        (Supports::default(), Vec::new());
        supports
            .items
            .iter()
            .max()
            .map_or(0, |&item| item as usize + 1)
    ];
    for (entity, &item) in supports.items.iter().enumerate() {
        let (own, rest) = &mut items[item as usize];
        let radius = || {
            supports
                .fixed_radii
                .get(entity - faces)
                .copied()
                .unwrap_or(0.0)
        };
        if entity < faces {
            own.fixed_faces.push(supports.fixed_faces[entity]);
        } else if entity < lines {
            own.fixed_edges.push(supports.fixed_edges[entity - faces]);
            own.fixed_radii.push(radius());
        } else if entity < corners {
            own.fixed_vertices
                .push(supports.fixed_vertices[entity - lines]);
            own.fixed_radii.push(radius());
        } else if entity < points {
            own.fixed_points
                .push(supports.fixed_points[entity - corners]);
            own.fixed_radii.push(radius());
        } else if let Some(id) = ids.next() {
            rest.push(id);
        }
    }
    items
        .into_iter()
        .map(|(own, rest)| {
            let held = if own.fixed_faces.len() + own.fixed_radii.len() > 0 {
                (0..)
                    .zip(fixed(&own))
                    .filter_map(|(node, held)| held.then_some(node))
                    .collect()
            } else {
                Vec::new()
            };
            (held, rest)
        })
        .collect()
}

/// The resolved supports, the TRI6 faces, the QUAD8 faces and the ids of both in this order.
type Resolved = (Supports, Vec<[u32; 6]>, Vec<[u32; 8]>, Vec<u32>);

/// Converts the radii and the surface points to mesh data. A fixed region uses the region rule
/// of a localized force. A resting or lifting point adds faces with a new id: the faces of its
/// mesh face that are fully inside the radius, or one face on the nearest node with the point
/// normal. The returned faces are the input faces followed by the added faces.
pub fn resolve(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> Resolved {
    let mut resolved = Supports {
        fixed_radii: Vec::new(),
        rest_points: Vec::new(),
        lift_points: Vec::new(),
        ..supports.clone()
    };
    let fixed = |supports: &Supports| {
        let (resolved, ..) = resolve(nodes, faces, face_ids, locks, geometry, supports);
        support_data(nodes, faces, face_ids, locks, geometry, &resolved).0
    };
    resolved.item_supports = item_supports(supports, &fixed);
    if supports.fixed_radii.iter().all(|&radius| radius <= 0.0)
        && supports.rest_points.is_empty()
        && supports.lift_points.is_empty()
        && supports.displacements.is_empty()
    {
        return (
            resolved,
            faces.tri6.to_vec(),
            faces.quad8.to_vec(),
            face_ids.to_vec(),
        );
    }
    if !supports.displacements.is_empty() {
        let mut taken = fixed(&Supports {
            fixed_faces: supports.fixed_faces.clone(),
            fixed_edges: supports.fixed_edges.clone(),
            fixed_vertices: supports.fixed_vertices.clone(),
            fixed_points: supports.fixed_points.clone(),
            fixed_radii: supports.fixed_radii.clone(),
            fixed_nodes: supports.fixed_nodes.clone(),
            ..Supports::default()
        });
        for item in &mut resolved.displacements {
            let held = fixed(&Supports {
                fixed_faces: item.faces.clone(),
                fixed_edges: item.edges.clone(),
                fixed_vertices: item.vertices.clone(),
                fixed_points: item.points.clone(),
                fixed_radii: vec![
                    item.radius;
                    item.edges.len() + item.vertices.len() + item.points.len()
                ],
                ..Supports::default()
            });
            item.nodes = (0..nodes.len() as u32)
                .filter(|&node| held[node as usize] && !taken[node as usize])
                .collect();
            for &node in &item.nodes {
                taken[node as usize] = true;
            }
        }
        if supports.fixed_radii.iter().all(|&radius| radius <= 0.0)
            && supports.rest_points.is_empty()
            && supports.lift_points.is_empty()
        {
            return (
                resolved,
                faces.tri6.to_vec(),
                faces.quad8.to_vec(),
                face_ids.to_vec(),
            );
        }
    }
    let mut all_faces = faces.tri6.to_vec();
    let mut all_quads = faces.quad8.to_vec();
    let (all_ids, quad_ids) = face_ids.split_at(all_faces.len());
    let (mut all_ids, mut quad_ids) = (all_ids.to_vec(), quad_ids.to_vec());
    let adjacency = face_adjacency(faces);
    let targets = supports
        .fixed_edges
        .iter()
        .map(|edge| Target::Edges(std::slice::from_ref(edge)))
        .chain(
            supports
                .fixed_vertices
                .iter()
                .map(|&vertex| Target::Vertex(vertex)),
        )
        .chain(
            supports
                .fixed_points
                .iter()
                .map(|&point| Target::Point(point)),
        );
    for (target, &radius) in targets.zip(&supports.fixed_radii) {
        let polylines = target_polylines(geometry, 1.0, target);
        if radius <= 0.0 || polylines.is_empty() || polylines.iter().any(Vec::is_empty) {
            continue;
        }
        let seeds = target_seeds(nodes, faces, locks, geometry, 1.0, target);
        let active = region_faces(
            nodes,
            faces,
            &adjacency,
            &seeds,
            &polylines,
            radius,
            &|_| true,
        );
        for (face, _) in faces.iter().zip(active).filter(|(_, active)| *active) {
            resolved.fixed_nodes.extend(face.iter().filter(|&&node| {
                face_within(nodes, face, &polylines, radius)
                    || within(&polylines, radius, nodes[node as usize])
            }));
        }
    }
    let points = supports
        .rest_points
        .iter()
        .map(|point| (point, false))
        .chain(supports.lift_points.iter().map(|point| (point, true)));
    for (index, (point, lift)) in points.enumerate() {
        let id = u32::MAX - 1 - index as u32;
        if lift {
            resolved.lift_faces.push(id);
        } else {
            resolved.rests_on_faces.push(id);
        }
        let target = Target::Point(point.point);
        let polylines = target_polylines(None, 1.0, target);
        let seeds = target_seeds(nodes, faces, locks, None, 1.0, target);
        let Some(seed) = seeds.iter().position(|&seed| seed) else {
            continue;
        };
        let region = if point.radius > 0.0 {
            region_faces(
                nodes,
                faces,
                &adjacency,
                &seeds,
                &polylines,
                point.radius,
                &|index| {
                    face_ids[index] == face_ids[seed]
                        && face_within(nodes, &faces[index], &polylines, point.radius)
                },
            )
        } else {
            Vec::new()
        };
        if region.iter().any(|&active| active) {
            for (face, _) in faces.iter().zip(region).filter(|(_, active)| *active) {
                if let Ok(quad) = face.try_into() {
                    all_quads.push(quad);
                    quad_ids.push(id);
                } else {
                    all_faces.push(face.try_into().expect("a face has 6 or 8 nodes"));
                    all_ids.push(id);
                }
            }
        } else if let Some(node) = nearest_node(nodes, faces, point.point) {
            all_faces.push([node; 6]);
            all_ids.push(id);
            resolved.point_normals.push((id, unit(point.normal)));
        }
    }
    all_ids.extend(quad_ids);
    (resolved, all_faces, all_quads, all_ids)
}

/// The fixed nodes, the rest face ids and the normals of each node on each rest face.
pub(crate) type SupportData = (Vec<bool>, Vec<u32>, Vec<Vec<Vec<Point>>>);

pub(crate) fn support_data(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> SupportData {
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
    for &point in &supports.fixed_points {
        if let Some(node) = nearest_node(nodes, faces, point) {
            fixed[node as usize] = true;
        }
    }
    for &node in &supports.fixed_nodes {
        fixed[node as usize] = true;
    }

    let mut rest_faces = supports.rests_on_faces.clone();
    rest_faces.sort_unstable();
    rest_faces.dedup();
    let mut normals: Vec<Vec<Vec<Point>>> = vec![vec![Vec::new(); rest_faces.len()]; nodes.len()];
    for (face, &id) in faces.iter().zip(face_ids) {
        let Ok(slot) = rest_faces.binary_search(&id) else {
            continue;
        };
        let lift = supports.lift_faces.contains(&id);
        if let Some(&(_, normal)) = supports
            .point_normals
            .iter()
            .find(|(point, _)| *point == id)
        {
            normals[face[0] as usize][slot].push(normal);
            continue;
        }
        let positions: Vec<Point> = face.iter().map(|&node| nodes[node as usize]).collect();
        let mut area = 0.0;
        let (points, weights) = face_quadrature(face.len());
        for (&natural, weight) in points.iter().zip(weights) {
            let (_, derivatives) = face_shape(face.len(), natural);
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
            let (_, derivatives) = face_shape(face.len(), face_natural(face.len(), local));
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
                // A lift face has one contact state for each node, so its normals stay in one sum.
                let group = groups.iter().position(|sum| {
                    lift || dot(unit(*sum), normal) >= FACE_ANGLE_DEG.to_radians().cos()
                });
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

    if !supports.deformed.is_empty() {
        let undeformed = normals.clone();
        for (slot, &id) in rest_faces.iter().enumerate() {
            if !supports.lift_faces.contains(&id)
                || supports.point_normals.iter().any(|(point, _)| *point == id)
            {
                continue;
            }
            let wall = Mesh {
                vertices: nodes.to_vec(),
                triangles: faces
                    .iter()
                    .zip(face_ids)
                    .filter(|(_, face_id)| **face_id == id)
                    .flat_map(|(face, _)| {
                        let c = corners(face);
                        (1..c.len() - 1).map(move |k| [c[0], c[k], c[k + 1]])
                    })
                    .collect(),
            };
            if wall.triangles.is_empty() {
                continue;
            }
            let bvh = Bvh::new(&wall);
            for (node, normals) in normals.iter_mut().enumerate() {
                if normals[slot].is_empty() {
                    continue;
                }
                let (_, nearest, triangle) = bvh.closest(&wall, supports.deformed[node]);
                let triangle = wall.triangles[triangle as usize];
                let mut normal = [0.0; 3];
                for (vertex, weight) in
                    triangle
                        .iter()
                        .zip(barycentric(&wall.vertices, triangle, nearest))
                {
                    for sum in &undeformed[*vertex as usize][slot] {
                        let vertex_normal = unit(*sum);
                        for component in 0..3 {
                            normal[component] += weight * vertex_normal[component];
                        }
                    }
                }
                normals[slot] = vec![normal];
            }
        }
    }

    (fixed, rest_faces, normals)
}

/// [`support_data`] with the lift faces also as rest faces. The slots are the ones of
/// [`contact_slots`].
pub(crate) fn contact_data(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> SupportData {
    let mut current = supports.clone();
    current
        .rests_on_faces
        .extend(supports.lift_faces.iter().copied());
    support_data(nodes, faces, face_ids, locks, geometry, &current)
}

/// The constraint directions of each node from `data`. With `active`, a lift slot holds a node
/// only where `active` is set.
pub(crate) fn selected_constraints(
    nodes: &[Point],
    supports: &Supports,
    (fixed, rest_faces, normals): &SupportData,
    active: Option<&[Vec<bool>]>,
) -> Vec<Vec<Point>> {
    let mut set: Vec<Option<&Displacement>> = vec![None; nodes.len()];
    for item in &supports.displacements {
        for &node in &item.nodes {
            set[node as usize] = Some(item);
        }
    }
    let mut constraints = Vec::with_capacity(nodes.len());
    for node in 0..nodes.len() {
        if fixed[node] || set[node].is_some_and(|item| item.fixed) {
            constraints.push(vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
            continue;
        }
        let mut basis: Vec<Point> = set[node]
            .map(|item| vec![unit(item.value)])
            .unwrap_or_default();
        for (slot, directions) in normals[node].iter().enumerate() {
            if active.is_some_and(|active| !active[node][slot])
                && supports.lift_faces.contains(&rest_faces[slot])
            {
                continue;
            }
            for normal in directions {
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
        }
        constraints.push(basis);
    }
    constraints
}

pub(crate) fn constraints(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> Vec<Vec<Point>> {
    let data = support_data(nodes, faces, face_ids, locks, geometry, supports);
    selected_constraints(nodes, supports, &data, None)
}

pub(crate) fn project_constraints(constraints: &[Vec<Point>]) -> Vec<[[f64; 3]; 3]> {
    let projectors: Vec<_> = (0..constraints.len()).map(|_| OnceLock::new()).collect();
    for_chunks(constraints.len(), 4096, |range| {
        for node in range {
            let basis = &constraints[node];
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
            projectors[node]
                .set(projector)
                .expect("each node is set once");
        }
    });
    projectors
        .into_iter()
        .map(|projector| projector.into_inner().expect("each node is set once"))
        .collect()
}

pub fn projectors(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    supports: &Supports,
) -> Vec<[[f64; 3]; 3]> {
    project_constraints(&constraints(
        nodes, faces, face_ids, locks, geometry, supports,
    ))
}

/// Gap and normal force of each lift face. `data` is the [`contact_data`] of the faces.
pub(crate) fn contact_values(
    nodes: &[Point],
    faces: Faces<'_>,
    face_ids: &[u32],
    supports: &Supports,
    (_, slots, normals): &SupportData,
    displacement: &[f64],
    reaction: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let values: Vec<_> = (0..faces.len()).map(|_| OnceLock::new()).collect();
    for_chunks(faces.len(), 4096, |range| {
        for index in range {
            let face = &faces[index];
            let id = face_ids[index];
            let mut gap = 0.0;
            let mut force = 0.0;
            if supports.lift_faces.contains(&id)
                && let Ok(slot) = slots.binary_search(&id)
            {
                let positions: Vec<Point> = face.iter().map(|&n| nodes[n as usize]).collect();
                let (shape, derivatives) = face_shape(face.len(), face_center(face.len()));
                let mut tangents = [[0.0; 3]; 2];
                for (position, derivative) in positions.iter().zip(derivatives) {
                    for coordinate in 0..2 {
                        for component in 0..3 {
                            tangents[coordinate][component] +=
                                position[component] * derivative[coordinate];
                        }
                    }
                }
                let normal = supports
                    .point_normals
                    .iter()
                    .find(|(point, _)| *point == id)
                    .map_or_else(|| cross(tangents[0], tangents[1]), |&(_, normal)| normal);
                if dot(normal, normal) != 0.0 {
                    let normal = unit(normal);
                    let mut center = [0.0; 3];
                    for (local, &node) in face.iter().enumerate() {
                        let node = node as usize;
                        for component in 0..3 {
                            center[component] += shape[local] * displacement[3 * node + component];
                        }
                        let reaction = [
                            reaction[3 * node],
                            reaction[3 * node + 1],
                            reaction[3 * node + 2],
                        ];
                        for normal in &normals[node][slot] {
                            force -= dot(reaction, unit(*normal));
                        }
                    }
                    gap = dot(center, normal);
                }
            }
            values[index]
                .set((gap, force))
                .expect("each face is set once");
        }
    });
    values
        .into_iter()
        .map(|value| value.into_inner().expect("each face is set once"))
        .unzip()
}

/// Ids of the slots of [`nodal_contact_values`] and of the active state of
/// [`selected_constraints`].
pub(crate) fn contact_slots(supports: &Supports) -> Vec<u32> {
    let mut ids = supports.rests_on_faces.clone();
    ids.extend(&supports.lift_faces);
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Multipliers `λ` of a node reaction `r = -Σ λ n` on the unit normals `n` that hold the node.
/// A normal that is parallel to the normals before it gets zero.
fn multipliers(normals: &[Point], reaction: Point) -> Vec<f64> {
    let count = normals.len();
    let mut rows: Vec<Vec<f64>> = normals
        .iter()
        .map(|normal| {
            let mut row: Vec<f64> = normals.iter().map(|other| dot(*normal, *other)).collect();
            row.push(-dot(reaction, *normal));
            row
        })
        .collect();
    for column in 0..count {
        if rows[column][column] < 1e-12 {
            continue;
        }
        for row in 0..count {
            if row != column {
                let factor = rows[row][column] / rows[column][column];
                for index in column..=count {
                    rows[row][index] -= factor * rows[column][index];
                }
            }
        }
    }
    (0..count)
        .map(|row| {
            if rows[row][row] < 1e-12 {
                0.0
            } else {
                rows[row][count] / rows[row][row]
            }
        })
        .collect()
}

/// Gap and normal force of each node on each slot of [`contact_slots`]. The gap is for the lift
/// slots only. The forces are on the slots that hold the node: the "Resting" slots and the lift
/// slots that `active` sets.
pub(crate) fn nodal_contact_values(
    nodes: &[Point],
    supports: &Supports,
    (fixed, rest_faces, normals): &SupportData,
    displacement: &[f64],
    reaction: &[f64],
    active: &[Vec<bool>],
) -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
    let values: Vec<_> = (0..nodes.len()).map(|_| OnceLock::new()).collect();
    for_chunks(nodes.len(), 4096, |range| {
        for node in range {
            let mut gaps = vec![0.0; rest_faces.len()];
            let mut forces = vec![0.0; rest_faces.len()];
            if !fixed[node] {
                let displacement =
                    std::array::from_fn(|component| displacement[3 * node + component]);
                let reaction = std::array::from_fn(|component| reaction[3 * node + component]);
                let mut held = Vec::new();
                for (slot, directions) in normals[node].iter().enumerate() {
                    let lift = supports.lift_faces.contains(&rest_faces[slot]);
                    for normal in directions
                        .iter()
                        .filter(|normal| dot(**normal, **normal) > 0.0)
                    {
                        let normal = unit(*normal);
                        if lift {
                            gaps[slot] = dot(displacement, normal);
                        }
                        if !lift || active[node][slot] {
                            held.push((slot, normal));
                        }
                    }
                }
                let (slots, directions): (Vec<usize>, Vec<Point>) = held.into_iter().unzip();
                for (slot, force) in slots.into_iter().zip(multipliers(&directions, reaction)) {
                    forces[slot] = force;
                }
            }
            values[node]
                .set((gaps, forces))
                .expect("each node is set once");
        }
    });
    values
        .into_iter()
        .map(|value| value.into_inner().expect("each node is set once"))
        .unzip()
}

pub(crate) fn rigid_body_held(nodes: &[Point], constraints: &[Vec<Point>]) -> bool {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for point in nodes {
        for component in 0..3 {
            lo[component] = lo[component].min(point[component]);
            hi[component] = hi[component].max(point[component]);
        }
    }
    let center: Point = std::array::from_fn(|component| 0.5 * (lo[component] + hi[component]));
    let diagonal = (0..3)
        .map(|component| (hi[component] - lo[component]).powi(2))
        .sum::<f64>()
        .sqrt();
    let scale = if diagonal.is_finite() && diagonal > 0.0 {
        diagonal
    } else {
        1.0
    };
    let mut matrix = [[0.0; 6]; 6];
    for (point, directions) in nodes.iter().zip(constraints) {
        for &direction in directions {
            let r = [
                point[0] - center[0],
                point[1] - center[1],
                point[2] - center[2],
            ];
            let moment = cross(r, direction);
            let row = [
                direction[0],
                direction[1],
                direction[2],
                moment[0],
                moment[1],
                moment[2],
            ];
            for i in 0..6 {
                for j in 0..6 {
                    matrix[i][j] += row[i] * row[j] / scale.powi(2);
                }
            }
        }
    }
    for _ in 0..100 {
        let size = (0..6).map(|i| matrix[i][i].abs()).fold(0.0, f64::max);
        let mut largest_off_diagonal = 0.0_f64;
        for p in 0..5 {
            for q in p + 1..6 {
                let pq = matrix[p][q];
                largest_off_diagonal = largest_off_diagonal.max(pq.abs());
                if size == 0.0 || pq.abs() <= size * 1e-15 {
                    continue;
                }
                let pp = matrix[p][p];
                let qq = matrix[q][q];
                let tau = (qq - pp) / (2.0 * pq);
                let t =
                    if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + (1.0 + tau * tau).sqrt());
                let c = 1.0 / (1.0 + t * t).sqrt();
                let s = t * c;
                matrix[p][p] = pp - t * pq;
                matrix[q][q] = qq + t * pq;
                matrix[p][q] = 0.0;
                matrix[q][p] = 0.0;
                for k in 0..6 {
                    if k != p && k != q {
                        let kp = matrix[k][p];
                        let kq = matrix[k][q];
                        matrix[k][p] = c * kp - s * kq;
                        matrix[p][k] = matrix[k][p];
                        matrix[k][q] = s * kp + c * kq;
                        matrix[q][k] = matrix[k][q];
                    }
                }
            }
        }
        if size == 0.0 || largest_off_diagonal <= size * 1e-15 {
            break;
        }
    }
    let largest = (0..6).map(|i| matrix[i][i]).fold(0.0, f64::max);
    let smallest = (0..6).map(|i| matrix[i][i]).fold(f64::INFINITY, f64::min);
    let ratio = if largest > 0.0 {
        smallest / largest
    } else {
        0.0
    };
    ratio.is_finite() && ratio > 1e-10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lifted_node_of_a_touching_lift_face_goes_to_the_other_items() {
        let supports = Supports {
            lift_faces: vec![1],
            item_supports: vec![(Vec::new(), vec![1]), (vec![0], Vec::new())],
            ..Supports::default()
        };
        let mut nodal = vec![vec![true]; 6];
        nodal[0][0] = false;
        let (_, reactions) = supports.reactions(
            Faces::tri6(&[[0, 1, 2, 3, 4, 5]]),
            &[1],
            &nodal,
            &[],
            &[0.0, 0.0, 1.0].repeat(6),
            &[[[0.0; 3]; 3]; 6],
        );
        assert_eq!(reactions, vec![[0.0, 0.0, 5.0], [0.0, 0.0, 1.0]]);
    }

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
            Faces::tri6(&[[0, 1, 2, 3, 4, 5]]),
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
        let p = projectors(
            &nodes,
            Faces::tri6(&faces),
            &[0, 1],
            &[Lock::Free; 9],
            None,
            &supports,
        );
        close(p[0], [[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
    }

    #[test]
    fn sharp_edge_inside_one_face_holds_each_rest_side_and_one_lift_normal() {
        let (nodes, faces) = perpendicular_faces();
        let rest = Supports {
            rests_on_faces: vec![0],
            ..Supports::default()
        };
        let p = projectors(
            &nodes,
            Faces::tri6(&faces),
            &[0, 0],
            &[Lock::Free; 9],
            None,
            &rest,
        );
        close(p[0], [[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
        let lift = Supports {
            lift_faces: vec![0],
            ..Supports::default()
        };
        let active = vec![vec![true]; nodes.len()];
        let data = contact_data(
            &nodes,
            Faces::tri6(&faces),
            &[0, 0],
            &[Lock::Free; 9],
            None,
            &lift,
        );
        let held = selected_constraints(&nodes, &lift, &data, Some(&active));
        assert_eq!(held[0].len(), 1);
    }

    #[cfg(feature = "threads")]
    #[test]
    fn parallel_contact_and_projectors_are_identical_with_one_four_and_eight_threads() {
        let mut nodes = Vec::new();
        let mut faces = Vec::new();
        for index in 0..20_000 {
            let base = nodes.len() as u32;
            let x = 2.0 * index as f64;
            nodes.extend([
                [x, 0.0, 0.0],
                [x + 1.0, 0.0, 0.0],
                [x, 1.0, 0.0],
                [x + 0.5, 0.0, 0.0],
                [x + 0.5, 0.5, 0.0],
                [x, 0.5, 0.0],
            ]);
            faces.push(std::array::from_fn(|local| base + local as u32));
        }
        let face_ids = vec![0; faces.len()];
        let displacement: Vec<_> = (0..nodes.len())
            .flat_map(|node| {
                [
                    0.0001 * (node % 7) as f64,
                    -0.0002 * (node % 5) as f64,
                    0.0003 * (node % 3) as f64,
                ]
            })
            .collect();
        let reaction: Vec<_> = (0..nodes.len())
            .flat_map(|node| {
                [
                    0.1 * (node % 11) as f64,
                    -0.2 * (node % 13) as f64,
                    0.3 * (node % 17) as f64,
                ]
            })
            .collect();
        let supports = Supports {
            rests_on_faces: vec![0],
            lift_faces: vec![0],
            ..Supports::default()
        };
        let directions = constraints(&nodes, Faces::tri6(&faces), &face_ids, &[], None, &supports);
        let data = contact_data(&nodes, Faces::tri6(&faces), &face_ids, &[], None, &supports);
        let run = || {
            let contact = contact_values(
                &nodes,
                Faces::tri6(&faces),
                &face_ids,
                &supports,
                &data,
                &displacement,
                &reaction,
            );
            (contact, project_constraints(&directions))
        };
        let serial = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap()
            .install(run);
        for threads in [4, 8] {
            let actual = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(run);
            assert_eq!(actual, serial);
        }
    }

    #[test]
    fn fixed_wins_over_rests_on() {
        let (nodes, faces) = perpendicular_faces();
        let supports = Supports {
            fixed_faces: vec![0],
            rests_on_faces: vec![0, 1],
            ..Supports::default()
        };
        let p = projectors(
            &nodes,
            Faces::tri6(&faces),
            &[0, 1],
            &[Lock::Free; 9],
            None,
            &supports,
        );
        close(p[0], [[0.0; 3]; 3]);
    }
}
