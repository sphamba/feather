use std::collections::HashMap;

use super::features::{FeatureError, delaunay_feature_nodes, sag_feature_nodes};
use super::size::SizeField;
use super::thin::{ThinPair, thin_pairs};
use super::{Lock, Params, Point, default_size, surface};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, sub, unit};
use crate::stl::Mesh;

/// The surface of a swept part: the mesh of the source face A, the projections of its nodes on the
/// target face B, and the side face of each boundary edge of A.
pub struct SweptSurface {
    pub pair: ThinPair,
    /// The nodes of A, then their projections on B in the same order.
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    /// The outward triangles of A. B has the same triangles on the projected nodes, reversed.
    pub triangles: Vec<[u32; 3]>,
    /// The boundary edges of A, in the direction of their triangle, with the id of the side face.
    pub sides: Vec<([u32; 2], u32)>,
}

impl SweptSurface {
    /// The count of nodes of A.
    pub fn source_count(&self) -> usize {
        self.nodes.len() / 2
    }
}

/// The thin pair of a swept part: the part has one thin pair, and each other face touches both
/// faces of the pair.
pub fn swept_pair(geometry: &Geometry, bvh: &Bvh, h: f64) -> Option<ThinPair> {
    let [pair] = thin_pairs(geometry, bvh, h)[..] else {
        return None;
    };
    let mut touches = vec![[false; 2]; geometry.faces.len()];
    for edge in &geometry.edges {
        for (side, face) in [pair.source, pair.target].into_iter().enumerate() {
            if edge.faces.contains(&face) {
                for &other in &edge.faces {
                    touches[other as usize][side] = true;
                }
            }
        }
    }
    (0..geometry.faces.len() as u32)
        .all(|face| {
            face == pair.source || face == pair.target || touches[face as usize] == [true, true]
        })
        .then_some(pair)
}

fn closest_on_segment(p: Point, a: Point, b: Point) -> Point {
    let ab = sub(b, a);
    let length2 = dot(ab, ab);
    let s = if length2 > 0.0 {
        (dot(sub(p, a), ab) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    [0, 1, 2].map(|k| a[k] + s * ab[k])
}

fn distance2(a: Point, b: Point) -> f64 {
    let d = sub(a, b);
    dot(d, d)
}

/// The surface of a swept part, or `None` if the part is not a swept part or a node of A has no
/// projection on B. On the pair faces, the local thickness does not limit the size.
pub fn swept_surface(
    geometry: &Geometry,
    bvh: &Bvh,
    params: &Params,
    thickness: f64,
) -> Result<Option<SweptSurface>, FeatureError> {
    let h_global = if params.h_global > 0.0 {
        params.h_global
    } else {
        default_size(&geometry.mesh.vertices)
    };
    let Some(pair) = swept_pair(geometry, bvh, h_global) else {
        return Ok(None);
    };
    let size = SizeField::with_free_faces(
        geometry,
        bvh,
        h_global,
        params.k_curv,
        params.follow_curvature,
        thickness,
        params.g,
        None,
        &[pair.source, pair.target],
    );
    let target = |point: Point| size.at(point);
    let theta_max = params.delaunay_theta_max.to_radians();
    let (feature_nodes, feature_segments) = if params.follow_curvature {
        delaunay_feature_nodes(geometry, target, theta_max, &[])
    } else {
        sag_feature_nodes(
            geometry,
            target,
            theta_max,
            size.sag,
            thickness,
            |_| false,
            &[],
        )
    };
    let outer = surface::remesh(
        geometry,
        bvh,
        target,
        &feature_nodes,
        &feature_segments,
        params.remesh_rounds,
    )?;

    // The triangles of A on compact node ids.
    let mut ids = HashMap::new();
    let mut nodes = Vec::new();
    let mut locks = Vec::new();
    let mut triangles = Vec::new();
    for (triangle, &face) in outer.triangles.iter().zip(&outer.face_ids) {
        if face == pair.source {
            triangles.push(triangle.map(|node| {
                *ids.entry(node).or_insert_with(|| {
                    nodes.push(outer.nodes[node as usize]);
                    locks.push(outer.locks[node as usize]);
                    nodes.len() as u32 - 1
                })
            }));
        }
    }
    let count = nodes.len();
    let mut normals = vec![[0.0; 3]; count];
    for triangle in &triangles {
        let [a, b, c] = triangle.map(|node| nodes[node as usize]);
        let normal = cross(sub(b, a), sub(c, a));
        for &node in triangle {
            let sum = &mut normals[node as usize];
            *sum = [0, 1, 2].map(|k| sum[k] + normal[k]);
        }
    }

    // The boundary edges of A with the side face across each edge.
    let mut directed = HashMap::new();
    for triangle in &triangles {
        for k in 0..3 {
            directed.insert([triangle[k], triangle[(k + 1) % 3]], ());
        }
    }
    let mut across = HashMap::new();
    for (triangle, &face) in outer.triangles.iter().zip(&outer.face_ids) {
        if face != pair.source {
            for k in 0..3 {
                across.insert([triangle[(k + 1) % 3], triangle[k]], face);
            }
        }
    }
    let original: Vec<u32> = {
        let mut original = vec![0; count];
        for (&old, &new) in &ids {
            original[new as usize] = old;
        }
        original
    };
    let mut sides = Vec::new();
    let mut boundary = vec![false; count];
    for triangle in &triangles {
        for k in 0..3 {
            let edge = [triangle[k], triangle[(k + 1) % 3]];
            if !directed.contains_key(&[edge[1], edge[0]]) {
                let face = across[&edge.map(|node| original[node as usize])];
                sides.push((edge, face));
                boundary[edge[0] as usize] = true;
                boundary[edge[1] as usize] = true;
            }
        }
    }

    // The projections on B: the inward ray hit, and on the boundary the closest point of the
    // boundary edges of B.
    let stl = &geometry.mesh;
    let target_mesh = Mesh {
        vertices: stl.vertices.clone(),
        triangles: geometry.faces[pair.target as usize]
            .triangles
            .iter()
            .map(|&t| stl.triangles[t as usize])
            .collect(),
    };
    let target_bvh = Bvh::new(&target_mesh);
    let mut segments = Vec::new();
    for (index, edge) in geometry.edges.iter().enumerate() {
        if edge.faces.contains(&pair.target) {
            for w in edge.points.windows(2) {
                segments.push(([w[0], w[1]].map(|v| stl.vertices[v as usize]), index as u32));
            }
        }
    }
    let corners: Vec<(Point, u32)> = geometry
        .vertices
        .iter()
        .enumerate()
        .map(|(index, vertex)| (stl.vertices[vertex.point as usize], index as u32))
        .filter(|&(point, _)| segments.iter().any(|(segment, _)| segment.contains(&point)))
        .collect();
    for node in 0..count {
        let p = nodes[node];
        let normal = unit(normals[node]);
        let hit = target_bvh
            .ray(&target_mesh, p, normal.map(|n| -n))
            .map(|(distance, _)| [0, 1, 2].map(|k| p[k] - distance * normal[k]));
        let (point, lock) = if let Lock::Corner(_) = locks[node] {
            let (point, index) = corners
                .iter()
                .copied()
                .min_by(|a, b| distance2(p, a.0).total_cmp(&distance2(p, b.0)))
                .expect("the target face has corners");
            (point, Lock::Corner(index))
        } else if boundary[node] {
            let guess = hit.unwrap_or_else(|| [0, 1, 2].map(|k| p[k] - pair.thickness * normal[k]));
            segments
                .iter()
                .map(|&([a, b], edge)| (closest_on_segment(guess, a, b), edge))
                .min_by(|a, b| distance2(guess, a.0).total_cmp(&distance2(guess, b.0)))
                .map(|(point, edge)| (point, Lock::Edge(edge)))
                .expect("the target face has boundary edges")
        } else {
            let Some(point) = hit else {
                return Ok(None);
            };
            (point, Lock::Face(pair.target))
        };
        nodes.push(point);
        locks.push(lock);
    }
    Ok(Some(SweptSurface {
        pair,
        nodes,
        locks,
        triangles,
        sides,
    }))
}
