//! Shape optimization with holes, docs/design/0046-optimize.md.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use crate::fem::assembly::{assemble_scaled, cell_energies};
use crate::fem::model::loads::{Load, load_vector, within};
use crate::fem::model::supports::{Supports, projectors, resolve};
use crate::fem::{Faces, contact};
use crate::geometry::bvh::Bvh;
use crate::geometry::level_set::{
    TetSplit, clean, cuts, extract, labelled_geometry, smooth, split_cells, tet_volume,
};
use crate::geometry::simplify::{merge, root};
use crate::geometry::{Edge, Geometry, Vertex, dot, sub};
use crate::io::stl::Mesh;
use crate::mesh::surface::imprint::BOUNDARY_SPACING;
use crate::mesh::{Constraints, Lock, Point, Zone};

const VOID_STIFFNESS: f64 = 1e-6;
const SHRINK: f64 = 0.97;
/// The relative change of the smallest compliance of the last 5 iterations from the 5 before, at
/// the end.
const SETTLED: f64 = 2e-2;
const MAX_ITERATIONS: usize = 60;
/// A compliance above this factor times the compliance of the iteration before shows a lost load
/// path.
const JUMP: f64 = 3.0;
/// The iteration count with no volume decrease above the target that stops the optimization.
const STALL: usize = 5;
const SMOOTHING_STEPS: usize = 50;
const BISECTION_STEPS: usize = 30;
/// Relative residual of the phase 1 solves.
const SOLVE_TOLERANCE: f64 = 1e-3;
/// The iteration limit of each phase 1 solve.
const SOLVE_ITERATIONS: usize = 2000;
/// Barycentric centres of the 8 equal parts of a tetrahedron: the 4 corner tetrahedra, then the 4
/// tetrahedra of the inner octahedron around its diagonal from the midpoint of edge 02 to the
/// midpoint of edge 13.
// Ceiling: 8 samples give a volume step of 1/8 of a linear tetrahedron. Upgrade: a finer lattice.
const SAMPLES: [[f64; 4]; 8] = [
    [0.625, 0.125, 0.125, 0.125],
    [0.125, 0.625, 0.125, 0.125],
    [0.125, 0.125, 0.625, 0.125],
    [0.125, 0.125, 0.125, 0.625],
    [0.25, 0.375, 0.25, 0.125],
    [0.125, 0.25, 0.375, 0.25],
    [0.25, 0.125, 0.25, 0.375],
    [0.375, 0.25, 0.125, 0.25],
];
/// The radius of the opening and the closing of the part, as a fraction of the filter radius.
const OPENING: f64 = 0.5;
/// The filter radius and the skin thickness above the walls, as factors of the local size.
const RADIUS: f64 = 1.35;
const SKIN: f64 = 0.5;
/// The Jacobi steps that smooth the local size.
const SIZE_SMOOTHING: usize = 10;
/// The correction steps of the start field of a run from a given shape.
const START_STEPS: usize = 10;

/// A mesh of quadratic tetrahedra in part units: the nodes, the tetrahedra and the boundary faces.
pub struct CellMesh {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 10]>,
    pub faces: Vec<[u32; 6]>,
    pub face_ids: Vec<u32>,
}

/// A mirror plane in part units: a point on it and its unit normal.
pub struct Plane {
    pub point: Point,
    pub normal: Point,
}

impl Plane {
    fn mirror(&self, p: Point) -> Point {
        let along = 2.0 * dot(sub(p, self.point), self.normal);
        std::array::from_fn(|axis| p[axis] - along * self.normal[axis])
    }
}

/// The solid volume in each tetrahedron and the sum, and the physical field that gives them.
struct Solid {
    volumes: Vec<f64>,
    total: f64,
    field: Vec<f64>,
}

/// Points in cubes of side `size`.
struct Grid {
    size: f64,
    cubes: HashMap<[i64; 3], Vec<u32>>,
}

impl Grid {
    fn new(points: &[Point], size: f64) -> Self {
        let mut cubes: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (index, &point) in points.iter().enumerate() {
            cubes
                .entry(point.map(|value| (value / size).floor() as i64))
                .or_default()
                .push(index as u32);
        }
        Self { size, cubes }
    }

    /// The indices of the points in the cubes that can hold a point nearer than `reach` to
    /// `point`.
    fn near(&self, point: Point, reach: f64) -> impl Iterator<Item = u32> + '_ {
        let k = (reach / self.size).ceil().max(1.0) as i64;
        let side = 2 * k + 1;
        let [x, y, z] = point.map(|value| (value / self.size).floor() as i64);
        (0..side.pow(3)).flat_map(move |n| {
            let key = [
                x + n % side - k,
                y + n / side % side - k,
                z + n / (side * side) - k,
            ];
            self.cubes.get(&key).into_iter().flatten().copied()
        })
    }
}

/// The edges of the tetrahedra `tets`, each once.
fn edges(tets: &[[u32; 4]]) -> BTreeSet<[u32; 2]> {
    tets.iter()
        .flat_map(|tet| {
            (0..4).flat_map(move |i| {
                (i + 1..4).map(move |j| [tet[i].min(tet[j]), tet[i].max(tet[j])])
            })
        })
        .collect()
}

/// The local element size at each node of `tets`: the mean length of the edges at the node, then
/// `SIZE_SMOOTHING` Jacobi steps (the mean of the node and its edge neighbours).
fn local_sizes(nodes: &[Point], edges: &BTreeSet<[u32; 2]>) -> Vec<f64> {
    let mut sum = vec![0.0; nodes.len()];
    let mut count = vec![0.0; nodes.len()];
    for &[a, b] in edges {
        let length = distance(nodes[a as usize], nodes[b as usize]);
        for node in [a, b] {
            sum[node as usize] += length;
            count[node as usize] += 1.0;
        }
    }
    let mut sizes: Vec<f64> = sum
        .iter()
        .zip(&count)
        .map(|(s, &c)| if c > 0.0 { s / c } else { 0.0 })
        .collect();
    for _ in 0..SIZE_SMOOTHING {
        let mut next = sizes.clone();
        for &[a, b] in edges {
            next[a as usize] += sizes[b as usize];
            next[b as usize] += sizes[a as usize];
        }
        sizes = next
            .iter()
            .zip(&count)
            .map(|(s, c)| s / (c + 1.0))
            .collect();
    }
    sizes
}

fn distance(a: Point, b: Point) -> f64 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn centre(corners: [Point; 4]) -> Point {
    std::array::from_fn(|axis| corners.iter().map(|corner| corner[axis]).sum::<f64>() / 4.0)
}

/// The barycentric coordinates of `p` in the tetrahedron `corners`.
fn barycentric(corners: [Point; 4], p: Point) -> [f64; 4] {
    let total = tet_volume(corners);
    std::array::from_fn(|k| {
        let mut moved = corners;
        moved[k] = p;
        tet_volume(moved) / total
    })
}

/// Whether a node with a load is only in groups of solid cells with no supported node. The cells
/// of a group share faces (`pairs`): a joint through a node or an edge is a hinge, which only the
/// void material holds.
fn lost_load_path(
    tets: &[[u32; 10]],
    pairs: &[[u32; 2]],
    solid: &[bool],
    loaded: &[bool],
    supported: &[bool],
) -> bool {
    let mut parent: Vec<u32> = (0..tets.len() as u32).collect();
    for &[a, b] in pairs {
        if solid[a as usize] && solid[b as usize] {
            merge(&mut parent, a, b);
        }
    }
    let cells = || (0..tets.len()).filter(|&cell| solid[cell]);
    let mut held = vec![false; tets.len()];
    for cell in cells() {
        if tets[cell].iter().any(|&node| supported[node as usize]) {
            held[root(&mut parent, cell as u32) as usize] = true;
        }
    }
    let mut carried = vec![None; loaded.len()];
    for cell in cells() {
        let held = held[root(&mut parent, cell as u32) as usize];
        for &node in &tets[cell] {
            *carried[node as usize].get_or_insert(false) |= held;
        }
    }
    loaded
        .iter()
        .zip(&carried)
        .any(|(&loaded, &carried)| loaded && carried == Some(false))
}

/// The design state of an optimization.
pub struct Design {
    mesh: CellMesh,
    /// The nodes in the solve units.
    scaled: Vec<Point>,
    /// The geometry of the solve in the solve units.
    geometry: Geometry,
    split: TetSplit,
    volumes: Vec<f64>,
    centres: Vec<Point>,
    corners: Vec<u32>,
    is_corner: Vec<bool>,
    /// The pairs of cells with a shared face.
    pairs: Vec<[u32; 2]>,
    /// The nodes with a load more than `1e-9` times the largest, without the weight.
    loaded: Vec<bool>,
    /// The nodes of a support or a contact.
    supported: Vec<bool>,
    /// The boundary triangles of the design mesh.
    boundary: Mesh,
    boundary_depth: Vec<f64>,
    /// For each corner node, the corner nodes nearer than its filter radius with the weights of
    /// the field smoothing.
    neighbours: Vec<Vec<(u32, f64)>>,
    /// The linear tetrahedron and the barycentric coordinates of the mirror point of each corner
    /// node, if there is a mirror plane and the mirror point is in the design mesh.
    mirrors: Vec<Option<([u32; 4], [f64; 4])>>,
    psi: Vec<f64>,
    /// The nodes nearer than the skin thickness to a seed: `ψ = 1` stays.
    frozen: Vec<bool>,
    /// The smallest physical field at each node: the skin thickness minus the distance to the
    /// nearest seed.
    kept: Vec<f64>,
    filtered: Option<Vec<f64>>,
    load: Vec<f64>,
    supports: Supports,
    d: [[f64; 6]; 6],
    /// The filter radius at each node.
    radius: Vec<f64>,
    /// The radius of the opening and the closing of the part at each node.
    opening: Vec<f64>,
    target: f64,
    /// The solid volume at the start.
    volume: f64,
    face_count: usize,
}

/// The settings of an optimization in part units.
pub struct Settings {
    pub volume_fraction: f64,
    /// The smallest filter radius.
    pub min_radius: f64,
    /// The skin thickness at a local size of 0.
    pub wall: f64,
    /// Face ids, edge ids and vertex ids of the features that keep the material near them.
    pub frozen: [Vec<u32>; 3],
    pub plane: Option<Plane>,
    /// The points and the zones of the supports and the loads in the design mesh, which keep the
    /// material near them.
    pub constraints: Constraints,
}

impl Design {
    /// `d`: the stiffness of the solid material.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mesh: CellMesh,
        scale: f64,
        geometry: Geometry,
        supports: Supports,
        loads: &[Load],
        load: Vec<f64>,
        d: [[f64; 6]; 6],
        settings: Settings,
        face_count: usize,
    ) -> Self {
        let scaled: Vec<Point> = mesh
            .nodes
            .iter()
            .map(|point| point.map(|value| scale * value))
            .collect();
        let split = split_cells(&mesh.tets, &mesh.faces, &mesh.face_ids);
        let corners_of = |tet: &[u32; 4]| tet.map(|node| mesh.nodes[node as usize]);
        let volumes = split
            .tets
            .iter()
            .map(|tet| tet_volume(corners_of(tet)).abs())
            .collect();
        let centres: Vec<Point> = split
            .tets
            .iter()
            .map(|tet| centre(corners_of(tet)))
            .collect();
        let corners: Vec<u32> = split
            .tets
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let boundary = Mesh {
            vertices: mesh.nodes.clone(),
            triangles: split
                .boundary
                .iter()
                .map(|&(tet, opposite, _)| {
                    let tet = split.tets[tet as usize];
                    std::array::from_fn(|k| tet[(opposite as usize + 1 + k) % 4])
                })
                .collect(),
        };
        let bvh = Bvh::new(&boundary);
        let mut is_corner = vec![false; mesh.nodes.len()];
        for &node in &corners {
            is_corner[node as usize] = true;
        }
        let mut boundary_depth = vec![0.0; mesh.nodes.len()];
        for &node in &corners {
            boundary_depth[node as usize] = bvh.closest(&boundary, mesh.nodes[node as usize]).0;
        }

        let mut seeds: Vec<Point> = Vec::new();
        let faces = Faces::new(&mesh.faces, &[]);
        let forces = load_vector(
            &scaled,
            &[],
            faces,
            &mesh.face_ids,
            &mesh.locks,
            Some(&geometry),
            1.0,
            0.0,
            [0.0; 3],
            loads,
        );
        let (resolved, tri6, quad8, resolved_ids) = resolve(
            &scaled,
            faces,
            &mesh.face_ids,
            &mesh.locks,
            Some(&geometry),
            &supports,
        );
        let projectors = projectors(
            &scaled,
            Faces::new(&tri6, &quad8),
            &resolved_ids,
            &mesh.locks,
            Some(&geometry),
            &resolved,
        );
        let identity = crate::solver::pcg::IDENTITY_BLOCK;
        let [frozen_faces, frozen_edges, frozen_vertices] = settings.frozen;
        let contact_faces: HashSet<u32> = supports
            .contacts
            .iter()
            .flat_map(|contact| contact.faces.iter().chain(&contact.b_faces))
            .copied()
            .collect();
        let contact_locks: HashSet<Lock> = supports
            .contacts
            .iter()
            .flat_map(|contact| {
                (contact.edges.iter().map(|&edge| Lock::Edge(edge)))
                    .chain(contact.vertices.iter().map(|&vertex| Lock::Corner(vertex)))
            })
            .collect();
        let frozen_faces: HashSet<u32> = supports
            .rests_on_faces
            .iter()
            .chain(&supports.lift_faces)
            .chain(&contact_faces)
            .chain(&frozen_faces)
            .copied()
            .collect();
        let frozen_locks: HashSet<Lock> = (frozen_edges.iter().map(|&edge| Lock::Edge(edge)))
            .chain(frozen_vertices.iter().map(|&vertex| Lock::Corner(vertex)))
            .chain(contact_locks.iter().copied())
            .collect();
        let mut supported: Vec<bool> = (0..mesh.nodes.len())
            .map(|node| {
                projectors.get(node).is_some_and(|p| *p != identity)
                    || contact_locks.contains(&mesh.locks[node])
            })
            .collect();
        for node in 0..mesh.nodes.len() {
            if forces[3 * node..3 * node + 3].iter().any(|&f| f != 0.0)
                || supported[node]
                || frozen_locks.contains(&mesh.locks[node])
            {
                seeds.push(mesh.nodes[node]);
            }
        }
        for (face, &id) in faces.iter().zip(&mesh.face_ids) {
            if frozen_faces.contains(&id) {
                seeds.extend(face.iter().map(|&node| mesh.nodes[node as usize]));
            }
            if contact_faces.contains(&id) {
                for &node in face {
                    supported[node as usize] = true;
                }
            }
        }
        for point in supports.rest_points.iter().chain(&supports.lift_points) {
            let at = point.point.map(|value| value / scale);
            seeds.push(at);
            seeds.extend(
                mesh.nodes
                    .iter()
                    .filter(|&&node| distance(node, at) <= point.radius / scale),
            );
        }
        seeds.extend(&settings.constraints.points);
        for zone in &settings.constraints.zones {
            seeds.extend(
                mesh.nodes
                    .iter()
                    .filter(|&&node| within(&zone.polylines, zone.radius, node)),
            );
        }
        let mut mirrors = vec![None; mesh.nodes.len()];
        let edges = edges(&split.tets);
        if let Some(plane) = &settings.plane {
            let reach = edges
                .iter()
                .map(|&[a, b]| distance(mesh.nodes[a as usize], mesh.nodes[b as usize]))
                .fold(0.0, f64::max);
            let grid = Grid::new(&centres, reach);
            for &node in &corners {
                let image = plane.mirror(mesh.nodes[node as usize]);
                mirrors[node as usize] = grid.near(image, reach).find_map(|tet| {
                    let tet = split.tets[tet as usize];
                    let weights = barycentric(tet.map(|n| mesh.nodes[n as usize]), image);
                    weights
                        .iter()
                        .all(|&w| w.is_finite() && w >= -1e-9)
                        .then_some((tet, weights))
                });
            }
        }
        let sizes = local_sizes(&mesh.nodes, &edges);
        let radius: Vec<f64> = sizes
            .iter()
            .map(|&h| settings.min_radius.max(RADIUS * h))
            .collect();
        let skin: Vec<f64> = sizes.iter().map(|&h| settings.wall + SKIN * h).collect();
        let mean = |values: &[f64]| {
            corners.iter().map(|&n| values[n as usize]).sum::<f64>() / corners.len() as f64
        };
        let points: Vec<Point> = corners.iter().map(|&n| mesh.nodes[n as usize]).collect();
        let grid = Grid::new(&points, mean(&radius));
        let neighbours = corners
            .iter()
            .zip(&points)
            .map(|(&node, &p)| {
                let radius = radius[node as usize];
                let near: Vec<(u32, f64)> = grid
                    .near(p, radius)
                    .map(|k| {
                        (
                            corners[k as usize],
                            1.0 - distance(points[k as usize], p) / radius,
                        )
                    })
                    .filter(|&(_, weight)| weight > 0.0)
                    .collect();
                let total: f64 = near.iter().map(|(_, weight)| weight).sum();
                near.into_iter()
                    .map(|(n, weight)| (n, weight / total))
                    .collect()
            })
            .collect();
        let grid = Grid::new(&seeds, mean(&skin));
        let mut kept = vec![f64::NEG_INFINITY; mesh.nodes.len()];
        for &node in &corners {
            let (p, skin) = (mesh.nodes[node as usize], skin[node as usize]);
            kept[node as usize] = grid
                .near(p, skin)
                .map(|seed| skin - distance(seeds[seed as usize], p))
                .fold(f64::NEG_INFINITY, f64::max);
        }
        let frozen = kept.iter().map(|&value| value > 0.0).collect();
        let norms: Vec<f64> = (forces.chunks(3))
            .map(|f| f.iter().map(|value| value * value).sum::<f64>().sqrt())
            .collect();
        let largest = norms.iter().copied().fold(0.0, f64::max);
        let mut first = HashMap::new();
        let mut pairs = Vec::new();
        for (cell, tet) in split.tets.iter().enumerate() {
            for opposite in 0..4 {
                let mut face: [u32; 3] = std::array::from_fn(|k| tet[(opposite + 1 + k) % 4]);
                face.sort_unstable();
                if let Some(other) = first.insert(face, cell as u32) {
                    pairs.push([other, cell as u32]);
                }
            }
        }
        Self {
            psi: vec![1.0; mesh.nodes.len()],
            scaled,
            geometry,
            split,
            volumes,
            centres,
            corners,
            is_corner,
            pairs,
            loaded: norms.iter().map(|&norm| norm > 1e-9 * largest).collect(),
            supported,
            boundary,
            boundary_depth,
            neighbours,
            mirrors,
            frozen,
            kept,
            filtered: None,
            load,
            supports: Supports {
                linear_tolerance: Some(SOLVE_TOLERANCE),
                linear_iterations: Some(SOLVE_ITERATIONS),
                ..supports
            },
            d,
            opening: radius.iter().map(|r| OPENING * r).collect(),
            radius,
            target: settings.volume_fraction,
            volume: 0.0,
            face_count,
            mesh,
        }
    }

    /// The signed distance of each corner node to the surface `field = 0`, positive where
    /// `field > 0`, from `-bound` to `bound` of the node.
    fn signed_distance(&self, field: &[f64], bound: &[f64]) -> Vec<f64> {
        let cuts = cuts(&self.mesh.nodes, &self.split, field);
        let mut distance: Vec<f64> = field
            .iter()
            .zip(bound)
            .map(|(&value, bound)| bound.copysign(value))
            .collect();
        if cuts.triangles.is_empty() {
            return distance;
        }
        let bvh = Bvh::new(&cuts);
        crate::util::par::for_chunks_mut(&mut distance, 256, |start, chunk| {
            for (offset, value) in chunk.iter_mut().enumerate() {
                let node = start + offset;
                if self.is_corner[node] {
                    let bound = bound[node];
                    let found = bvh
                        .closest_below(&cuts, self.mesh.nodes[node], bound * bound)
                        .0;
                    *value = found
                        .min(bound)
                        .copysign(if field[node] > 0.0 { 1.0 } else { -1.0 });
                }
            }
        });
        distance
    }

    /// The field of the part that `ψ` gives: the signed distance to the surface `ψ = 0`, smoothed
    /// over the corner nodes nearer than the filter radius with the weight `1 - distance / R`,
    /// then a morphological opening and closing with the radius `r`: members thinner than `2r`
    /// and gaps narrower than `2r` go away. The value is the signed distance to the surface near
    /// it. Then material nearer than `r` to the original boundary is removed by `r - depth`, so
    /// that a new surface meets the original boundary at about 135° and not at a thin wedge. The
    /// skin stays: the field is at least the skin thickness minus the distance to the nearest
    /// seed.
    fn physical(&self, psi: &[f64]) -> Vec<f64> {
        let r = &self.opening;
        let bound: Vec<f64> = r.iter().map(|r| 3.0 * r).collect();
        let bound = &bound[..];
        let shift = |field: Vec<f64>, sign: f64| -> Vec<f64> {
            field
                .into_iter()
                .zip(r)
                .map(|(value, r)| value + sign * r)
                .collect()
        };
        let distance = self.signed_distance(psi, bound);
        let mut smoothed = distance.clone();
        for (&node, near) in self.corners.iter().zip(&self.neighbours) {
            smoothed[node as usize] = near
                .iter()
                .map(|&(n, weight)| weight * distance[n as usize])
                .sum();
        }
        let eroded = shift(self.signed_distance(&smoothed, bound), -1.0);
        let opened = shift(self.signed_distance(&eroded, bound), 1.0);
        let mut closed = shift(self.signed_distance(&shift(opened, 1.0), bound), -1.0);
        for (((value, &kept), &depth), &r) in closed
            .iter_mut()
            .zip(&self.kept)
            .zip(&self.boundary_depth)
            .zip(r)
        {
            *value = (*value - (r - depth).max(0.0)).max(kept);
        }
        closed
    }

    /// The solid volume of each cell for the physical field of `psi`.
    fn solid(&self, psi: &[f64]) -> Solid {
        let field = self.physical(psi);
        let psi = &field[..];
        let volumes: Vec<f64> = self
            .split
            .tets
            .iter()
            .zip(&self.volumes)
            .map(|(tet, &volume)| {
                match tet.iter().filter(|&&node| psi[node as usize] > 0.0).count() {
                    0 => 0.0,
                    4 => volume,
                    _ => {
                        let samples = SAMPLES.iter().filter(|weights| {
                            tet.iter()
                                .zip(*weights)
                                .map(|(&node, weight)| weight * psi[node as usize])
                                .sum::<f64>()
                                > 0.0
                        });
                        volume * samples.count() as f64 / SAMPLES.len() as f64
                    }
                }
            })
            .collect();
        Solid {
            total: volumes.iter().sum(),
            volumes,
            field,
        }
    }

    /// Whether a loaded node of a solid cell has no path through the solid cells to a support.
    fn lost_load_path(&self, solid: &Solid) -> bool {
        let solid: Vec<bool> = (solid.volumes.iter().zip(&self.volumes))
            .map(|(solid, volume)| *solid > 1e-9 * volume)
            .collect();
        lost_load_path(
            &self.mesh.tets,
            &self.pairs,
            &solid,
            &self.loaded,
            &self.supported,
        )
    }

    /// Solves `K(ψ) u = f` and returns `u` and the energy of each cell with the solid material.
    fn solve(
        &self,
        solid: &Solid,
        initial: Option<&[f64]>,
    ) -> Result<(Vec<f64>, Vec<f64>), String> {
        let factors: Vec<f64> = solid
            .volumes
            .iter()
            .zip(&self.volumes)
            .map(|(solid, volume)| (solid + VOID_STIFFNESS * (volume - solid)) / volume)
            .collect();
        let mesh = &self.mesh;
        let matrix = assemble_scaled(&self.scaled, &mesh.tets, &self.d, &factors);
        let solution = crate::util::par::block_on(contact::solve_mixed(
            &self.scaled,
            &mesh.tets,
            &[],
            &[],
            Faces::new(&mesh.faces, &[]),
            &mesh.face_ids,
            &mesh.locks,
            Some(&self.geometry),
            matrix,
            &self.load,
            &self.supports,
            &mut |_, _, _, _| {},
            false,
            initial,
        ))?;
        let energies = cell_energies(&self.scaled, &mesh.tets, &self.d, &solution.displacement);
        Ok((solution.displacement, energies))
    }

    /// The filtered value at each corner node of the tetrahedron values at `centres`, with the weight
    /// `volume (1 - distance / R)`.
    fn filter(&self, centres: &[Point], values: &[f64], volumes: &[f64]) -> Vec<f64> {
        let reach = self
            .corners
            .iter()
            .map(|&n| self.radius[n as usize])
            .sum::<f64>()
            / self.corners.len() as f64;
        let grid = Grid::new(centres, reach);
        let mut result = vec![0.0; self.mesh.nodes.len()];
        for &node in &self.corners {
            let (p, radius) = (self.mesh.nodes[node as usize], self.radius[node as usize]);
            let (mut sum, mut total) = (0.0, 0.0);
            for cell in grid.near(p, radius) {
                let weight = volumes[cell as usize]
                    * (1.0 - distance(centres[cell as usize], p) / radius).max(0.0);
                sum += weight * values[cell as usize];
                total += weight;
            }
            result[node as usize] = if total > 0.0 { sum / total } else { 0.0 };
        }
        result
    }

    /// The mean of each node value and the value at the mirror point of the node.
    fn symmetric(&self, values: Vec<f64>) -> Vec<f64> {
        let mut result = values.clone();
        for (value, mirror) in result.iter_mut().zip(&self.mirrors) {
            if let Some((tet, weights)) = mirror {
                let image: f64 = tet
                    .iter()
                    .zip(weights)
                    .map(|(&node, weight)| weight * values[node as usize])
                    .sum();
                *value = 0.5 * (*value + image);
            }
        }
        result
    }

    /// Updates `ψ` from the filtered sensitivity at the nodes, with the solid volume `target`.
    fn update(
        &mut self,
        sensitivity: Vec<f64>,
        solid: &Solid,
        target: f64,
    ) -> Result<Solid, String> {
        let filtered = match self.filtered.take() {
            Some(previous) => sensitivity
                .iter()
                .zip(&previous)
                .map(|(value, previous)| 0.5 * (value + previous))
                .collect(),
            None => sensitivity,
        };
        let mut weights = vec![0.0; self.mesh.nodes.len()];
        for (tet, &solid) in self.split.tets.iter().zip(&solid.volumes) {
            for &node in tet {
                weights[node as usize] += solid / 4.0;
            }
        }
        let total: f64 = weights.iter().sum();
        let reference = weights
            .iter()
            .zip(&filtered)
            .map(|(w, a)| w * a)
            .sum::<f64>()
            / total;
        if !(reference > 0.0 && reference.is_finite()) {
            return Err("The loads give no strain energy to optimize.".into());
        }
        let ratio: Vec<f64> = filtered.iter().map(|value| value / reference).collect();
        let range = self.free().map(|node| ratio[node]);
        let low = range.clone().fold(f64::INFINITY, f64::min) - 1.0;
        let high = range.fold(f64::NEG_INFINITY, f64::max) + 1.0;
        self.filtered = Some(filtered);
        Ok(self.fit(target, [low, high], |node, psi, lambda| {
            0.5 * (psi + ratio[node] - lambda)
        }))
    }

    fn free(&self) -> impl Iterator<Item = usize> + Clone + '_ {
        self.corners
            .iter()
            .map(|&node| node as usize)
            .filter(|&node| !self.frozen[node])
    }

    /// Sets `ψ ← clamp(new(node, ψ, λ), -1, 1)` at the free nodes, with `λ` from `range` so
    /// that the solid volume is `target`. `new` decreases with `λ`. The search is a bisection
    /// until both ends have a volume, then the Illinois false position.
    fn fit(&mut self, target: f64, range: [f64; 2], new: impl Fn(usize, f64, f64) -> f64) -> Solid {
        let [mut low, mut high] = range;
        let (mut excess_low, mut excess_high) = (None, None);
        let mut low_moved = None;
        let mut best: Option<(f64, Vec<f64>, Solid)> = None;
        for _ in 0..BISECTION_STEPS {
            let lambda = match (excess_low, excess_high) {
                (Some(a), Some(b)) => low + a / (a - b) * (high - low),
                _ => 0.5 * (low + high),
            };
            let mut psi = self.psi.clone();
            for node in self.free() {
                psi[node] = new(node, psi[node], lambda).clamp(-1.0, 1.0);
            }
            let trial = self.solid(&psi);
            let excess = trial.total - target;
            let error = excess.abs();
            let moved_low = excess > 0.0;
            if moved_low {
                low = lambda;
                excess_low = Some(excess);
            } else {
                high = lambda;
                excess_high = Some(excess);
            }
            if low_moved == Some(moved_low) {
                let kept = if moved_low {
                    &mut excess_high
                } else {
                    &mut excess_low
                };
                *kept = kept.map(|value| 0.5 * value);
            }
            low_moved = Some(moved_low);
            let done = error < 1e-3 * self.volume;
            if best.as_ref().is_none_or(|(best, _, _)| error < *best) {
                best = Some((error, psi, trial));
            }
            if done {
                break;
            }
        }
        let (_, psi, solid) = best.expect("the bisection makes one step at least");
        self.psi = psi;
        solid
    }

    /// Starts from the shape with the signed distance `distance` (positive inside), in place of
    /// the full design mesh. The physical field smooths the region `ψ > 0`, thus `ψ` is the field
    /// whose physical field is about the shape: start from the distance and add the difference
    /// between the distance and the physical field, `START_STEPS` times. Then `ψ` is this field
    /// divided by `r`, from -1 to 1, minus `λ` so that the solid volume is `volume`. With `r`, `ψ`
    /// is 1 or -1 except near the surface, as in a run, thus an update does not break a thin
    /// member. The limit to 1 moves the surface to the inside, and `λ` moves it back. The frozen
    /// nodes keep `ψ = 1`. The volume fractions are relative to `volume`.
    pub fn start(&mut self, distance: impl Fn(Point) -> f64, volume: f64) {
        let mut target = vec![0.0; self.mesh.nodes.len()];
        for &node in &self.corners {
            let (node, bound) = (node as usize, 3.0 * self.opening[node as usize]);
            target[node] = distance(self.mesh.nodes[node]).clamp(-bound, bound);
        }
        let mut field = target.clone();
        for _ in 0..START_STEPS {
            let physical = self.physical(&field);
            for node in self.free() {
                field[node] += target[node] - physical[node];
            }
        }
        for node in self.free().collect::<Vec<_>>() {
            self.psi[node] = (field[node] / self.opening[node]).clamp(-1.0, 1.0);
        }
        self.volume = volume;
        self.fit(volume, [-1.0, 1.0], |_, psi, lambda| psi - lambda);
    }

    /// Runs the optimization on the design mesh. `progress` gets the iteration, the volume
    /// fraction and the compliance, and returns true to stop. At each iteration before
    /// `progress`, `preview` gets the raw surface of the current design: 9 coordinates in part units
    /// per triangle. Returns the volume fraction. If the compliance jumps, or if a design loses a
    /// load path that the design before has, the design of the iteration before is the result, and
    /// the design with no load path is not solved. In a run from a shape (`start`), the shape is
    /// not for the loads: it can lose a load path while it changes, and get a new one. Thus these
    /// rules apply only after a design of an update reaches the volume target, and a result with a
    /// compliance more than `JUMP` times that of the shape gives an error. If a solve fails after
    /// the first iteration, the design of the iteration before is the result. If the volume stays
    /// above the target for `STALL` iterations, the design with the smallest compliance of these
    /// iterations is the result.
    pub fn run(
        &mut self,
        progress: &mut dyn FnMut(usize, f64, f64) -> bool,
        mut preview: Option<&mut dyn FnMut(Vec<f32>)>,
    ) -> Result<f64, String> {
        if self.corners.iter().all(|&node| self.frozen[node as usize]) {
            return Err(
                "All the part is near a support, a load or a frozen feature. Freeze fewer features, or make the mesh size or the wall thickness smaller."
                    .into(),
            );
        }
        let mut solid = self.solid(&self.psi);
        let mut jump_rule = self.volume == 0.0;
        if jump_rule {
            self.volume = solid.total;
        }
        // The shape of a run from a shape: `ψ`, the volume fraction and the compliance.
        let mut start = None;
        let mut last: Option<Vec<f64>> = None;
        let mut history = Vec::new();
        // `ψ`, the volume fraction and the compliance of the last iterations.
        let mut recent: VecDeque<(Vec<f64>, f64, f64)> = VecDeque::new();
        let limit = self.target + 0.005;
        let reached = |fraction: f64| fraction <= limit;
        // The design of the iteration before has a load path from each load to a support.
        let mut connected = false;
        for iteration in 1..=MAX_ITERATIONS {
            let lost = self.lost_load_path(&solid);
            let solved = if jump_rule && connected && lost {
                Err(String::new())
            } else {
                self.solve(&solid, last.as_deref())
            };
            connected = !lost;
            let (u, energies) = match (solved, recent.back()) {
                (Ok(solved), _) => solved,
                (Err(_), Some(previous)) => return self.result(previous.clone(), &start),
                (Err(error), None) => return Err(error),
            };
            let compliance: f64 = self.load.iter().zip(&u).map(|(f, u)| f * u).sum();
            last = Some(u);
            let fraction = solid.total / self.volume;
            if let Some(preview) = preview.as_mut() {
                let surface = extract(&self.mesh.nodes, &self.split, &solid.field, 0).mesh;
                preview(
                    surface
                        .triangles
                        .iter()
                        .flatten()
                        .flat_map(|&v| surface.vertices[v as usize].map(|value| value as f32))
                        .collect(),
                );
            }
            if progress(iteration, fraction, compliance) {
                return Err("The optimization was stopped.".into());
            }
            if jump_rule
                && let Some((psi, fraction, previous)) = recent.back()
                && compliance > JUMP * previous
            {
                self.psi = psi.clone();
                return Ok(*fraction);
            }
            if !jump_rule && iteration == 1 {
                start = Some((self.psi.clone(), fraction, compliance));
            }
            jump_rule |= iteration > 1 && reached(fraction);
            recent.push_back((self.psi.clone(), fraction, compliance));
            if recent.len() > STALL + 1 {
                recent.pop_front();
            }
            if recent.len() > STALL && !reached(fraction) && recent[0].1 - fraction < 1e-3 {
                let best = recent
                    .iter()
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .expect("the history has iterations");
                return self.result(best.clone(), &start);
            }
            history.push(compliance);
            let settled = history.len() >= 10 && {
                let [before, last] = [10, 5].map(|start| {
                    history[history.len() - start..][..5]
                        .iter()
                        .copied()
                        .fold(f64::INFINITY, f64::min)
                });
                (last - before).abs() < SETTLED * last.abs()
            };
            if (reached(fraction) && settled) || iteration == MAX_ITERATIONS {
                let least = recent
                    .iter()
                    .filter(|(_, fraction, _)| reached(*fraction))
                    .fold(f64::INFINITY, |least, entry| least.min(entry.2));
                let best = recent
                    .iter()
                    .rev()
                    .find(|(_, fraction, c)| reached(*fraction) && *c <= (1.0 + SETTLED) * least)
                    .cloned()
                    .unwrap_or_else(|| (self.psi.clone(), fraction, compliance));
                return self.result(best, &start);
            }
            let sensitivity: Vec<f64> = energies
                .iter()
                .zip(&solid.volumes)
                .zip(&self.volumes)
                .map(|((&energy, &solid), &volume)| {
                    let stiffness = if solid > 1e-9 * volume {
                        1.0
                    } else {
                        VOID_STIFFNESS
                    };
                    stiffness * energy / volume
                })
                .collect();
            let nodes = self.symmetric(self.filter(&self.centres, &sensitivity, &self.volumes));
            let target = (self.target * self.volume).max(SHRINK * solid.total);
            solid = self.update(nodes, &solid, target)?;
        }
        unreachable!("the last iteration returns")
    }

    /// Sets `ψ` of the result and returns its volume fraction. If the compliance is more than
    /// `JUMP` times that of the start shape, the design has lost a load path, and the part must
    /// not change.
    fn result(
        &mut self,
        (psi, fraction, compliance): (Vec<f64>, f64, f64),
        start: &Option<(Vec<f64>, f64, f64)>,
    ) -> Result<f64, String> {
        if start
            .as_ref()
            .is_some_and(|start| compliance > JUMP * start.2)
        {
            return Err(
                "The optimization found no better shape for the loads. The part did not change."
                    .into(),
            );
        }
        self.psi = psi;
        Ok(fraction)
    }

    /// The surface of the current design as a geometry in part units. The faces of the original
    /// part keep their ids. The new surfaces get the id `skin_face`: the id after them, or the
    /// face of the new surfaces of an earlier optimization, so that no edge divides the two.
    pub fn geometry(&self, skin_face: u32) -> Result<Geometry, String> {
        let new_face = self.face_count as u32;
        let surface = extract(
            &self.mesh.nodes,
            &self.split,
            &self.physical(&self.psi),
            new_face,
        );
        let frozen = &self.frozen;
        let smallest = self
            .corners
            .iter()
            .map(|&n| self.radius[n as usize])
            .fold(f64::INFINITY, f64::min);
        let surface = clean(surface, smallest.powi(3), |[a, b]| {
            frozen[a as usize] || frozen[b as usize]
        });
        if surface.mesh.triangles.is_empty() {
            return Err("The optimization removed the whole part.".into());
        }
        let mut mesh = surface.mesh;
        let boundary = Bvh::new(&self.boundary);
        smooth(
            &mut mesh,
            &surface.labels,
            new_face,
            SMOOTHING_STEPS,
            |point| boundary.closest(&self.boundary, point).1,
        );
        let corners = surface
            .sources
            .iter()
            .enumerate()
            .filter(|(_, [a, b])| a == b && matches!(self.mesh.locks[*a as usize], Lock::Corner(_)))
            .map(|(v, _)| v as u32)
            .collect();
        let labels = surface
            .labels
            .iter()
            .map(|&label| if label == new_face { skin_face } else { label })
            .collect();
        let count = self.face_count.max(skin_face as usize + 1);
        let geometry = labelled_geometry(mesh, labels, count, &corners);
        crate::mesh::surface::features::check(&geometry).map_err(|error| error.to_string())?;
        Ok(geometry)
    }
}

/// The point of `polyline` nearest to `p` and its arc length along `polyline`.
fn closest_on_polyline(polyline: &[Point], p: Point) -> (Point, f64) {
    let mut start = 0.0;
    let mut best = (polyline[0], 0.0);
    for pair in polyline.windows(2) {
        let along = sub(pair[1], pair[0]);
        let length = dot(along, along).sqrt();
        let t = if length > 0.0 {
            (dot(sub(p, pair[0]), along) / (length * length)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = std::array::from_fn(|k| pair[0][k] + t * along[k]);
        if distance(p, q) < distance(p, best.0) {
            best = (q, start + t * length);
        }
        start += length;
    }
    best
}

/// The arc length along `polyline` of the point nearest to `p`, if `p` is within `tolerance` of it.
fn arc_position(polyline: &[Point], p: Point, tolerance: f64) -> Option<f64> {
    let (q, position) = closest_on_polyline(polyline, p);
    (distance(p, q) <= tolerance).then_some(position)
}

/// Moves the vertices inside the faces that are nearer to a zone boundary than the sag of its
/// chords onto the boundary. The design mesh has the boundary of each zone as chords between
/// points on it, and the mesh of the result cuts the exact boundary again.
pub fn snap_to_zones(geometry: &mut Geometry, zones: &[Zone]) {
    let on_edge: HashSet<u32> = geometry
        .edges
        .iter()
        .flat_map(|edge| edge.points.iter().copied())
        .collect();
    for zone in zones {
        let chord = BOUNDARY_SPACING * zone.radius;
        let sag = zone.radius - (zone.radius.powi(2) - chord.powi(2) / 4.0).sqrt();
        let tolerance = 1e-6 * zone.radius;
        for (v, p) in geometry.mesh.vertices.iter_mut().enumerate() {
            if on_edge.contains(&(v as u32)) {
                continue;
            }
            let (q, gap) = zone
                .polylines
                .iter()
                .map(|polyline| closest_on_polyline(polyline, *p).0)
                .map(|q| (q, distance(*p, q)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((*p, 0.0));
            if gap >= zone.radius - sag - tolerance && gap < zone.radius && gap > 0.0 {
                *p = std::array::from_fn(|k| q[k] + (p[k] - q[k]) * zone.radius / gap);
            }
        }
    }
}

fn length(polyline: &[Point]) -> f64 {
    polyline
        .windows(2)
        .map(|pair| distance(pair[0], pair[1]))
        .sum()
}

/// The length of `old` that the segments of `new` cover, along `old`.
fn common_length(old: &[Point], new: &[Point], tolerance: f64) -> f64 {
    let total = length(old);
    let closed = old.len() > 2 && distance(old[0], old[old.len() - 1]) <= tolerance;
    new.windows(2)
        .filter_map(|pair| {
            let [a, b] = [pair[0], pair[1]].map(|p| arc_position(old, p, tolerance));
            let step = (b? - a?).abs();
            Some(if closed { step.min(total - step) } else { step })
        })
        .sum()
}

/// `new` with the edges and the vertices of `old` at their ids. A vertex of `old` gets the vertex at
/// the same position, and an edge of `old` gets the edge with the same faces that covers the most
/// of its length. An edge or a vertex of `old` with no match stays as a removed entry at its id.
/// The other edges and vertices of `new` get the ids after those of `old`. Each edge of `kept[0]`
/// and each vertex of `kept[1]` must stay complete: the same end points and the same length.
pub fn keep_ids(old: &Geometry, new: Geometry, kept: [&[u32]; 2]) -> Result<Geometry, String> {
    let tolerance = 1e-6 * crate::geometry::simplify::diagonal(&old.mesh);
    let polyline = |geometry: &Geometry, edge: &Edge| -> Vec<Point> {
        edge.points
            .iter()
            .map(|&v| geometry.mesh.vertices[v as usize])
            .collect()
    };
    let old_lines: Vec<Vec<Point>> = old.edges.iter().map(|edge| polyline(old, edge)).collect();
    let new_lines: Vec<Vec<Point>> = new.edges.iter().map(|edge| polyline(&new, edge)).collect();

    let mut vertex_of = vec![None; new.vertices.len()];
    for (id, vertex) in old.vertices.iter().enumerate() {
        if vertex.point == Vertex::REMOVED {
            continue;
        }
        let p = old.mesh.vertices[vertex.point as usize];
        if let Some(slot) = new
            .vertices
            .iter()
            .zip(&mut vertex_of)
            .find_map(|(w, slot)| {
                (slot.is_none() && distance(new.mesh.vertices[w.point as usize], p) <= tolerance)
                    .then_some(slot)
            })
        {
            *slot = Some(id);
        }
    }

    let mut pairs = Vec::new();
    for (j, edge) in new.edges.iter().enumerate() {
        for (i, old_edge) in old.edges.iter().enumerate() {
            if old_edge.faces == edge.faces && !old_edge.points.is_empty() {
                let common = common_length(&old_lines[i], &new_lines[j], tolerance);
                if common > 0.0 {
                    pairs.push((common, i, j));
                }
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut edge_of = vec![None; new.edges.len()];
    let mut matched = vec![false; old.edges.len()];
    for (_, i, j) in pairs {
        if !matched[i] && edge_of[j].is_none() {
            matched[i] = true;
            edge_of[j] = Some(i);
        }
    }

    let ends = |line: &[Point]| [line[0], line[line.len() - 1]];
    let near = |a: Point, b: Point| distance(a, b) <= tolerance;
    for &id in kept[0] {
        let Some(old_line) = old_lines.get(id as usize) else {
            continue;
        };
        let complete = edge_of
            .iter()
            .position(|&i| i == Some(id as usize))
            .is_some_and(|j| {
                let [a, b] = ends(old_line);
                let [c, d] = ends(&new_lines[j]);
                let total = length(old_line);
                ((near(a, c) && near(b, d)) || (near(a, d) && near(b, c)))
                    && common_length(old_line, &new_lines[j], tolerance)
                        >= total - 1e-6 * total - tolerance
            });
        if !complete {
            return Err(format!(
                "The optimized shape does not keep the edge {id} of a support, a load or a frozen feature complete."
            ));
        }
    }
    for &id in kept[1] {
        if (id as usize) < old.vertices.len() && !vertex_of.contains(&Some(id as usize)) {
            return Err(format!(
                "The optimized shape does not keep the vertex {id} of a support, a load or a frozen feature."
            ));
        }
    }

    let mut edges = vec![
        Edge {
            points: vec![],
            faces: vec![],
        };
        old.edges.len()
    ];
    let mut vertices = vec![
        Vertex {
            point: Vertex::REMOVED
        };
        old.vertices.len()
    ];
    let Geometry {
        mesh,
        triangle_face,
        faces,
        edges: new_edges,
        vertices: new_vertices,
        smoothed_edges,
    } = new;
    for (edge, slot) in new_edges.into_iter().zip(edge_of) {
        match slot {
            Some(id) => edges[id] = edge,
            None => edges.push(edge),
        }
    }
    for (vertex, slot) in new_vertices.into_iter().zip(vertex_of) {
        match slot {
            Some(id) => vertices[id] = vertex,
            None => vertices.push(vertex),
        }
    }
    Ok(Geometry {
        mesh,
        triangle_face,
        faces,
        edges,
        vertices,
        smoothed_edges,
    })
}

#[cfg(test)]
mod tests {
    use super::lost_load_path;

    #[test]
    fn a_loaded_group_with_no_support_is_a_lost_load_path() {
        // Cells 0 and 1 share a face. Cells 2 and 3 share only a node with the cell before.
        let tets = [
            [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
            [1, 2, 3, 10, 5, 11, 7, 12, 13, 14],
            [12, 20, 21, 22, 23, 24, 25, 26, 27, 28],
            [28, 30, 31, 32, 33, 34, 35, 36, 37, 38],
        ];
        let pairs = [[0, 1]];
        let mut supported = vec![false; 40];
        supported[0] = true;
        let lost = |solid: [bool; 4], load: usize| {
            let mut loaded = vec![false; 40];
            loaded[load] = true;
            lost_load_path(&tets, &pairs, &solid, &loaded, &supported)
        };
        let solid = [true; 4];
        assert!(!lost(solid, 14));
        assert!(!lost(solid, 12));
        assert!(lost(solid, 25));
        assert!(lost(solid, 33));
        assert!(!lost([true, true, true, false], 33));
        assert!(lost([false, true, true, true], 14));
    }
}
