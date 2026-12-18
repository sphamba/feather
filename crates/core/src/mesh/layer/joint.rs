//! The column mesh of a part where thin areas join thick areas: columns in the thin areas and tets
//! in the rest, with the column sides at the cuts as a fixed inner boundary of the rest.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, cross, dot, sub, unit};
use crate::mesh::delaunay::mesher;
use crate::mesh::layer::sweep::{
    Columns, area_solid, area_surface, closest_on_segment, columns, distance2, finish, free_size,
    remesh, rim_folds,
};
use crate::mesh::layer::thin::{ThinPair, cut_edges, cut_thin_areas, thin_pairs};
use crate::mesh::layer::{Built, LayerMesh, build_layer_retry, collapsed_count, cut_at_infill};
use crate::mesh::surface::SurfaceMesh;
use crate::mesh::surface::features::{FeatureError, FeatureNode, FeatureSegment};
use crate::mesh::surface::imprint::with_vertices;
use crate::mesh::{Lock, Params, Point, boundary_triangles, default_size, volume};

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
    let (_, t) = crate::mesh::quality::project_face(geometry, bvh, area.pair.source, point(a))?;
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
/// (`thickness == 0`), all wall, or with walls and an infill `solid`. With the solid, the rest is
/// cut at the infill surface. `None` if the part has no such area.
pub fn joint_mesh(
    geometry: &Geometry,
    solid: Option<&Geometry>,
    params: &Params,
    thickness: f64,
) -> Result<Option<LayerMesh>, FeatureError> {
    let h_global = if params.h_global > 0.0 {
        params.h_global
    } else {
        default_size(&geometry.mesh.vertices)
    };
    // With walls, the infill between them must be thin.
    let limit = h_global + 4.0 * thickness;
    let Some(cut) = cut_thin_areas(geometry, &Bvh::new(&geometry.mesh), limit) else {
        return Ok(None);
    };
    let geometry = &cut.geometry;
    let bvh = Bvh::new(&geometry.mesh);
    let areas = areas(geometry, &bvh, limit);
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
    // The tet route reports the gap.
    if size.narrow_gap.is_some() {
        return Ok(None);
    }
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
    let first_joint = geometry.faces.len() as u32;
    let merge = |diagonal: &dyn Fn(Point, Point) -> Option<bool>| {
        let Some(merged) = merge(
            geometry, &bvh, &outer, &areas, solid, thickness, &lookup, diagonal,
        )?
        else {
            return Ok(None);
        };
        let (rest, global) = rest_surface(&outer, &merged, &thin, first_joint);
        Ok(Some((merged, rest, global)))
    };
    let Some((mut merged, mut rest, mut global)) = merge(&|_, _| None)? else {
        return Ok(None);
    };
    // The 4 nodes of a joint quad are on one sphere, so the Delaunay tets can have either diagonal.
    // The columns take the diagonals of the Delaunay tets that the rest recovery starts from.
    let edges = mesher::start_edges(&rest, geometry);
    let joined = |a: u32, b: u32| edges.contains(&[a.min(b), a.max(b)]);
    let joints_in_delaunay = rest
        .triangles
        .iter()
        .zip(&rest.face_ids)
        .filter(|(_, face)| **face >= first_joint)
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
        (merged, rest, global) = found;
    }

    // The rest gets its own geometry, where the mesher can split the joints.
    let joints = RestGeometry::new(geometry, &thin, &merged, first_joint);
    let position: HashMap<[u64; 3], u32> = rest
        .nodes
        .iter()
        .zip(&global)
        .map(|(p, &node)| (p.map(f64::to_bits), node))
        .collect();
    for ((lock, p), &node) in rest.locks.iter_mut().zip(&rest.nodes).zip(&global) {
        *lock = joints.lock(geometry, merged.locks[node as usize], node, *p, tolerance);
    }
    for face in &mut rest.face_ids {
        *face = joints.new_face[face];
    }
    let cut_segments = segments(geometry);
    // The lock in the part of a rest node, merged by its position.
    let map_node = |merged: &mut Columns, p: Point, lock: Lock| {
        position
            .get(&p.map(f64::to_bits))
            .copied()
            .unwrap_or_else(|| {
                let lock = match lock {
                    Lock::Face(face) if joints.old_face[face as usize] < first_joint => {
                        Lock::Face(joints.old_face[face as usize])
                    }
                    Lock::Edge(_) | Lock::Corner(_) | Lock::Inner => {
                        classify(geometry, &bvh, &cut_segments, p, tolerance)
                    }
                    _ => Lock::Free,
                };
                merged.nodes.push(p);
                merged.locks.push(lock);
                merged.nodes.len() as u32 - 1
            })
    };
    // The faces of the rest on the part, the columns and the rest cells as a mesh.
    let complete = |mut merged: Columns, faces: Vec<([u32; 3], u32)>| {
        for (triangle, face) in faces {
            merged.faces.push(triangle);
            merged.face_ids.push(face);
        }
        let mut mesh = finish(geometry, &bvh, merged)?;
        let faces = mesh
            .faces
            .iter()
            .map(|face| [face[0], face[1], face[2]])
            .chain(mesh.quads.iter().map(|quad| [quad[0], quad[1], quad[2]]))
            .collect();
        cut.restore(&mesh.nodes, || faces, &mut mesh.locks, &mut mesh.face_ids);
        Ok::<_, FeatureError>(mesh)
    };

    // With walls and infill, the rest gets the wall layer of the layered mesh. The joints are open
    // faces of the layer, so the infill of the columns goes on in the core.
    if let Some(solid) = solid.filter(|_| thickness > 0.0) {
        let solid_bvh = Bvh::new(&solid.mesh);
        let built = build_layer_retry(
            rest.clone(),
            &joints.geometry,
            &joints.bvh,
            (solid, &solid_bvh),
            &|p| size.at(p),
            params,
            thickness,
            Vec::new(),
            &mut |_, _| {},
            &mut BTreeSet::new(),
            &mut BTreeSet::from([rest.triangles.clone()]),
            &mut BTreeMap::new(),
            false,
            joints.new_face[&first_joint],
        );
        if let Ok(Built::Layer(layer)) = built {
            let mut merged = merged.clone();
            let map: Vec<u32> = layer
                .nodes
                .iter()
                .zip(&layer.locks)
                .map(|(&p, &lock)| map_node(&mut merged, p, lock))
                .collect();
            let mut parts = vec![Vec::new(); merged.joints.len()];
            let mut faces = Vec::new();
            for (prism, &face) in layer.prisms.iter().zip(&layer.face_ids) {
                let triangle = [prism[0], prism[1], prism[2]].map(|n| map[n as usize]);
                let old = joints.old_face[face as usize];
                if old >= first_joint {
                    parts[(old - first_joint) as usize].push(triangle);
                } else {
                    faces.push((triangle, old));
                }
                if collapsed_count(prism) == 0 {
                    merged.prisms.push(prism.map(|n| map[n as usize]));
                    merged.raw_prisms.push(true);
                }
            }
            for pyramid in &layer.pyramids {
                merged.pyramids.push(pyramid.map(|n| map[n as usize]));
                merged.raw_pyramids.push(true);
            }
            merged
                .tets
                .extend(layer.tets.iter().map(|tet| tet.map(|n| map[n as usize])));
            merged.raw_tets.extend(&layer.raw_tets);
            if split_columns(&mut merged, &parts)
                && let Ok(mesh) = complete(merged, faces)
            {
                return Ok(Some(mesh));
            }
        }
    }

    // Only the boundary recovery splits the joints. Then they are frozen, so that the refinement
    // does not split them more.
    let mut recovered = mesher::recover_surface(rest, &joints.geometry, &joints.bvh, params);
    for (triangle, &face) in recovered.boundary.iter().zip(&recovered.face_ids) {
        if joints.old_face[face as usize] >= first_joint {
            for &node in triangle {
                recovered.locks[node as usize] = Lock::Inner;
            }
        }
    }
    let core = mesher::core_recovered(
        recovered,
        &joints.geometry,
        &joints.bvh,
        |p| size.at(p),
        params,
    )?;
    let map: Vec<u32> = core
        .nodes
        .iter()
        .zip(&core.locks)
        .map(|(&p, &lock)| map_node(&mut merged, p, lock))
        .collect();
    let mut parts = vec![Vec::new(); merged.joints.len()];
    let mut faces = Vec::new();
    for (triangle, &face) in boundary_triangles(&core.tets)
        .iter()
        .zip(&core.boundary_face_ids)
    {
        let triangle = triangle.map(|node| map[node as usize]);
        let old = joints.old_face[face as usize];
        if old >= first_joint {
            parts[(old - first_joint) as usize].push(triangle);
        } else {
            faces.push((triangle, old));
        }
    }
    if !split_columns(&mut merged, &parts) {
        return Ok(None);
    }
    let rest: Vec<[u32; 4]> = core
        .tets
        .iter()
        .map(|tet| tet.map(|node| map[node as usize]))
        .collect();
    if let Some(solid) = solid.filter(|_| thickness > 0.0) {
        // The joint nodes stay in place, so that the column cells on them keep their shape.
        let joint_nodes: Vec<u32> = parts.iter().flatten().flatten().copied().collect();
        let locks: Vec<Lock> = joint_nodes
            .iter()
            .map(|&node| std::mem::replace(&mut merged.locks[node as usize], Lock::Inner))
            .collect();
        let (tets, infill) = cut_at_infill(
            rest,
            &mut merged.nodes,
            &mut merged.locks,
            0,
            (solid, &Bvh::new(&solid.mesh)),
            thickness,
        );
        for (node, lock) in joint_nodes.into_iter().zip(locks) {
            merged.locks[node as usize] = lock;
        }
        merged.tets.extend(tets);
        merged
            .raw_tets
            .extend(infill.into_iter().map(|infill| !infill));
    } else {
        merged.raw_tets.extend(rest.iter().map(|_| thickness > 0.0));
        merged.tets.extend(rest);
    }
    complete(merged, faces).map(Some)
}

/// The geometry of the rest: its faces of the part and one planar face for each joint triangle,
/// with the joint nodes as corners.
struct RestGeometry {
    geometry: Geometry,
    bvh: Bvh,
    /// The STL vertex of each joint node.
    vertex: HashMap<u32, u32>,
    /// The corner at each STL vertex.
    corner: HashMap<u32, u32>,
    /// The rest face of each face of the part or joint label, and the reverse.
    new_face: HashMap<u32, u32>,
    old_face: Vec<u32>,
    segments: Vec<(Point, Point, u32)>,
}

impl RestGeometry {
    /// The joint `j` has the face label `first_joint + j`.
    fn new(geometry: &Geometry, thin: &BTreeSet<u32>, merged: &Columns, first_joint: u32) -> Self {
        let joint_nodes: BTreeSet<u32> = merged.joints.iter().flatten().copied().collect();
        let on_surface: Vec<u32> = joint_nodes
            .into_iter()
            .filter(|&node| {
                matches!(
                    merged.locks[node as usize],
                    Lock::Face(_) | Lock::Edge(_) | Lock::Corner(_)
                )
            })
            .collect();
        let points: Vec<Point> = on_surface
            .iter()
            .map(|&node| merged.nodes[node as usize])
            .collect();
        let (mut mesh, faces, ids) = with_vertices(geometry, &points);
        let mut vertex: HashMap<u32, u32> = on_surface.into_iter().zip(ids).collect();
        let (mut triangles, mut labels) = (Vec::new(), Vec::new());
        for (&triangle, &face) in mesh.triangles.iter().zip(&faces) {
            if !thin.contains(&face) {
                triangles.push(triangle);
                labels.push(face);
            }
        }
        for (j, &[a, b, c]) in merged.joints.iter().enumerate() {
            triangles.push([a, c, b].map(|node| {
                *vertex.entry(node).or_insert_with(|| {
                    mesh.vertices.push(merged.nodes[node as usize]);
                    mesh.vertices.len() as u32 - 1
                })
            }));
            labels.push(first_joint + j as u32);
        }
        split_t_junctions(&mesh.vertices, &mut triangles, &mut labels);
        mesh.triangles = triangles;
        let old_face: Vec<u32> = labels
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let new_face = old_face
            .iter()
            .enumerate()
            .map(|(new, &old)| (old, new as u32))
            .collect();
        let corners = vertex.values().copied().collect();
        let geometry =
            Geometry::from_faces_with_smoothed_edges(mesh, labels, BTreeSet::new(), &corners);
        let corner = geometry
            .vertices
            .iter()
            .enumerate()
            .map(|(c, v)| (v.point, c as u32))
            .collect();
        let bvh = Bvh::new(&geometry.mesh);
        let segments = segments(&geometry);
        Self {
            segments,
            geometry,
            bvh,
            vertex,
            corner,
            new_face,
            old_face,
        }
    }

    /// The lock in the rest geometry of the merged `node` at `p`, with the `lock` in the part.
    fn lock(&self, part: &Geometry, lock: Lock, node: u32, p: Point, tolerance: f64) -> Lock {
        let corner = match lock {
            _ if self.vertex.contains_key(&node) => self.corner.get(&self.vertex[&node]),
            Lock::Corner(c) => self.corner.get(&part.vertices[c as usize].point),
            Lock::Face(face) => return Lock::Face(self.new_face[&face]),
            _ => None,
        };
        corner.map_or_else(
            || classify(&self.geometry, &self.bvh, &self.segments, p, tolerance),
            |&c| Lock::Corner(c),
        )
    }
}

/// The straight pieces of the edges of `geometry`, with their edge.
fn segments(geometry: &Geometry) -> Vec<(Point, Point, u32)> {
    let p = |v: u32| geometry.mesh.vertices[v as usize];
    geometry
        .edges
        .iter()
        .enumerate()
        .flat_map(|(e, edge)| {
            edge.points
                .windows(2)
                .map(move |w| (p(w[0]), p(w[1]), e as u32))
        })
        .collect()
}

/// The edge or face lock of the point `p` on the surface of `geometry`, else free.
fn classify(
    geometry: &Geometry,
    bvh: &Bvh,
    segments: &[(Point, Point, u32)],
    p: Point,
    tolerance: f64,
) -> Lock {
    let (distance, _, triangle) = bvh.closest(&geometry.mesh, p);
    if distance > tolerance {
        return Lock::Free;
    }
    segments
        .iter()
        .find(|(a, b, _)| distance2(p, closest_on_segment(p, *a, *b)) <= tolerance * tolerance)
        .map_or(
            Lock::Face(geometry.triangle_face[triangle as usize]),
            |&(_, _, edge)| Lock::Edge(edge),
        )
}

/// Splits each triangle edge with vertices of other open edges on it, so that the triangles close.
fn split_t_junctions(vertices: &[Point], triangles: &mut Vec<[u32; 3]>, labels: &mut Vec<u32>) {
    loop {
        let directed: HashSet<[u32; 2]> = triangles
            .iter()
            .flat_map(|t| (0..3).map(move |k| [t[k], t[(k + 1) % 3]]))
            .collect();
        let open: Vec<(usize, usize)> = (0..triangles.len())
            .flat_map(|t| (0..3).map(move |k| (t, k)))
            .filter(|&(t, k)| !directed.contains(&[triangles[t][(k + 1) % 3], triangles[t][k]]))
            .collect();
        let loose: BTreeSet<u32> = open
            .iter()
            .flat_map(|&(t, k)| [triangles[t][k], triangles[t][(k + 1) % 3]])
            .collect();
        let mut done = vec![false; triangles.len()];
        for (t, k) in open {
            if done[t] {
                continue;
            }
            let [a, b, c] = [0, 1, 2].map(|i| triangles[t][(k + i) % 3]);
            let (pa, pb) = (vertices[a as usize], vertices[b as usize]);
            let d = sub(pb, pa);
            let length2 = dot(d, d);
            let mut inside: Vec<(f64, u32)> = loose
                .iter()
                .filter_map(|&v| {
                    let q = vertices[v as usize];
                    let s = dot(sub(q, pa), d) / length2;
                    let foot = [0, 1, 2].map(|i| pa[i] + s * d[i]);
                    (s > 1e-9 && s < 1.0 - 1e-9 && distance2(foot, q) <= 1e-18 * length2)
                        .then_some((s, v))
                })
                .collect();
            if inside.is_empty() {
                continue;
            }
            inside.sort_by(|x, y| x.0.total_cmp(&y.0));
            let chain: Vec<u32> = std::iter::once(a)
                .chain(inside.into_iter().map(|(_, v)| v))
                .chain([b])
                .collect();
            triangles[t] = [chain[0], chain[1], c];
            for w in chain[1..].windows(2) {
                triangles.push([w[0], w[1], c]);
                labels.push(labels[t]);
            }
            done[t] = true;
        }
        if !done.contains(&true) {
            break;
        }
    }
}

/// Splits the column cells and faces at the joints into the joint triangles `parts` of the rest
/// mesh. A tet on a joint triangle becomes a cone over its parts. A tet or a face with a split
/// edge becomes a fan from the edge. `false` if a prism, a pyramid or a quad has a split edge.
fn split_columns(merged: &mut Columns, parts: &[Vec<[u32; 3]>]) -> bool {
    let nodes = &merged.nodes;
    let sorted = |mut key: [u32; 3]| {
        key.sort_unstable();
        key
    };
    // The nodes on each joint edge, from its lower node to its upper node.
    let mut on_edge: HashMap<[u32; 2], Vec<u32>> = HashMap::new();
    let mut joint_of = HashMap::new();
    for (j, (&joint, part)) in merged.joints.iter().zip(parts).enumerate() {
        if part.len() > 1 {
            joint_of.insert(sorted(joint), j);
        }
        for k in 0..3 {
            let (u, v) = (
                joint[k].min(joint[(k + 1) % 3]),
                joint[k].max(joint[(k + 1) % 3]),
            );
            let (pu, pv) = (nodes[u as usize], nodes[v as usize]);
            let d = sub(pv, pu);
            let length2 = dot(d, d);
            let mut inside: Vec<(f64, u32)> = part
                .iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter_map(|n| {
                    let q = nodes[n as usize];
                    let s = dot(sub(q, pu), d) / length2;
                    let foot = [0, 1, 2].map(|i| pu[i] + s * d[i]);
                    (s > 1e-9 && s < 1.0 - 1e-9 && distance2(foot, q) <= 1e-18 * length2)
                        .then_some((s, n))
                })
                .collect();
            if !inside.is_empty() {
                inside.sort_by(|x, y| x.0.total_cmp(&y.0));
                on_edge.insert([u, v], inside.into_iter().map(|(_, n)| n).collect());
            }
        }
    }
    let split_edge = |cell: &[u32]| {
        cell.iter().enumerate().find_map(|(i, &a)| {
            cell[i + 1..].iter().find_map(|&b| {
                let key = [a.min(b), a.max(b)];
                on_edge.get(&key).map(|points| (key, points))
            })
        })
    };
    if merged
        .prisms
        .iter()
        .map(|cell| &cell[..])
        .chain(merged.pyramids.iter().map(|cell| &cell[..]))
        .chain(merged.quads.iter().map(|quad| &quad[..]))
        .any(|cell| split_edge(cell).is_some())
    {
        return false;
    }
    let orient = |mut tet: [u32; 4]| {
        if volume(tet.map(|node| nodes[node as usize])) < 0.0 {
            tet.swap(1, 2);
        }
        tet
    };
    // Each new tet and face goes back to the list, because it can have more split edges.
    let (mut tets, mut raw_tets) = (Vec::new(), Vec::new());
    let mut list: Vec<([u32; 4], bool)> = merged
        .tets
        .iter()
        .copied()
        .zip(merged.raw_tets.iter().copied())
        .collect();
    while let Some((tet, raw)) = list.pop() {
        let joint = (0..4).find_map(|k| {
            let face = [tet[(k + 1) % 4], tet[(k + 2) % 4], tet[(k + 3) % 4]];
            joint_of.get(&sorted(face)).map(|&j| (tet[k], j))
        });
        if let Some((apex, j)) = joint {
            list.extend(
                parts[j]
                    .iter()
                    .map(|s| (orient([s[0], s[1], s[2], apex]), raw)),
            );
        } else if let Some(([u, v], points)) = split_edge(&tet) {
            let [c, d] = {
                let mut others = tet.iter().copied().filter(|&n| n != u && n != v);
                [others.next().unwrap(), others.next().unwrap()]
            };
            let chain: Vec<u32> = std::iter::once(u)
                .chain(points.iter().copied())
                .chain([v])
                .collect();
            list.extend(chain.windows(2).map(|w| (orient([w[0], w[1], c, d]), raw)));
        } else {
            tets.push(tet);
            raw_tets.push(raw);
        }
    }
    let (mut faces, mut face_ids) = (Vec::new(), Vec::new());
    let mut list: Vec<([u32; 3], u32)> = merged
        .faces
        .iter()
        .copied()
        .zip(merged.face_ids.iter().copied())
        .collect();
    while let Some((face, id)) = list.pop() {
        let split = (0..3).find_map(|k| {
            let (a, b) = (face[k], face[(k + 1) % 3]);
            on_edge.get(&[a.min(b), a.max(b)]).map(|points| (k, points))
        });
        let Some((k, points)) = split else {
            faces.push(face);
            face_ids.push(id);
            continue;
        };
        let (a, b, c) = (face[k], face[(k + 1) % 3], face[(k + 2) % 3]);
        let mut chain: Vec<u32> = std::iter::once(a.min(b))
            .chain(points.iter().copied())
            .chain([a.max(b)])
            .collect();
        if a > b {
            chain.reverse();
        }
        list.extend(chain.windows(2).map(|w| ([w[0], w[1], c], id)));
    }
    (merged.tets, merged.raw_tets, merged.faces, merged.face_ids) =
        (tets, raw_tets, faces, face_ids);
    true
}

/// The columns of all areas on the nodes of `outer`.
#[allow(clippy::too_many_arguments)]
fn merge(
    geometry: &Geometry,
    bvh: &Bvh,
    outer: &SurfaceMesh,
    areas: &[Area],
    solid: Option<&Geometry>,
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
        quads: Vec::new(),
        quad_ids: Vec::new(),
        joints: Vec::new(),
        areas: Vec::new(),
    };
    for area in areas {
        let Some((surface, original)) =
            area_surface(geometry, bvh, outer, area.pair, &area.cut_faces)
        else {
            return Ok(None);
        };
        let Some(area_solid) = area_solid(&surface, solid, thickness) else {
            return Ok(None);
        };
        if area_solid.is_some() && rim_folds(geometry, bvh, area.pair.source, thickness) {
            return Ok(None);
        }
        let local = columns(geometry, bvh, surface, area_solid, thickness, diagonal)?;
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
            .quads
            .extend(local.quads.iter().map(|quad| quad.map(|n| to(&n))));
        merged.quad_ids.extend(local.quad_ids);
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

/// The rest surface: the faces out of the thin areas, closed by the joints with the face labels
/// `first_joint + j`. Also the merged node of each rest node.
fn rest_surface(
    outer: &SurfaceMesh,
    merged: &Columns,
    thin: &BTreeSet<u32>,
    first_joint: u32,
) -> (SurfaceMesh, Vec<u32>) {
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
        add(&mut rest, node);
    }
    for (j, &[a, b, c]) in merged.joints.iter().enumerate() {
        let triangle = [a, c, b].map(|node| add(&mut rest, node));
        rest.triangles.push(triangle);
        rest.face_ids.push(first_joint + j as u32);
    }
    split_t_junctions(&rest.nodes, &mut rest.triangles, &mut rest.face_ids);
    (rest, global)
}
