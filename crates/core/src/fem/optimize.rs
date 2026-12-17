//! Shape optimization with holes, docs/design/0046-optimize.md.

use std::collections::{BTreeSet, HashMap};

use crate::fem::assembly::{assemble_scaled, cell_energies};
use crate::fem::loads::{Load, load_vector};
use crate::fem::supports::Supports;
use crate::fem::{Faces, contact};
use crate::geometry::Geometry;
use crate::geometry::bvh::Bvh;
use crate::geometry::level_set::{
    TetSplit, clean, cuts, extract, labelled_geometry, smooth, split_cells, tet_volume,
};
use crate::mesh::{Lock, Point};
use crate::stl::Mesh;

const VOID_STIFFNESS: f64 = 1e-6;
const SHRINK: f64 = 0.97;
/// The relative change of the mean compliance of the last 5 iterations from the 5 before, at the
/// end.
const SETTLED: f64 = 5e-3;
const MAX_ITERATIONS: usize = 60;
const SMOOTHING_STEPS: usize = 10;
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

/// The wall material `d`, the infill fraction and the stiffness factor of the infill.
pub struct Material {
    pub d: [[f64; 6]; 6],
    pub infill: f64,
    pub core: f64,
}

/// The volume of void, wall and infill in each cell, and the mass.
struct Band {
    volumes: Vec<[f64; 3]>,
    mass: f64,
}

impl Band {
    fn cell_mass(&self, cell: usize, infill: f64) -> f64 {
        self.volumes[cell][1] + infill * self.volumes[cell][2]
    }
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

/// The design state from the start of the optimization to its end.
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
    /// The longest edge of the linear tetrahedra.
    reach: f64,
    boundary_depth: Vec<f64>,
    psi: Vec<f64>,
    frozen: Vec<bool>,
    filtered: Option<Vec<f64>>,
    load: Vec<f64>,
    supports: Supports,
    material: Material,
    wall: f64,
    radius: f64,
    /// The radius of the opening and the closing of the part.
    opening: f64,
    target: f64,
    band_mass: f64,
    fitted_mass: f64,
    face_count: usize,
    /// The compliance `fᵀu` of each linear solve, phase 1 then phase 2.
    pub compliance: Vec<f64>,
    /// The last geometry that was meshed and solved in phase 2.
    pub meshed: Option<Geometry>,
}

/// The settings of an optimization in part units.
pub struct Settings {
    pub mass_fraction: f64,
    pub wall: f64,
    pub radius: f64,
}

impl Design {
    /// `projectors`: the node projectors of the last solve. `fitted_mass`: the mass of the
    /// solved mesh, the reference of the phase 2 mass fraction.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mesh: CellMesh,
        scale: f64,
        geometry: Geometry,
        supports: Supports,
        loads: &[Load],
        projectors: &[[[f64; 3]; 3]],
        load: Vec<f64>,
        material: Material,
        settings: Settings,
        fitted_mass: f64,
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
        let reach = split
            .tets
            .iter()
            .flat_map(|tet| (0..4).flat_map(move |i| (i + 1..4).map(move |j| [tet[i], tet[j]])))
            .map(|[a, b]| distance(mesh.nodes[a as usize], mesh.nodes[b as usize]))
            .fold(0.0, f64::max);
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
        let identity = crate::solver::pcg::IDENTITY_BLOCK;
        let contact_faces: BTreeSet<u32> = supports
            .rests_on_faces
            .iter()
            .chain(&supports.lift_faces)
            .chain(
                supports
                    .contacts
                    .iter()
                    .flat_map(|contact| contact.faces.iter().chain(&contact.b_faces)),
            )
            .copied()
            .collect();
        let contact_locks: std::collections::HashSet<Lock> = supports
            .contacts
            .iter()
            .flat_map(|contact| {
                let edges = contact.edges.iter().map(|&edge| Lock::Edge(edge));
                edges.chain(contact.vertices.iter().map(|&vertex| Lock::Corner(vertex)))
            })
            .collect();
        for node in 0..mesh.nodes.len() {
            if forces[3 * node..3 * node + 3].iter().any(|&f| f != 0.0)
                || projectors.get(node).is_some_and(|p| *p != identity)
                || contact_locks.contains(&mesh.locks[node])
            {
                seeds.push(mesh.nodes[node]);
            }
        }
        for (face, &id) in faces.iter().zip(&mesh.face_ids) {
            if contact_faces.contains(&id) {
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
        let radius = settings.radius;
        let grid = Grid::new(&seeds, radius);
        let mut frozen = vec![false; mesh.nodes.len()];
        for &node in &corners {
            let p = mesh.nodes[node as usize];
            frozen[node as usize] = grid
                .near(p)
                .any(|seed| distance(seeds[seed as usize], p) < radius);
        }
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
            reach,
            boundary_depth,
            frozen,
            filtered: None,
            load,
            supports: Supports {
                linear_tolerance: Some(SOLVE_TOLERANCE),
                ..supports
            },
            material,
            wall: settings.wall,
            radius,
            opening: OPENING * radius,
            target: settings.mass_fraction,
            band_mass: 0.0,
            fitted_mass,
            face_count,
            compliance: Vec::new(),
            meshed: None,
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

    /// The field of the part that `ψ` gives after a morphological opening and closing with the
    /// radius `r`: members thinner than `2r` and gaps narrower than `2r` go away. The value is
    /// the signed distance to the surface near it. Then material nearer than `r` to the original
    /// boundary is removed by `r - depth`, so that a new surface meets the original boundary at
    /// about 135° and not at a thin wedge. The frozen nodes stay in the part.
    fn physical(&self, psi: &[f64]) -> Vec<f64> {
        let r = self.opening;
        let bound = 3.0 * r;
        let shift = |field: Vec<f64>, by: f64| -> Vec<f64> {
            field.into_iter().map(|value| value + by).collect()
        };
        let eroded = shift(self.signed_distance(psi, bound), -r);
        let opened = shift(self.signed_distance(&eroded, bound), r);
        let mut closed = shift(self.signed_distance(&shift(opened, r), bound), -r);
        for ((value, &frozen), &depth) in closed
            .iter_mut()
            .zip(&self.frozen)
            .zip(&self.boundary_depth)
        {
            *value -= (r - depth).max(0.0);
            if frozen {
                *value = value.max(r);
            }
        }
        closed
    }

    /// The depth of each corner node below the surface of `psi`, negative out of the part, so that
    /// its linear value in a cut tetrahedron is near 0 at the surface.
    fn depths(&self, psi: &[f64]) -> Vec<f64> {
        let surface = extract(&self.mesh.nodes, &self.split, psi, u32::MAX);
        let cuts = Mesh {
            triangles: surface
                .mesh
                .triangles
                .iter()
                .zip(&surface.labels)
                .filter(|(_, label)| **label == u32::MAX)
                .map(|(triangle, _)| *triangle)
                .collect(),
            vertices: surface.mesh.vertices,
        };
        let mut depth = self.boundary_depth.clone();
        if cuts.triangles.is_empty() {
            return depth;
        }
        let bvh = Bvh::new(&cuts);
        // A sample with a depth below the wall thickness has a corner at most one edge length
        // deeper, thus the search stops there.
        let bound = self.wall + self.reach;
        crate::par::for_chunks_mut(&mut depth, 256, |start, chunk| {
            for (offset, value) in chunk.iter_mut().enumerate() {
                let node = start + offset;
                if self.is_corner[node] {
                    let cut = bvh
                        .closest_below(&cuts, self.mesh.nodes[node], bound * bound)
                        .0;
                    *value = if psi[node] > 0.0 {
                        value.min(cut)
                    } else {
                        -cut
                    };
                }
            }
        });
        depth
    }

    fn band(&self, psi: &[f64]) -> Band {
        let psi = &self.physical(psi)[..];
        let depth = if self.wall > 0.0 {
            self.depths(psi)
        } else {
            Vec::new()
        };
        let kind = |psi: f64, depth: f64| -> usize {
            if psi <= 0.0 {
                0
            } else if self.wall > 0.0 && depth <= self.wall {
                1
            } else {
                2
            }
        };
        let mut volumes = vec![[0.0; 3]; self.cell_volumes.len()];
        for ((tet, &cell), &volume) in self
            .split
            .tets
            .iter()
            .zip(&self.split.cells)
            .zip(&self.tet_volumes)
        {
            let corner = |node: u32| {
                kind(
                    psi[node as usize],
                    depth.get(node as usize).copied().unwrap_or(0.0),
                )
            };
            let first = corner(tet[0]);
            if tet[1..].iter().all(|&node| corner(node) == first) {
                volumes[cell as usize][first] += volume;
                continue;
            }
            for weights in &SAMPLES {
                let at = |values: &[f64]| -> f64 {
                    tet.iter()
                        .zip(weights)
                        .map(|(&node, weight)| {
                            weight * values.get(node as usize).copied().unwrap_or(0.0)
                        })
                        .sum()
                };
                volumes[cell as usize][kind(at(psi), at(&depth))] += volume / SAMPLES.len() as f64;
            }
        }
        let infill = self.material.infill;
        let mass = volumes
            .iter()
            .map(|[_, wall, core]| wall + infill * core)
            .sum();
        Band { volumes, mass }
    }

    /// Solves `K(ψ) u = f` and returns `u` and the energy of each cell with the wall material.
    fn solve(&self, band: &Band, initial: Option<&[f64]>) -> Result<(Vec<f64>, Vec<f64>), String> {
        let factors: Vec<f64> = band
            .volumes
            .iter()
            .zip(&self.cell_volumes)
            .map(|([void, wall, core], volume)| {
                (wall + VOID_STIFFNESS * void + self.material.core * core) / volume
            })
            .collect();
        let mesh = &self.mesh;
        let matrix = assemble_scaled(
            &self.scaled,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            &self.material.d,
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
            &self.material.d,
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

    /// Updates `ψ` from the filtered sensitivity at the nodes, with the band mass `target`.
    fn update(&mut self, sensitivity: Vec<f64>, band: &Band, target: f64) -> Result<Band, String> {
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
            let share = band.cell_mass(cell as usize, self.material.infill) * volume
                / self.cell_volumes[cell as usize]
                / 4.0;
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
    /// that the band mass is `target`. `new` decreases with `λ`. The search is a bisection until
    /// both ends have a mass, then the Illinois false position.
    fn fit(&mut self, target: f64, range: [f64; 2], new: impl Fn(usize, f64, f64) -> f64) -> Band {
        let [mut low, mut high] = range;
        let (mut excess_low, mut excess_high) = (None, None);
        let mut low_moved = None;
        let mut best: Option<(f64, Vec<f64>, Band)> = None;
        for _ in 0..BISECTION_STEPS {
            let lambda = match (excess_low, excess_high) {
                (Some(a), Some(b)) => low + a / (a - b) * (high - low),
                _ => 0.5 * (low + high),
            };
            let mut psi = self.psi.clone();
            for node in self.free() {
                psi[node] = new(node, psi[node], lambda).clamp(-1.0, 1.0);
            }
            let trial = self.band(&psi);
            let excess = trial.mass - target;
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
            let done = error < 1e-3 * self.band_mass;
            if best.as_ref().is_none_or(|(best, _, _)| error < *best) {
                best = Some((error, psi, trial));
            }
            if done {
                break;
            }
        }
        let (_, psi, band) = best.expect("the bisection makes one step at least");
        self.psi = psi;
        band
    }

    /// Phase 1 on the design mesh. `progress` gets the iteration, the mass fraction and the
    /// compliance, and returns true to stop. Returns the mass fraction.
    pub fn run(
        &mut self,
        progress: &mut dyn FnMut(usize, f64, f64) -> bool,
    ) -> Result<f64, String> {
        if self.corners.iter().all(|&node| self.frozen[node as usize]) {
            return Err(
                "All the part is near a support or a load. Make the mesh size smaller.".into(),
            );
        }
        let mut band = self.band(&self.psi);
        self.band_mass = band.mass;
        let infill = self.material.infill;
        let mut last: Option<Vec<f64>> = None;
        for iteration in 1..=MAX_ITERATIONS {
            let (u, energies) = self.solve(&band, last.as_deref())?;
            let compliance: f64 = self.load.iter().zip(&u).map(|(f, u)| f * u).sum();
            self.compliance.push(compliance);
            last = Some(u);
            let fraction = band.mass / self.band_mass;
            if progress(iteration, fraction, compliance) {
                return Err("The optimization was stopped.".into());
            }
            let history = &self.compliance;
            let settled = history.len() >= 10 && {
                let [before, last] =
                    [10, 5].map(|start| history[history.len() - start..][..5].iter().sum::<f64>());
                (last - before).abs() < SETTLED * last.abs()
            };
            if (fraction <= self.target + 0.005 && settled) || iteration == MAX_ITERATIONS {
                return Ok(fraction);
            }
            let sensitivity: Vec<f64> = energies
                .iter()
                .enumerate()
                .map(|(cell, &energy)| {
                    let [_, wall, core] = band.volumes[cell];
                    let volume = self.cell_volumes[cell];
                    let mass = band.cell_mass(cell, infill);
                    if mass > 1e-9 * volume {
                        (wall + self.material.core * core) / volume * energy / mass
                    } else {
                        VOID_STIFFNESS * energy / volume
                    }
                })
                .collect();
            let nodes = self.filter(&self.centres, &sensitivity, &self.cell_volumes);
            let target = (self.target * self.band_mass).max(SHRINK * band.mass);
            band = self.update(nodes, &band, target)?;
        }
        unreachable!("the last iteration returns")
    }

    /// The compliance of the band model of the current `ψ`.
    #[cfg(test)]
    pub(crate) fn band_compliance(&self) -> Result<f64, String> {
        let (u, _) = self.solve(&self.band(&self.psi), None)?;
        Ok(self.load.iter().zip(&u).map(|(f, u)| f * u).sum())
    }

    /// The wall and the infill volume of the band model of the current `ψ`.
    #[cfg(test)]
    pub(crate) fn band_volumes(&self) -> [f64; 2] {
        let band = self.band(&self.psi);
        [1, 2].map(|kind| band.volumes.iter().map(|v| v[kind]).sum())
    }

    /// One phase 2 update from the mass of a mesh of the current geometry: a shift of the level
    /// of `ψ` so that the fitted mass goes to the target. The topology of phase 1 stays. Returns
    /// the mass fraction of that mesh.
    pub fn step(&mut self, fitted_mass: f64) -> Result<f64, String> {
        let band = self.band(&self.psi);
        // Half the correction: the fitted mass changes about 2 times as fast as the band mass.
        let target = band.mass * (1.0 + 0.5 * (self.target * self.fitted_mass / fitted_mass - 1.0));
        self.fit(target, [-2.0, 2.0], |_, psi, lambda| psi - lambda);
        Ok(fitted_mass / self.fitted_mass)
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
