pub mod delaunay;
pub mod delaunay_mesher;
pub mod features;
pub mod lattice;
pub mod layer;
pub mod octree;
pub mod quality;
pub mod recover;
pub mod refine;
pub mod size;
pub mod stuff;
pub mod surface;
pub mod tet10;
pub mod warp;

use std::collections::{BTreeMap, HashMap};

use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot};
use features::{FeatureError, check, feature_nodes, separation};
use lattice::Lattice;
use octree::Octree;
use size::SizeField;

pub type Point = [f64; 3];

pub const GRADED_SURFACE: bool = false;
pub const MESHER: Mesher = Mesher::Delaunay;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mesher {
    Octree,
    Delaunay,
}

/// Geometric entity that a node must stay on. Ids index `Geometry::vertices`, `edges` and `faces`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lock {
    Free,
    /// Frozen internal boundary with no STL projection target.
    Inner,
    Corner(u32),
    Edge(u32),
    Face(u32),
}

/// docs/mesh_octree.md section 12. Angles in degrees.
#[derive(Clone, Debug)]
pub struct Params {
    pub theta_max: f64,
    pub k_curv: f64,
    pub g: f64,
    pub alpha_long: f64,
    pub alpha_short: f64,
    pub beta: f64,
    pub lambda: f64,
    pub theta_quality: f64,
    pub quality_rounds: u32,
    pub theta_reject: f64,
    pub d_max: f64,
    pub max_depth: u32,
    pub max_passes: u32,
    pub graded_surface: bool,
    /// Bounding box diagonal / 4 if not positive.
    pub h_global: f64,
    pub mesher: Mesher,
    /// Maximum turning angle between Delaunay feature segments.
    pub delaunay_theta_max: f64,
    pub remesh_rounds: u32,
    /// Maximum Delaunay radius-edge ratio before refinement.
    pub b: f64,
    /// Multiplied by the surface node count to get the recovery Steiner-point limit.
    pub max_steiner_factor: usize,
    pub max_refine_points: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            theta_max: 45.0,
            k_curv: 0.5,
            g: 1.5,
            alpha_long: 0.24999,
            alpha_short: 0.41189,
            beta: 0.6,
            lambda: 4.0,
            theta_quality: 15.0,
            quality_rounds: 10,
            theta_reject: 2.0,
            d_max: 0.1,
            max_depth: 12,
            max_passes: 6,
            graded_surface: GRADED_SURFACE,
            h_global: 0.0,
            mesher: MESHER,
            delaunay_theta_max: 24.0,
            remesh_rounds: 5,
            b: 2.0,
            max_steiner_factor: 4,
            max_refine_points: 200_000,
        }
    }
}

pub struct TetMesh {
    pub nodes: Vec<Point>,
    /// Node tags and movement constraints.
    pub locks: Vec<Lock>,
    /// Positively oriented.
    pub tets: Vec<[u32; 4]>,
    /// STL face ids, aligned with `boundary_triangles(&tets)`.
    pub boundary_face_ids: Vec<u32>,
    pub warnings: Vec<String>,
    pub passes: u32,
    pub conflict_counts: BTreeMap<String, usize>,
}

/// Points with a width threshold: a leaf that contains a point refines while its width is larger.
struct Targets {
    cell: f64,
    all: Vec<(Point, f64)>,
    grid: HashMap<[i64; 3], Vec<usize>>,
}

impl Targets {
    fn push(&mut self, p: Point, w: f64) {
        self.grid
            .entry(p.map(|x| (x / self.cell).floor() as i64))
            .or_default()
            .push(self.all.len());
        self.all.push((p, w));
    }

    fn wants(&self, lo: Point, w: f64) -> bool {
        let hit =
            |&(p, t): &(Point, f64)| w > t && (0..3).all(|k| (lo[k]..=lo[k] + w).contains(&p[k]));
        let (a, b) = (
            lo.map(|x| (x / self.cell).floor() as i64),
            lo.map(|x| ((x + w) / self.cell).floor() as i64),
        );
        if (0..3)
            .map(|k| (b[k] - a[k] + 1) as usize)
            .product::<usize>()
            > self.all.len()
        {
            return self.all.iter().any(hit);
        }
        (a[0]..=b[0]).any(|x| {
            (a[1]..=b[1]).any(|y| {
                (a[2]..=b[2]).any(|z| {
                    self.grid
                        .get(&[x, y, z])
                        .is_some_and(|v| v.iter().any(|&i| hit(&self.all[i])))
                })
            })
        })
    }
}

/// Outward boundary triangles in a deterministic order.
pub fn boundary_triangles(tets: &[[u32; 4]]) -> Vec<[u32; 3]> {
    let mut faces: BTreeMap<[u32; 3], Vec<[u32; 3]>> = BTreeMap::new();
    for &[a, b, c, d] in tets {
        for face in [[a, c, b], [a, b, d], [b, c, d], [a, d, c]] {
            let mut key = face;
            key.sort_unstable();
            faces.entry(key).or_default().push(face);
        }
    }
    faces
        .into_values()
        .filter_map(|oriented| (oriented.len() == 1).then_some(oriented[0]))
        .collect()
}

pub fn mesh(
    geometry: &Geometry,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<TetMesh, FeatureError> {
    match params.mesher {
        Mesher::Octree => octree_mesh(geometry, params, results, progress),
        Mesher::Delaunay => delaunay_mesher::mesh(geometry, params, results, progress),
    }
}

/// Stages 1 to 9 of docs/mesh_octree.md, with the pass loop of section 1.
fn octree_mesh(
    geometry: &Geometry,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<TetMesh, FeatureError> {
    check(geometry)?;
    let stl = &geometry.mesh;
    let bvh = Bvh::new(stl);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &stl.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let ext = [0, 1, 2].map(|k| hi[k] - lo[k]);
    let h_global = if params.h_global > 0.0 {
        params.h_global
    } else {
        dot(ext, ext).sqrt() / 4.0
    };
    progress("size field", 0);
    let size = SizeField::new(geometry, &bvh, h_global, params.k_curv, params.g, results);
    progress("feature nodes", 0);
    let (nodes, segments) = feature_nodes(geometry, |p| size.at(p), params.theta_max.to_radians());
    let width = ext.iter().copied().fold(0.0, f64::max) * 1.2;
    let origin = [0, 1, 2].map(|k| (lo[k] + hi[k] - width) / 2.0);
    let mut targets = Targets {
        cell: width / 64.0,
        all: vec![],
        grid: HashMap::new(),
    };
    for (n, d) in nodes.iter().zip(separation(&nodes)) {
        let target = if results.is_none() {
            d.max(size.at(n.position))
        } else {
            d
        };
        targets.push(n.position, target);
    }
    // Continuation uses only signs, so it does not need closest-point distances.
    let f = |p: Point| bvh.winding_number(stl, p) - 0.5;
    let mut pass = 0;
    let (stuffed, conflicts, boundary_face_ids, conflict_counts) = loop {
        pass += 1;
        progress("octree", pass);
        let size_max_depth = if results.is_none() {
            params.max_depth.min(6)
        } else {
            params.max_depth
        };
        let size_refine = |q: Point, w: f64| {
            let c = q.map(|x| x + w / 2.0);
            let probe = (0..8)
                .map(|i| std::array::from_fn(|k| q[k] + w * ((i >> k) & 1) as f64))
                .chain([c]);
            probe.map(|p| size.at(p)).fold(f64::INFINITY, f64::min) < w
        };
        let feature_refine = |q: Point, w: f64| targets.wants(q, w);
        let octree = if params.graded_surface {
            Octree::build_graded(
                origin,
                width,
                params.max_depth,
                size_max_depth,
                size_refine,
                feature_refine,
                f,
            )
        } else {
            Octree::build(
                origin,
                width,
                size_max_depth,
                |q, w| size_refine(q, w) || feature_refine(q, w),
                f,
            )
        };
        progress("lattice", pass);
        let lattice = Lattice::new(&octree);
        progress("feature warp", pass);
        let warp = warp::warp(&lattice, &nodes, &segments, params.beta, params.lambda);
        progress("stuffing", pass);
        let mut stuffed = stuff::stuff(
            &lattice,
            geometry,
            &bvh,
            &warp.locked,
            params.alpha_long,
            params.alpha_short,
            params.graded_surface,
        );
        progress("tags", pass);
        for face in boundary_triangles(&stuffed.tets) {
            for i in face {
                if stuffed.locks[i as usize] == Lock::Free {
                    let closest = bvh.closest(stl, stuffed.nodes[i as usize]);
                    stuffed.locks[i as usize] =
                        Lock::Face(geometry.triangle_face[closest.2 as usize]);
                }
            }
        }
        progress("quality", pass);
        quality::improve(
            &mut stuffed.nodes,
            &mut stuffed.locks,
            &mut stuffed.tets,
            geometry,
            &bvh,
            params,
        );
        let boundary_face_ids = boundary_triangles(&stuffed.tets)
            .into_iter()
            .map(|face| {
                let center = [0, 1, 2].map(|k| {
                    face.iter()
                        .map(|&i| stuffed.nodes[i as usize][k])
                        .sum::<f64>()
                        / 3.0
                });
                let closest = bvh.closest(stl, center);
                geometry.triangle_face[closest.2 as usize]
            })
            .collect();
        progress("verification", pass);
        let leaf = |p: Point| octree.leaf_containing(p).map_or(width, |l| l.1);
        let feature_conflicts = warp.conflicts.len();
        let mut conflicts = warp.conflicts;
        conflicts.extend(&stuffed.conflicts);
        let verification = quality::verify(&stuffed, &warp.paths, stl, &bvh, params, leaf);
        conflicts.extend(&verification.conflicts);
        let conflict_counts = [
            ("feature warp", feature_conflicts),
            (
                "stuffing",
                stuffed.conflicts.len() - stuffed.non_bcc_conflicts,
            ),
            ("non-BCC mixed signs", stuffed.non_bcc_conflicts),
            ("feature chains", verification.feature_chains),
            ("dihedral angles", verification.dihedral),
            ("boundary deviation", verification.boundary),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(name, n)| (name.to_owned(), n))
        .collect();
        if conflicts.is_empty() || pass >= params.max_passes {
            break (stuffed, conflicts, boundary_face_ids, conflict_counts);
        }
        let finest = width / (1u64 << octree.max_depth) as f64;
        let mut can_refine = false;
        for &p in &conflicts {
            if let Some((_, w)) = octree.leaf_containing(p)
                && w > finest
            {
                // Without grading or result sizes, conflicts stay above the first-mesh size field.
                let requested = if results.is_none() && !params.graded_surface {
                    (w / 2.0).max(size.at(p))
                } else {
                    w / 2.0
                };
                if requested < w {
                    can_refine = true;
                    targets.push(p, requested);
                }
            }
        }
        if !can_refine {
            break (stuffed, conflicts, boundary_face_ids, conflict_counts);
        }
    };
    let mut warnings = vec![];
    if !conflicts.is_empty() {
        warnings.push(format!(
            "The mesh has {} conflicts after {pass} passes. Some corners, edges or elements can be wrong.",
            conflicts.len()
        ));
    }
    let v_stl: f64 = stl
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| stl.vertices[i as usize]);
            dot(a, cross(b, c)) / 6.0
        })
        .sum();
    let v_mesh = quality::report(&stuffed.nodes, &stuffed.tets).volume;
    let error = (v_mesh - v_stl).abs() / v_stl;
    if error > 0.01 {
        warnings.push(format!(
            "The mesh volume is different from the part volume by {:.1} %.",
            100.0 * error
        ));
    }
    Ok(TetMesh {
        nodes: stuffed.nodes,
        locks: stuffed.locks,
        tets: stuffed.tets,
        boundary_face_ids,
        warnings,
        passes: pass,
        conflict_counts,
    })
}
