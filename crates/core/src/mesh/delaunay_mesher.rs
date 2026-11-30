//! Bottom-up Delaunay volume mesh generation.

use std::collections::{BTreeMap, BTreeSet};

use super::features::{FeatureError, check, delaunay_feature_nodes};
use super::size::SizeField;
use super::stuff::volume;
use super::{Params, Point, TetMesh, boundary_triangles, quality, recover, refine, surface};
use crate::geometry::Geometry;
use crate::geometry::bvh::Bvh;

fn triangle_key(mut triangle: [u32; 3]) -> [u32; 3] {
    triangle.sort_unstable();
    triangle
}

fn usable_retry(mesh: &TetMesh, geometry: &Geometry, bvh: &Bvh, theta: f64) -> bool {
    if mesh.tets.is_empty()
        || mesh
            .tets
            .iter()
            .any(|tet| volume(tet.map(|node| mesh.nodes[node as usize])) <= 0.0)
    {
        return false;
    }
    let report = quality::report(&mesh.nodes, &mesh.tets);
    if report.min_dihedral <= theta
        || report.max_dihedral >= 180.0 - theta
        || !report.min_dihedral.is_finite()
        || !report.max_dihedral.is_finite()
    {
        return false;
    }
    let stl_volume: f64 = geometry
        .mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|node| geometry.mesh.vertices[node as usize]);
            volume([[0.0; 3], a, b, c]) / 6.0
        })
        .sum();
    if (report.volume - stl_volume).abs() > 0.01 * stl_volume.abs() {
        return false;
    }
    let boundary = boundary_triangles(&mesh.tets);
    if boundary.len() != mesh.boundary_face_ids.len() {
        return false;
    }
    let present: BTreeSet<_> = mesh.boundary_face_ids.iter().copied().collect();
    if (0..geometry.faces.len() as u32).any(|face| !present.contains(&face)) {
        return false;
    }
    boundary
        .iter()
        .zip(&mesh.boundary_face_ids)
        .all(|(tri, id)| {
            let center = [0, 1, 2].map(|axis| {
                tri.iter()
                    .map(|&node| mesh.nodes[node as usize][axis])
                    .sum::<f64>()
                    / 3.0
            });
            let closest = bvh.closest(&geometry.mesh, center);
            geometry.triangle_face.get(closest.2 as usize) == Some(id)
        })
}

/// Runs the single-pass Delaunay pipeline from docs/mesh_delaunay.md.
pub fn mesh(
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
        ext.iter().map(|x| x * x).sum::<f64>().sqrt() / 4.0
    };

    let size = SizeField::new(geometry, &bvh, h_global, params.k_curv, params.g, results);
    progress("size field", 0);
    let (feature_nodes, feature_segments) = delaunay_feature_nodes(
        geometry,
        |p| size.at(p),
        params.delaunay_theta_max.to_radians(),
    );
    progress("feature nodes", 0);
    let surface = surface::remesh(
        geometry,
        &bvh,
        |p| size.at(p),
        &feature_nodes,
        &feature_segments,
        params.remesh_rounds,
    );
    progress("surface remeshing", 1);
    core_impl(
        surface,
        geometry,
        &bvh,
        &|p| size.at(p),
        params,
        results,
        true,
        progress,
    )
}

/// Runs the Delaunay core on an existing surface without an alternate mesher.
pub fn core(
    surface: surface::SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    h: impl Fn(Point) -> f64,
    params: &Params,
) -> Result<TetMesh, FeatureError> {
    core_impl(
        surface,
        geometry,
        bvh,
        &h,
        params,
        None,
        false,
        &mut |_, _| {},
    )
}

#[allow(clippy::too_many_arguments)]
fn core_impl(
    surface: surface::SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    h: &dyn Fn(Point) -> f64,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    octree_fallback: bool,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<TetMesh, FeatureError> {
    let has_inner = surface.locks.contains(&super::Lock::Inner);
    let max_steiner = params
        .max_steiner_factor
        .saturating_mul(surface.nodes.len());
    let retry_surface = surface::SurfaceMesh {
        nodes: surface.nodes.clone(),
        locks: surface.locks.clone(),
        triangles: surface.triangles.clone(),
        face_ids: surface.face_ids.clone(),
    };
    let recovered = recover::recover(surface, geometry, bvh, max_steiner);
    // Retry a clean flat-hull failure. Do not repeat a divergent split sequence.
    let recovered = if recovered.tets.is_empty() && recovered.warnings.len() == 2 {
        recover::recover_with_enclosure(retry_surface, geometry, bvh, max_steiner, 16.0)
    } else {
        recovered
    };
    progress("boundary recovery", 1);
    if has_inner && (recovered.missing_edges > 0 || recovered.missing_faces > 0) {
        return Err(FeatureError::UnrecoveredInner {
            missing_edges: recovered.missing_edges,
            missing_faces: recovered.missing_faces,
        });
    }
    if recovered.tets.is_empty() && octree_fallback && !has_inner {
        let mesh = super::octree_mesh(geometry, params, results, progress)?;
        if mesh.tets.is_empty() {
            return Err(FeatureError::NoElements {
                boundary_recovered: false,
                missing_edges: recovered.missing_edges,
                missing_faces: recovered.missing_faces,
            });
        }
        return Ok(mesh);
    }
    if recovered.tets.is_empty() {
        return Err(FeatureError::NoElements {
            boundary_recovered: false,
            missing_edges: recovered.missing_edges,
            missing_faces: recovered.missing_faces,
        });
    }
    let mut refined = refine::refine(
        recovered,
        h,
        geometry,
        bvh,
        params.b,
        params.max_refine_points,
    );
    progress("refinement", 1);

    quality::improve(
        &mut refined.nodes,
        &mut refined.locks,
        &mut refined.tets,
        geometry,
        bvh,
        params,
    );
    progress("quality", 1);

    let separation = refine::separate_features(&mut refined, geometry, params.max_refine_points);
    progress("feature separation", 1);

    if refined.tets.is_empty() {
        return Err(FeatureError::NoElements {
            boundary_recovered: true,
            missing_edges: 0,
            missing_faces: 0,
        });
    }
    let mut face_ids = BTreeMap::new();
    for (&triangle, &id) in refined.boundary.iter().zip(&refined.face_ids) {
        face_ids.insert(triangle_key(triangle), id);
    }
    let boundary = boundary_triangles(&refined.tets);
    assert_eq!(
        boundary.len(),
        face_ids.len(),
        "quality improvement changed boundary connectivity"
    );
    let boundary_face_ids = boundary
        .into_iter()
        .map(|triangle| {
            *face_ids
                .get(&triangle_key(triangle))
                .expect("quality improvement changed a boundary triangle")
        })
        .collect();

    let mut warnings = std::mem::take(&mut refined.warnings);

    let bad_dihedral = crate::par::map_reduce(
        refined.tets.len(),
        4096,
        |range| {
            refined.tets[range]
                .iter()
                .filter(|&&tet| {
                    let points = tet.map(|node| refined.nodes[node as usize]);
                    let angles = quality::dihedral_angles(points);
                    let min = angles.iter().copied().fold(f64::INFINITY, f64::min);
                    let max = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    volume(points) <= 0.0
                        || !min.is_finite()
                        || !max.is_finite()
                        || min <= params.theta_reject
                        || max >= 180.0 - params.theta_reject
                })
                .count()
        },
        |a, b| a + b,
    )
    .unwrap_or(0);
    if bad_dihedral > 0 {
        let retry_params = Params {
            graded_surface: true,
            ..params.clone()
        };
        if octree_fallback
            && !has_inner
            && let Ok(retry) = super::octree_mesh(geometry, &retry_params, results, progress)
            && usable_retry(&retry, geometry, bvh, params.theta_reject)
        {
            return Ok(retry);
        }
        warnings.push(format!(
            "{bad_dihedral} tetrahedra remain outside the dihedral-angle target of {:.1} degrees.",
            params.theta_reject
        ));
    }
    let mut conflict_counts = BTreeMap::new();
    if bad_dihedral > 0 {
        conflict_counts.insert("dihedral angles".to_owned(), bad_dihedral);
    }
    let bad_features = separation.invalid_tets + separation.invalid_boundary_triangles;
    if bad_features > 0 {
        conflict_counts.insert("non-adjacent feature contacts".to_owned(), bad_features);
    }
    if separation.missing_open_edges > 0 {
        conflict_counts.insert(
            "open feature interiors".to_owned(),
            separation.missing_open_edges,
        );
    }

    let v_stl: f64 = geometry
        .mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|i| geometry.mesh.vertices[i as usize]);
            volume([[0.0; 3], a, b, c]) / 6.0
        })
        .sum();
    let v_mesh = quality::report(&refined.nodes, &refined.tets).volume;
    let error = (v_mesh - v_stl).abs() / v_stl.abs().max(f64::MIN_POSITIVE);
    if !has_inner && error > 0.01 {
        warnings.push(format!(
            "The mesh volume is different from the part volume by {:.1} %.",
            100.0 * error
        ));
    }
    progress("tags and checks", 1);

    Ok(TetMesh {
        nodes: refined.nodes,
        locks: refined.locks,
        tets: refined.tets,
        boundary_face_ids,
        warnings,
        passes: 1,
        conflict_counts,
    })
}
