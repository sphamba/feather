//! The column mesh of a part where thin areas join thick areas: columns in the thin areas and tets
//! in the rest, with the column sides at the cuts as a fixed inner boundary of the rest.

use std::collections::{BTreeSet, HashMap};

use super::delaunay_mesher;
use super::features::{FeatureError, FeatureNode, FeatureSegment};
use super::layer::LayerMesh;
use super::surface::SurfaceMesh;
use super::sweep::{Columns, area_surface, columns, finish, free_size, remesh};
use super::thin::{ThinPair, cut_edges, cut_thin_areas, thin_pairs};
use super::{Lock, Params, Point, boundary_triangles, default_size};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, sub, unit};

/// A thin area: its pair, its side faces, the faces across its cut edges, and its cut edges.
struct Area {
    pair: ThinPair,
    sides: Vec<u32>,
    cut_faces: Vec<u32>,
    cuts: Vec<u32>,
}

/// The faces across the edges of `face`, with the edges.
fn neighbours(geometry: &Geometry, face: u32) -> Vec<(u32, u32)> {
    geometry
        .edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| edge.faces.contains(&face))
        .flat_map(|(id, edge)| {
            edge.faces
                .iter()
                .filter(move |&&other| other != face)
                .map(move |&other| (other, id as u32))
        })
        .collect()
}

/// The thin areas of the cut geometry. Each side face touches the source and the target, and no
/// face is in two areas.
fn areas(geometry: &Geometry, bvh: &Bvh, h: f64) -> Vec<Area> {
    let mut used = BTreeSet::new();
    let mut areas = Vec::new();
    for pair in thin_pairs(geometry, bvh, h) {
        if pair.partial {
            continue;
        }
        let cuts = cut_edges(geometry, &pair);
        let around = neighbours(geometry, pair.source);
        let mut sides: Vec<u32> = around
            .iter()
            .filter(|(_, edge)| !cuts.contains(edge))
            .map(|&(face, _)| face)
            .collect();
        let mut cut_faces: Vec<u32> = around
            .iter()
            .filter(|(_, edge)| cuts.contains(edge))
            .map(|&(face, _)| face)
            .collect();
        sides.sort_unstable();
        sides.dedup();
        cut_faces.sort_unstable();
        cut_faces.dedup();
        let touches_target = |face: &u32| {
            neighbours(geometry, *face)
                .iter()
                .any(|&(other, _)| other == pair.target)
        };
        let faces: Vec<u32> = [pair.source, pair.target]
            .into_iter()
            .chain(sides.iter().copied())
            .collect();
        if sides.iter().all(touches_target)
            && !sides.iter().any(|face| cut_faces.contains(face))
            && faces.iter().all(|face| !used.contains(face))
        {
            used.extend(faces);
            areas.push(Area {
                pair,
                sides,
                cut_faces,
                cuts,
            });
        }
    }
    areas
}

/// The position along the polyline `points` of its point closest to `p`, as a segment index and a
/// fraction of the segment.
fn locate(points: &[Point], p: Point) -> (usize, f64) {
    let mut best = (f64::INFINITY, (0, 0.0));
    for k in 0..points.len() - 1 {
        let (a, b) = (points[k], points[k + 1]);
        let ab = sub(b, a);
        let t = (dot(sub(p, a), ab) / dot(ab, ab).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
        let q = [0, 1, 2].map(|i| a[i] + t * ab[i]);
        let d = dot(sub(p, q), sub(p, q));
        if d < best.0 {
            best = (d, if t >= 1.0 { (k + 1, 0.0) } else { (k, t) });
        }
    }
    best.1
}

/// Replaces the feature nodes inside the open edge `edge` with nodes at the points of the edge
/// closest to `interior`.
fn replace_edge_nodes(
    geometry: &Geometry,
    nodes: &mut Vec<FeatureNode>,
    segments: &mut Vec<FeatureSegment>,
    edge: u32,
    interior: &[Point],
) {
    let points: Vec<Point> = geometry.edges[edge as usize]
        .points
        .iter()
        .map(|&v| geometry.mesh.vertices[v as usize])
        .collect();
    let chain: Vec<u32> = segments
        .iter()
        .filter(|segment| segment.edge == edge)
        .flat_map(|segment| segment.nodes)
        .collect();
    let (Some(&first), Some(&last)) = (chain.first(), chain.last()) else {
        return;
    };
    let old: BTreeSet<u32> = chain[1..chain.len() - 1].iter().copied().collect();
    let mut map = vec![u32::MAX; nodes.len()];
    let mut kept = Vec::new();
    for (id, node) in std::mem::take(nodes).into_iter().enumerate() {
        if !old.contains(&(id as u32)) {
            map[id] = kept.len() as u32;
            kept.push(node);
        }
    }
    *nodes = kept;
    segments.retain(|segment| segment.edge != edge);
    for segment in segments.iter_mut() {
        segment.nodes = segment.nodes.map(|node| map[node as usize]);
    }
    let at = |(k, t): (usize, f64)| {
        if t > 0.0 {
            [0, 1, 2].map(|i| points[k][i] + t * (points[k + 1][i] - points[k][i]))
        } else {
            points[k]
        }
    };
    let mut locs: Vec<(usize, f64)> = interior.iter().map(|&p| locate(&points, p)).collect();
    locs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut ids = vec![map[first as usize]];
    for &loc in &locs {
        nodes.push(FeatureNode {
            position: at(loc),
            lock: Lock::Edge(edge),
        });
        ids.push(nodes.len() as u32 - 1);
    }
    ids.push(map[last as usize]);
    locs.insert(0, (0, 0.0));
    locs.push((points.len() - 1, 0.0));
    for w in 0..locs.len() - 1 {
        let ((ka, ta), (kb, tb)) = (locs[w], locs[w + 1]);
        let mut polyline = vec![at((ka, ta))];
        polyline.extend((ka + 1..=kb).map(|k| points[k]));
        if tb > 0.0 {
            polyline.push(at((kb, tb)));
        }
        segments.push(FeatureSegment {
            edge,
            nodes: [ids[w], ids[w + 1]],
            polyline,
        });
    }
}

/// The edges at a cut edge `cut` of the source: the cut line on the target, and the cut segments on
/// the side faces from the ends of `cut` to the ends of the cut line.
fn cut_lines(geometry: &Geometry, bvh: &Bvh, area: &Area, cut: u32) -> Option<(u32, Vec<u32>)> {
    let point = |v: u32| geometry.mesh.vertices[v as usize];
    let points = &geometry.edges[cut as usize].points;
    let [a, b] = [points[0], points[points.len() - 1]];
    let along = unit(sub(point(b), point(a)));
    let (_, t) = super::quality::project_face(geometry, bvh, area.pair.source, point(a))?;
    let [p, q, r] = geometry.mesh.triangles[t as usize].map(point);
    let normal = unit(cross(along, cross(sub(q, p), sub(r, p))));
    let tolerance = 1e-6 * area.pair.thickness;
    let line = geometry.edges.iter().position(|edge| {
        edge.faces.contains(&area.pair.target)
            && edge
                .points
                .iter()
                .all(|&v| dot(sub(point(v), point(a)), normal).abs() <= tolerance)
    })? as u32;
    let ends = &geometry.edges[line as usize].points;
    let line_ends = [ends[0], ends[ends.len() - 1]];
    let segments = geometry
        .edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| {
            let [x, y] = [edge.points[0], edge.points[edge.points.len() - 1]];
            !edge.faces.contains(&area.pair.source)
                && !edge.faces.contains(&area.pair.target)
                && [(x, y), (y, x)]
                    .iter()
                    .any(|(s, t)| [a, b].contains(s) && line_ends.contains(t))
        })
        .map(|(id, _)| id as u32)
        .collect();
    Some((line, segments))
}

/// Finds a node of `nodes` within `tolerance` of a point.
struct Lookup {
    cell: f64,
    grid: HashMap<[i64; 3], Vec<u32>>,
}

impl Lookup {
    fn new(nodes: &[Point], tolerance: f64) -> Self {
        let cell = 4.0 * tolerance;
        let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (id, &p) in nodes.iter().enumerate() {
            grid.entry(p.map(|x| (x / cell).floor() as i64))
                .or_default()
                .push(id as u32);
        }
        Self { cell, grid }
    }

    fn find(&self, nodes: &[Point], p: Point) -> Option<u32> {
        let key = p.map(|x| (x / self.cell).floor() as i64);
        let limit = (0.25 * self.cell).powi(2);
        (0..27)
            .filter_map(|i| {
                let cell = [i % 3, i / 3 % 3, i / 9].map(|d| d as i64 - 1);
                self.grid.get(&[0, 1, 2].map(|k| key[k] + cell[k]))
            })
            .flatten()
            .copied()
            .find(|&id| {
                let d = sub(nodes[id as usize], p);
                dot(d, d) <= limit
            })
    }
}

/// The column mesh of a part with thin areas that end at straight concave edges, without walls
/// (`thickness == 0`) or all wall. `None` if the part has no such area.
pub fn joint_mesh(
    geometry: &Geometry,
    params: &Params,
    thickness: f64,
) -> Result<Option<LayerMesh>, FeatureError> {
    let h_global = if params.h_global > 0.0 {
        params.h_global
    } else {
        default_size(&geometry.mesh.vertices)
    };
    let Some(cut) = cut_thin_areas(geometry, &Bvh::new(&geometry.mesh), h_global) else {
        return Ok(None);
    };
    let geometry = &cut.geometry;
    let bvh = Bvh::new(&geometry.mesh);
    let areas = areas(geometry, &bvh, h_global);
    if areas.is_empty() {
        return Ok(None);
    }
    let mut lines = Vec::new();
    for area in &areas {
        for &edge in &area.cuts {
            let Some(found) = cut_lines(geometry, &bvh, area, edge) else {
                return Ok(None);
            };
            lines.push((edge, found));
        }
    }
    let pairs: Vec<ThinPair> = areas.iter().map(|area| area.pair).collect();
    let size = free_size(geometry, &bvh, params, h_global, thickness, &pairs);
    let kept: Vec<[Point; 2]> = lines
        .iter()
        .flat_map(|(edge, (line, sides))| [*edge, *line].into_iter().chain(sides.iter().copied()))
        .map(|edge| {
            let points = &geometry.edges[edge as usize].points;
            [points[0], points[points.len() - 1]].map(|v| geometry.mesh.vertices[v as usize])
        })
        .collect();
    let outer = remesh(
        geometry,
        &bvh,
        params,
        &size,
        thickness,
        &kept,
        |nodes, segments| {
            for (edge, (line, sides)) in &lines {
                let interior: Vec<Point> = segments
                    .iter()
                    .filter(|segment| segment.edge == *edge)
                    .skip(1)
                    .map(|segment| nodes[segment.nodes[0] as usize].position)
                    .collect();
                replace_edge_nodes(geometry, nodes, segments, *line, &interior);
                for &side in sides {
                    let points = &geometry.edges[side as usize].points;
                    let [a, b] = [points[0], points[points.len() - 1]]
                        .map(|v| geometry.mesh.vertices[v as usize]);
                    let middle = [0, 1, 2].map(|k| 0.5 * (a[k] + b[k]));
                    replace_edge_nodes(geometry, nodes, segments, side, &[middle]);
                }
            }
        },
    )?;

    let tolerance = 1e-6 * h_global;
    let lookup = Lookup::new(&outer.nodes, tolerance);
    let thin: BTreeSet<u32> = areas
        .iter()
        .flat_map(|area| {
            [area.pair.source, area.pair.target]
                .into_iter()
                .chain(area.sides.iter().copied())
        })
        .collect();
    let merge = |diagonal: &dyn Fn(Point, Point) -> Option<bool>| {
        let Some(merged) = merge(geometry, &bvh, &outer, &areas, thickness, &lookup, diagonal)?
        else {
            return Ok(None);
        };
        let (rest, global, joint_keys) = rest_surface(&outer, &merged, &thin);
        Ok(Some((merged, rest, global, joint_keys)))
    };
    let Some((mut merged, mut rest, mut global, mut joint_keys)) = merge(&|_, _| None)? else {
        return Ok(None);
    };
    // The 4 nodes of a joint quad are on one sphere, so the Delaunay tets can have either diagonal.
    // The columns take the diagonals of the Delaunay tets that the rest recovery starts from.
    let edges = delaunay_mesher::inner_delaunay_edges(&rest.nodes, geometry);
    let joined = |a: u32, b: u32| edges.contains(&[a.min(b), a.max(b)]);
    let joints_in_delaunay = rest
        .triangles
        .iter()
        .zip(&rest.face_ids)
        .filter(|(_, face)| **face == u32::MAX)
        .all(|(t, _)| (0..3).all(|k| joined(t[k], t[(k + 1) % 3])));
    if !joints_in_delaunay {
        let index: HashMap<[u64; 3], u32> = rest
            .nodes
            .iter()
            .enumerate()
            .map(|(node, p)| (p.map(f64::to_bits), node as u32))
            .collect();
        let diagonal = |p: Point, q: Point| {
            let [a, b] = [p, q].map(|p| index.get(&p.map(f64::to_bits)).copied());
            Some(joined(a?, b?))
        };
        let Some(found) = merge(&diagonal)? else {
            return Ok(None);
        };
        (merged, rest, global, joint_keys) = found;
    }
    let position: HashMap<[u64; 3], u32> = rest
        .nodes
        .iter()
        .zip(&global)
        .map(|(p, &node)| (p.map(f64::to_bits), node))
        .collect();
    let core = delaunay_mesher::core(rest, geometry, &bvh, |p| size.at(p), params)?;
    let map: Vec<u32> = core
        .nodes
        .iter()
        .zip(&core.locks)
        .map(|(p, &lock)| {
            position
                .get(&p.map(f64::to_bits))
                .copied()
                .unwrap_or_else(|| {
                    merged.nodes.push(*p);
                    merged.locks.push(lock);
                    merged.nodes.len() as u32 - 1
                })
        })
        .collect();
    let wall = thickness > 0.0;
    for tet in &core.tets {
        merged.tets.push(tet.map(|node| map[node as usize]));
        merged.raw_tets.push(wall);
    }
    for (triangle, &face) in boundary_triangles(&core.tets)
        .iter()
        .zip(&core.boundary_face_ids)
    {
        let triangle = triangle.map(|node| map[node as usize]);
        let mut key = triangle;
        key.sort_unstable();
        if !joint_keys.contains(&key) {
            merged.faces.push(triangle);
            merged.face_ids.push(face);
        }
    }
    let mut mesh = finish(geometry, &bvh, merged)?;
    let faces = mesh
        .faces
        .iter()
        .map(|face| [face[0], face[1], face[2]])
        .collect();
    cut.restore(&mesh.nodes, || faces, &mut mesh.locks, &mut mesh.face_ids);
    Ok(Some(mesh))
}

/// The columns of all areas on the nodes of `outer`.
#[allow(clippy::too_many_arguments)]
fn merge(
    geometry: &Geometry,
    bvh: &Bvh,
    outer: &SurfaceMesh,
    areas: &[Area],
    thickness: f64,
    lookup: &Lookup,
    diagonal: &dyn Fn(Point, Point) -> Option<bool>,
) -> Result<Option<Columns>, FeatureError> {
    let mut merged = Columns {
        nodes: outer.nodes.clone(),
        locks: outer.locks.clone(),
        tets: Vec::new(),
        raw_tets: Vec::new(),
        prisms: Vec::new(),
        raw_prisms: Vec::new(),
        pyramids: Vec::new(),
        raw_pyramids: Vec::new(),
        faces: Vec::new(),
        face_ids: Vec::new(),
        joints: Vec::new(),
        areas: Vec::new(),
    };
    for area in areas {
        let Some((surface, original)) =
            area_surface(geometry, bvh, outer, area.pair, &area.cut_faces)
        else {
            return Ok(None);
        };
        let local = columns(geometry, bvh, surface, None, thickness, diagonal)?;
        let map: Vec<u32> = (0..local.nodes.len())
            .map(|node| {
                original.get(node).copied().unwrap_or_else(|| {
                    let p = local.nodes[node];
                    lookup.find(&outer.nodes, p).unwrap_or_else(|| {
                        merged.nodes.push(p);
                        merged.locks.push(local.locks[node]);
                        merged.nodes.len() as u32 - 1
                    })
                })
            })
            .collect();
        let to = |node: &u32| map[*node as usize];
        merged
            .tets
            .extend(local.tets.iter().map(|cell| cell.map(|n| to(&n))));
        merged
            .prisms
            .extend(local.prisms.iter().map(|cell| cell.map(|n| to(&n))));
        merged
            .pyramids
            .extend(local.pyramids.iter().map(|cell| cell.map(|n| to(&n))));
        merged.raw_tets.extend(local.raw_tets);
        merged.raw_prisms.extend(local.raw_prisms);
        merged.raw_pyramids.extend(local.raw_pyramids);
        merged
            .faces
            .extend(local.faces.iter().map(|face| face.map(|n| to(&n))));
        merged.face_ids.extend(local.face_ids);
        merged
            .joints
            .extend(local.joints.iter().map(|face| face.map(|n| to(&n))));
        merged
            .areas
            .extend(local.areas.into_iter().map(|mut columns| {
                for level in &mut columns.levels {
                    level.iter_mut().for_each(|node| *node = to(node));
                }
                columns
            }));
    }

    Ok(Some(merged))
}

/// The rest surface: the faces out of the thin areas, closed by the joints with frozen nodes. Also
/// the merged node of each rest node and the sorted joint triangles.
fn rest_surface(
    outer: &SurfaceMesh,
    merged: &Columns,
    thin: &BTreeSet<u32>,
) -> (SurfaceMesh, Vec<u32>, BTreeSet<[u32; 3]>) {
    let mut compact = HashMap::new();
    let mut rest = SurfaceMesh {
        nodes: Vec::new(),
        locks: Vec::new(),
        triangles: Vec::new(),
        face_ids: Vec::new(),
    };
    let mut global = Vec::new();
    let mut add = |rest: &mut SurfaceMesh, node: u32| {
        *compact.entry(node).or_insert_with(|| {
            rest.nodes.push(merged.nodes[node as usize]);
            rest.locks.push(merged.locks[node as usize]);
            global.push(node);
            rest.nodes.len() as u32 - 1
        })
    };
    for (&triangle, &face) in outer.triangles.iter().zip(&outer.face_ids) {
        if !thin.contains(&face) {
            let triangle = triangle.map(|node| add(&mut rest, node));
            rest.triangles.push(triangle);
            rest.face_ids.push(face);
        }
    }
    // The joint nodes in a fixed order, so that the rest nodes do not depend on the diagonals.
    let joint_nodes: BTreeSet<u32> = merged.joints.iter().flatten().copied().collect();
    for &node in &joint_nodes {
        let node = add(&mut rest, node);
        rest.locks[node as usize] = Lock::Inner;
    }
    let mut joint_keys = BTreeSet::new();
    for &[a, b, c] in &merged.joints {
        let triangle = [a, c, b].map(|node| add(&mut rest, node));
        rest.triangles.push(triangle);
        rest.face_ids.push(u32::MAX);
        let mut key = [a, b, c];
        key.sort_unstable();
        joint_keys.insert(key);
    }
    (rest, global, joint_keys)
}
