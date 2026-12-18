use std::collections::{HashMap, HashSet};

use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, Vertex, cross, dot, sub, unit};
use crate::io::stl::Mesh;
use crate::mesh::layer::thin::{ThinPair, cut_edges, thin_pairs};
use crate::mesh::layer::{
    LayerMesh, QuadraticCells, compact_layer_mesh, curve_mid_edge_nodes, layer_volumes,
    straighten_invalid_tets,
};
use crate::mesh::quality::project_face;
use crate::mesh::size::SizeField;
use crate::mesh::surface::SurfaceMesh;
use crate::mesh::surface::features::{
    FeatureError, FeatureNode, FeatureSegment, delaunay_feature_nodes, sag_feature_nodes,
};
use crate::mesh::tet10::edge_key;
use crate::mesh::{Lock, Params, Point, default_size, surface, volume};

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
    /// The unit outward normals at the nodes of A.
    pub normals: Vec<Point>,
}

impl SweptSurface {
    /// The count of nodes of A.
    pub fn source_count(&self) -> usize {
        self.nodes.len() / 2
    }
}

/// The thin pair of a swept part: the part has one thin pair, the faces of the pair do not touch,
/// and each other face touches both faces of the pair.
pub fn swept_pair(geometry: &Geometry, bvh: &Bvh, h: f64) -> Option<ThinPair> {
    let [pair] = thin_pairs(geometry, bvh, h)[..] else {
        return None;
    };
    if pair.partial || !cut_edges(geometry, &pair).is_empty() {
        return None;
    }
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
            let in_pair = face == pair.source || face == pair.target;
            in_pair != (touches[face as usize] == [true, true])
        })
        .then_some(pair)
}

pub(super) fn closest_on_segment(p: Point, a: Point, b: Point) -> Point {
    let ab = sub(b, a);
    let length2 = dot(ab, ab);
    let s = if length2 > 0.0 {
        (dot(sub(p, a), ab) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    [0, 1, 2].map(|k| a[k] + s * ab[k])
}

pub(super) fn distance2(a: Point, b: Point) -> f64 {
    let d = sub(a, b);
    dot(d, d)
}

fn facet_normal(geometry: &Geometry, triangle: u32) -> Point {
    let [a, b, c] =
        geometry.mesh.triangles[triangle as usize].map(|v| geometry.mesh.vertices[v as usize]);
    cross(sub(b, a), sub(c, a))
}

/// True if the inner offset by `t` of a boundary edge of A folds back, as on a convex side round
/// with a radius less than `t`.
pub(super) fn rim_folds(geometry: &Geometry, bvh: &Bvh, source: u32, t: f64) -> bool {
    let rims = geometry
        .edges
        .iter()
        .filter(|edge| edge.faces.contains(&source));
    rims.into_iter().any(|edge| {
        let Some(&side) = edge.faces.iter().find(|&&face| face != source) else {
            return false;
        };
        let offsets: Vec<(Point, Point)> = edge
            .points
            .windows(2)
            .map(|w| {
                let [a, b] = [w[0], w[1]].map(|v| geometry.mesh.vertices[v as usize]);
                let m = [0, 1, 2].map(|k| 0.5 * (a[k] + b[k]));
                let n = project_face(geometry, bvh, side, m).map_or([0.0; 3], |(_, triangle)| {
                    unit(facet_normal(geometry, triangle))
                });
                (m, [0, 1, 2].map(|k| m[k] - t * n[k]))
            })
            .collect();
        offsets
            .windows(2)
            .any(|w| dot(sub(w[1].1, w[0].1), sub(w[1].0, w[0].0)) <= 0.0)
    })
}

/// The surface of a swept part, or `None` if the part is not a swept part, a node of A has no
/// projection on B, or the inner offset by a wall `thickness` folds at a boundary edge of A. On
/// the pair faces, the local thickness does not limit the size.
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
    // With walls, the infill between them must be thin.
    let Some(pair) = swept_pair(geometry, bvh, h_global + 4.0 * thickness) else {
        return Ok(None);
    };
    if thickness > 0.0 && rim_folds(geometry, bvh, pair.source, thickness) {
        return Ok(None);
    }
    let size = free_size(geometry, bvh, params, h_global, thickness, &[pair]);
    let outer = remesh(geometry, bvh, params, &size, thickness, &[], |_, _| {})?;
    Ok(area_surface(geometry, bvh, &outer, pair, &[]).map(|(surface, _)| surface))
}

/// The size field where the local thickness does not limit the size on the faces of the pairs.
pub(super) fn free_size(
    geometry: &Geometry,
    bvh: &Bvh,
    params: &Params,
    h_global: f64,
    thickness: f64,
    pairs: &[ThinPair],
) -> SizeField {
    let free: Vec<u32> = pairs
        .iter()
        .flat_map(|pair| [pair.source, pair.target])
        .collect();
    SizeField::with_free_faces(
        geometry,
        bvh,
        h_global,
        params.k_curv,
        params.follow_curvature,
        thickness,
        params.g,
        None,
        &free,
        &params.coarse_faces,
    )
}

/// The surface mesh of the part. `adjust` can change the feature nodes before the remesh. The
/// remesh does not split or join the feature segments on the straight `lines`.
pub(super) fn remesh(
    geometry: &Geometry,
    bvh: &Bvh,
    params: &Params,
    size: &SizeField,
    thickness: f64,
    lines: &[[Point; 2]],
    adjust: impl FnOnce(&mut Vec<FeatureNode>, &mut Vec<FeatureSegment>),
) -> Result<SurfaceMesh, FeatureError> {
    let target = |point: Point| size.at(point);
    let theta_max = params.delaunay_theta_max.to_radians();
    let (mut feature_nodes, mut feature_segments) = if params.follow_curvature {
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
    adjust(&mut feature_nodes, &mut feature_segments);
    let longest = lines
        .iter()
        .map(|&[a, b]| distance2(a, b).sqrt())
        .fold(0.0, f64::max);
    let tolerance = 1e-6 * longest;
    let on_line = |p: Point| {
        lines
            .iter()
            .any(|&[a, b]| distance2(p, closest_on_segment(p, a, b)) <= tolerance * tolerance)
    };
    surface::remesh(
        geometry,
        bvh,
        |p: Point| {
            let h = size.at(p);
            if on_line(p) { h.max(2.0 * longest) } else { h }
        },
        &feature_nodes,
        &feature_segments,
        params.remesh_rounds,
    )
}

/// The surface of the thin area of `pair` on the surface mesh `outer`, with the node of `outer` at
/// each node of A. The boundary edges of A next to the faces `cut_faces` are cuts, with the side
/// face `u32::MAX`. `None` if a node of A has no projection on B.
pub(super) fn area_surface(
    geometry: &Geometry,
    bvh: &Bvh,
    outer: &SurfaceMesh,
    pair: ThinPair,
    cut_faces: &[u32],
) -> Option<(SweptSurface, Vec<u32>)> {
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
    // The normal of the closest facet of A, which follows the part better than a coarse A mesh.
    let normals: Vec<Point> = nodes
        .iter()
        .map(|&p| {
            let (_, t) = project_face(geometry, bvh, pair.source, p).expect("A has facets");
            facet_normal(geometry, t)
        })
        .collect();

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
                let face = if cut_faces.contains(&face) {
                    u32::MAX
                } else {
                    face
                };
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
        .filter(|(_, vertex)| vertex.point != Vertex::REMOVED)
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
            (hit?, Lock::Face(pair.target))
        };
        nodes.push(point);
        locks.push(lock);
    }
    let surface = SweptSurface {
        pair,
        nodes,
        locks,
        triangles,
        sides,
        normals: normals.into_iter().map(unit).collect(),
    };
    Some((surface, original))
}

/// The smallest vector `m` with `m · n = t` for each unit normal `n`, after the merge of nearly
/// equal normals. At most 3 normals count.
fn miter(normals: &[Point], t: f64) -> Point {
    let mut unique: Vec<Point> = Vec::new();
    for &normal in normals {
        if unique.len() < 3 && !unique.iter().any(|&other| dot(other, normal) > 0.99) {
            unique.push(normal);
        }
    }
    let g = |i: usize, j: usize| dot(unique[i], unique[j]);
    let weights = match unique.len() {
        1 => vec![t],
        2 => vec![t / (1.0 + g(0, 1)); 2],
        _ => {
            let det = |m: [[f64; 3]; 3]| dot(m[0], cross(m[1], m[2]));
            let gram = [0, 1, 2].map(|i| [0, 1, 2].map(|j| g(i, j)));
            let full = det(gram);
            (0..3)
                .map(|column| {
                    let mut m = gram;
                    for row in &mut m {
                        row[column] = t;
                    }
                    det(m) / full
                })
                .collect()
        }
    };
    unique
        .iter()
        .zip(weights)
        .fold([0.0; 3], |sum, (normal, w)| {
            [0, 1, 2].map(|k| sum[k] + w * normal[k])
        })
}

/// The tets, the pyramid and the center node of a column cell.
type ColumnCells = (Vec<[u32; 4]>, Option<[u32; 5]>, Option<Point>);

/// The cells of a column cell between the triangles `upper` and `lower` of the A triangle `tri`,
/// where the quad sides `kept[k]` (edge k to k + 1) stay quads. The other quads of the edges
/// (a, b) are split from the upper node of a to the lower node of b if `first(a, b)`. One kept quad
/// gives a pyramid and a tet, no kept quad gives 3 tets. If the splits of the quads are cyclic,
/// the cell gets a center node with the index `center` and a tet on each face triangle.
fn split_column(
    nodes: &[Point],
    center: u32,
    first: impl Fn(u32, u32) -> bool,
    tri: [u32; 3],
    upper: [u32; 3],
    lower: [u32; 3],
    kept: [bool; 3],
) -> Result<ColumnCells, FeatureError> {
    let orient = |mut tet: [u32; 4]| {
        if volume(tet.map(|node| nodes[node as usize])) < 0.0 {
            tet.swap(1, 2);
        }
        tet
    };
    let invalid = || FeatureError::LayerRecovery {
        cause: "A column cell next to the rim of a thin area is not valid.".to_string(),
        position: nodes[upper[0] as usize],
    };
    if let Some(k) = kept.iter().position(|&kept| kept) {
        let (u, v, w) = (k, (k + 1) % 3, (k + 2) % 3);
        let pyramid = crate::mesh::layer::linear_pyramid(
            nodes,
            &[upper[w], upper[u], upper[v], upper[w], lower[u], lower[v]],
        )
        .ok_or_else(invalid)?;
        return Ok((
            vec![orient([upper[w], lower[w], lower[u], lower[v]])],
            Some(pyramid),
            None,
        ));
    }
    let before = |p: usize, q: usize| first(tri[p], tri[q]);
    let mut corners = [0, 1, 2];
    corners.sort_by(|&p, &q| before(q, p).cmp(&before(p, q)));
    let [i, j, k] = corners;
    if !(before(i, j) && before(j, k) && before(i, k)) {
        let mut faces = vec![upper, [lower[0], lower[2], lower[1]]];
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let [au, bu, ad, bd] = [upper[a], upper[b], lower[a], lower[b]];
            faces.extend(if first(tri[a], tri[b]) {
                [[bu, au, bd], [au, ad, bd]]
            } else {
                [[bu, au, ad], [bu, ad, bd]]
            });
        }
        let corners: Vec<u32> = upper.into_iter().chain(lower).collect();
        let point = [0, 1, 2].map(|axis| {
            corners
                .iter()
                .map(|&n| nodes[n as usize][axis])
                .sum::<f64>()
                / 6.0
        });
        let signs: Vec<f64> = faces
            .iter()
            .map(|face| {
                let [p, q, r] = face.map(|n| nodes[n as usize]);
                volume([p, q, r, point])
            })
            .collect();
        let outward = signs.iter().all(|&v| v > 0.0);
        if !outward && !signs.iter().all(|&v| v < 0.0) {
            return Err(invalid());
        }
        let tets = faces
            .into_iter()
            .map(|[p, q, r]| {
                if outward {
                    [p, q, r, center]
                } else {
                    [q, p, r, center]
                }
            })
            .collect();
        return Ok((tets, None, Some(point)));
    }
    let (x, y) = (upper, lower);
    Ok((
        vec![
            orient([x[i], y[i], y[j], y[k]]),
            orient([x[i], x[j], y[j], y[k]]),
            orient([x[i], x[j], y[k], x[k]]),
        ],
        None,
        None,
    ))
}

/// The volume mesh of a swept part: columns of cells through the thickness, from the triangles of
/// A to their projections on B. With walls (`thickness > 0` and an infill `solid`), the columns
/// have a wall, an infill and a wall layer, and the side faces have wall prisms. Else they have 2
/// layers of infill (`thickness == 0`) or of wall. A part where thin areas join thick areas gets
/// the joint mesh. `None` if the part has no such column mesh.
pub fn swept_mesh(
    geometry: &Geometry,
    solid: Option<&Geometry>,
    params: &Params,
    thickness: f64,
) -> Result<Option<LayerMesh>, FeatureError> {
    let bvh = Bvh::new(&geometry.mesh);
    let Some(surface) = swept_surface(geometry, &bvh, params, thickness)? else {
        return crate::mesh::layer::joint::joint_mesh(geometry, solid, params, thickness);
    };
    let Some(solid) = area_solid(&surface, solid, thickness) else {
        return Ok(None);
    };
    let columns = columns(geometry, &bvh, surface, solid, thickness, &|_, _| None)?;
    finish(geometry, &bvh, columns).map(Some)
}

/// The infill solid of the columns of `surface`: the `solid` if it is between A and B at each
/// inner node of A, no solid (only wall layers) if it is between them at no inner node, and `None`
/// if it is between them at some only.
pub(super) fn area_solid<'a>(
    surface: &SweptSurface,
    solid: Option<&'a Geometry>,
    thickness: f64,
) -> Option<Option<&'a Geometry>> {
    let Some(solid) = solid.filter(|_| thickness > 0.0) else {
        return Some(None);
    };
    let count = surface.source_count();
    let mut rim = vec![false; count];
    for &([a, b], _) in &surface.sides {
        rim[a as usize] = true;
        rim[b as usize] = true;
    }
    let bvh = Bvh::new(&solid.mesh);
    let inside: HashSet<bool> = (0..count)
        .filter(|&node| !rim[node])
        .map(|node| {
            let [p, q] = [node, node + count].map(|node| surface.nodes[node]);
            bvh.winding_number(&solid.mesh, [0, 1, 2].map(|k| 0.5 * (p[k] + q[k]))) > 0.5
        })
        .collect();
    match (inside.contains(&true), inside.contains(&false)) {
        (true, false) => Some(Some(solid)),
        (false, true) => Some(None),
        _ => None,
    }
}

/// The triangles of A on the indices of its nodes, and the node of each column at each level.
#[derive(Clone)]
pub(super) struct Area {
    pub triangles: Vec<[u32; 3]>,
    pub levels: Vec<Vec<u32>>,
}

/// Linear cells with their boundary faces, before the mid-edge nodes.
#[derive(Clone)]
pub(super) struct Columns {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 4]>,
    pub raw_tets: Vec<bool>,
    pub prisms: Vec<[u32; 6]>,
    pub raw_prisms: Vec<bool>,
    pub pyramids: Vec<[u32; 5]>,
    pub raw_pyramids: Vec<bool>,
    /// Outward boundary triangles with their face ids.
    pub faces: Vec<[u32; 3]>,
    pub face_ids: Vec<u32>,
    /// Outward boundary quads with their face ids.
    pub quads: Vec<[u32; 4]>,
    pub quad_ids: Vec<u32>,
    /// The column sides at the cut edges, outward from the columns.
    pub joints: Vec<[u32; 3]>,
    pub areas: Vec<Area>,
}

/// The linear column cells of a swept surface. `diagonal(p, q)` tells if the side diagonal from p to
/// q must be in the mesh, `None` if it is free.
pub(super) fn columns(
    geometry: &Geometry,
    bvh: &Bvh,
    surface: SweptSurface,
    solid: Option<&Geometry>,
    thickness: f64,
    diagonal: &dyn Fn(Point, Point) -> Option<bool>,
) -> Result<Columns, FeatureError> {
    let count = surface.source_count();
    let SweptSurface {
        pair,
        mut nodes,
        mut locks,
        triangles,
        sides,
        normals,
    } = surface;
    let mut boundary = vec![false; count];
    let mut cut = vec![false; count];
    let mut side_normals = vec![Vec::new(); count];
    let mut side_faces = vec![u32::MAX; count];
    for &([a, b], face) in &sides {
        let [pa, pb, qa] = [a, b, a + count as u32].map(|node| nodes[node as usize]);
        let normal = unit(cross(sub(pa, pb), sub(qa, pb)));
        for node in [a, b] {
            boundary[node as usize] = true;
            cut[node as usize] |= face == u32::MAX;
            // The inner nodes at a cut stay on the cut plane.
            if face != u32::MAX {
                side_normals[node as usize].push(normal);
            }
            side_faces[node as usize] = face;
        }
    }
    let walls = solid.filter(|_| thickness > 0.0);
    // The cells that split at the rim: next to the triangle faces of the side walls, or next to
    // the joints. The split diagonals go through these rim nodes.
    let rim = if walls.is_some() { &boundary } else { &cut };
    let rank = |node: u32| (!rim[node as usize], node);
    let below = |node: u32| node + count as u32;
    let source: Vec<u32> = (0..count as u32).collect();
    let target: Vec<u32> = source.iter().map(|&node| below(node)).collect();
    let add_node = |nodes: &mut Vec<Point>, locks: &mut Vec<Lock>, point, lock| {
        nodes.push(point);
        locks.push(lock);
        nodes.len() as u32 - 1
    };
    // The node of each column at each level, and the wall flag of each layer.
    let (levels, layer_walls): (Vec<Vec<u32>>, Vec<bool>) = if let Some(solid) = walls {
        let solid_bvh = Bvh::new(&solid.mesh);
        let mut inner = |outward: Point, node: u32, at: u32| {
            let mut all = vec![outward];
            all.extend(&side_normals[node as usize]);
            let m = miter(&all, thickness);
            let p = nodes[at as usize];
            let point = solid_bvh
                .closest(&solid.mesh, [0, 1, 2].map(|k| p[k] - m[k]))
                .1;
            add_node(&mut nodes, &mut locks, point, Lock::Inner)
        };
        let upper: Vec<u32> = source
            .iter()
            .map(|&node| inner(normals[node as usize], node, node))
            .collect();
        let lower: Vec<u32> = source
            .iter()
            .map(|&node| inner(normals[node as usize].map(|n| -n), node, below(node)))
            .collect();
        (
            vec![source.clone(), upper, lower, target.clone()],
            vec![true, false, true],
        )
    } else {
        let vertical: Vec<(usize, &crate::geometry::Edge)> = geometry
            .edges
            .iter()
            .enumerate()
            .filter(|(_, edge)| {
                !edge.faces.contains(&pair.source) && !edge.faces.contains(&pair.target)
            })
            .collect();
        let middle: Vec<u32> = source
            .iter()
            .map(|&node| {
                let [p, q] = [node, below(node)].map(|node| nodes[node as usize]);
                let mid = [0, 1, 2].map(|k| 0.5 * (p[k] + q[k]));
                let (point, lock) = if !boundary[node as usize] {
                    (mid, Lock::Free)
                } else if let Lock::Corner(_) = locks[node as usize] {
                    vertical
                        .iter()
                        .flat_map(|(index, edge)| {
                            edge.points.windows(2).map(move |w| {
                                let [a, b] =
                                    [w[0], w[1]].map(|v| geometry.mesh.vertices[v as usize]);
                                (closest_on_segment(mid, a, b), *index as u32)
                            })
                        })
                        .min_by(|a, b| distance2(mid, a.0).total_cmp(&distance2(mid, b.0)))
                        .filter(|&(point, _)| 16.0 * distance2(mid, point) <= distance2(p, q))
                        .map_or((mid, Lock::Free), |(point, edge)| (point, Lock::Edge(edge)))
                } else if side_faces[node as usize] == u32::MAX {
                    (mid, Lock::Free)
                } else {
                    (
                        bvh.closest(&geometry.mesh, mid).1,
                        Lock::Face(side_faces[node as usize]),
                    )
                };
                add_node(&mut nodes, &mut locks, point, lock)
            })
            .collect();
        let wall = thickness > 0.0;
        (
            vec![source.clone(), middle, target.clone()],
            vec![wall, wall],
        )
    };

    let mut across = HashMap::new();
    for (index, triangle) in triangles.iter().enumerate() {
        for k in 0..3 {
            across.insert([triangle[k], triangle[(k + 1) % 3]], index);
        }
    }
    let ring: Vec<bool> = triangles
        .iter()
        .map(|triangle| triangle.iter().any(|&node| rim[node as usize]))
        .collect();
    let cut_ring: Vec<bool> = triangles
        .iter()
        .map(|triangle| triangle.iter().any(|&node| cut[node as usize]))
        .collect();
    let mut faces: Vec<[u32; 3]> = Vec::new();
    let (mut quads, mut quad_ids) = (Vec::new(), Vec::new());
    let mut joints = Vec::new();
    let mut face_ids = Vec::new();
    for triangle in &triangles {
        faces.push(*triangle);
        face_ids.push(pair.source);
        let [a, b, c] = triangle.map(below);
        faces.push([a, c, b]);
        face_ids.push(pair.target);
    }
    let given = |layer: usize, a: u32, b: u32| {
        let ranked = rank(a) < rank(b);
        let (x, y) = if ranked { (a, b) } else { (b, a) };
        let split = |x: u32, y: u32| {
            let [p, q] = [(layer, x), (layer + 1, y)]
                .map(|(level, node)| nodes[levels[level][node as usize] as usize]);
            diagonal(p, q)
        };
        ranked != (split(x, y) == Some(false) && split(y, x) == Some(true))
    };
    // A given diagonal can make the splits of a column cell cyclic. Then the side quad on a face
    // of the part takes the other diagonal.
    let free: HashSet<[u32; 2]> = sides
        .iter()
        .filter(|(_, face)| *face != u32::MAX)
        .map(|&([a, b], _)| [a.min(b), a.max(b)])
        .collect();
    let mut flipped = HashSet::new();
    for layer in 0..levels.len() - 1 {
        for tri in &triangles {
            let order = [0, 1, 2].map(|k| given(layer, tri[k], tri[(k + 1) % 3]));
            if order[0] != order[1] || order[1] != order[2] {
                continue;
            }
            if let Some(edge) = (0..3)
                .map(|k| [tri[k].min(tri[(k + 1) % 3]), tri[k].max(tri[(k + 1) % 3])])
                .find(|edge| free.contains(edge))
            {
                flipped.insert((layer, edge));
            }
        }
    }
    // If the side quad of the edge (a, b) in `layer` is split from the upper node of a. In the
    // wall layers of a column with side walls, the quads split from the nodes at a cut, as the
    // pyramids of the cells next to the side walls.
    let first = |layer: usize, a: u32, b: u32| {
        if walls.is_some() && layer != 1 && cut[a as usize] != cut[b as usize] {
            return cut[a as usize];
        }
        given(layer, a, b) != flipped.contains(&(layer, [a.min(b), a.max(b)]))
    };
    // The side quad of the edge (a, b) between the levels `up` and `down`, as 2 outward triangles.
    let side_triangles = |a: u32, b: u32, up: &[u32], down: &[u32], first: bool| {
        let [au, bu, ad, bd] = [
            up[a as usize],
            up[b as usize],
            down[a as usize],
            down[b as usize],
        ];
        if first {
            [[bu, au, bd], [au, ad, bd]]
        } else {
            [[bu, au, ad], [bu, ad, bd]]
        }
    };
    let mut prisms: Vec<[u32; 6]> = Vec::new();
    let mut raw_prisms = Vec::new();
    let mut tets: Vec<[u32; 4]> = Vec::new();
    let mut raw_tets = Vec::new();
    let mut pyramids: Vec<[u32; 5]> = Vec::new();
    let mut raw_pyramids = Vec::new();
    // The side walls with a line on a cut edge, with the diagonals of their faces to the layers.
    let mut cut_walls = Vec::new();
    for &([a, b], face) in &sides {
        if walls.is_some() && face != u32::MAX && (cut[a as usize] || cut[b as usize]) {
            cut_walls.push((a, b, face, [0, 1, 2].map(|layer| first(layer, a, b))));
        } else if walls.is_some() && face != u32::MAX {
            for outer in side_triangles(a, b, &source, &target, first(1, a, b)) {
                let inner = outer.map(|node| {
                    if (node as usize) < count {
                        levels[1][node as usize]
                    } else {
                        levels[2][node as usize - count]
                    }
                });
                faces.push(outer);
                face_ids.push(face);
                prisms.push([outer[0], outer[1], outer[2], inner[0], inner[1], inner[2]]);
                raw_prisms.push(true);
            }
        } else {
            for layer in 0..layer_walls.len() {
                let (up, down) = (&levels[layer], &levels[layer + 1]);
                if face != u32::MAX && !ring[across[&[a, b]]] {
                    quads.push([
                        up[b as usize],
                        up[a as usize],
                        down[a as usize],
                        down[b as usize],
                    ]);
                    quad_ids.push(face);
                    continue;
                }
                for outer in side_triangles(a, b, up, down, first(layer, a, b)) {
                    if face == u32::MAX {
                        joints.push(outer);
                    } else {
                        faces.push(outer);
                        face_ids.push(face);
                    }
                }
            }
        }
    }

    let mut centers = Vec::new();
    for (layer, &wall) in layer_walls.iter().enumerate() {
        // The wall layers of a column with side walls split only at the cuts, and keep their
        // quads to the side walls that are not at a cut. The other layers split at the rim.
        let wall_layer = walls.is_some() && layer != 1;
        let ring = if wall_layer { &cut_ring } else { &ring };
        for (index, &tri) in triangles.iter().enumerate() {
            let [upper, lower] =
                [layer, layer + 1].map(|level| tri.map(|node| levels[level][node as usize]));
            if !ring[index] {
                prisms.push([upper[0], upper[1], upper[2], lower[0], lower[1], lower[2]]);
                raw_prisms.push(wall);
                continue;
            }
            let kept = [0, 1, 2].map(|k| {
                let [u, v] = [tri[k], tri[(k + 1) % 3]];
                across.get(&[v, u]).map_or(
                    wall_layer && !cut[u as usize] && !cut[v as usize],
                    |&other| !ring[other],
                )
            });
            let center = (nodes.len() + centers.len()) as u32;
            let (cell_tets, pyramid, point) = split_column(
                &nodes,
                center,
                |a, b| first(layer, a, b),
                tri,
                upper,
                lower,
                kept,
            )?;
            centers.extend(point);
            raw_tets.extend(cell_tets.iter().map(|_| wall));
            tets.extend(cell_tets);
            if let Some(pyramid) = pyramid {
                pyramids.push(pyramid);
                raw_pyramids.push(wall);
            }
        }
    }

    locks.resize(nodes.len() + centers.len(), Lock::Free);
    nodes.extend(centers);

    // A side wall at a cut gets a center node. Its face to the next side wall stays a quad, its
    // face on the cut plane is a joint, and its other faces split by their diagonals.
    let invalid = |position: Point| FeatureError::LayerRecovery {
        cause: "A side wall at the end of a thin area is not valid.".to_string(),
        position,
    };
    for (a, b, face, firsts) in cut_walls {
        let line = |node: u32| [0, 1, 2, 3].map(|level| levels[level][node as usize]);
        let hex: Vec<u32> = line(a).into_iter().chain(line(b)).collect();
        let center =
            [0, 1, 2].map(|k| hex.iter().map(|&n| nodes[n as usize][k]).sum::<f64>() / 8.0);
        let c = add_node(&mut nodes, &mut locks, center, Lock::Free);
        // The faces of the side wall, outward.
        let mut outward = Vec::new();
        for outer in side_triangles(a, b, &source, &target, firsts[1]) {
            faces.push(outer);
            face_ids.push(face);
            outward.push(outer);
        }
        for (layer, &first) in firsts.iter().enumerate() {
            outward.extend(
                side_triangles(a, b, &levels[layer], &levels[layer + 1], first)
                    .map(|[p, q, r]| [p, r, q]),
            );
        }
        let along = sub(nodes[b as usize], nodes[a as usize]);
        for (node, sign) in [(a, -1.0), (b, 1.0)] {
            let [p0, p1, p2, p3] = line(node);
            let at = |n: u32| nodes[n as usize];
            let normal = cross(sub(at(p2), at(p0)), sub(at(p3), at(p1)));
            let quad = if sign * dot(normal, along) > 0.0 {
                [p0, p1, p2, p3]
            } else {
                [p3, p2, p1, p0]
            };
            if cut[node as usize] {
                for tri in [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]] {
                    joints.push(tri);
                    outward.push(tri);
                }
                continue;
            }
            let pyramid = [quad[3], quad[2], quad[1], quad[0], c];
            let positive = (0..4).all(|i| {
                volume([i, (i + 1) % 4, (i + 3) % 4, 4].map(|k| nodes[pyramid[k] as usize])) > 0.0
            });
            if !positive {
                return Err(invalid(nodes[node as usize]));
            }
            pyramids.push(pyramid);
            raw_pyramids.push(true);
        }
        for [p, q, r] in outward {
            let tet = [p, r, q, c];
            if volume(tet.map(|n| nodes[n as usize])) <= 0.0 {
                return Err(invalid(center));
            }
            tets.push(tet);
            raw_tets.push(true);
        }
    }

    Ok(Columns {
        nodes,
        locks,
        tets,
        raw_tets,
        prisms,
        raw_prisms,
        pyramids,
        raw_pyramids,
        faces,
        face_ids,
        quads,
        quad_ids,
        joints,
        areas: vec![Area { triangles, levels }],
    })
}

/// The quadratic mesh of the columns: the mid-edge nodes go to the part surface, and the mid-edge
/// nodes inside each column follow the mid-edge nodes of A and B.
pub(super) fn finish(
    geometry: &Geometry,
    bvh: &Bvh,
    columns: Columns,
) -> Result<LayerMesh, FeatureError> {
    let Columns {
        mut nodes,
        mut locks,
        tets,
        raw_tets,
        prisms,
        raw_prisms,
        pyramids,
        raw_pyramids,
        faces,
        face_ids,
        quads,
        quad_ids,
        areas,
        ..
    } = columns;
    let face_cells: Vec<[u32; 6]> = faces.iter().map(|&[a, b, c]| [a, b, c, a, b, c]).collect();
    let cells = QuadraticCells::new(
        &tets,
        &face_cells,
        &prisms,
        &pyramids,
        &face_ids,
        &quads,
        &quad_ids,
        &mut nodes,
        &mut locks,
        geometry,
    );
    // The inner mid-edge nodes of each column follow the curved A and B, linear through the
    // thickness, so that the thin layers next to A and B stay valid.
    let mut followers = vec![Vec::new(); nodes.len()];
    for Area { triangles, levels } in &areas {
        let edges: std::collections::BTreeSet<(u32, u32)> = triangles
            .iter()
            .flat_map(|t| [0, 1, 2].map(|k| edge_key(t[k], t[(k + 1) % 3])))
            .collect();
        let last = levels.len() - 1;
        for &(u, v) in &edges {
            let [u, v] = [u, v].map(|node| node as usize);
            // A joint can split the edge.
            let [Some(&ma), Some(&mb)] = [0, last].map(|level| {
                cells
                    .edge_nodes
                    .get(&edge_key(levels[level][u], levels[level][v]))
            }) else {
                continue;
            };
            let ab = sub(nodes[mb as usize], nodes[ma as usize]);
            // The edges of the column between (u, v) at the levels i and j, with the diagonals.
            for i in 0..levels.len() {
                for j in i.saturating_sub(1)..(i + 2).min(levels.len()) {
                    let Some(&m) = cells.edge_nodes.get(&edge_key(levels[i][u], levels[j][v]))
                    else {
                        continue;
                    };
                    if matches!(locks[m as usize], Lock::Free | Lock::Inner) {
                        let w = dot(sub(nodes[m as usize], nodes[ma as usize]), ab) / dot(ab, ab);
                        followers[ma as usize].push((m, 1.0 - w));
                        followers[mb as usize].push((m, w));
                    }
                }
            }
        }
    }
    let (rejected, straight) =
        curve_mid_edge_nodes(geometry, bvh, &cells, &mut nodes, &locks, &followers);
    straighten_invalid_tets(&cells, &mut nodes, &straight)?;
    let mut warnings = Vec::new();
    if rejected * 100 > cells.edge_nodes.len() {
        warnings.push(format!(
            "{} of {} mid-edge nodes stayed straight. The wall surface can be inaccurate.",
            crate::mesh::group(rejected),
            crate::mesh::group(cells.edge_nodes.len())
        ));
    }
    let (wall_volume, core_volume) =
        layer_volumes(&cells, &nodes, &raw_tets, &raw_prisms, &raw_pyramids);
    Ok(LayerMesh {
        raw_tets,
        raw_prisms,
        raw_pyramids,
        face_ids: [face_ids, quad_ids].concat(),
        wall_volume,
        core_volume,
        warnings,
        ..compact_layer_mesh(cells, &face_cells, &quads, &nodes, &locks)
    })
}
