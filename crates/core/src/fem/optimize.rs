//! Shape optimization with holes, docs/design/0046-optimize.md.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use crate::fem::assembly::{assemble_scaled, cell_energies};
use crate::fem::loads::{Load, load_vector};
use crate::fem::supports::{Supports, projectors, resolve};
use crate::fem::{Faces, contact};
use crate::geometry::bvh::Bvh;
use crate::geometry::level_set::{
    TetSplit, clean, cuts, extract, labelled_geometry, smooth, split_cells, tet_volume,
};
use crate::geometry::{Geometry, dot, sub};
use crate::mesh::{Lock, Point};
use crate::stl::Mesh;

const VOID_STIFFNESS: f64 = 1e-6;
const SHRINK: f64 = 0.97;
/// The relative change of the smallest compliance of the last 5 iterations from the 5 before, at
/// the end.
const SETTLED: f64 = 5e-3;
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

/// A cell mesh in part units: the nodes, the cells and the boundary faces.
pub struct CellMesh {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 10]>,
    pub prisms: Vec<[u32; 15]>,
    pub pyramids: Vec<[u32; 13]>,
    pub faces: Vec<[u32; 6]>,
    pub quads: Vec<[u32; 8]>,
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

/// The solid volume in each cell and the sum.
struct Solid {
    volumes: Vec<f64>,
    total: f64,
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

    /// The indices of the points in the 27 cubes around `point`.
    fn near(&self, point: Point) -> impl Iterator<Item = u32> + '_ {
        let [x, y, z] = point.map(|value| (value / self.size).floor() as i64);
        (0..27).flat_map(move |k| {
            let key = [x + k % 3 - 1, y + k / 3 % 3 - 1, z + k / 9 - 1];
            self.cubes.get(&key).into_iter().flatten().copied()
        })
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (0..3)
        .map(|axis| (a[axis] - b[axis]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The volume and the centre of each cell, from its linear tetrahedra.
fn cell_volumes(
    nodes: &[Point],
    split: &TetSplit,
    count: usize,
) -> (Vec<f64>, Vec<f64>, Vec<Point>) {
    let tet_volumes: Vec<f64> = split
        .tets
        .iter()
        .map(|tet| tet_volume(tet.map(|node| nodes[node as usize])).abs())
        .collect();
    let mut volumes = vec![0.0; count];
    let mut centres = vec![[0.0; 3]; count];
    for ((tet, &cell), &volume) in split.tets.iter().zip(&split.cells).zip(&tet_volumes) {
        volumes[cell as usize] += volume;
        for &node in tet {
            for axis in 0..3 {
                centres[cell as usize][axis] += volume * nodes[node as usize][axis] / 4.0;
            }
        }
    }
    for (centre, &volume) in centres.iter_mut().zip(&volumes) {
        *centre = centre.map(|value| value / volume.max(f64::MIN_POSITIVE));
    }
    (tet_volumes, volumes, centres)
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

/// The design state of an optimization.
pub struct Design {
    mesh: CellMesh,
    /// The nodes in the solve units.
    scaled: Vec<Point>,
    /// The geometry of the solve in the solve units.
    geometry: Geometry,
    split: TetSplit,
    tet_volumes: Vec<f64>,
    cell_volumes: Vec<f64>,
    centres: Vec<Point>,
    corners: Vec<u32>,
    is_corner: Vec<bool>,
    /// The boundary triangles of the design mesh.
    boundary: Mesh,
    boundary_depth: Vec<f64>,
    /// For each corner node, the corner nodes nearer than the filter radius with the weights of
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
    radius: f64,
    /// The radius of the opening and the closing of the part.
    opening: f64,
    target: f64,
    /// The solid volume at the start.
    volume: f64,
    face_count: usize,
    /// The compliance `fᵀu` of each linear solve.
    compliance: Vec<f64>,
}

/// The settings of an optimization in part units.
pub struct Settings {
    pub volume_fraction: f64,
    pub radius: f64,
    /// The thickness of the material that stays at the seeds.
    pub skin: f64,
    /// Face ids, edge ids and vertex ids of the features that keep the material near them.
    pub frozen: [Vec<u32>; 3],
    pub plane: Option<Plane>,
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
        let split = split_cells(
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &mesh.faces,
            &mesh.quads,
            &mesh.face_ids,
        );
        let cell_count = mesh.tets.len() + mesh.prisms.len() + mesh.pyramids.len();
        let (tet_volumes, cell_volumes, centres) = cell_volumes(&mesh.nodes, &split, cell_count);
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
        let faces = Faces::new(&mesh.faces, &mesh.quads);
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
        let frozen_faces: HashSet<u32> = supports
            .rests_on_faces
            .iter()
            .chain(&supports.lift_faces)
            .chain(
                supports
                    .contacts
                    .iter()
                    .flat_map(|contact| contact.faces.iter().chain(&contact.b_faces)),
            )
            .chain(&frozen_faces)
            .copied()
            .collect();
        let frozen_locks: HashSet<Lock> = supports
            .contacts
            .iter()
            .flat_map(|contact| &contact.edges)
            .chain(&frozen_edges)
            .map(|&edge| Lock::Edge(edge))
            .chain(
                supports
                    .contacts
                    .iter()
                    .flat_map(|contact| &contact.vertices)
                    .chain(&frozen_vertices)
                    .map(|&vertex| Lock::Corner(vertex)),
            )
            .collect();
        for node in 0..mesh.nodes.len() {
            if forces[3 * node..3 * node + 3].iter().any(|&f| f != 0.0)
                || projectors.get(node).is_some_and(|p| *p != identity)
                || frozen_locks.contains(&mesh.locks[node])
            {
                seeds.push(mesh.nodes[node]);
            }
        }
        for (face, &id) in faces.iter().zip(&mesh.face_ids) {
            if frozen_faces.contains(&id) {
                seeds.extend(face.iter().map(|&node| mesh.nodes[node as usize]));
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
        let mut mirrors = vec![None; mesh.nodes.len()];
        if let Some(plane) = &settings.plane {
            seeds.extend(seeds.clone().into_iter().map(|seed| plane.mirror(seed)));
            let reach = split
                .tets
                .iter()
                .flat_map(|tet| (0..4).flat_map(move |i| (i + 1..4).map(move |j| [tet[i], tet[j]])))
                .map(|[a, b]| distance(mesh.nodes[a as usize], mesh.nodes[b as usize]))
                .fold(0.0, f64::max);
            let tet_centres: Vec<Point> = split
                .tets
                .iter()
                .map(|tet| {
                    std::array::from_fn(|axis| {
                        tet.iter()
                            .map(|&n| mesh.nodes[n as usize][axis])
                            .sum::<f64>()
                            / 4.0
                    })
                })
                .collect();
            let grid = Grid::new(&tet_centres, reach);
            for &node in &corners {
                let image = plane.mirror(mesh.nodes[node as usize]);
                mirrors[node as usize] = grid.near(image).find_map(|tet| {
                    let tet = split.tets[tet as usize];
                    let weights = barycentric(tet.map(|n| mesh.nodes[n as usize]), image);
                    weights
                        .iter()
                        .all(|&w| w.is_finite() && w >= -1e-9)
                        .then_some((tet, weights))
                });
            }
        }
        let radius = settings.radius;
        let points: Vec<Point> = corners.iter().map(|&n| mesh.nodes[n as usize]).collect();
        let grid = Grid::new(&points, radius);
        let neighbours = points
            .iter()
            .map(|&p| {
                let near: Vec<(u32, f64)> = grid
                    .near(p)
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
        let skin = settings.skin;
        let grid = Grid::new(&seeds, skin);
        let mut kept = vec![f64::NEG_INFINITY; mesh.nodes.len()];
        for &node in &corners {
            let p = mesh.nodes[node as usize];
            kept[node as usize] = grid
                .near(p)
                .map(|seed| skin - distance(seeds[seed as usize], p))
                .fold(f64::NEG_INFINITY, f64::max);
        }
        let frozen = kept.iter().map(|&value| value > 0.0).collect();
        Self {
            psi: vec![1.0; mesh.nodes.len()],
            scaled,
            geometry,
            split,
            tet_volumes,
            cell_volumes,
            centres,
            corners,
            is_corner,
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
                ..supports
            },
            d,
            radius,
            opening: OPENING * radius,
            target: settings.volume_fraction,
            volume: 0.0,
            face_count,
            compliance: Vec::new(),
            mesh,
        }
    }

    /// The signed distance of each corner node to the surface `field = 0`, positive where
    /// `field > 0`, from `-bound` to `bound`.
    fn signed_distance(&self, field: &[f64], bound: f64) -> Vec<f64> {
        let cuts = cuts(&self.mesh.nodes, &self.split, field);
        let mut distance: Vec<f64> = field.iter().map(|&value| bound.copysign(value)).collect();
        if cuts.triangles.is_empty() {
            return distance;
        }
        let bvh = Bvh::new(&cuts);
        crate::par::for_chunks_mut(&mut distance, 256, |start, chunk| {
            for (offset, value) in chunk.iter_mut().enumerate() {
                let node = start + offset;
                if self.is_corner[node] {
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
        let r = self.opening;
        let bound = 3.0 * r;
        let shift = |field: Vec<f64>, by: f64| -> Vec<f64> {
            field.into_iter().map(|value| value + by).collect()
        };
        let distance = self.signed_distance(psi, bound);
        let mut smoothed = distance.clone();
        for (&node, near) in self.corners.iter().zip(&self.neighbours) {
            smoothed[node as usize] = near
                .iter()
                .map(|&(n, weight)| weight * distance[n as usize])
                .sum();
        }
        let eroded = shift(self.signed_distance(&smoothed, bound), -r);
        let opened = shift(self.signed_distance(&eroded, bound), r);
        let mut closed = shift(self.signed_distance(&shift(opened, r), bound), -r);
        for ((value, &kept), &depth) in closed.iter_mut().zip(&self.kept).zip(&self.boundary_depth)
        {
            *value = (*value - (r - depth).max(0.0)).max(kept);
        }
        closed
    }

    /// The solid volume of each cell for the physical field of `psi`.
    fn solid(&self, psi: &[f64]) -> Solid {
        let psi = &self.physical(psi)[..];
        let mut volumes = vec![0.0; self.cell_volumes.len()];
        for ((tet, &cell), &volume) in self
            .split
            .tets
            .iter()
            .zip(&self.split.cells)
            .zip(&self.tet_volumes)
        {
            let inside = tet.iter().filter(|&&node| psi[node as usize] > 0.0).count();
            volumes[cell as usize] += match inside {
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
            };
        }
        Solid {
            total: volumes.iter().sum(),
            volumes,
        }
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
            .zip(&self.cell_volumes)
            .map(|(solid, volume)| (solid + VOID_STIFFNESS * (volume - solid)) / volume)
            .collect();
        let mesh = &self.mesh;
        let matrix = assemble_scaled(
            &self.scaled,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &self.d,
            &factors,
        );
        let solution = crate::par::block_on(contact::solve_mixed(
            &self.scaled,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            Faces::new(&mesh.faces, &mesh.quads),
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
        let energies = cell_energies(
            &self.scaled,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &self.d,
            &solution.displacement,
        );
        Ok((solution.displacement, energies))
    }

    /// The filtered value at each corner node of the cell values at `centres`, with the weight
    /// `volume (1 - distance / R)`.
    fn filter(&self, centres: &[Point], values: &[f64], volumes: &[f64]) -> Vec<f64> {
        let grid = Grid::new(centres, self.radius);
        let mut result = vec![0.0; self.mesh.nodes.len()];
        for &node in &self.corners {
            let p = self.mesh.nodes[node as usize];
            let (mut sum, mut total) = (0.0, 0.0);
            for cell in grid.near(p) {
                let weight = volumes[cell as usize]
                    * (1.0 - distance(centres[cell as usize], p) / self.radius).max(0.0);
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
        for ((tet, &cell), &volume) in self
            .split
            .tets
            .iter()
            .zip(&self.split.cells)
            .zip(&self.tet_volumes)
        {
            let share =
                solid.volumes[cell as usize] * volume / self.cell_volumes[cell as usize] / 4.0;
            for &node in tet {
                weights[node as usize] += share;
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

    /// Runs the optimization on the design mesh. `progress` gets the iteration, the volume
    /// fraction and the compliance, and returns true to stop. Returns the volume fraction. If the
    /// compliance jumps, the design of the iteration before is the result. If the volume stays
    /// above the target for `STALL` iterations, the design with the smallest compliance of these
    /// iterations is the result.
    pub fn run(
        &mut self,
        progress: &mut dyn FnMut(usize, f64, f64) -> bool,
    ) -> Result<f64, String> {
        if self.corners.iter().all(|&node| self.frozen[node as usize]) {
            return Err(
                "All the part is near a support, a load or a frozen feature. Make the mesh size smaller."
                    .into(),
            );
        }
        let mut solid = self.solid(&self.psi);
        self.volume = solid.total;
        let mut last: Option<Vec<f64>> = None;
        // `ψ`, the volume fraction and the compliance of the last iterations.
        let mut recent: VecDeque<(Vec<f64>, f64, f64)> = VecDeque::new();
        let limit = self.target + 0.005;
        let reached = |fraction: f64| fraction <= limit;
        for iteration in 1..=MAX_ITERATIONS {
            let (u, energies) = self.solve(&solid, last.as_deref())?;
            let compliance: f64 = self.load.iter().zip(&u).map(|(f, u)| f * u).sum();
            last = Some(u);
            let fraction = solid.total / self.volume;
            if progress(iteration, fraction, compliance) {
                return Err("The optimization was stopped.".into());
            }
            if let Some((psi, fraction, previous)) = recent.back()
                && compliance > JUMP * previous
            {
                self.psi = psi.clone();
                return Ok(*fraction);
            }
            recent.push_back((self.psi.clone(), fraction, compliance));
            if recent.len() > STALL + 1 {
                recent.pop_front();
            }
            if recent.len() > STALL && !reached(fraction) && recent[0].1 - fraction < 1e-3 {
                let (psi, fraction, _) = recent
                    .iter()
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .expect("the history has iterations");
                self.psi = psi.clone();
                return Ok(*fraction);
            }
            self.compliance.push(compliance);
            let history = &self.compliance;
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
                if let Some((psi, fraction, _)) = recent
                    .iter()
                    .rev()
                    .find(|(_, fraction, c)| reached(*fraction) && *c <= (1.0 + SETTLED) * least)
                {
                    self.psi = psi.clone();
                    return Ok(*fraction);
                }
                return Ok(fraction);
            }
            let sensitivity: Vec<f64> = energies
                .iter()
                .zip(&solid.volumes)
                .zip(&self.cell_volumes)
                .map(|((&energy, &solid), &volume)| {
                    let stiffness = if solid > 1e-9 * volume {
                        1.0
                    } else {
                        VOID_STIFFNESS
                    };
                    stiffness * energy / volume
                })
                .collect();
            let nodes =
                self.symmetric(self.filter(&self.centres, &sensitivity, &self.cell_volumes));
            let target = (self.target * self.volume).max(SHRINK * solid.total);
            solid = self.update(nodes, &solid, target)?;
        }
        unreachable!("the last iteration returns")
    }

    /// The surface of the current design as a geometry in part units. The faces of the original
    /// part keep their ids. The new surfaces get the id after them.
    pub fn geometry(&self) -> Result<Geometry, String> {
        let new_face = self.face_count as u32;
        let surface = extract(
            &self.mesh.nodes,
            &self.split,
            &self.physical(&self.psi),
            new_face,
        );
        let frozen = &self.frozen;
        let surface = clean(surface, self.radius.powi(3), |[a, b]| {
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
        let geometry = labelled_geometry(mesh, surface.labels, self.face_count + 1, &corners);
        crate::mesh::features::check(&geometry).map_err(|error| error.to_string())?;
        Ok(geometry)
    }
}
