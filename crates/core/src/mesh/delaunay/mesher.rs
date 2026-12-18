//! Bottom-up Delaunay volume mesh generation.

use std::collections::BTreeMap;

use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, bodies};
use crate::mesh::delaunay::{recover, refine};
use crate::mesh::size::SizeField;
use crate::mesh::surface::features::{
    FeatureError, check, delaunay_feature_nodes, sag_feature_nodes,
};
use crate::mesh::surface::imprint::{Imprint, imprint};
use crate::mesh::{Params, Point, TetMesh, boundary_triangles, group, quality, surface, volume};

fn triangle_key(mut triangle: [u32; 3]) -> [u32; 3] {
    triangle.sort_unstable();
    triangle
}

fn count_bad_dihedral(mesh: &refine::Refined, theta: f64) -> usize {
    crate::util::par::map_reduce(
        mesh.tets.len(),
        4096,
        |range| {
            mesh.tets[range]
                .iter()
                .filter(|&&tet| {
                    let points = tet.map(|node| mesh.nodes[node as usize]);
                    let angles = quality::dihedral_angles(points);
                    let min = angles.iter().copied().fold(f64::INFINITY, f64::min);
                    let max = angles.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    volume(points) <= 0.0
                        || !min.is_finite()
                        || !max.is_finite()
                        || min <= theta
                        || max >= 180.0 - theta
                })
                .count()
        },
        |a, b| a + b,
    )
    .unwrap_or(0)
}

fn improve_and_separate(
    refined: &mut refine::Refined,
    geometry: &Geometry,
    source: Option<&Imprint>,
    bvh: &Bvh,
    params: &Params,
    progress: &mut dyn FnMut(&str, u32),
) -> refine::FeatureSeparationReport {
    quality::improve(
        &mut refined.nodes,
        &mut refined.locks,
        &mut refined.tets,
        &refined.boundary,
        geometry,
        bvh,
        params,
    );
    progress("quality", 1);
    let separation = if refined
        .boundary
        .iter()
        .flatten()
        .all(|&node| refined.locks[node as usize] == crate::mesh::Lock::Inner)
    {
        Default::default()
    } else {
        refine::separate_features(refined, geometry, source, params.max_refine_points)
    };
    progress("feature separation", 1);
    separation
}

/// Runs the single-pass Delaunay pipeline from docs/design/0002-mesh-delaunay.md.
pub fn mesh(
    geometry: &Geometry,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<TetMesh, FeatureError> {
    check(geometry)?;
    let part = geometry;
    let stl = &geometry.mesh;
    let bvh = Bvh::new(stl);
    let h_global = if params.h_global > 0.0 {
        params.h_global
    } else {
        crate::mesh::default_size(&stl.vertices)
    };
    let mut size = SizeField::with_free_faces(
        geometry,
        &bvh,
        h_global,
        params.k_curv,
        params.follow_curvature,
        0.0,
        params.g,
        results,
        &[],
        &params.coarse_faces,
    );
    if let Some((gap, position)) = size.narrow_gap {
        return Err(FeatureError::NarrowGap {
            gap,
            min: size.h_min,
            position,
        });
    }
    progress("size field", 0);
    let imprinted = imprint(geometry, &params.constraints, |p| size.at(p));
    if let Some(imprinted) = &imprinted {
        let sizes: Vec<_> = imprinted
            .curve
            .iter()
            .map(|&(point, radius)| (point, radius * params.delaunay_theta_max.to_radians()))
            .collect();
        size.limit(&sizes, params.g);
    }
    let (geometry, bvh) = match &imprinted {
        Some(imprinted) => (&imprinted.geometry, Bvh::new(&imprinted.geometry.mesh)),
        None => (geometry, bvh),
    };
    let zone_curve = imprinted
        .as_ref()
        .map_or(&[][..], |imprinted| &imprinted.curve);
    let attempt = |size: &SizeField,
                   progress: &mut dyn FnMut(&str, u32)|
     -> Result<(TetMesh, bool), FeatureError> {
        let (feature_nodes, feature_segments) = if params.follow_curvature {
            delaunay_feature_nodes(
                geometry,
                |p| size.at(p),
                params.delaunay_theta_max.to_radians(),
                zone_curve,
            )
        } else {
            sag_feature_nodes(
                geometry,
                |p| size.at(p),
                params.delaunay_theta_max.to_radians(),
                size.sag,
                0.0,
                |_| false,
                zone_curve,
            )
        };
        progress("feature nodes", 0);
        let surface = surface::remesh(
            geometry,
            &bvh,
            |p| size.at(p),
            &feature_nodes,
            &feature_segments,
            params.remesh_rounds,
        )?;
        progress("surface remeshing", 1);
        let has_inner = surface.locks.contains(&crate::mesh::Lock::Inner);
        let labels = bodies(&surface.nodes, &surface.triangles);
        let count = labels.iter().max().map_or(1, |&b| b + 1);
        let mesh = if count > 1 && !has_inner {
            // Each body gets its own Delaunay mesh, so a gap between two bodies needs no boundary recovery.
            let mut merged = TetMesh {
                nodes: Vec::new(),
                locks: Vec::new(),
                tets: Vec::new(),
                boundary_face_ids: Vec::new(),
                warnings: Vec::new(),
                passes: 1,
                conflict_counts: BTreeMap::new(),
            };
            for body in 0..count {
                let part = core_impl(
                    body_surface(&surface, &labels, body),
                    geometry,
                    imprinted.as_ref(),
                    &bvh,
                    &|p| size.at(p),
                    params,
                    progress,
                )?;
                let offset = merged.nodes.len() as u32;
                merged.nodes.extend(part.nodes);
                merged.locks.extend(part.locks);
                merged
                    .tets
                    .extend(part.tets.iter().map(|tet| tet.map(|node| node + offset)));
                merged.boundary_face_ids.extend(part.boundary_face_ids);
                merged.warnings.extend(part.warnings);
                for (conflict, n) in part.conflict_counts {
                    *merged.conflict_counts.entry(conflict).or_default() += n;
                }
            }
            merged
        } else {
            core_impl(
                surface,
                geometry,
                imprinted.as_ref(),
                &bvh,
                &|p| size.at(p),
                params,
                progress,
            )?
        };
        Ok((mesh, has_inner))
    };
    let (mut mesh, has_inner) = match attempt(&size, progress) {
        // Boundary recovery fails when the remesh cannot match both walls of a gap, so mesh the gaps finer once.
        Err(FeatureError::NoElements {
            boundary_recovered: false,
            ..
        }) if !size.gaps.is_empty() => {
            let gaps = std::mem::take(&mut size.gaps);
            size.limit(&gaps, params.g);
            attempt(&size, progress)?
        }
        result => result?,
    };
    if !has_inner {
        mesh.warnings.extend(volume_warning(part, &mesh));
    }
    if let Some(imprinted) = imprinted {
        imprinted.restore(
            &mesh.nodes,
            || boundary_triangles(&mesh.tets),
            &mut mesh.locks,
            &mut mesh.boundary_face_ids,
        );
    }
    Ok(mesh)
}

/// Runs the Delaunay core on an existing surface.
pub fn core(
    surface: surface::SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    h: impl Fn(Point) -> f64 + Sync,
    params: &Params,
) -> Result<TetMesh, FeatureError> {
    let recovered = recover_surface(surface, geometry, bvh, params);
    core_recovered(recovered, geometry, bvh, h, params)
}

/// Continues `core` after its boundary recovery.
pub(crate) fn core_recovered(
    recovered: recover::Recovered,
    geometry: &Geometry,
    bvh: &Bvh,
    h: impl Fn(Point) -> f64 + Sync,
    params: &Params,
) -> Result<TetMesh, FeatureError> {
    let has_inner = recovered.locks.contains(&crate::mesh::Lock::Inner);
    let mut mesh = finish(recovered, geometry, None, bvh, &h, params, &mut |_, _| {})?;
    if !has_inner {
        mesh.warnings.extend(volume_warning(geometry, &mesh));
    }
    Ok(mesh)
}

/// The triangles of one body, with the nodes they use in their original order.
fn body_surface(surface: &surface::SurfaceMesh, labels: &[u32], body: u32) -> surface::SurfaceMesh {
    let mut index = vec![u32::MAX; surface.nodes.len()];
    for (tri, _) in surface
        .triangles
        .iter()
        .zip(labels)
        .filter(|(_, l)| **l == body)
    {
        for &v in tri {
            index[v as usize] = 0;
        }
    }
    let mut part = surface::SurfaceMesh {
        nodes: Vec::new(),
        locks: Vec::new(),
        triangles: Vec::new(),
        face_ids: Vec::new(),
    };
    for (v, i) in index.iter_mut().enumerate().filter(|(_, i)| **i == 0) {
        *i = part.nodes.len() as u32;
        part.nodes.push(surface.nodes[v]);
        part.locks.push(surface.locks[v]);
    }
    for ((tri, &id), _) in surface
        .triangles
        .iter()
        .zip(&surface.face_ids)
        .zip(labels)
        .filter(|(_, l)| **l == body)
    {
        part.triangles.push(tri.map(|v| index[v as usize]));
        part.face_ids.push(id);
    }
    part
}

fn volume_warning(geometry: &Geometry, mesh: &TetMesh) -> Option<String> {
    let v_stl: f64 = geometry
        .mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|i| geometry.mesh.vertices[i as usize]);
            volume([[0.0; 3], a, b, c]) / 6.0
        })
        .sum();
    let v_mesh = quality::report(&mesh.nodes, &mesh.tets).volume;
    let error = (v_mesh - v_stl).abs() / v_stl.abs().max(f64::MIN_POSITIVE);
    (error > 0.01).then(|| {
        format!(
            "The mesh volume is different from the part volume by {:.1} %.",
            100.0 * error
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn core_impl(
    surface: surface::SurfaceMesh,
    geometry: &Geometry,
    source: Option<&Imprint>,
    bvh: &Bvh,
    h: &(dyn Fn(Point) -> f64 + Sync),
    params: &Params,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<TetMesh, FeatureError> {
    let recovered = recover_surface(surface, geometry, bvh, params);
    finish(recovered, geometry, source, bvh, h, params, progress)
}

const INNER_ENCLOSURE: f64 = 16.0;

/// The Delaunay edges between the nodes of `surface` that `recover_surface` starts from.
pub(crate) fn start_edges(
    surface: &surface::SurfaceMesh,
    geometry: &Geometry,
) -> std::collections::BTreeSet<[u32; 2]> {
    let enclosure = if surface.locks.contains(&crate::mesh::Lock::Inner) {
        INNER_ENCLOSURE
    } else {
        recover::ENCLOSURE
    };
    recover::delaunay_edges(&surface.nodes, geometry, enclosure)
}

pub(crate) fn recover_surface(
    surface: surface::SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    params: &Params,
) -> recover::Recovered {
    let max_steiner = params
        .max_steiner_factor
        .saturating_mul(surface.nodes.len());
    if surface.locks.contains(&crate::mesh::Lock::Inner) {
        return recover::recover_with_enclosure(
            surface,
            geometry,
            bvh,
            max_steiner,
            INNER_ENCLOSURE,
        );
    }
    let retry_surface = surface.clone();
    let recovered = recover::recover(surface, geometry, bvh, max_steiner);
    // Retry a clean flat-hull failure. Do not repeat a divergent split sequence.
    if recovered.tets.is_empty() && recovered.warnings.len() == 2 {
        recover::recover_with_enclosure(retry_surface, geometry, bvh, max_steiner, INNER_ENCLOSURE)
    } else {
        recovered
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    recovered: recover::Recovered,
    geometry: &Geometry,
    source: Option<&Imprint>,
    bvh: &Bvh,
    h: &(dyn Fn(Point) -> f64 + Sync),
    params: &Params,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<TetMesh, FeatureError> {
    let has_inner = recovered.locks.contains(&crate::mesh::Lock::Inner);
    progress("boundary recovery", 1);
    if has_inner && (recovered.missing_edges > 0 || recovered.missing_faces > 0) {
        return Err(FeatureError::UnrecoveredInner {
            missing_edges: recovered.missing_edges,
            missing_faces: recovered.missing_faces,
        });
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

    let retry_refined = refined.clone();
    let mut separation =
        improve_and_separate(&mut refined, geometry, source, bvh, params, progress);
    let mut bad_dihedral = count_bad_dihedral(&refined, params.theta_reject);
    let retry_params = Params {
        quality_rounds: 20,
        theta_quality: 20.0,
        ..params.clone()
    };
    if bad_dihedral > 0 && refine::split_fixed_slivers(&mut refined, geometry, params.theta_reject)
    {
        // The node that splits a flat sliver can need the flips and moves of the retry around it.
        for quality_params in [params, &retry_params] {
            if bad_dihedral == 0 {
                break;
            }
            quality::improve(
                &mut refined.nodes,
                &mut refined.locks,
                &mut refined.tets,
                &refined.boundary,
                geometry,
                bvh,
                quality_params,
            );
            bad_dihedral = count_bad_dihedral(&refined, params.theta_reject);
        }
    }
    if bad_dihedral > 0 {
        refined = retry_refined;
        separation =
            improve_and_separate(&mut refined, geometry, source, bvh, &retry_params, progress);
        quality::improve(
            &mut refined.nodes,
            &mut refined.locks,
            &mut refined.tets,
            &refined.boundary,
            geometry,
            bvh,
            &retry_params,
        );
        if refine::split_fixed_slivers(&mut refined, geometry, params.theta_reject) {
            quality::improve(
                &mut refined.nodes,
                &mut refined.locks,
                &mut refined.tets,
                &refined.boundary,
                geometry,
                bvh,
                &retry_params,
            );
        }
        progress("quality", 1);
        bad_dihedral = count_bad_dihedral(&refined, params.theta_reject);
    }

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
    if boundary.len() != face_ids.len() {
        return Err(FeatureError::BoundaryChanged);
    }
    let boundary_face_ids = boundary
        .into_iter()
        .map(|triangle| face_ids.get(&triangle_key(triangle)).copied())
        .collect::<Option<_>>()
        .ok_or(FeatureError::BoundaryChanged)?;

    let mut warnings = std::mem::take(&mut refined.warnings);

    if bad_dihedral > 0 {
        warnings.push(format!(
            "{} tetrahedra remain outside the dihedral-angle target of {:.1} degrees.",
            group(bad_dihedral),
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
