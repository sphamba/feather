pub mod delaunay;
pub mod delaunay_mesher;
pub mod features;
pub mod imprint;
pub mod joint;
pub mod layer;
pub mod quality;
pub mod recover;
pub mod refine;
pub mod size;
pub mod surface;
pub mod sweep;
pub mod tet10;
pub mod thin;

use std::collections::BTreeMap;

use crate::geometry::Geometry;
use features::FeatureError;

pub type Point = [f64; 3];

/// Multiply-rotate hasher for integer keys of internal maps. It is fast but not
/// resistant to chosen keys, so use it only for mesh ids and point bits.
#[derive(Default)]
pub(crate) struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

pub(crate) type IdMap<K, V> =
    std::collections::HashMap<K, V, std::hash::BuildHasherDefault<IdHasher>>;
pub(crate) type IdSet<K> = std::collections::HashSet<K, std::hash::BuildHasherDefault<IdHasher>>;

/// Groups the digits in threes with U+202F when the count has 4 digits or more.
pub(crate) fn group(n: usize) -> String {
    let digits = n.to_string();
    if digits.len() < 4 {
        return digits;
    }
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{202f}');
        }
        text.push(digit);
    }
    text
}

pub(crate) fn plural(n: usize, word: &str) -> String {
    format!("{} {word}{}", group(n), if n == 1 { "" } else { "s" })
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

/// Delaunay mesh parameters. Angles are in degrees.
#[derive(Clone, Debug)]
pub struct Params {
    pub k_curv: f64,
    pub g: f64,
    pub theta_quality: f64,
    pub quality_rounds: u32,
    pub theta_reject: f64,
    /// Bounding box diagonal / 4 if not positive.
    pub h_global: f64,
    /// Maximum turning angle between Delaunay feature segments.
    pub delaunay_theta_max: f64,
    pub remesh_rounds: u32,
    /// Maximum Delaunay radius-edge ratio before refinement.
    pub b: f64,
    /// Multiplied by the surface node count to get the recovery Steiner-point limit.
    pub max_steiner_factor: usize,
    pub max_refine_points: usize,
    pub constraints: Constraints,
    /// Limits the size on curved surfaces to the radius * `k_curv` and the turn between feature
    /// segments to `delaunay_theta_max`. Else one chord sag limit from the part volume applies.
    pub follow_curvature: bool,
    /// Faces where the curvature does not limit the size.
    pub coarse_faces: Vec<u32>,
}

/// Support and load targets that the surface mesh follows.
#[derive(Clone, Debug, Default)]
pub struct Constraints {
    /// Surface points that become mesh nodes.
    pub points: Vec<Point>,
    pub zones: Vec<Zone>,
    /// Tangent edges that stay mesh edges. The mesh can go across the other tangent edges.
    pub edges: Vec<u32>,
}

/// Surface region within `radius` of the target polylines, connected to the target. Its
/// boundary becomes mesh edges. `clip` keeps the region on the face at the target.
#[derive(Clone, Debug)]
pub struct Zone {
    pub polylines: Vec<Vec<Point>>,
    pub radius: f64,
    pub clip: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            k_curv: 0.5,
            g: 1.5,
            theta_quality: 15.0,
            quality_rounds: 10,
            theta_reject: 2.0,
            h_global: 0.0,
            delaunay_theta_max: 24.0,
            remesh_rounds: 5,
            b: 2.0,
            max_steiner_factor: 4,
            max_refine_points: 200_000,
            constraints: Constraints::default(),
            follow_curvature: false,
            coarse_faces: Vec::new(),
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

/// The default global element size: a quarter of the bounding box diagonal of `points`.
pub fn default_size(points: &[Point]) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt() / 4.0
}

pub fn volume(p: [Point; 4]) -> f64 {
    let d = |i: usize| [0, 1, 2].map(|k| p[i][k] - p[0][k]);
    let (a, b, c) = (d(1), d(2), d(3));
    let v = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0]);
    // Below the floating-point error bound of the determinant, only the exact predicate gives the sign.
    let bound = 1e-15
        * [a, b, c]
            .iter()
            .map(|e| e.iter().map(|x| x.abs()).sum::<f64>())
            .product::<f64>();
    if v.abs() > bound {
        v
    } else {
        -delaunay::Delaunay::orient(p[0], p[1], p[2], p[3])
    }
}

/// Outward boundary triangles in a deterministic order.
pub fn boundary_triangles(tets: &[[u32; 4]]) -> Vec<[u32; 3]> {
    let mut faces: Vec<([u32; 3], [u32; 3])> = tets
        .iter()
        .flat_map(|&[a, b, c, d]| {
            [[a, c, b], [a, b, d], [b, c, d], [a, d, c]].map(|face| {
                let mut key = face;
                key.sort_unstable();
                (key, face)
            })
        })
        .collect();
    faces.sort_unstable_by_key(|&(key, _)| key);
    faces
        .chunk_by(|a, b| a.0 == b.0)
        .filter_map(|group| (group.len() == 1).then_some(group[0].1))
        .collect()
}

pub fn mesh(
    geometry: &Geometry,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<TetMesh, FeatureError> {
    delaunay_mesher::mesh(geometry, params, results, progress)
}

#[cfg(test)]
mod tests {
    #[test]
    fn groups_counts_from_four_digits() {
        let texts = [0, 999, 1234, 1_234_567].map(super::group);
        assert_eq!(
            texts,
            ["0", "999", "1\u{202f}234", "1\u{202f}234\u{202f}567"]
        );
        assert_eq!(super::plural(12345, "node"), "12\u{202f}345 nodes");
    }
}
