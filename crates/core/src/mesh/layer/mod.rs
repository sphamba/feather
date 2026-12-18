pub mod joint;
pub mod sweep;
pub mod thin;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use super::delaunay::{mesher, recover, refine};
use super::quality::{dihedral_angles, project_edge, project_face};
use super::size::SizeField;
use super::surface::SurfaceMesh;
use super::surface::features::{FeatureError, check, delaunay_feature_nodes, sag_feature_nodes};
use super::surface::imprint::imprint;
use super::tet10::{det_j_samples, edge_key, middle_lock, midpoint};
use super::{
    IdMap, IdSet, Lock, Params, Point, TetMesh, boundary_triangles, group, surface, volume,
};
use crate::fem::element::prism::{penta15_derivatives, penta15_det_j};
use crate::fem::element::pyramid::pyra13_det_j;
use crate::fem::element::quadrature::{
    PENTA15_POINTS, PENTA15_WEIGHTS, PYRA13_POINTS, PYRA13_WEIGHTS, TET10_POINTS, TET10_WEIGHTS,
};
use crate::fem::element::{det3, jacobian, tet10_det_j};
use crate::geometry::bvh::{Bvh, closest_on_triangle};
use crate::geometry::{Geometry, cross, dot, edge_triangles, sub, unit};
use crate::io::stl::Mesh;

const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const PRISM_EDGES: [[usize; 2]; 9] = [
    [0, 1],
    [1, 2],
    [2, 0],
    [3, 4],
    [4, 5],
    [5, 3],
    [0, 3],
    [1, 4],
    [2, 5],
];
const PRISM_NATURAL_NODES: [[f64; 3]; 15] = [
    [0.0, 0.0, -1.0],
    [1.0, 0.0, -1.0],
    [0.0, 1.0, -1.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0],
    [0.0, 1.0, 1.0],
    [0.5, 0.0, -1.0],
    [0.5, 0.5, -1.0],
    [0.0, 0.5, -1.0],
    [0.5, 0.0, 1.0],
    [0.5, 0.5, 1.0],
    [0.0, 0.5, 1.0],
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
];

pub struct LayerMesh {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 10]>,
    pub prisms: Vec<[u32; 15]>,
    pub pyramids: Vec<[u32; 13]>,
    pub raw_tets: Vec<bool>,
    /// Wall prisms. The other prisms are infill.
    pub raw_prisms: Vec<bool>,
    /// Wall pyramids. The other pyramids are infill.
    pub raw_pyramids: Vec<bool>,
    pub faces: Vec<[u32; 6]>,
    /// QUAD8 boundary faces: the 4 corners, then the mid-edge nodes of the edges 01, 12, 23, 30.
    pub quads: Vec<[u32; 8]>,
    /// STL face ids, aligned with `faces` and then `quads`.
    pub face_ids: Vec<u32>,
    pub wall_volume: f64,
    pub core_volume: f64,
    pub warnings: Vec<String>,
}

fn prism_det_j_samples(points: &[Point; 15]) -> [f64; 24] {
    static DERIVATIVES: std::sync::LazyLock<[[[f64; 3]; 15]; 24]> =
        std::sync::LazyLock::new(|| {
            std::array::from_fn(|i| {
                let [xi, eta, z] = if i < 15 {
                    PRISM_NATURAL_NODES[i]
                } else {
                    PENTA15_POINTS[i - 15]
                };
                penta15_derivatives(xi, eta, z)
            })
        });
    std::array::from_fn(|i| -det3(jacobian(points, DERIVATIVES[i])))
}

/// Maps the items in fixed chunks, so the order does not depend on the thread count.
fn par_map<T: Send>(len: usize, chunk: usize, f: impl Fn(usize) -> T + Send + Sync) -> Vec<T> {
    crate::util::par::map_reduce(
        len,
        chunk,
        |range| range.map(&f).collect::<Vec<_>>(),
        |mut a, mut b| {
            a.append(&mut b);
            a
        },
    )
    .unwrap_or_default()
}

fn cell_points<const N: usize>(nodes: &[Point], cell: &[u32; N]) -> [Point; N] {
    cell.map(|node| nodes[node as usize])
}

fn valid_prism(points: &[Point; 15], reference: Option<&[f64; 24]>) -> bool {
    prism_det_j_samples(points)
        .iter()
        .enumerate()
        .all(|(i, &value)| {
            value > 0.0 && reference.is_none_or(|straight| value >= 0.1 * straight[i])
        })
}

fn valid_tet(points: &[Point; 10], reference: Option<&[f64; 14]>) -> bool {
    det_j_samples(points).iter().enumerate().all(|(i, &value)| {
        value > 0.0 && reference.is_none_or(|straight| value >= 0.1 * straight[i])
    })
}

fn surface_neighbours(surface: &SurfaceMesh) -> Vec<Vec<u32>> {
    let mut sets = vec![BTreeSet::new(); surface.nodes.len()];
    for &(a, b) in edge_triangles(&surface.triangles).keys() {
        sets[a as usize].insert(b);
        sets[b as usize].insert(a);
    }
    sets.into_iter()
        .map(|nodes| nodes.into_iter().collect())
        .collect()
}

fn surface_directions(surface: &SurfaceMesh, neighbours: &[Vec<u32>]) -> Vec<Point> {
    let mut incident = vec![Vec::new(); surface.nodes.len()];
    let mut sums = vec![[0.0; 3]; surface.nodes.len()];
    for triangle in &surface.triangles {
        let points = triangle.map(|node| surface.nodes[node as usize]);
        let cross_normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
        if dot(cross_normal, cross_normal) == 0.0 {
            continue;
        }
        let normal = unit(cross_normal).map(|value| -value);
        for corner in 0..3 {
            let node = triangle[corner] as usize;
            let a = sub(points[(corner + 1) % 3], points[corner]);
            let b = sub(points[(corner + 2) % 3], points[corner]);
            let angle = if dot(a, a) == 0.0 || dot(b, b) == 0.0 {
                0.0
            } else {
                dot(unit(a), unit(b)).clamp(-1.0, 1.0).acos()
            };
            for axis in 0..3 {
                sums[node][axis] += angle * normal[axis];
            }
            incident[node].push(normal);
        }
    }
    let mut averaged: Vec<_> = sums
        .into_iter()
        .map(|sum| {
            if dot(sum, sum) > 1e-24 {
                unit(sum)
            } else {
                [0.0; 3]
            }
        })
        .collect();
    for _ in 0..3 {
        let old = averaged.clone();
        crate::util::par::for_chunks_mut(&mut averaged, 4096, |start, chunk| {
            for (index, averaged) in chunk.iter_mut().enumerate() {
                let node = start + index;
                let compatible =
                    |other: u32| match (surface.locks[node], surface.locks[other as usize]) {
                        (Lock::Face(a), Lock::Face(b)) => a == b,
                        (Lock::Edge(a), Lock::Edge(b)) => a == b,
                        _ => false,
                    };
                let mut sum = old[node];
                for &other in &neighbours[node] {
                    if compatible(other) {
                        for axis in 0..3 {
                            sum[axis] += old[other as usize][axis];
                        }
                    }
                }
                if dot(sum, sum) > 1e-24 {
                    *averaged = unit(sum);
                }
            }
        });
    }
    crate::util::par::for_chunks_mut(&mut averaged, 512, |start, chunk| {
        for (index, d) in chunk.iter_mut().enumerate() {
            let normals = &incident[start + index];
            if dot(*d, *d) == 0.0 {
                *d = normals.first().copied().unwrap_or([0.0; 3]);
            }
            for _ in 0..32 {
                for &normal in normals {
                    let error = 1.0 - dot(normal, *d);
                    if error > 0.0 {
                        for axis in 0..3 {
                            d[axis] += error * normal[axis];
                        }
                    }
                }
            }
            if normals.iter().any(|normal| dot(*normal, *d) <= 0.0) || dot(*d, *d) > 4.0 {
                *d = [0.0; 3];
            }
        }
    });
    averaged
}

/// The infill solid and its tree.
type Solid<'a> = (&'a Geometry, &'a Bvh);

/// Cuts the core tets at the infill surface. The core is first refined where the surface passes
/// between its nodes, down to edges of one line width t/3. With no layer, the core is also refined
/// where the cut would cut off the edges and corners of the infill. Each cut point is on the
/// surface and is shared by all tets on its edge, so the mesh stays conforming. A tet that the
/// surface still cuts between its nodes takes the side of its centroid. The nodes before
/// `layer_nodes` stay out of the infill, so the faces of the layer cells stay whole. Returns the
/// tets and which are in the infill.
pub(super) fn cut_at_infill(
    tets: Vec<[u32; 4]>,
    nodes: &mut Vec<Point>,
    locks: &mut Vec<Lock>,
    layer_nodes: usize,
    (infill, infill_bvh): (&Geometry, &Bvh),
    thickness: f64,
) -> (Vec<[u32; 4]>, Vec<bool>) {
    let mesh = &infill.mesh;
    // The ball of radius |level| around a point has no infill surface. A point of `known` whose
    // ball reaches the ball of `point`, or with no infill triangle on the segment to `point`, gives
    // the side of `point`.
    let signed = |point: Point, known: &[(Point, f64)]| {
        let distance = infill_bvh.closest(mesh, point).0;
        let reached = known.iter().find(|&&(at, level)| {
            let offset = sub(at, point);
            level != 0.0 && dot(offset, offset).sqrt() < (1.0 - 1e-9) * (level.abs() + distance)
        });
        let clear = || {
            known.iter().find(|&&(at, level)| {
                level != 0.0 && infill_bvh.segment_hits(mesh, at, point).is_empty()
            })
        };
        let outside = match reached.or_else(clear) {
            Some(&(_, level)) => level > 0.0,
            None => infill_bvh.winding_number(mesh, point) < 0.5,
        };
        if outside { distance } else { -distance }
    };
    let mut level = par_map(nodes.len(), 256, |node| match signed(nodes[node], &[]) {
        level if level.abs() <= 1e-6 * thickness || (level < 0.0 && node < layer_nodes) => 0.0,
        level => level,
    });
    let crossing = |nodes: &[Point], level: &[f64], a: u32, b: u32| {
        let (p, q) = (nodes[a as usize], nodes[b as usize]);
        let at = |t: f64| [0, 1, 2].map(|axis| p[axis] + t * (q[axis] - p[axis]));
        // One infill triangle on the edge is the crossing.
        if let [(t, _)] = infill_bvh.segment_hits(mesh, p, q)[..] {
            return t;
        }
        let ((mut t0, mut l0), (mut t1, mut l1)) =
            ((0.0, level[a as usize]), (1.0, level[b as usize]));
        let mut t = l0 / (l0 - l1);
        let mut known = vec![(p, l0), (q, l1)];
        for _ in 0..30 {
            let l = signed(at(t), &known);
            known.push((at(t), l));
            if l.abs() <= 1e-6 * thickness {
                break;
            }
            if (l < 0.0) == (l0 < 0.0) {
                (t0, l0, l1) = (t, l, l1 / 2.0);
            } else {
                (t1, l1, l0) = (t, l, l0 / 2.0);
            }
            t = t0 + l0 / (l0 - l1) * (t1 - t0);
        }
        t
    };
    let mut crossings = HashMap::new();
    let line = thickness / 3.0;
    // With no layer, the core cut also makes the edges and corners of the infill.
    let tets = bisect_at_infill(
        tets,
        nodes,
        &mut level,
        &signed,
        thickness,
        line,
        layer_nodes == 0,
    );
    // A cut near a node makes a sliver, so that node goes on the surface.
    let mut snap = vec![false; nodes.len()];
    for tet in &tets {
        for [a, b] in TET_EDGES.map(|[a, b]| [tet[a].min(tet[b]), tet[a].max(tet[b])]) {
            if level[a as usize] * level[b as usize] < 0.0 {
                let t = *crossings
                    .entry([a, b])
                    .or_insert_with(|| crossing(nodes, &level, a, b));
                snap[a as usize] |= t < 0.15;
                snap[b as usize] |= t > 0.85;
            }
        }
    }
    let mut moved = HashMap::new();
    for node in (0..nodes.len()).filter(|&node| snap[node]) {
        level[node] = 0.0;
        if node >= layer_nodes && matches!(locks.get(node), None | Some(Lock::Free)) {
            moved.insert(node as u32, nodes[node]);
            nodes[node] = infill_bvh.closest(mesh, nodes[node]).1;
        }
    }
    // A move that inverts or flattens a tet goes back, so its node stays off the surface.
    while !moved.is_empty() {
        let inverted: Vec<u32> = tets
            .iter()
            .filter(|tet| flat_or_inverted(tet.map(|node| nodes[node as usize])))
            .flatten()
            .copied()
            .filter(|node| moved.contains_key(node))
            .collect();
        if inverted.is_empty() {
            break;
        }
        for node in inverted {
            if let Some(point) = moved.remove(&node) {
                nodes[node as usize] = point;
            }
        }
    }
    let mut cuts = BTreeMap::new();
    let mut cut = |nodes: &mut Vec<Point>, level: &[f64], a: u32, b: u32| {
        let (a, b) = (a.min(b), a.max(b));
        *cuts.entry([a, b]).or_insert_with(|| {
            let t = crossings
                .get(&[a, b])
                .copied()
                .unwrap_or_else(|| crossing(nodes, level, a, b));
            let (p, q) = (nodes[a as usize], nodes[b as usize]);
            nodes.push([0, 1, 2].map(|axis| p[axis] + t * (q[axis] - p[axis])));
            nodes.len() as u32 - 1
        })
    };
    let mut cells = Vec::with_capacity(tets.len());
    let mut inside = Vec::with_capacity(tets.len());
    let mut push = |mut tet: [u32; 4], infill: bool, nodes: &[Point]| {
        if volume(tet.map(|node| nodes[node as usize])) < 0.0 {
            tet.swap(1, 2);
        }
        cells.push(tet);
        inside.push(infill);
    };
    // Shortcut: at most 3 centroid splits, and only when the sub-tets keep their shape. A layer
    // that can also be refined next to the infill would resolve the rest.
    let mut stack: Vec<_> = tets.into_iter().map(|tet| (tet, 0)).collect();
    while let Some((tet, depth)) = stack.pop() {
        let centroid =
            [0, 1, 2].map(|axis| tet.iter().map(|&n| nodes[n as usize][axis]).sum::<f64>() / 4.0);
        let linear = tet.iter().map(|&n| level[n as usize]).sum::<f64>() / 4.0;
        let exact = signed(
            centroid,
            &tet.map(|n| (nodes[n as usize], level[n as usize])),
        );
        let opposite = tet
            .iter()
            .map(|&n| level[n as usize])
            .filter(|level| level * exact < 0.0)
            .fold(0.0, |most: f64, level| most.max(level.abs()));
        let longest = |corners: [Point; 4]| {
            TET_EDGES
                .iter()
                .map(|&[a, b]| dot(sub(corners[a], corners[b]), sub(corners[a], corners[b])))
                .fold(0.0, f64::max)
        };
        let fine = longest(tet.map(|n| nodes[n as usize])) >= line * line
            && (0..4).all(|k| {
                let mut corners = tet.map(|n| nodes[n as usize]);
                corners[k] = centroid;
                volume(corners) / longest(corners).powf(1.5) > 1e-2
            });
        if depth < 3 && fine && exact * linear < 0.0 && exact.abs() > 0.18 * opposite {
            let center = nodes.len() as u32;
            nodes.push(centroid);
            level.resize(center as usize, 0.0);
            level.push(exact);
            for k in 0..4 {
                let mut sub = tet;
                sub[k] = center;
                stack.push((sub, depth + 1));
            }
            continue;
        }
        let side = |sign: f64| -> Vec<u32> {
            tet.into_iter()
                .filter(|&node| level[node as usize] * sign > 0.0)
                .collect()
        };
        let (inner, outer) = (side(-1.0), side(1.0));
        if inner.is_empty() || outer.is_empty() {
            let on_part = tet
                .iter()
                .filter(|&&node| match locks.get(node as usize) {
                    Some(Lock::Face(_) | Lock::Edge(_) | Lock::Corner(_)) => true,
                    Some(Lock::Inner) => false,
                    _ => (node as usize) < layer_nodes / 2,
                })
                .count();
            let infill = on_part < 3
                && if exact * linear < 0.0 && exact.abs() > 1e-6 * thickness {
                    exact < 0.0
                } else {
                    !inner.is_empty() || outer.is_empty() && exact < 0.0
                };
            push(tet, infill, nodes);
            continue;
        }
        let zero: Vec<u32> = tet
            .into_iter()
            .filter(|node| !inner.contains(node) && !outer.contains(node))
            .collect();
        for (one, other, infill) in [(&inner, &outer, true), (&outer, &inner, false)] {
            match (one.as_slice(), other.as_slice(), zero.as_slice()) {
                (&[m], &[p, q, r], _) => push(
                    [
                        m,
                        cut(nodes, &level, m, p),
                        cut(nodes, &level, m, q),
                        cut(nodes, &level, m, r),
                    ],
                    infill,
                    nodes,
                ),
                (&[m], &[p], &[y, z]) => push([y, z, m, cut(nodes, &level, m, p)], infill, nodes),
                (&[m], &[p, q], &[z]) => push(
                    [z, m, cut(nodes, &level, m, p), cut(nodes, &level, m, q)],
                    infill,
                    nodes,
                ),
                (&[m, n], &[p], &[z]) => {
                    // The quad diagonal from its smallest node matches the next cell.
                    let mut quad = [m, n, cut(nodes, &level, n, p), cut(nodes, &level, m, p)];
                    let first = (0..4).min_by_key(|&k| quad[k]).expect("a quad has 4 nodes");
                    quad.rotate_left(first);
                    push([quad[0], quad[1], quad[2], z], infill, nodes);
                    push([quad[0], quad[2], quad[3], z], infill, nodes);
                }
                (one, other, _) => {
                    let prism = match (one, other) {
                        (&[a, b], &[c, d]) => [
                            a,
                            cut(nodes, &level, a, c),
                            cut(nodes, &level, a, d),
                            b,
                            cut(nodes, &level, b, c),
                            cut(nodes, &level, b, d),
                        ],
                        (&[m, n, o], &[p]) => [
                            m,
                            n,
                            o,
                            cut(nodes, &level, m, p),
                            cut(nodes, &level, n, p),
                            cut(nodes, &level, o, p),
                        ],
                        _ => unreachable!("a cut tet has 4 nodes"),
                    };
                    for tet in split_prism(nodes, &prism) {
                        push(tet, infill, nodes);
                    }
                }
            }
        }
    }
    locks.resize(nodes.len(), Lock::Free);
    (cells, inside)
}

/// Signed distance to the infill, positive outside, from the point and evaluated points near it.
type SignedDistance<'a> = dyn Fn(Point, &[(Point, f64)]) -> f64 + 'a;

/// Bisects the inner core edges of length `line` or more that do not cross the infill surface by
/// their levels but have a quarter point or midpoint on its other side. The edges on the core
/// boundary stay whole, so the core still fits the layer.
fn bisect_at_infill(
    mut tets: Vec<[u32; 4]>,
    nodes: &mut Vec<Point>,
    level: &mut Vec<f64>,
    signed: &SignedDistance,
    thickness: f64,
    line: f64,
    corners: bool,
) -> Vec<[u32; 4]> {
    let mut faces = HashMap::new();
    for tet in &tets {
        for skip in 0..4 {
            let mut face: Vec<u32> = (0..4).filter(|&k| k != skip).map(|k| tet[k]).collect();
            face.sort_unstable();
            *faces.entry(face).or_insert(0) += 1;
        }
    }
    let boundary: BTreeSet<(u32, u32)> = faces
        .into_iter()
        .filter(|&(_, count)| count == 1)
        .flat_map(|(face, _)| [(face[0], face[1]), (face[0], face[2]), (face[1], face[2])])
        .collect();
    // The flat tets stay whole, because later steps drop them.
    let mut alive: Vec<bool> = tets
        .iter()
        .map(|tet| !flat_or_inverted(tet.map(|node| nodes[node as usize])))
        .collect();
    let flat: Vec<usize> = (0..tets.len()).filter(|&t| !alive[t]).collect();
    let mut edge_tets: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    let mut queue = std::collections::BinaryHeap::new();
    let add = |index: usize,
               tet: [u32; 4],
               nodes: &[Point],
               edge_tets: &mut HashMap<(u32, u32), Vec<usize>>,
               queue: &mut std::collections::BinaryHeap<(u64, u32, u32)>| {
        for [a, b] in TET_EDGES.map(|[a, b]| [tet[a].min(tet[b]), tet[a].max(tet[b])]) {
            edge_tets.entry((a, b)).or_default().push(index);
            let length = dot(
                sub(nodes[a as usize], nodes[b as usize]),
                sub(nodes[a as usize], nodes[b as usize]),
            );
            queue.push((length.sqrt().to_bits(), a, b));
        }
    };
    for (index, &tet) in tets.iter().enumerate() {
        add(index, tet, nodes, &mut edge_tets, &mut queue);
    }
    let mut generation = vec![0_u8; nodes.len()];
    let mut checked = HashMap::new();
    let mut cut_off = HashMap::new();
    let edge_length = |nodes: &[Point], (a, b): (u32, u32)| {
        let d = sub(nodes[a as usize], nodes[b as usize]);
        dot(d, d).sqrt()
    };
    while let Some((length, a, b)) = queue.pop() {
        let around = |edge: &(u32, u32), alive: &[bool]| -> Vec<usize> {
            edge_tets[edge]
                .iter()
                .copied()
                .filter(|&t| alive[t])
                .collect()
        };
        if around(&(a, b), &alive).is_empty()
            || boundary.contains(&(a, b))
            || f64::from_bits(length) < line
        {
            continue;
        }
        let (p, q) = (nodes[a as usize], nodes[b as usize]);
        let (la, lb) = (level[a as usize], level[b as usize]);
        let mut known = vec![(p, la), (q, lb)];
        let wrong_side = |t: f64| {
            let point = [0, 1, 2].map(|axis| p[axis] + t * (q[axis] - p[axis]));
            let exact = signed(point, &known);
            known.push((point, exact));
            exact.abs() > 1e-2 * thickness && exact * (la + t * (lb - la)) < 0.0
        };
        let longest_edge = |tet: [u32; 4]| {
            TET_EDGES
                .map(|[i, j]| (tet[i].min(tet[j]), tet[i].max(tet[j])))
                .into_iter()
                .max_by(|&x, &y| edge_length(nodes, x).total_cmp(&edge_length(nodes, y)))
                .expect("a tet has edges")
        };
        // The cut plane of a tet that crosses the surface cuts off the edges and corners of the
        // infill. With `corners`, such a tet splits at its longest edge when its centroid or a
        // face centroid is far on the other side of that plane.
        let cuts_off = |tet: [u32; 4]| {
            let levels = tet.map(|node| level[node as usize]);
            if !corners || !levels.iter().any(|&l| l < 0.0) || !levels.iter().any(|&l| l > 0.0) {
                return false;
            }
            let corners = tet.map(|node| nodes[node as usize]);
            let known: Vec<_> = corners.into_iter().zip(levels).collect();
            (0..5).any(|skip| {
                let used: Vec<usize> = (0..4).filter(|&k| k != skip).collect();
                let n = used.len() as f64;
                let point =
                    [0, 1, 2].map(|axis| used.iter().map(|&k| corners[k][axis]).sum::<f64>() / n);
                let linear = used.iter().map(|&k| levels[k]).sum::<f64>() / n;
                let exact = signed(point, &known);
                exact.abs() > 0.1 * thickness && exact * linear <= 0.0
            })
        };
        // The distance changes at most as fast as the position, so such an edge stays on its side.
        if (la * lb < 0.0
            || la.abs() + lb.abs() >= f64::from_bits(length)
            || !*checked
                .entry((a, b))
                .or_insert_with(|| [0.25, 0.5, 0.75].into_iter().any(wrong_side)))
            && !around(&(a, b), &alive).into_iter().any(|t| {
                longest_edge(tets[t]) == (a, b)
                    && *cut_off.entry(t).or_insert_with(|| cuts_off(tets[t]))
            })
        {
            continue;
        }
        // The longest edge goes first, so the bisection ends and keeps the tet shapes. Next to a
        // longest edge on the core boundary, the edge itself splits a few times.
        let mut edge = (a, b);
        let edge = loop {
            let longest = around(&edge, &alive)
                .into_iter()
                .flat_map(|t| {
                    TET_EDGES.map(|[i, j]| (tets[t][i].min(tets[t][j]), tets[t][i].max(tets[t][j])))
                })
                .max_by(|&x, &y| edge_length(nodes, x).total_cmp(&edge_length(nodes, y)))
                .expect("an inner edge has tets");
            if edge_length(nodes, longest) <= edge_length(nodes, edge) {
                break Some(edge);
            }
            if boundary.contains(&longest) {
                break None;
            }
            edge = longest;
        };
        let edge = match edge {
            Some(edge) => edge,
            None if generation[a as usize].max(generation[b as usize]) < 3 => (a, b),
            None => continue,
        };
        if edge != (a, b) {
            queue.push((length, a, b));
        }
        let (a, b) = edge;
        let middle = midpoint(nodes[a as usize], nodes[b as usize]);
        let center = nodes.len() as u32;
        nodes.push(middle);
        level.push(signed(
            middle,
            &[a, b].map(|end| (nodes[end as usize], level[end as usize])),
        ));
        generation.push(generation[a as usize].max(generation[b as usize]) + 1);
        for index in around(&edge, &alive) {
            alive[index] = false;
            for end in [a, b] {
                let tet = tets[index].map(|node| if node == end { center } else { node });
                alive.push(true);
                tets.push(tet);
                add(tets.len() - 1, tet, nodes, &mut edge_tets, &mut queue);
            }
        }
    }
    for t in flat {
        alive[t] = true;
    }
    tets.into_iter()
        .zip(alive)
        .filter_map(|(tet, alive)| alive.then_some(tet))
        .collect()
}

#[derive(Clone)]
struct OffsetField {
    directions: Vec<Point>,
    heights: Vec<f64>,
}

impl OffsetField {
    /// The inner nodes near the infill surface go on it. A node that the thin rule keeps below the
    /// full height keeps the core gap, and the core cut at the infill gives the interface there.
    fn new(
        surface: &SurfaceMesh,
        thickness: f64,
        h: &(dyn Fn(Point) -> f64 + Sync),
        solid: Solid,
        smoothed: &mut SmoothMemo,
    ) -> Self {
        let neighbours = surface_neighbours(surface);
        let mut directions = surface_directions(surface, &neighbours);
        let mesh = Mesh {
            vertices: surface.nodes.clone(),
            triangles: surface.triangles.clone(),
        };
        let bvh = Bvh::new(&mesh);
        // The inner point at distance `height` from the whole surface. On a convex round of
        // radius r < height, this is the offset corner.
        let offset = |point: Point, direction: Point, height: f64| {
            let mut inner = [0, 1, 2].map(|axis| point[axis] + height * direction[axis]);
            for _ in 0..16 {
                let (distance, closest, _) = bvh.closest(&mesh, inner);
                if distance >= (1.0 - 1e-3) * height {
                    return Some(inner);
                }
                if distance == 0.0 {
                    return None;
                }
                let away = unit(sub(inner, closest));
                inner = [0, 1, 2].map(|axis| closest[axis] + height * away[axis]);
            }
            None
        };
        let mut heights = vec![0.0; directions.len()];
        crate::util::par::for_chunks_mut(&mut heights, 256, |start, chunk| {
            for (index, height) in chunk.iter_mut().enumerate() {
                let (point, direction) = (surface.nodes[start + index], directions[start + index]);
                // Half of the core gap. In a thin area the two walls meet near the mid-surface.
                let gap = 0.25
                    * h(point).max(h(
                        [0, 1, 2].map(|axis| point[axis] + thickness * direction[axis])
                    ));
                if dot(direction, direction) == 0.0 {
                    continue;
                }
                *height = bvh
                    .ray(&mesh, point, direction)
                    .map_or(thickness, |(hit, _)| {
                        let half = 0.5 * hit - gap;
                        if hit < 2.0 * thickness {
                            half
                        } else {
                            thickness.min(half.max(gap))
                        }
                    });
                if *height < gap.min(thickness) {
                    *height = 0.0;
                }
            }
        });
        // A convex round of radius r < height folds the normal offset. There, the nodes move
        // to the true offset, which has a sharp corner.
        let mut folded = BTreeSet::new();
        for triangle in &surface.triangles {
            let [a, b, c] = triangle.map(|node| surface.nodes[node as usize]);
            let [d, e, f] = triangle.map(|node| {
                let node = node as usize;
                [0, 1, 2]
                    .map(|axis| surface.nodes[node][axis] + heights[node] * directions[node][axis])
            });
            let area = cross(sub(b, a), sub(c, a));
            if dot(cross(sub(e, d), sub(f, d)), area) < 0.0 {
                folded.extend(triangle.map(|node| node as usize));
            }
        }
        for node in folded.into_iter().filter(|&node| heights[node] > 0.0) {
            let point = surface.nodes[node];
            if let Some(inner) = offset(point, directions[node], heights[node]) {
                directions[node] = sub(inner, point).map(|value| value / heights[node]);
            }
        }
        let thin: Vec<bool> = heights.iter().map(|&height| height < thickness).collect();
        for _ in 0..8 {
            for node in 0..heights.len() {
                for &other in &neighbours[node] {
                    let step = sub(surface.nodes[node], surface.nodes[other as usize]);
                    let limit = heights[other as usize] + 0.25 * dot(step, step).sqrt();
                    if heights[other as usize] > 0.0 && heights[node] > limit {
                        heights[node] = limit;
                    }
                }
            }
        }
        {
            let (Geometry { mesh, .. }, bvh) = solid;
            let inner = |node: usize| {
                [0, 1, 2]
                    .map(|axis| surface.nodes[node][axis] + heights[node] * directions[node][axis])
            };
            let mut positions: Vec<Option<Point>> = (0..heights.len())
                .map(|node| {
                    let (distance, closest, _) = bvh.closest(mesh, inner(node));
                    (heights[node] > 0.0 && !thin[node] && distance < 0.5 * thickness)
                        .then_some(closest)
                })
                .collect();
            // Face nodes near an infill edge pile up on it. Smoothing on the infill surface spreads
            // the moved nodes out between their neighbours. A node moves again only next to a node
            // that moved more than the tolerance.
            let moved: Vec<usize> = (0..heights.len())
                .filter(|&node| {
                    matches!(surface.locks[node], Lock::Face(_))
                        && positions[node].is_some_and(|position| {
                            let offset = sub(position, inner(node));
                            dot(offset, offset) > 1e-6 * thickness * thickness
                        })
                })
                .collect();
            let mut is_moved = vec![false; heights.len()];
            for &node in &moved {
                is_moved[node] = true;
            }
            // A node keeps its smoothed position from an earlier field if its snap and its
            // neighbours did not change.
            let entries: Vec<_> = (0..heights.len())
                .map(|node| {
                    let mut others: Vec<[u64; 3]> = neighbours[node]
                        .iter()
                        .map(|&other| surface.nodes[other as usize].map(f64::to_bits))
                        .collect();
                    others.sort_unstable();
                    let mut hasher = std::hash::DefaultHasher::new();
                    others.hash(&mut hasher);
                    (
                        positions[node].map(|position| position.map(f64::to_bits)),
                        hasher.finish(),
                    )
                })
                .collect();
            let cached: Vec<Option<Option<Point>>> = (0..heights.len())
                .map(|node| {
                    smoothed
                        .get(&surface.nodes[node].map(f64::to_bits))
                        .filter(|(snapped, signature, position)| {
                            (*snapped, *signature) == entries[node]
                                && position.is_some() == is_moved[node]
                        })
                        .map(|&(_, _, position)| position)
                })
                .collect();
            for &node in &moved {
                if let Some(position) = cached[node] {
                    positions[node] = position;
                }
            }
            let tolerance2 = (1e-4 * thickness).powi(2);
            let mut active: Vec<bool> = (0..heights.len())
                .map(|node| {
                    cached[node].is_none()
                        || neighbours[node]
                            .iter()
                            .any(|&other| cached[other as usize].is_none())
                })
                .collect();
            for _ in 0..32 {
                let mut next = vec![false; heights.len()];
                for &node in moved.iter().filter(|&&node| active[node]) {
                    let (sum, count) = neighbours[node]
                        .iter()
                        .filter_map(|&other| positions[other as usize])
                        .fold(([0.0; 3], 0), |(sum, count), p| {
                            ([0, 1, 2].map(|axis| sum[axis] + p[axis]), count + 1)
                        });
                    if count == 0 {
                        continue;
                    }
                    let mean = sum.map(|value| value / count as f64);
                    // The node is on the infill, so the nearest point is not farther than it.
                    let previous = positions[node].expect("a moved node has a position");
                    let step = sub(mean, previous);
                    let bound2 = (1.0 + 1e-6) * dot(step, step) + (1e-9 * thickness).powi(2);
                    let (_, closest, triangle) = bvh.closest_below(mesh, mean, bound2);
                    let position = if triangle == u32::MAX {
                        bvh.closest(mesh, mean).1
                    } else {
                        closest
                    };
                    let shift = sub(position, previous);
                    if dot(shift, shift) > tolerance2 {
                        next[node] = true;
                        for &other in &neighbours[node] {
                            next[other as usize] = true;
                        }
                    }
                    positions[node] = Some(position);
                }
                if !next.contains(&true) {
                    break;
                }
                active = next;
            }
            for (node, (snapped, signature)) in entries.into_iter().enumerate() {
                smoothed.insert(
                    surface.nodes[node].map(f64::to_bits),
                    (
                        snapped,
                        signature,
                        positions[node].filter(|_| is_moved[node]),
                    ),
                );
            }
            // `place_inner` merges the nodes of a small inner triangle, and a merged prism does not
            // match the prisms next to it. The nodes of a triangle that the snap makes small stay
            // at the offset.
            let mut changed = true;
            while changed {
                changed = false;
                for triangle in &surface.triangles {
                    let triangle = triangle.map(|node| node as usize);
                    if triangle.iter().any(|&node| heights[node] == 0.0)
                        || triangle.iter().all(|&node| positions[node].is_none())
                    {
                        continue;
                    }
                    let [a, b, c] = triangle.map(|node| surface.nodes[node]);
                    let [d, e, f] =
                        triangle.map(|node| positions[node].unwrap_or_else(|| inner(node)));
                    let area = cross(sub(b, a), sub(c, a));
                    if dot(cross(sub(e, d), sub(f, d)), area) < 0.2 * dot(area, area) {
                        for node in triangle {
                            changed |= positions[node].take().is_some();
                        }
                    }
                }
            }
            for (node, position) in positions.into_iter().enumerate() {
                if let Some(position) = position {
                    directions[node] =
                        sub(position, surface.nodes[node]).map(|value| value / heights[node]);
                }
            }
        }
        Self {
            directions,
            heights,
        }
    }
}

fn edge_node(
    a: u32,
    b: u32,
    nodes: &mut Vec<Point>,
    locks: &mut Vec<Lock>,
    edge_nodes: &mut BTreeMap<(u32, u32), u32>,
) -> u32 {
    let key = edge_key(a, b);
    let next = nodes.len() as u32;
    *edge_nodes.entry(key).or_insert_with(|| {
        nodes.push(midpoint(nodes[a as usize], nodes[b as usize]));
        locks.push(Lock::Free);
        next
    })
}

fn linear_prism_points(nodes: &[Point], prism: &[u32; 6]) -> [Point; 15] {
    let mut points = [[0.0; 3]; 15];
    points[..6].copy_from_slice(&cell_points(nodes, prism));
    for (i, &[a, b]) in PRISM_EDGES.iter().enumerate() {
        points[6 + i] = midpoint(points[a], points[b]);
    }
    points
}

fn distinct_count(prism: &[u32; 6]) -> usize {
    prism.iter().collect::<BTreeSet<_>>().len()
}

/// Counts the collapsed edges. A prism with merged inner nodes counts as two, so it becomes tets.
pub(super) fn collapsed_count(prism: &[u32; 6]) -> usize {
    let collapsed = (0..3).filter(|&i| prism[i] == prism[i + 3]).count();
    let merged = (0..3).any(|i| prism[3 + i] == prism[3 + (i + 1) % 3]);
    if merged && collapsed < 2 {
        2
    } else {
        collapsed
    }
}

/// Places the inner nodes. Inner nodes that fold onto an offset corner merge into one node.
fn place_inner(
    nodes: &mut [Point],
    heights: &[f64],
    directions: &[Point],
    prisms: &mut [[u32; 6]],
) {
    let outer_count = heights.len();
    let raw: Vec<Point> = (0..outer_count)
        .map(|node| {
            [0, 1, 2].map(|axis| nodes[node][axis] + heights[node] * directions[node][axis])
        })
        .collect();
    let mut roots: Vec<usize> = (0..outer_count).collect();
    let root = |roots: &[usize], mut node: usize| {
        while roots[node] != node {
            node = roots[node];
        }
        node
    };
    let mut positions = raw.clone();
    for _ in 0..8 {
        let mut sums = vec![([0.0; 3], 0.0); outer_count];
        for node in 0..outer_count {
            let (sum, count) = &mut sums[root(&roots, node)];
            for axis in 0..3 {
                sum[axis] += raw[node][axis];
            }
            *count += 1.0;
        }
        for (node, (sum, count)) in sums.into_iter().enumerate() {
            if count > 0.0 {
                positions[node] = sum.map(|value| value / count);
            }
        }
        let mut merged = false;
        for prism in prisms.iter() {
            let outer = [0, 1, 2].map(|i| prism[i] as usize);
            if outer.iter().any(|&node| heights[node] == 0.0) {
                continue;
            }
            let top = outer.map(|node| root(&roots, node));
            if top[0] == top[1] || top[1] == top[2] || top[2] == top[0] {
                continue;
            }
            let [a, b, c] = outer.map(|node| nodes[node]);
            let [d, e, f] = top.map(|node| positions[node]);
            let area = cross(sub(b, a), sub(c, a));
            if dot(cross(sub(e, d), sub(f, d)), area) >= 0.1 * dot(area, area) {
                continue;
            }
            let (i, _) = (0..3)
                .map(|i| (i, sub(positions[top[i]], positions[top[(i + 1) % 3]])))
                .min_by(|x, y| dot(x.1, x.1).total_cmp(&dot(y.1, y.1)))
                .expect("a triangle has 3 edges");
            let (x, y) = (top[i], top[(i + 1) % 3]);
            roots[x.max(y)] = x.min(y);
            merged = true;
        }
        if !merged {
            break;
        }
    }
    for node in 0..outer_count {
        nodes[node + outer_count] = positions[root(&roots, node)];
    }
    for prism in prisms {
        for i in 0..3 {
            let node = prism[i] as usize;
            prism[i + 3] = if heights[node] == 0.0 {
                prism[i]
            } else {
                (root(&roots, node) + outer_count) as u32
            };
        }
    }
}

fn pyramid_tets(nodes: &[Point], pyramid: &[u32; 5]) -> [[u32; 4]; 2] {
    let smallest = (0..4)
        .min_by_key(|&i| pyramid[i])
        .expect("a quad has 4 corners");
    let diagonal = [pyramid[smallest], pyramid[(smallest + 2) % 4]];
    let mut tets = if diagonal == [pyramid[0], pyramid[2]] {
        [
            [pyramid[0], pyramid[1], pyramid[2], pyramid[4]],
            [pyramid[0], pyramid[2], pyramid[3], pyramid[4]],
        ]
    } else {
        [
            [pyramid[0], pyramid[1], pyramid[3], pyramid[4]],
            [pyramid[1], pyramid[2], pyramid[3], pyramid[4]],
        ]
    };
    for tet in &mut tets {
        if volume(tet.map(|node| nodes[node as usize])) < 0.0 {
            tet.swap(1, 2);
        }
    }
    tets
}

pub(super) fn linear_pyramid(nodes: &[Point], prism: &[u32; 6]) -> Option<[u32; 5]> {
    let collapsed = (0..3).find(|&i| prism[i] == prism[i + 3])?;
    if collapsed_count(prism) != 1 {
        return None;
    }
    let a = (collapsed + 1) % 3;
    let b = (collapsed + 2) % 3;
    let mut pyramid = [
        prism[a],
        prism[b],
        prism[b + 3],
        prism[a + 3],
        prism[collapsed],
    ];
    // The Jacobian is bilinear over the base, so the four corner tets give its sign.
    let positive = |pyramid: &[u32; 5]| {
        (0..4).all(|i| {
            volume([i, (i + 1) % 4, (i + 3) % 4, 4].map(|corner| nodes[pyramid[corner] as usize]))
                > 0.0
        })
    };
    if !positive(&pyramid) {
        pyramid.swap(0, 1);
        pyramid.swap(2, 3);
    }
    positive(&pyramid).then_some(pyramid)
}

fn split_prism(nodes: &[Point], prism: &[u32; 6]) -> Vec<[u32; 4]> {
    let mut allowed = [[false; 6]; 6];
    for &[a, b] in &PRISM_EDGES {
        allowed[a][b] = true;
        allowed[b][a] = true;
    }
    for i in 0..3 {
        let next = (i + 1) % 3;
        let quad = [i, next, 3 + next, 3 + i];
        let smallest = (0..4)
            .min_by_key(|&corner| prism[quad[corner]])
            .expect("a quad has 4 corners");
        let (a, b) = (quad[smallest], quad[(smallest + 2) % 4]);
        allowed[a][b] = true;
        allowed[b][a] = true;
    }
    let points = |tet: [usize; 4]| tet.map(|i| nodes[prism[i] as usize]);
    let mut candidates = Vec::new();
    for a in 0..3 {
        for b in a + 1..4 {
            for c in b + 1..5 {
                for d in c + 1..6 {
                    let local = [a, b, c, d];
                    if !TET_EDGES
                        .into_iter()
                        .all(|[i, j]| allowed[local[i]][local[j]])
                    {
                        continue;
                    }
                    let mut tet = local.map(|i| prism[i]);
                    let mut tet_volume = volume(points(local));
                    if (0..4).any(|i| (i + 1..4).any(|j| tet[i] == tet[j])) {
                        tet_volume = 0.0;
                    }
                    if tet_volume < 0.0 {
                        tet.swap(1, 2);
                        tet_volume = -tet_volume;
                    }
                    candidates.push((tet, tet_volume));
                }
            }
        }
    }
    if candidates.len() != 3 {
        return Vec::new();
    }
    // A tet flatter than rounding noise is degenerate.
    let (lo, hi) = bounds(&prism.map(|node| nodes[node as usize]));
    let floor = 1e-9 * dot(sub(hi, lo), sub(hi, lo)).powf(1.5);
    candidates
        .into_iter()
        .filter(|(_, volume)| *volume > floor)
        .map(|(tet, _)| tet)
        .collect()
}

fn segment_triangle_hit(a: Point, b: Point, triangle: [Point; 3], epsilon: f64) -> bool {
    let direction = sub(b, a);
    let e1 = sub(triangle[1], triangle[0]);
    let e2 = sub(triangle[2], triangle[0]);
    let p = cross(direction, e2);
    let determinant = dot(e1, p);
    if determinant.abs() <= epsilon {
        return false;
    }
    let inverse = 1.0 / determinant;
    let s = sub(a, triangle[0]);
    let u = dot(s, p) * inverse;
    let q = cross(s, e1);
    let v = dot(direction, q) * inverse;
    let t = dot(e2, q) * inverse;
    u >= -epsilon && v >= -epsilon && u + v <= 1.0 + epsilon && t >= -epsilon && t <= 1.0 + epsilon
}

fn orient2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn segments2_intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2], epsilon: f64) -> bool {
    let ab_c = orient2(a, b, c);
    let ab_d = orient2(a, b, d);
    let cd_a = orient2(c, d, a);
    let cd_b = orient2(c, d, b);
    if (ab_c > epsilon && ab_d < -epsilon || ab_c < -epsilon && ab_d > epsilon)
        && (cd_a > epsilon && cd_b < -epsilon || cd_a < -epsilon && cd_b > epsilon)
    {
        return true;
    }
    let on = |p: [f64; 2], a: [f64; 2], b: [f64; 2], value: f64| {
        value.abs() <= epsilon
            && (0..2).all(|axis| {
                p[axis] >= a[axis].min(b[axis]) - epsilon
                    && p[axis] <= a[axis].max(b[axis]) + epsilon
            })
    };
    on(c, a, b, ab_c) || on(d, a, b, ab_d) || on(a, c, d, cd_a) || on(b, c, d, cd_b)
}

fn triangles_intersect(a: [Point; 3], b: [Point; 3], epsilon: f64) -> bool {
    let na = cross(sub(a[1], a[0]), sub(a[2], a[0]));
    let nb = cross(sub(b[1], b[0]), sub(b[2], b[0]));
    if dot(na, na) <= epsilon || dot(nb, nb) <= epsilon {
        return false;
    }
    let coplanar = dot(cross(na, nb), cross(na, nb)) <= epsilon * dot(na, na) * dot(nb, nb)
        && dot(unit(na), sub(b[0], a[0])).abs() <= epsilon;
    if coplanar {
        let axis = (0..3)
            .max_by(|&i, &j| na[i].abs().total_cmp(&na[j].abs()))
            .expect("the range of 3 axes is not empty");
        let axes = [if axis == 0 { 1 } else { 0 }, if axis == 2 { 1 } else { 2 }];
        let project = |point: Point| [point[axes[0]], point[axes[1]]];
        let aa = a.map(project);
        let bb = b.map(project);
        for i in 0..3 {
            if segments2_intersect(aa[i], aa[(i + 1) % 3], bb[i], bb[(i + 1) % 3], epsilon) {
                return true;
            }
        }
        let inside = |p, triangle: [[f64; 2]; 3]| {
            let signs = [0, 1, 2].map(|i| orient2(triangle[i], triangle[(i + 1) % 3], p));
            signs.iter().all(|&value| value >= -epsilon)
                || signs.iter().all(|&value| value <= epsilon)
        };
        return inside(aa[0], bb) || inside(bb[0], aa);
    }
    (0..3).any(|i| {
        segment_triangle_hit(a[i], a[(i + 1) % 3], b, epsilon)
            || segment_triangle_hit(b[i], b[(i + 1) % 3], a, epsilon)
    })
}

pub(crate) fn segment_distance2(a: Point, b: Point, c: Point, d: Point) -> f64 {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (aa, bb, cc) = (dot(u, u), dot(u, v), dot(v, v));
    let (dd, ee) = (dot(u, w), dot(v, w));
    let denominator = aa * cc - bb * bb;
    let mut s = if denominator > 1e-30 * aa * cc {
        ((bb * ee - cc * dd) / denominator).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = if cc > 0.0 {
        ((ee + bb * s) / cc).clamp(0.0, 1.0)
    } else {
        0.0
    };
    s = if aa > 0.0 {
        ((bb * t - dd) / aa).clamp(0.0, 1.0)
    } else {
        0.0
    };
    t = if cc > 0.0 {
        ((ee + bb * s) / cc).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let difference = [
        w[0] + s * u[0] - t * v[0],
        w[1] + s * u[1] - t * v[1],
        w[2] + s * u[2] - t * v[2],
    ];
    dot(difference, difference)
}

fn triangle_distance2(a: [Point; 3], b: [Point; 3]) -> f64 {
    let mut distance = a
        .iter()
        .flat_map(|&point| {
            let nearest = crate::geometry::bvh::closest_on_triangle(point, b[0], b[1], b[2]);
            [dot(sub(point, nearest), sub(point, nearest))]
        })
        .chain(b.iter().map(|&point| {
            let nearest = crate::geometry::bvh::closest_on_triangle(point, a[0], a[1], a[2]);
            dot(sub(point, nearest), sub(point, nearest))
        }))
        .fold(f64::INFINITY, f64::min);
    for i in 0..3 {
        for j in 0..3 {
            distance = distance.min(segment_distance2(
                a[i],
                a[(i + 1) % 3],
                b[j],
                b[(j + 1) % 3],
            ));
        }
    }
    distance
}

/// Returns the distance from `point` to the part surface, or infinity when it is not
/// below `limit`. A miss of the slightly wider bounded query proves the second case.
fn surface_distance(bvh: &Bvh, geometry: &Geometry, point: Point, limit: f64) -> f64 {
    let wider = (1.0 + 1e-6) * limit * limit;
    let (distance, _, triangle) = bvh.closest_below(&geometry.mesh, point, wider);
    if triangle == u32::MAX {
        f64::INFINITY
    } else {
        distance
    }
}

#[allow(clippy::too_many_arguments)]
fn envelope_failures(
    nodes: &[Point],
    outer_count: usize,
    prisms: &[[u32; 6]],
    geometry: &Geometry,
    bvh: &Bvh,
    h: &(dyn Fn(Point) -> f64 + Sync),
    theta: f64,
    only: Option<&[bool]>,
) -> Vec<bool> {
    let mut reduce = vec![false; outer_count];
    let append = |mut a: Vec<u32>, mut b: Vec<u32>| {
        a.append(&mut b);
        a
    };
    let marked = crate::util::par::map_reduce(
        prisms.len(),
        256,
        |range| {
            let mut marked = Vec::new();
            for (prism, _) in prisms[range.clone()]
                .iter()
                .zip(range)
                .filter(|&(_, index)| only.is_none_or(|only| only[index]))
            {
                // Two merged inner nodes over an uncollapsed outer triangle split the side quads
                // into tets, which do not match the prisms next to them. A collapse of the third
                // node makes the cell a tet.
                if let Some(lone) = (0..3).find(|&i| {
                    let [a, b, c] = [i, (i + 1) % 3, (i + 2) % 3].map(|k| prism[3 + k]);
                    a != b && b == c && (0..3).all(|k| prism[k] != prism[k + 3])
                }) {
                    marked.push(prism[lone]);
                    continue;
                }
                let collapsed = collapsed_count(prism);
                let valid = collapsed == 3
                    || (collapsed == 0 && valid_prism(&linear_prism_points(nodes, prism), None))
                    || (collapsed > 0
                        && split_prism(nodes, prism).len() + 3 == distinct_count(prism)
                        && (collapsed != 1 || linear_pyramid(nodes, prism).is_some()));
                if !valid {
                    marked.extend(
                        (0..3)
                            .filter(|&i| prism[i] != prism[i + 3])
                            .map(|i| prism[i]),
                    );
                } else if let Some(flat) = (0..3)
                    .any(|i| prism[3 + i] == prism[3 + (i + 1) % 3])
                    .then(|| split_prism(nodes, prism))
                    .into_iter()
                    .flatten()
                    .find(|tet| {
                        dihedral_angles(tet.map(|node| nodes[node as usize]))
                            .into_iter()
                            .any(|angle| angle < theta)
                    })
                {
                    // Collapse the outer nodes off the flat tet, so the wall pinches at a node off its plane.
                    marked.extend(prism[..3].iter().filter(|node| !flat.contains(node)));
                }
            }
            marked
        },
        append,
    );
    for node in marked.into_iter().flatten() {
        reduce[node as usize] = true;
    }
    let (lo, hi) = bounds(nodes);
    let epsilon = 1e-10 * dot(sub(hi, lo), sub(hi, lo)).sqrt().max(1.0);
    // Inner faces with merged nodes have no area. They do not bound the core.
    let (owners, fresh): (Vec<&[u32; 6]>, Vec<bool>) = prisms
        .iter()
        .enumerate()
        .filter(|(_, prism)| {
            let [a, b, c] = [3, 4, 5].map(|i| nodes[prism[i] as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            dot(normal, normal) > epsilon
        })
        .map(|(index, prism)| (prism, only.is_none_or(|only| only[index])))
        .unzip();
    let inner = Mesh {
        vertices: nodes.to_vec(),
        triangles: (owners.iter())
            .map(|prism| [prism[3], prism[4], prism[5]])
            .collect(),
    };
    let inner_bvh = Bvh::new(&inner);
    // Pairs farther apart than the clearance and than the largest gap that the
    // tolerances of `triangles_intersect` accept can not fail, so skip them.
    let tolerance = 10.0 * (epsilon.sqrt() + epsilon);
    let boxes: Vec<_> = inner
        .triangles
        .iter()
        .map(|triangle| {
            let points = triangle.map(|node| inner.vertices[node as usize]);
            let edge = (0..3)
                .map(|i| {
                    let edge = sub(points[(i + 1) % 3], points[i]);
                    dot(edge, edge).sqrt()
                })
                .fold(0.0, f64::max);
            let (lo, hi) = bounds(&points);
            (lo, hi, tolerance * edge + 10.0 * epsilon)
        })
        .collect();
    // A pair is checked from its first triangle. An unchanged first triangle finds the changed
    // triangles after it in their own tree, whose query box comes from `inner`.
    let changed = only.map(|_| {
        let ids: Vec<u32> = (0..inner.triangles.len() as u32)
            .filter(|&index| fresh[index as usize])
            .collect();
        let mesh = Mesh {
            vertices: inner.vertices.clone(),
            triangles: ids
                .iter()
                .map(|&index| inner.triangles[index as usize])
                .collect(),
        };
        (Bvh::new(&mesh), ids)
    });
    let marked = crate::util::par::map_reduce(
        inner.triangles.len(),
        64,
        |range| {
            let mut marked = Vec::new();
            for index in range {
                let triangle = inner.triangles[index];
                let points = triangle.map(|node| inner.vertices[node as usize]);
                let center =
                    [0, 1, 2].map(|axis| points.iter().map(|p| p[axis]).sum::<f64>() / 3.0);
                let clearance = 0.25 * h(center);
                let candidates = match &changed {
                    Some((bvh, ids)) if !fresh[index] => bvh
                        .nearby_candidates(&inner, index as u32, clearance)
                        .into_iter()
                        .map(|other| ids[other as usize])
                        .collect(),
                    _ => inner_bvh.nearby_candidates(&inner, index as u32, clearance),
                };
                let normal_a = unit(cross(sub(points[1], points[0]), sub(points[2], points[0])));
                let (lo, hi, gap) = boxes[index];
                for other in candidates {
                    if other as usize <= index {
                        continue;
                    }
                    let (other_lo, other_hi, other_gap) = boxes[other as usize];
                    let pad = (1.0 + 1e-9) * clearance + gap.max(other_gap);
                    if (0..3).any(|axis| {
                        other_lo[axis] > hi[axis] + pad || lo[axis] > other_hi[axis] + pad
                    }) {
                        continue;
                    }
                    let other_triangle = inner.triangles[other as usize];
                    if triangle.iter().any(|node| other_triangle.contains(node)) {
                        continue;
                    }
                    let other_points = other_triangle.map(|node| inner.vertices[node as usize]);
                    let intersects = triangles_intersect(points, other_points, epsilon);
                    let normal_b = unit(cross(
                        sub(other_points[1], other_points[0]),
                        sub(other_points[2], other_points[0]),
                    ));
                    let too_near = dot(normal_a, normal_b) < -0.5
                        && triangle_distance2(points, other_points) < clearance * clearance;
                    if intersects || too_near {
                        // Collapse the outer vertices whose inner nodes are near the other face.
                        let pair = [owners[index], owners[other as usize]];
                        let near: Vec<u32> = [
                            (pair[0], points, other_points),
                            (pair[1], other_points, points),
                        ]
                        .into_iter()
                        .flat_map(|(prism, points, [a, b, c])| {
                            (0..3)
                                .filter(move |&i| {
                                    let offset =
                                        sub(points[i], closest_on_triangle(points[i], a, b, c));
                                    prism[i] != prism[3 + i]
                                        && dot(offset, offset) < clearance * clearance
                                })
                                .map(move |i| prism[i])
                        })
                        .collect();
                        if near.is_empty() {
                            marked.extend(pair.iter().flat_map(|prism| &prism[..3]));
                        } else {
                            marked.extend(near);
                        }
                    }
                }
            }
            marked
        },
        append,
    );
    for node in marked.into_iter().flatten() {
        reduce[node as usize] = true;
    }
    let mut inner_nodes = vec![u32::MAX; outer_count];
    let mut fresh_nodes = vec![only.is_none(); outer_count];
    for (index, prism) in prisms.iter().enumerate() {
        for i in 0..3 {
            let inner_node = &mut inner_nodes[prism[i] as usize];
            if *inner_node == u32::MAX {
                *inner_node = prism[3 + i];
            }
            fresh_nodes[prism[i] as usize] |= only.is_some_and(|only| only[index]);
        }
    }
    crate::util::par::for_chunks_mut(&mut reduce, 64, |start, chunk| {
        for (index, reduce) in chunk.iter_mut().enumerate() {
            let (outer, inner_node) = (start + index, inner_nodes[start + index]);
            if *reduce || inner_node == u32::MAX {
                continue;
            }
            let offset = sub(nodes[outer], nodes[inner_node as usize]);
            if dot(offset, offset) <= epsilon {
                continue;
            }
            let outer_point = nodes[outer];
            let inner_point = nodes[inner_node as usize];
            let original_hit = fresh_nodes[outer]
                && bvh
                    .segment_hits(&geometry.mesh, outer_point, inner_point)
                    .into_iter()
                    .any(|(t, triangle)| {
                        let triangle_points = geometry.mesh.triangles[triangle as usize]
                            .map(|node| geometry.mesh.vertices[node as usize]);
                        let incident = triangle_points.iter().any(|&point| {
                            dot(sub(point, outer_point), sub(point, outer_point)) <= epsilon
                        }) || {
                            let closest = crate::geometry::bvh::closest_on_triangle(
                                outer_point,
                                triangle_points[0],
                                triangle_points[1],
                                triangle_points[2],
                            );
                            dot(sub(closest, outer_point), sub(closest, outer_point)) <= epsilon
                        };
                        t > 1e-9 && t < 1.0 - 1e-9 && !incident
                    });
            if original_hit
                || (fresh_nodes[outer]
                    && surface_distance(
                        bvh,
                        geometry,
                        inner_point,
                        0.5 * dot(offset, offset).sqrt(),
                    )
                    .powi(2)
                        < 0.25 * dot(offset, offset))
                || inner_bvh
                    .segment_hits(&inner, outer_point, inner_point)
                    .into_iter()
                    .any(|(t, triangle)| {
                        fresh[triangle as usize]
                            && t > 1e-9
                            && t < 1.0 - 1e-9
                            && !inner.triangles[triangle as usize].contains(&inner_node)
                    })
            {
                *reduce = true;
            }
        }
    });
    reduce
}

fn cell_components<const N: usize>(
    cells: &[[u32; N]],
    node_count: usize,
    corners: usize,
) -> (Vec<usize>, usize, Vec<Vec<u32>>) {
    let mut vertex_cells = vec![Vec::new(); node_count];
    for (cell, nodes) in cells.iter().enumerate() {
        for &node in &nodes[..corners] {
            vertex_cells[node as usize].push(cell as u32);
        }
    }
    let mut components = vec![usize::MAX; cells.len()];
    let mut component = 0;
    for start in 0..cells.len() {
        if components[start] != usize::MAX {
            continue;
        }
        let mut stack = vec![start];
        components[start] = component;
        while let Some(cell) = stack.pop() {
            for &node in &cells[cell][..corners] {
                for &next in &vertex_cells[node as usize] {
                    if components[next as usize] == usize::MAX {
                        components[next as usize] = component;
                        stack.push(next as usize);
                    }
                }
            }
        }
        component += 1;
    }
    (components, component, vertex_cells)
}

fn prism_outer_key(prism: &[u32; 6]) -> [u32; 3] {
    let mut key = [prism[0], prism[1], prism[2]];
    key.sort_unstable();
    key
}

fn residual_boundary(
    nodes: &[Point],
    locks: &[Lock],
    prisms: &[[u32; 6]],
    face_ids: &[u32],
    topology_tets: &[[u32; 4]],
) -> (SurfaceMesh, Vec<u32>) {
    let mut outer_triangles = BTreeMap::new();
    for (prism, &id) in prisms.iter().zip(face_ids) {
        outer_triangles.insert(prism_outer_key(prism), ([prism[0], prism[1], prism[2]], id));
    }
    let mut triangles = Vec::new();
    let mut triangle_ids = Vec::new();
    let mut covered_outer = BTreeSet::new();
    for mut triangle in boundary_triangles(topology_tets) {
        let mut key = triangle;
        key.sort_unstable();
        if outer_triangles.contains_key(&key) {
            covered_outer.insert(key);
            continue;
        }
        triangle.swap(1, 2);
        triangles.push(triangle);
        triangle_ids.push(u32::MAX);
    }
    for (key, (triangle, id)) in outer_triangles {
        if !covered_outer.contains(&key) {
            triangles.push(triangle);
            triangle_ids.push(id);
        }
    }
    let used: BTreeSet<u32> = triangles.iter().flatten().copied().collect();
    let mut remap = BTreeMap::new();
    let mut surface_nodes = Vec::new();
    let mut surface_locks = Vec::new();
    let mut combined_ids = Vec::new();
    for old in used {
        remap.insert(old, surface_nodes.len() as u32);
        surface_nodes.push(nodes[old as usize]);
        surface_locks.push(locks[old as usize]);
        combined_ids.push(old);
    }
    let triangles = triangles
        .into_iter()
        .map(|triangle| triangle.map(|node| remap[&node]))
        .collect();
    (
        SurfaceMesh {
            locks: surface_locks,
            nodes: surface_nodes,
            face_ids: triangle_ids,
            triangles,
        },
        combined_ids,
    )
}

fn bounds(points: &[Point]) -> (Point, Point) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in points {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(point[axis]);
            hi[axis] = hi[axis].max(point[axis]);
        }
    }
    (lo, hi)
}

/// Builds a layer directly from the feature-preserving Delaunay surface remesh. The inner wall
/// surface goes on the `infill` surface and the tetrahedra outside the infill solid are walls.
pub fn layered_mesh(
    geometry: &Geometry,
    infill: &Geometry,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    thickness: f64,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<LayerMesh, FeatureError> {
    check(geometry)?;
    let bvh = Bvh::new(&geometry.mesh);
    let solid_bvh = Bvh::new(&infill.mesh);
    let solid = (infill, &solid_bvh);
    let (lo, hi) = bounds(&geometry.mesh.vertices);
    let extent = sub(hi, lo);
    if extent.iter().any(|&width| width < 2.0 * thickness) {
        return full_collapse(
            geometry,
            &bvh,
            solid,
            params,
            thickness,
            progress,
            Vec::new(),
        );
    }
    let h_global = if params.h_global > 0.0 {
        params.h_global
    } else {
        super::default_size(&geometry.mesh.vertices)
    };
    let surface_started = crate::util::par::now();
    let mut size = SizeField::with_free_faces(
        geometry,
        &bvh,
        h_global,
        params.k_curv,
        params.follow_curvature,
        thickness,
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
    // Boundary recovery cannot split the frozen inner wall surface, so near a narrow gap a face must
    // be small enough for an empty sphere between that surface and the matched face across the gap.
    let gaps = std::mem::take(&mut size.gaps);
    size.limit(&gaps, params.g);
    // The size at the part vertices can miss a thin section of the infill. Samples on each infill
    // triangle, half the largest size at its corners apart, limit the size to 4 times the infill
    // thickness where it is less than 0.4 times the wall thickness, but not below the wall
    // thickness. A thicker infill section stays in the cut, and a smaller size there only adds
    // nodes.
    // Shortcut: on a tapered infill, about 2 % of the infill volume stays in wall cells. A layer
    // that can also be refined next to the infill would resolve it.
    {
        let (Geometry { mesh, .. }, infill_bvh) = solid;
        let normals = crate::geometry::triangle_normals(&mesh.vertices, &mesh.triangles);
        let samples = par_map(mesh.triangles.len(), 64, |t| {
            // A ray hit needs an opposite triangle near this one.
            if !infill_bvh
                .nearby_candidates(mesh, t as u32, 0.4 * thickness)
                .into_iter()
                .any(|other| dot(normals[other as usize], normals[t]) < -0.9)
            {
                return Vec::new();
            }
            let corners = mesh.triangles[t].map(|v| mesh.vertices[v as usize]);
            let longest = (0..3)
                .map(|k| {
                    let edge = sub(corners[(k + 1) % 3], corners[k]);
                    dot(edge, edge)
                })
                .fold(0.0, f64::max)
                .sqrt();
            let spacing = corners
                .iter()
                .map(|&corner| 0.5 * size.at(corner))
                .fold(thickness, f64::max);
            let steps = (longest / spacing).ceil().max(1.0) as usize;
            let mut samples = Vec::new();
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let (u, v) = (i as f64 / steps as f64, j as f64 / steps as f64);
                    let point = [0, 1, 2].map(|axis| {
                        (1.0 - u - v) * corners[0][axis]
                            + u * corners[1][axis]
                            + v * corners[2][axis]
                    });
                    if let Some((distance, _)) = infill_bvh
                        .ray_below(mesh, point, normals[t].map(|n| -n), 0.4 * thickness)
                        .filter(|&(_, hit)| dot(normals[hit as usize], normals[t]) < -0.9)
                    {
                        samples.push((point, (4.0 * distance).max(thickness)));
                    }
                }
            }
            samples
        });
        let samples = samples.concat();
        crate::util::par::count("thin infill samples", samples.len() as u64);
        size.limit(&samples, params.g);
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
    // Same as the unbounded query when the part surface is nearer than `limit`.
    let target_near_below = |point, limit: f64| {
        let (distance, _, triangle) = bvh.closest_below(&geometry.mesh, point, limit * limit);
        (triangle != u32::MAX).then(|| {
            let h = size.at(point).min(
                (size.curvature_radius(triangle) * thickness).sqrt() + (params.g - 1.0) * distance,
            );
            (h, triangle)
        })
    };
    let target_near =
        |point| target_near_below(point, f64::INFINITY).expect("the part has triangles");
    let min_radius = (0..geometry.mesh.triangles.len() as u32)
        .map(|triangle| size.curvature_radius(triangle))
        .fold(f64::INFINITY, f64::min);
    let curvature_floor = if params.g < 1.0 {
        0.0
    } else {
        (min_radius * thickness).sqrt()
    };
    let target = |point| {
        let h = size.at(point);
        if h <= curvature_floor {
            h
        } else {
            target_near(point).0
        }
    };
    let shape_bvh = imprinted
        .as_ref()
        .map(|imprinted| Bvh::new(&imprinted.geometry.mesh));
    let shape = imprinted
        .as_ref()
        .map_or(geometry, |imprinted| &imprinted.geometry);
    let shape_bvh = shape_bvh.as_ref().unwrap_or(&bvh);
    let theta_max = params.delaunay_theta_max.to_radians();
    let (feature_nodes, feature_segments) = if params.follow_curvature {
        delaunay_feature_nodes(shape, target, theta_max, &[])
    } else {
        sag_feature_nodes(
            shape,
            target,
            theta_max,
            size.sag,
            thickness,
            |edge| {
                imprinted.as_ref().is_some_and(|imprinted| {
                    matches!(imprinted.edge_root[edge as usize], Lock::Face(_))
                })
            },
            &[],
        )
    };
    progress("feature nodes", 0);
    let remesh_sizes = std::sync::Mutex::new(IdMap::default());
    let outer = surface::remesh(
        shape,
        shape_bvh,
        |point: Point| {
            let key = point.map(f64::to_bits);
            if let Some(&h) = remesh_sizes
                .lock()
                .expect("the size cache lock is not poisoned")
                .get(&key)
            {
                return h;
            }
            let (h, triangle) = target_near_below(point, 0.1 * size.at(point))
                .unwrap_or_else(|| target_near(point));
            let [a, b, c] = geometry.mesh.triangles[triangle as usize]
                .map(|node| geometry.mesh.vertices[node as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            let h = if dot(normal, normal) == 0.0 {
                h
            } else {
                let inner = sub(point, unit(normal).map(|value| thickness * value));
                let inner_size = size.at(inner);
                if inner_size <= curvature_floor || h <= curvature_floor && params.g >= 1.0 {
                    h.min(inner_size)
                } else if params.g > 1.0 {
                    // Farther surfaces give a curvature term of at least `h`.
                    let limit = (1.0 + 1e-6) * (h - curvature_floor) / (params.g - 1.0);
                    target_near_below(inner, limit)
                        .map_or(h.min(inner_size), |(near, _)| h.min(near))
                } else {
                    h.min(target_near(inner).0)
                }
            };
            remesh_sizes
                .lock()
                .expect("the size cache lock is not poisoned")
                .insert(key, h);
            h
        },
        &feature_nodes,
        &feature_segments,
        params.remesh_rounds,
    )?;
    let unseparated = outer.clone();
    let mut separated = refine::Refined {
        nodes: outer.nodes,
        locks: outer.locks,
        tets: Vec::new(),
        boundary: outer.triangles,
        face_ids: outer.face_ids,
        warnings: Vec::new(),
        interior_inserted: 0,
        surface_inserted: 0,
    };
    let separation = refine::separate_features(
        &mut separated,
        shape,
        imprinted.as_ref(),
        params.max_refine_points,
    );
    let mut outer = SurfaceMesh {
        nodes: separated.nodes,
        locks: separated.locks,
        triangles: separated.boundary,
        face_ids: separated.face_ids,
    };
    flip_around_face_nodes(&mut outer, shape, unseparated.nodes.len());
    progress("surface remeshing", 1);
    crate::util::par::record(
        "surface",
        crate::util::par::now().saturating_sub(surface_started),
    );
    let targets = std::sync::Mutex::new(IdMap::default());
    let cached_target = |point: Point| {
        let key = point.map(f64::to_bits);
        if let Some(&h) = targets
            .lock()
            .expect("the size cache lock is not poisoned")
            .get(&key)
        {
            return h;
        }
        let h = target(point);
        targets
            .lock()
            .expect("the size cache lock is not poisoned")
            .insert(key, h);
        h
    };
    let build = |surface: SurfaceMesh, warnings, progress: &mut dyn FnMut(&str, u32), fallback| {
        let mut seen = BTreeSet::from([surface.triangles.clone()]);
        crate::util::par::phase("layer", || {
            match build_layer_retry(
                surface,
                shape,
                shape_bvh,
                solid,
                &cached_target,
                params,
                thickness,
                warnings,
                progress,
                &mut BTreeSet::new(),
                &mut seen,
                &mut BTreeMap::new(),
                fallback,
                u32::MAX,
            )? {
                Built::Layer(layer) => quadratic_layer(layer, shape, shape_bvh),
                Built::Collapse(warnings) => full_collapse(
                    shape, shape_bvh, solid, params, thickness, progress, warnings,
                ),
            }
        })
    };
    let mut mesh = match build(outer, separated.warnings, progress, separation.inserted > 0) {
        Err(_) if separation.inserted > 0 => build(
            unseparated,
            vec![
                "Feature separation on the outer surface was not applied because the wall layer cannot be built on the separated surface."
                    .to_string(),
            ],
            progress,
            false,
        )?,
        layer => layer?,
    };
    progress("wall layer and frozen core", 1);
    if let Some(imprinted) = imprinted {
        imprinted.restore(
            &mesh.nodes,
            || {
                mesh.faces
                    .iter()
                    .map(|face| [face[0], face[1], face[2]])
                    .collect()
            },
            &mut mesh.locks,
            &mut mesh.face_ids,
        );
    }
    Ok(mesh)
}

/// Lawson flips around face nodes from `first` on. Every new edge ends at a face node, so no flip joins two features.
fn flip_around_face_nodes(surface: &mut SurfaceMesh, geometry: &Geometry, first: usize) {
    let normal = |t: [u32; 3], s: &SurfaceMesh| {
        let [a, b, c] = t.map(|n| s.nodes[n as usize]);
        cross(sub(b, a), sub(c, a))
    };
    let mut stack: Vec<u32> = (first..surface.nodes.len())
        .filter(|&n| matches!(surface.locks[n], Lock::Face(_)))
        .map(|n| n as u32)
        .collect();
    let mut budget = 3 * surface.triangles.len();
    while let Some(m) = stack.pop() {
        for i in 0..surface.triangles.len() {
            let t = surface.triangles[i];
            let Some(k) = t.iter().position(|&n| n == m) else {
                continue;
            };
            let (a, c) = (t[(k + 1) % 3], t[(k + 2) % 3]);
            let Some(j) = surface
                .triangles
                .iter()
                .position(|o| (0..3).any(|q| o[q] == c && o[(q + 1) % 3] == a))
            else {
                continue;
            };
            let d = *surface.triangles[j]
                .iter()
                .find(|&&n| n != a && n != c)
                .expect("a triangle has 3 distinct nodes");
            let p = |n: u32| surface.nodes[n as usize];
            if budget == 0
                || surface
                    .triangles
                    .iter()
                    .any(|o| o.contains(&m) && o.contains(&d))
                || surface.face_ids[i] != surface.face_ids[j]
                || recover::feature_edge(geometry, &surface.locks, a, c).is_some()
                || corner_angle(p(m), p(a), p(c)) + corner_angle(p(d), p(c), p(a))
                    <= std::f64::consts::PI
            {
                continue;
            }
            let old = normal(t, surface);
            let new = [[m, a, d], [m, d, c]];
            if new.iter().any(|&n| dot(normal(n, surface), old) <= 0.0) {
                continue;
            }
            surface.triangles[i] = new[0];
            surface.triangles[j] = new[1];
            budget -= 1;
            stack.push(m);
            break;
        }
    }
}

/// Flips the outer edges whose inner quad is not Delaunay while the outer quad stays near Delaunay.
/// The core recovery cannot restore a frozen inner edge that is not Delaunay.
fn flip_inner_to_delaunay(
    surface: &mut SurfaceMesh,
    geometry: &Geometry,
    nodes: &[Point],
    prisms: &mut [[u32; 6]],
) -> Option<Vec<bool>> {
    let mut inner = vec![0; surface.nodes.len()];
    for prism in prisms.iter() {
        for k in 0..3 {
            inner[prism[k] as usize] = prism[3 + k];
        }
    }
    let normal = |[a, b, c]: [Point; 3]| cross(sub(b, a), sub(c, a));
    let mut edges: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (index, triangle) in surface.triangles.iter().enumerate() {
        for k in 0..3 {
            edges
                .entry(edge_key(triangle[k], triangle[(k + 1) % 3]))
                .or_default()
                .push(index);
        }
    }
    let mut touched = vec![false; surface.triangles.len()];
    for (&(x, y), incident) in &edges {
        let &[i, j] = incident.as_slice() else {
            continue;
        };
        let t = surface.triangles[i];
        let k = (0..3)
            .find(|&k| t[k] != x && t[k] != y)
            .expect("a triangle has 3 distinct nodes");
        let (m, a, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
        let Some(&d) = surface.triangles[j]
            .iter()
            .find(|&&node| node != a && node != c)
        else {
            continue;
        };
        let before = [m, a, c];
        let after = [[m, a, d], [m, d, c]];
        let p = |node: u32| surface.nodes[node as usize];
        let q = |node: u32| nodes[inner[node as usize] as usize];
        if touched[i]
            || touched[j]
            || surface.face_ids[i] != surface.face_ids[j]
            || edges.contains_key(&edge_key(m, d))
            || recover::feature_edge(geometry, &surface.locks, a, c).is_some()
            || corner_angle(q(m), q(a), q(c)) + corner_angle(q(d), q(c), q(a))
                <= std::f64::consts::PI + 1e-9
            || corner_angle(p(a), p(m), p(d)) + corner_angle(p(c), p(d), p(m))
                > std::f64::consts::PI + 0.3
            || [p(m), p(a), p(c), p(d)] == [q(m), q(a), q(c), q(d)]
            || (0..2).any(|side| {
                let position = |node: u32| if side == 0 { p(node) } else { q(node) };
                let old = normal(before.map(position));
                after
                    .iter()
                    .any(|triangle| dot(normal(triangle.map(position)), old) <= 0.0)
            })
            || [m, d].iter().all(|&node| {
                matches!(
                    surface.locks[node as usize],
                    Lock::Edge(_) | Lock::Corner(_)
                )
            }) && refine::edge_conflicts(geometry, &surface.locks, [m, d], surface.face_ids[i])
        {
            continue;
        }
        for (index, triangle) in [i, j].into_iter().zip(after) {
            surface.triangles[index] = triangle;
            prisms[index] = [0, 1, 2, 0, 1, 2].map(|k| triangle[k]);
            for k in 0..3 {
                prisms[index][3 + k] = inner[triangle[k] as usize];
            }
            touched[index] = true;
        }
    }
    touched.contains(&true).then_some(touched)
}

fn corner_angle(p: Point, a: Point, b: Point) -> f64 {
    dot(unit(sub(a, p)), unit(sub(b, p)))
        .clamp(-1.0, 1.0)
        .acos()
}

fn split_surface_components(surface: &SurfaceMesh) -> Vec<SurfaceMesh> {
    let (components, component_count, _) =
        cell_components(&surface.triangles, surface.nodes.len(), 3);
    (0..component_count)
        .map(|component| {
            let triangles: Vec<u32> = components
                .iter()
                .enumerate()
                .filter(|&(_, &other)| other == component)
                .map(|(index, _)| index as u32)
                .collect();
            let used: BTreeSet<u32> = triangles
                .iter()
                .flat_map(|&index| surface.triangles[index as usize])
                .collect();
            let mut remap = BTreeMap::new();
            let mut nodes = Vec::new();
            let mut locks = Vec::new();
            for old in used {
                remap.insert(old, nodes.len() as u32);
                nodes.push(surface.nodes[old as usize]);
                locks.push(surface.locks[old as usize]);
            }
            SurfaceMesh {
                nodes,
                locks,
                triangles: triangles
                    .iter()
                    .map(|&index| surface.triangles[index as usize].map(|node| remap[&node]))
                    .collect(),
                face_ids: triangles
                    .iter()
                    .map(|&index| surface.face_ids[index as usize])
                    .collect(),
            }
        })
        .collect()
}

/// Freezes the nodes of the faces that wall cells share with the core. The other outer faces can split.
fn freeze_wall_faces(surface: &mut SurfaceMesh) {
    for (triangle, &id) in surface.triangles.iter().zip(&surface.face_ids) {
        if id == u32::MAX {
            for node in triangle {
                surface.locks[*node as usize] = Lock::Inner;
            }
        }
    }
}

type EnvelopeMemo = (
    HashMap<
        (Vec<[u64; 3]>, Vec<[u32; 3]>, Vec<Lock>, BTreeSet<[u64; 3]>),
        (OffsetField, BTreeSet<[u64; 3]>, Vec<[u32; 3]>),
    >,
    SmoothMemo,
);

/// The snapped position, the neighbour signature and the smoothed position of a surface node.
type SmoothMemo = HashMap<[u64; 3], (Option<[u64; 3]>, u64, Option<Point>)>;

type CoreMemo =
    HashMap<(Vec<[u64; 3]>, Vec<[u32; 3]>, Vec<u32>, usize), (FeatureError, RecoveryFailure)>;

type RecoveryFailure = (
    BTreeSet<[[u64; 3]; 3]>,
    BTreeSet<[[u64; 3]; 2]>,
    BTreeSet<[[u64; 3]; 2]>,
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum RepairKind {
    Surface,
    Collapse,
}

struct LayerRetry {
    surface: Option<SurfaceMesh>,
    missing_constraints: usize,
    kind: RepairKind,
    error: FeatureError,
}

type AcceptedLayer = (SurfaceMesh, usize, BTreeSet<[u64; 3]>, Vec<String>);

fn recovery_failure(recovered: &recover::Recovered) -> RecoveryFailure {
    let mut present = IdSet::default();
    let mut present_edges = IdSet::default();
    for (_, tet) in recovered.delaunay.live_tets() {
        for i in 0..4 {
            for j in i + 1..4 {
                present_edges.insert((
                    tet.nodes[i].min(tet.nodes[j]),
                    tet.nodes[i].max(tet.nodes[j]),
                ));
            }
        }
        for face in [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]] {
            let mut key = face.map(|index| tet.nodes[index]);
            key.sort_unstable();
            present.insert(key);
        }
    }
    let mut missing = BTreeSet::new();
    let mut missing_triangles = BTreeSet::new();
    for triangle in &recovered.boundary {
        let mut key = *triangle;
        key.sort_unstable();
        if !present.contains(&key) {
            let mut points =
                triangle.map(|node| recovered.delaunay.nodes[node as usize].map(f64::to_bits));
            points.sort_unstable();
            missing.insert(points);
            missing_triangles.insert(key);
        }
    }
    let mut incident_faces = BTreeMap::new();
    for (triangle, &id) in recovered.boundary.iter().zip(&recovered.face_ids) {
        let mut key = *triangle;
        key.sort_unstable();
        let missing = missing_triangles.contains(&key);
        for i in 0..3 {
            let a = triangle[i];
            let b = triangle[(i + 1) % 3];
            incident_faces
                .entry((a.min(b), a.max(b)))
                .or_insert_with(Vec::new)
                .push((id, missing));
        }
    }
    let mut encroached = BTreeSet::new();
    let mut face_encroached = BTreeSet::new();
    for ((a, b), incidents) in incident_faces {
        let missing_face = incidents.iter().any(|&(_, missing)| missing);
        let present = present_edges.contains(&(a, b));
        if incidents.iter().any(|&(id, _)| id == u32::MAX) || (present && !missing_face) {
            continue;
        }
        let pa = recovered.delaunay.nodes[a as usize];
        let pb = recovered.delaunay.nodes[b as usize];
        let center = midpoint(pa, pb);
        let radius2 = dot(sub(pa, center), sub(pa, center));
        let strongly_delaunay =
            recovered
                .delaunay
                .nodes
                .iter()
                .enumerate()
                .all(|(node, &point)| {
                    node == a as usize
                        || node == b as usize
                        || dot(sub(point, center), sub(point, center)) + 1e-12 * radius2 >= radius2
                });
        if !strongly_delaunay {
            let mut key = [pa.map(f64::to_bits), pb.map(f64::to_bits)];
            key.sort_unstable();
            if present {
                if missing_face {
                    face_encroached.insert(key);
                }
            } else {
                encroached.insert(key);
            }
        }
    }
    (missing, encroached, face_encroached)
}

fn geometric_triangle_key(surface: &SurfaceMesh, triangle: [u32; 3]) -> [[u64; 3]; 3] {
    let mut key = triangle.map(|node| surface.nodes[node as usize].map(f64::to_bits));
    key.sort_unstable();
    key
}

fn flip_outer_triangle(
    surface: &mut SurfaceMesh,
    geometry: &Geometry,
    missing: &[[u64; 3]; 3],
    seen: &mut BTreeSet<Vec<[u32; 3]>>,
    repair_vertices: Option<&BTreeSet<usize>>,
    nearest_fallback: bool,
    any_quad: bool,
) -> bool {
    let points = missing.map(|point| point.map(f64::from_bits));
    let position = [0, 1, 2].map(|axis| points.iter().map(|point| point[axis]).sum::<f64>() / 3.0);
    let Some(source_face) = surface
        .triangles
        .iter()
        .position(|&triangle| geometric_triangle_key(surface, triangle) == *missing)
        .or_else(|| {
            if !nearest_fallback {
                return None;
            }
            surface
                .triangles
                .iter()
                .enumerate()
                .filter(|(_, triangle)| {
                    repair_vertices.is_none_or(|repair_vertices| {
                        triangle
                            .iter()
                            .filter(|&&node| repair_vertices.contains(&(node as usize)))
                            .count()
                            >= 2
                    })
                })
                .map(|(index, triangle)| {
                    let [a, b, c] = triangle.map(|node| surface.nodes[node as usize]);
                    let nearest = crate::geometry::bvh::closest_on_triangle(position, a, b, c);
                    (index, dot(sub(position, nearest), sub(position, nearest)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(index, _)| index)
        })
    else {
        return false;
    };
    let source = surface.triangles[source_face];
    let mut edges: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
    for (t, triangle) in surface.triangles.iter().enumerate() {
        if triangle.iter().any(|node| source.contains(node)) {
            for k in 0..3 {
                let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
                edges
                    .entry((a.min(b), a.max(b)))
                    .or_default()
                    .push(t as u32);
            }
        }
    }
    for (&edge, incident) in &edges {
        if incident.len() != 2
            || !incident.contains(&(source_face as u32))
            || repair_vertices.is_some_and(|repair_vertices| {
                !repair_vertices.contains(&(edge.0 as usize))
                    || !repair_vertices.contains(&(edge.1 as usize))
            })
        {
            continue;
        }
        let other = if incident[0] as usize == source_face {
            incident[1] as usize
        } else {
            incident[0] as usize
        };
        if surface.face_ids[source_face] != surface.face_ids[other] {
            continue;
        }
        let mut first = source_face;
        let mut a = edge.0;
        let mut b = edge.1;
        let oriented = |triangle: [u32; 3], a, b| {
            (0..3).any(|index| triangle[index] == a && triangle[(index + 1) % 3] == b)
        };
        if !oriented(surface.triangles[first], a, b) {
            std::mem::swap(&mut a, &mut b);
        }
        if !oriented(surface.triangles[first], a, b) || !oriented(surface.triangles[other], b, a) {
            first = other;
            if !oriented(surface.triangles[first], a, b) {
                continue;
            }
        }
        let third = |triangle: [u32; 3], a, b| {
            *triangle
                .iter()
                .find(|&&node| node != a && node != b)
                .expect("a triangle has 3 distinct nodes")
        };
        let first_triangle = surface.triangles[first];
        let second = if first == source_face {
            other
        } else {
            source_face
        };
        let other_triangle = surface.triangles[second];
        let c = third(first_triangle, a, b);
        let d = third(other_triangle, a, b);
        if edges.contains_key(&(c.min(d), c.max(d))) {
            continue;
        }
        let p = |node: u32| surface.nodes[node as usize];
        let cocircular = (corner_angle(p(c), p(a), p(b)) + corner_angle(p(d), p(b), p(a))
            - std::f64::consts::PI)
            .abs()
            < 1e-9
            && dot(
                unit(cross(sub(p(b), p(a)), sub(p(c), p(a)))),
                unit(cross(sub(p(a), p(b)), sub(p(d), p(b)))),
            ) > 1.0 - 1e-9;
        let replacement = [[a, d, c], [b, c, d]];
        if !(any_quad || cocircular)
            || [c, d].iter().all(|&node| {
                matches!(
                    surface.locks[node as usize],
                    Lock::Edge(_) | Lock::Corner(_)
                )
            }) && refine::edge_conflicts(
                geometry,
                &surface.locks,
                [c, d],
                surface.face_ids[first],
            )
        {
            continue;
        }
        let old_normal = cross(
            sub(surface.nodes[b as usize], surface.nodes[a as usize]),
            sub(surface.nodes[c as usize], surface.nodes[a as usize]),
        );
        if replacement.iter().any(|triangle| {
            let points = triangle.map(|node| surface.nodes[node as usize]);
            let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
            dot(normal, old_normal) <= 0.0
        }) {
            continue;
        }
        let old_triangles = surface.triangles.clone();
        surface.triangles[first] = replacement[0];
        surface.triangles[second] = replacement[1];
        if seen.insert(surface.triangles.clone()) {
            return true;
        }
        surface.triangles = old_triangles;
    }
    false
}

fn split_outer_edge(
    surface: &mut SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    missing: &[[u64; 3]; 2],
    split_counts: &mut BTreeMap<[u64; 3], u32>,
) -> bool {
    let [Some(first), Some(second)] =
        missing.map(|key| (surface.nodes.iter()).position(|point| point.map(f64::to_bits) == key))
    else {
        return false;
    };
    let (a, b) = (first.min(second) as u32, first.max(second) as u32);
    let incident: Vec<u32> = (0..surface.triangles.len() as u32)
        .filter(|&index| {
            [a, b]
                .iter()
                .all(|node| surface.triangles[index as usize].contains(node))
        })
        .collect();
    if incident.is_empty() {
        return false;
    }
    let pa = surface.nodes[a as usize];
    let pb = surface.nodes[b as usize];
    let center = midpoint(pa, pb);
    let key = center.map(f64::to_bits);
    if split_counts.get(&key).copied().unwrap_or(0) >= 2 {
        return false;
    }
    let feature = recover::feature_edge(geometry, &surface.locks, a, b);
    let face = surface.face_ids[incident[0] as usize];
    let point = if let Some(edge) = feature {
        recover::project_feature(geometry, center, edge)
    } else {
        project_face(geometry, bvh, face, center).map(|(point, _)| point)
    };
    let Some(point) = point else {
        return false;
    };
    if point == pa || point == pb || surface.nodes.contains(&point) {
        return false;
    }
    let valid = |points: [Point; 3]| {
        let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
        dot(normal, normal) > 0.0
    };
    let mut replacements = Vec::new();
    for &index in &incident {
        let triangle = surface.triangles[index as usize];
        let c = *triangle
            .iter()
            .find(|&&node| node != a && node != b)
            .expect("a triangle has 3 distinct nodes");
        let forward = (0..3).any(|i| triangle[i] == a && triangle[(i + 1) % 3] == b);
        let new = surface.nodes.len() as u32;
        let pair = if forward {
            [[a, new, c], [new, b, c]]
        } else {
            [[b, new, c], [new, a, c]]
        };
        if pair.into_iter().any(|triangle| {
            !valid(triangle.map(|node| {
                if node == new {
                    point
                } else {
                    surface.nodes[node as usize]
                }
            }))
        }) {
            return false;
        }
        replacements.push((index, pair));
    }
    surface.nodes.push(point);
    surface
        .locks
        .push(feature.map_or(Lock::Face(face), Lock::Edge));
    for (index, pair) in replacements.into_iter().rev() {
        surface.triangles[index as usize] = pair[0];
        surface.triangles.push(pair[1]);
        surface.face_ids.push(surface.face_ids[index as usize]);
    }
    *split_counts.entry(key).or_default() += 1;
    true
}

const PROGRESS_WINDOW: usize = 12;

/// The linear cells of a layer. The prisms have their outer face on the surface, with the ids
/// `face_ids`. The prisms with collapsed nodes give the pyramids and some of the tets.
pub(super) struct LinearLayer {
    pub nodes: Vec<Point>,
    pub locks: Vec<Lock>,
    pub tets: Vec<[u32; 4]>,
    /// Wall tets. The other tets are infill.
    pub raw_tets: Vec<bool>,
    pub prisms: Vec<[u32; 6]>,
    pub face_ids: Vec<u32>,
    pub pyramids: Vec<[u32; 5]>,
    pub warnings: Vec<String>,
}

/// A layer, or the warnings of a part where the layer collapses fully.
pub(super) enum Built {
    Layer(LinearLayer),
    Collapse(Vec<String>),
}

/// The surface faces with ids from `open` on are open faces: they get no wall, and the core is
/// open to the infill at them. `u32::MAX` if the surface has no open faces.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_layer_retry(
    surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    solid: Solid,
    h: &(dyn Fn(Point) -> f64 + Sync),
    params: &Params,
    thickness: f64,
    warnings: Vec<String>,
    progress: &mut dyn FnMut(&str, u32),
    collapsed: &mut BTreeSet<[u64; 3]>,
    seen: &mut BTreeSet<Vec<[u32; 3]>>,
    split_counts: &mut BTreeMap<[u64; 3], u32>,
    fallback: bool,
    open: u32,
) -> Result<Built, FeatureError> {
    let mut surface = surface;
    let mut warnings = warnings;
    let initial_surface = surface.clone();
    let initial_warnings = warnings.clone();
    let initial_collapsed = collapsed.clone();
    let initial_seen = seen.clone();
    let initial_split_counts = split_counts.clone();
    let mut accepted: Option<AcceptedLayer> = None;
    let mut current_kind = None;
    let mut evaluating = true;
    let mut nearest_collapse = false;
    let mut collapse_rings = 0;
    let mut envelopes = EnvelopeMemo::default();
    let mut cores = HashMap::new();
    let mut collapse_position = None;
    let mut retries = 0;
    let mut best = usize::MAX;
    let mut stalled = 0;
    let mut history = Vec::new();
    loop {
        crate::util::par::count("layer attempts", 1);
        let input = surface.clone();
        let input_collapsed = collapsed.clone();
        let input_warnings = warnings.clone();
        match build_layer_attempt(
            surface,
            geometry,
            bvh,
            solid,
            h,
            params,
            thickness,
            &mut warnings,
            progress,
            collapsed,
            seen,
            split_counts,
            evaluating,
            nearest_collapse,
            &mut collapse_position,
            &mut collapse_rings,
            &mut envelopes,
            &mut cores,
            open,
        )? {
            Ok(built) => return Ok(built),
            Err(retry) => {
                retries += 1;
                if retry.missing_constraints < best {
                    best = retry.missing_constraints;
                    stalled = 0;
                } else if retry.missing_constraints > 0 {
                    stalled += 1;
                }
                let regressed = evaluating
                    && current_kind == Some(RepairKind::Surface)
                    && accepted
                        .as_ref()
                        .is_some_and(|(_, count, _, _)| retry.missing_constraints > *count);
                let retry_limit: usize = if evaluating { 128 } else { 256 };
                // Work budget on a large surface: stop a stage when it stalls, or when its
                // recent progress can not remove the missing constraints in the retry limit.
                // More missing faces than surface nodes come from a split cascade in the recovery.
                // Flips and splits do not remove it, thus go to the collapse stage. A collapse stage
                // with a fallback surface also stops early.
                history.push(best);
                let recent = history
                    .len()
                    .checked_sub(PROGRESS_WINDOW + 1)
                    .map(|index| history[index] - best);
                let stalled_out = stalled * input.nodes.len() > 100_000
                    || best > input.nodes.len() && !nearest_collapse
                    || stalled > 3 && nearest_collapse && fallback
                    || PROGRESS_WINDOW * input.nodes.len() > 100_000
                        && recent.is_some_and(|drop| {
                            best * PROGRESS_WINDOW > drop * retry_limit.saturating_sub(retries)
                        });
                let terminal = retries > retry_limit
                    || stalled_out
                    || ((regressed || retry.surface.is_none())
                        && (current_kind.is_none() || current_kind == Some(RepairKind::Collapse)));
                if terminal && !evaluating && nearest_collapse {
                    if stalled_out && !fallback {
                        return Ok(Built::Collapse(warnings));
                    }
                    return Err(retry.error);
                }
                if terminal {
                    surface = initial_surface.clone();
                    warnings = initial_warnings.clone();
                    *collapsed = initial_collapsed.clone();
                    *seen = initial_seen.clone();
                    *split_counts = initial_split_counts.clone();
                    accepted = None;
                    current_kind = None;
                    if evaluating {
                        evaluating = false;
                    } else {
                        nearest_collapse = true;
                    }
                    retries = 0;
                    best = usize::MAX;
                    stalled = 0;
                    history.clear();
                    continue;
                }
                if regressed || retry.surface.is_none() {
                    let (base, _, base_collapsed, base_warnings) = accepted
                        .as_ref()
                        .expect("a repair stage has an accepted surface");
                    surface = base.clone();
                    *collapsed = base_collapsed.clone();
                    warnings = base_warnings.clone();
                    current_kind = None;
                    continue;
                }
                accepted = Some((
                    input,
                    retry.missing_constraints,
                    input_collapsed,
                    input_warnings,
                ));
                surface = retry.surface.expect("the retry has a surface");
                current_kind = Some(retry.kind);
            }
        }
    }
}

/// Meshes the part without a wall layer. The tets are cut at the infill surface.
fn full_collapse(
    geometry: &Geometry,
    bvh: &Bvh,
    solid: Solid,
    params: &Params,
    thickness: f64,
    progress: &mut dyn FnMut(&str, u32),
    mut warnings: Vec<String>,
) -> Result<LayerMesh, FeatureError> {
    let mut linear = super::mesh(geometry, params, None, progress)?;
    // The cut keeps the part faces whole.
    let face_ids: HashMap<[u32; 3], u32> = boundary_triangles(&linear.tets)
        .into_iter()
        .map(recover::face_key)
        .zip(linear.boundary_face_ids)
        .collect();
    let (tets, cut_infill) = cut_at_infill(
        std::mem::take(&mut linear.tets),
        &mut linear.nodes,
        &mut linear.locks,
        0,
        solid,
        thickness,
    );
    let infill: Vec<bool>;
    (linear.tets, infill) = tets
        .into_iter()
        .zip(cut_infill)
        .filter(|(tet, _)| !flat_or_inverted(tet.map(|node| linear.nodes[node as usize])))
        .unzip();
    linear.boundary_face_ids = boundary_triangles(&linear.tets)
        .into_iter()
        .map(|triangle| face_ids[&recover::face_key(triangle)])
        .collect();
    let quadratic = super::tet10::tet10(&linear, geometry, bvh);
    let mut raw_tets = Vec::with_capacity(quadratic.tets.len());
    let mut wall_volume = 0.0;
    let mut core_volume = 0.0;
    for (index, tet) in quadratic.tets.iter().enumerate() {
        let raw = !infill[index];
        raw_tets.push(raw);
        let cell_volume = TET10_POINTS
            .iter()
            .zip(TET10_WEIGHTS)
            .map(|(&natural, weight)| {
                weight * tet10_det_j(&cell_points(&quadratic.nodes, tet), natural)
            })
            .sum::<f64>();
        if raw {
            wall_volume += cell_volume;
        } else {
            core_volume += cell_volume;
        }
    }
    warnings.extend(quadratic.warnings);
    Ok(LayerMesh {
        nodes: quadratic.nodes,
        locks: quadratic.locks,
        tets: quadratic.tets,
        prisms: Vec::new(),
        pyramids: Vec::new(),
        raw_tets,
        raw_prisms: Vec::new(),
        raw_pyramids: Vec::new(),
        faces: quadratic.faces,
        face_ids: quadratic.face_ids,
        quads: Vec::new(),
        wall_volume,
        core_volume,
        warnings,
    })
}

#[derive(Clone, Copy)]
struct LayerInput<'a> {
    geometry: &'a Geometry,
    bvh: &'a Bvh,
    h: &'a (dyn Fn(Point) -> f64 + Sync),
    params: &'a Params,
    thickness: f64,
    solid: Solid<'a>,
    open: u32,
}

/// Offsets the surface inwards and collapses the nodes whose prisms leave the envelope.
/// Returns the outer and inner nodes, their locks, the linear prisms and the node heights.
fn inflate_envelope(
    input: LayerInput,
    surface: &mut SurfaceMesh,
    collapsed: &mut BTreeSet<[u64; 3]>,
    envelopes: &mut EnvelopeMemo,
    progress: &mut dyn FnMut(&str, u32),
) -> (Vec<Point>, Vec<Lock>, Vec<[u32; 6]>, Vec<f64>) {
    let outer_count = surface.nodes.len();
    let key = (
        surface
            .nodes
            .iter()
            .map(|point| point.map(f64::to_bits))
            .collect(),
        surface.triangles.clone(),
        surface.locks.clone(),
        collapsed.clone(),
    );
    let memo = envelopes.0.get(&key).cloned();
    // The field depends only on the surface, so a retry that only collapses nodes reuses it.
    let field = envelopes
        .0
        .iter()
        .find(|(other, _)| other.0 == key.0 && other.1 == key.1 && other.2 == key.2)
        .map_or_else(
            || {
                OffsetField::new(
                    surface,
                    input.thickness,
                    input.h,
                    input.solid,
                    &mut envelopes.1,
                )
            },
            |(_, (field, _, _))| field.clone(),
        );
    if let Some((_, after, triangles)) = &memo {
        collapsed.clone_from(after);
        surface.triangles.clone_from(triangles);
    }
    let OffsetField {
        directions,
        mut heights,
    } = field.clone();
    for (node, height) in heights.iter_mut().enumerate() {
        if collapsed.contains(&surface.nodes[node].map(f64::to_bits)) {
            *height = 0.0;
        }
    }
    let mut nodes = surface.nodes.clone();
    nodes.extend_from_slice(&surface.nodes);
    let mut locks = surface.locks.clone();
    locks.extend(vec![Lock::Inner; outer_count]);
    let mut linear_prisms: Vec<[u32; 6]> = surface
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            [
                a,
                b,
                c,
                a + outer_count as u32,
                b + outer_count as u32,
                c + outer_count as u32,
            ]
        })
        .collect();
    let mut flip_rounds = 0;
    let mut checked: Option<(Vec<Point>, Vec<[u32; 6]>)> = None;
    loop {
        progress("quality", 1);
        place_inner(&mut nodes, &heights, &directions, &mut linear_prisms);
        if memo.is_some() {
            break;
        }
        // The prisms that did not change since the last check pass it again.
        let changed_prisms: Option<Vec<bool>> = checked.map(|(checked_nodes, checked_prisms)| {
            linear_prisms
                .iter()
                .zip(&checked_prisms)
                .map(|(prism, checked)| {
                    prism != checked
                        || prism
                            .iter()
                            .any(|&node| nodes[node as usize] != checked_nodes[node as usize])
                })
                .collect()
        });
        let reduce = envelope_failures(
            &nodes,
            outer_count,
            &linear_prisms,
            input.geometry,
            input.bvh,
            input.h,
            input.params.theta_reject,
            changed_prisms.as_deref(),
        );
        checked = Some((nodes.clone(), linear_prisms.clone()));
        let mut changed = false;
        for node in 0..outer_count {
            if reduce[node] && heights[node] > 0.0 {
                heights[node] = 0.0;
                collapsed.insert(surface.nodes[node].map(f64::to_bits));
                changed = true;
            }
        }
        if !changed {
            if flip_rounds == 8
                || flip_inner_to_delaunay(surface, input.geometry, &nodes, &mut linear_prisms)
                    .is_none()
            {
                break;
            }
            flip_rounds += 1;
        }
    }
    if memo.is_none() {
        envelopes
            .0
            .insert(key, (field, collapsed.clone(), surface.triangles.clone()));
    }
    place_inner(&mut nodes, &heights, &directions, &mut linear_prisms);
    (nodes, locks, linear_prisms, heights)
}

/// Meshes one component of the residual boundary. A known failure comes from the memo.
fn recover_core(
    input: LayerInput,
    component: &SurfaceMesh,
    residual_nodes: usize,
    cores: &mut CoreMemo,
) -> (Result<TetMesh, FeatureError>, RecoveryFailure) {
    let params = Params {
        max_steiner_factor: input
            .params
            .max_steiner_factor
            .saturating_mul(residual_nodes / component.nodes.len().max(1)),
        ..input.params.clone()
    };
    let mut frozen = component.clone();
    freeze_wall_faces(&mut frozen);
    let key = (
        component
            .nodes
            .iter()
            .map(|point| point.map(f64::to_bits))
            .collect(),
        component.triangles.clone(),
        component.face_ids.clone(),
        params.max_steiner_factor,
    );
    if let Some((error, failure)) = cores.get(&key) {
        return (Err(error.clone()), failure.clone());
    }
    let mut failure = RecoveryFailure::default();
    let result = crate::util::par::phase("volume mesh", || {
        let mut recovered = mesher::recover_surface(frozen, input.geometry, input.bvh, &params);
        if recovered.locks.contains(&Lock::Inner)
            && recovered.missing_edges + recovered.missing_faces > 0
        {
            failure = recovery_failure(&recovered);
        }
        // Only the recovery splits the open faces, so that the cells behind them split less.
        for (triangle, &id) in recovered.boundary.iter().zip(&recovered.face_ids) {
            if id != u32::MAX && id >= input.open {
                for &node in triangle {
                    recovered.locks[node as usize] = Lock::Inner;
                }
            }
        }
        mesher::core_recovered(recovered, input.geometry, input.bvh, input.h, &params)
    });
    if let Err(error @ FeatureError::UnrecoveredInner { .. }) = &result {
        cores.insert(key, (error.clone(), failure.clone()));
    }
    (result, failure)
}

/// Adds the core nodes and tets to the layer. The core faces on the outer surface become fully
/// collapsed prisms.
fn merge_core(
    core: TetMesh,
    inner_position: &BTreeMap<[u64; 3], u32>,
    nodes: &mut Vec<Point>,
    locks: &mut Vec<Lock>,
    linear_tets: &mut Vec<[u32; 4]>,
    core_outer: &mut Vec<([u32; 6], u32)>,
) {
    let mut core_map = vec![u32::MAX; core.nodes.len()];
    for (node, (&point, &lock)) in core.nodes.iter().zip(&core.locks).enumerate() {
        if let Some(&combined) = inner_position.get(&point.map(f64::to_bits)) {
            core_map[node] = combined;
        } else {
            core_map[node] = nodes.len() as u32;
            nodes.push(point);
            locks.push(lock);
        }
    }
    for (triangle, id) in boundary_triangles(&core.tets)
        .into_iter()
        .zip(core.boundary_face_ids)
    {
        if id != u32::MAX {
            let triangle = triangle.map(|node| core_map[node as usize]);
            core_outer.push((
                [triangle, triangle]
                    .concat()
                    .try_into()
                    .expect("2 triangles have 6 nodes"),
                id,
            ));
        }
    }
    linear_tets.extend(
        core.tets
            .into_iter()
            .map(|tet| tet.map(|node| core_map[node as usize])),
    );
}

/// The state that a failed core recovery changes before the next attempt.
struct LayerRepair<'a> {
    geometry: &'a Geometry,
    bvh: &'a Bvh,
    surface: &'a SurfaceMesh,
    heights: &'a [f64],
    inner_position: &'a BTreeMap<[u64; 3], u32>,
    outer_count: usize,
    local_repairs: bool,
    nearest_collapse: bool,
    collapsed: &'a mut BTreeSet<[u64; 3]>,
    seen: &'a mut BTreeSet<Vec<[u32; 3]>>,
    split_counts: &'a mut BTreeMap<[u64; 3], u32>,
    collapse_position: &'a mut Option<Point>,
    collapse_rings: &'a mut usize,
}

impl LayerRepair<'_> {
    fn outer_node(&self, point: &[u64; 3]) -> Option<usize> {
        self.inner_position
            .get(point)
            .map(|&combined| combined as usize % self.outer_count)
    }

    fn retry(
        mut self,
        error: FeatureError,
        (missing, encroached, face_encroached): RecoveryFailure,
        component: &SurfaceMesh,
    ) -> LayerRetry {
        let missing_constraints = match &error {
            FeatureError::UnrecoveredInner {
                missing_edges,
                missing_faces,
            } => missing_edges + missing_faces,
            _ => missing.len(),
        };
        let position = if let Some(triangle) = missing.first() {
            let points = triangle.map(|point| point.map(f64::from_bits));
            [0, 1, 2].map(|axis| points.iter().map(|point| point[axis]).sum::<f64>() / 3.0)
        } else {
            [0, 1, 2].map(|axis| {
                component.nodes.iter().map(|point| point[axis]).sum::<f64>()
                    / component.nodes.len().max(1) as f64
            })
        };
        let faults: Vec<Vec<usize>> = missing
            .iter()
            .map(|face| {
                face.iter()
                    .filter_map(|point| self.outer_node(point))
                    .collect()
            })
            .chain(
                encroached
                    .iter()
                    .filter(|_| self.local_repairs)
                    .map(|edge| {
                        edge.iter()
                            .filter_map(|point| self.outer_node(point))
                            .collect()
                    }),
            )
            .collect();
        let repair_vertices: BTreeSet<usize> = faults.iter().flatten().copied().collect();
        let mut repair_surface = self.surface.clone();
        let mut retry = self.flip_missing_faces(&mut repair_surface, &missing, &repair_vertices);
        if !retry && !self.nearest_collapse {
            retry = self.split_encroached_edge(
                &mut repair_surface,
                &encroached,
                &face_encroached,
                &repair_vertices,
            ) || self.collapsed.is_empty()
                && self.split_nearest_edge(&mut repair_surface, position, &repair_vertices);
        }
        let mut kind = RepairKind::Surface;
        if !retry {
            kind = RepairKind::Collapse;
            retry = self.collapse_fault_nodes(&faults);
        }
        if !retry {
            retry = self.split_collapsed_faces(&mut repair_surface, &missing);
            if retry {
                kind = RepairKind::Surface;
            }
        }
        if !retry && self.nearest_collapse {
            retry = self.collapse_nearest_ring(position);
        }
        LayerRetry {
            surface: retry.then_some(repair_surface),
            missing_constraints,
            kind,
            error: FeatureError::LayerRecovery {
                cause: error.to_string(),
                position,
            },
        }
    }

    fn flip_missing_faces(
        &mut self,
        repair_surface: &mut SurfaceMesh,
        missing: &BTreeSet<[[u64; 3]; 3]>,
        repair_vertices: &BTreeSet<usize>,
    ) -> bool {
        let flip_faces: Vec<[[u64; 3]; 3]> = if self.local_repairs {
            missing
                .iter()
                .filter_map(|face| {
                    let nodes = [
                        self.outer_node(&face[0])?,
                        self.outer_node(&face[1])?,
                        self.outer_node(&face[2])?,
                    ];
                    (nodes[0] != nodes[1] && nodes[1] != nodes[2] && nodes[0] != nodes[2]).then(
                        || {
                            let mut key =
                                nodes.map(|node| self.surface.nodes[node].map(f64::to_bits));
                            key.sort_unstable();
                            key
                        },
                    )
                })
                .collect()
        } else {
            missing.first().copied().into_iter().collect()
        };
        let any_quad = self.collapsed.is_empty() || self.split_counts.len() >= 8;
        let can_flip = self.seen.len() <= 64 || self.split_counts.len() >= 8;
        can_flip
            && flip_faces.iter().any(|face| {
                flip_outer_triangle(
                    repair_surface,
                    self.geometry,
                    face,
                    self.seen,
                    self.local_repairs.then_some(repair_vertices),
                    self.collapsed.is_empty(),
                    any_quad,
                )
            })
    }

    fn split_encroached_edge(
        &mut self,
        repair_surface: &mut SurfaceMesh,
        encroached: &BTreeSet<[[u64; 3]; 2]>,
        face_encroached: &BTreeSet<[[u64; 3]; 2]>,
        repair_vertices: &BTreeSet<usize>,
    ) -> bool {
        let face_limit = if self.local_repairs { usize::MAX } else { 1 };
        for edge in encroached
            .iter()
            .chain(face_encroached.iter().take(face_limit))
        {
            let mut key = *edge;
            if self.local_repairs {
                let (Some(a), Some(b)) = (self.outer_node(&edge[0]), self.outer_node(&edge[1]))
                else {
                    continue;
                };
                let nodes = [a, b];
                if !nodes.iter().all(|node| repair_vertices.contains(node)) {
                    continue;
                }
                key = nodes.map(|node| self.surface.nodes[node].map(f64::to_bits));
            }
            key.sort_unstable();
            if split_outer_edge(
                repair_surface,
                self.geometry,
                self.bvh,
                &key,
                self.split_counts,
            ) {
                return true;
            }
        }
        false
    }

    /// Splits the longest edge of the outer triangle nearest to the failure.
    fn split_nearest_edge(
        &mut self,
        repair_surface: &mut SurfaceMesh,
        position: Point,
        repair_vertices: &BTreeSet<usize>,
    ) -> bool {
        let local_repairs = self.local_repairs;
        let nearest = repair_surface
            .triangles
            .iter()
            .filter(|triangle| {
                !local_repairs
                    || triangle
                        .iter()
                        .filter(|&&node| repair_vertices.contains(&(node as usize)))
                        .count()
                        >= 2
            })
            .min_by(|a, b| {
                let distance = |triangle: &[u32; 3]| {
                    let [a, b, c] = triangle.map(|node| repair_surface.nodes[node as usize]);
                    let point = crate::geometry::bvh::closest_on_triangle(position, a, b, c);
                    dot(sub(position, point), sub(position, point))
                };
                distance(a).total_cmp(&distance(b))
            });
        let Some(triangle) = nearest else {
            return false;
        };
        let edge = [[0, 1], [1, 2], [2, 0]]
            .into_iter()
            .map(|edge| edge.map(|index| triangle[index]))
            .filter(|edge| {
                !local_repairs
                    || edge
                        .iter()
                        .all(|&node| repair_vertices.contains(&(node as usize)))
            })
            .max_by(|a, b| {
                let length = |edge: &[u32; 2]| {
                    let [a, b] = edge.map(|node| repair_surface.nodes[node as usize]);
                    dot(sub(a, b), sub(a, b))
                };
                length(a).total_cmp(&length(b))
            });
        let Some([a, b]) = edge else {
            return false;
        };
        let mut key = [
            repair_surface.nodes[a as usize].map(f64::to_bits),
            repair_surface.nodes[b as usize].map(f64::to_bits),
        ];
        key.sort_unstable();
        split_outer_edge(
            repair_surface,
            self.geometry,
            self.bvh,
            &key,
            self.split_counts,
        )
    }

    fn collapse_fault_nodes(&mut self, faults: &[Vec<usize>]) -> bool {
        let per_fault = if self.local_repairs && !self.nearest_collapse {
            1
        } else {
            usize::MAX
        };
        let mut changed = false;
        for fault in faults {
            for &node in fault
                .iter()
                .filter(|&&node| self.heights[node] > 0.0)
                .take(per_fault)
            {
                changed |= self
                    .collapsed
                    .insert(self.surface.nodes[node].map(f64::to_bits));
            }
        }
        changed
    }

    /// A fully collapsed face has no height left, so split its edges, longest first.
    fn split_collapsed_faces(
        &mut self,
        repair_surface: &mut SurfaceMesh,
        missing: &BTreeSet<[[u64; 3]; 3]>,
    ) -> bool {
        missing.iter().any(|face| {
            let mut edges: Vec<[[u64; 3]; 2]> = [[0, 1], [1, 2], [2, 0]]
                .map(|[i, j]| [face[i], face[j]])
                .into_iter()
                .filter(|edge| {
                    edge.iter().all(|point| {
                        self.inner_position.get(point).is_some_and(|&node| {
                            self.heights[node as usize % self.outer_count] == 0.0
                        })
                    })
                })
                .collect();
            let length = |edge: &[[u64; 3]; 2]| {
                let [a, b] = edge.map(|point| point.map(f64::from_bits));
                dot(sub(a, b), sub(a, b))
            };
            edges.sort_by(|x, y| length(y).total_cmp(&length(x)));
            edges.into_iter().any(|mut key| {
                key.sort_unstable();
                split_outer_edge(
                    repair_surface,
                    self.geometry,
                    self.bvh,
                    &key,
                    self.split_counts,
                )
            })
        })
    }

    /// Collapses the rings around the node nearest to the failure. A repeated failure at the same
    /// position doubles the ring count, up to 4.
    fn collapse_nearest_ring(&mut self, position: Point) -> bool {
        *self.collapse_rings =
            if *self.collapse_position == Some(position) && *self.collapse_rings > 0 {
                (2 * *self.collapse_rings).min(4)
            } else {
                1
            };
        *self.collapse_position = Some(position);
        let surface = self.surface;
        let distance = |node: usize| {
            dot(
                sub(surface.nodes[node], position),
                sub(surface.nodes[node], position),
            )
        };
        let Some(nearest) = (0..self.outer_count)
            .filter(|&node| self.heights[node] > 0.0)
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
        else {
            return false;
        };
        let neighbours = surface_neighbours(surface);
        let mut ring = BTreeSet::from([nearest as u32]);
        for _ in 0..*self.collapse_rings {
            let next: Vec<_> = ring
                .iter()
                .flat_map(|&node| neighbours[node as usize].iter().copied())
                .collect();
            ring.extend(next);
        }
        let mut changed = false;
        for node in ring {
            let node = node as usize;
            if self.heights[node] > 0.0 {
                changed |= self.collapsed.insert(surface.nodes[node].map(f64::to_bits));
            }
        }
        changed
    }
}

/// Adds the tets of the prisms with two collapsed nodes, marks the wall tets and drops the flat
/// tets. `core_infill` marks the core tets in the infill. A negative tet is
/// an error.
fn classify_tets(
    mut linear_tets: Vec<[u32; 4]>,
    core_infill: &[bool],
    linear_prisms: &[[u32; 6]],
    split: &[Vec<[u32; 4]>],
    nodes: &[Point],
) -> Result<(Vec<[u32; 4]>, Vec<bool>), FeatureError> {
    let mut raw_tets: Vec<bool> = core_infill.iter().map(|&infill| !infill).collect();
    for (prism, split) in linear_prisms.iter().zip(split) {
        if collapsed_count(prism) == 2 {
            raw_tets.extend(split.iter().map(|_| true));
            linear_tets.extend(split.iter().copied());
        }
    }
    assert!(raw_tets.len() == linear_tets.len());
    let mut positive_tets = Vec::with_capacity(linear_tets.len());
    let mut positive_raw = Vec::with_capacity(raw_tets.len());
    for (tet, raw) in linear_tets.into_iter().zip(raw_tets) {
        let points = tet.map(|node| nodes[node as usize]);
        if volume(points) < -flat_volume(points) {
            return Err(FeatureError::UnrecoveredInner {
                missing_edges: 0,
                missing_faces: 0,
            });
        }
        if !flat_or_inverted(points) {
            positive_tets.push(tet);
            positive_raw.push(raw);
        }
    }
    Ok((positive_tets, positive_raw))
}

/// Volume below which a tet is flat, relative to its longest edge.
fn flat_volume(points: [Point; 4]) -> f64 {
    let longest = TET_EDGES
        .iter()
        .map(|&[a, b]| dot(sub(points[a], points[b]), sub(points[a], points[b])))
        .fold(0.0_f64, f64::max);
    1e-12 * longest.powf(1.5)
}

fn flat_or_inverted(points: [Point; 4]) -> bool {
    volume(points) <= flat_volume(points)
}

fn quadratic_cell<const L: usize, const Q: usize>(
    source: &[u32; L],
    edges: &[[usize; 2]],
    nodes: &mut Vec<Point>,
    locks: &mut Vec<Lock>,
    edge_nodes: &mut BTreeMap<(u32, u32), u32>,
) -> [u32; Q] {
    let mut cell = [0; Q];
    cell[..L].copy_from_slice(source);
    for (local, &[a, b]) in edges.iter().enumerate() {
        cell[L + local] = edge_node(source[a], source[b], nodes, locks, edge_nodes);
    }
    cell
}

pub(super) struct QuadraticCells {
    tets: Vec<[u32; 10]>,
    prisms: Vec<[u32; 15]>,
    pyramids: Vec<[u32; 13]>,
    pyramid_tets: Vec<[[u32; 10]; 2]>,
    pub(super) edge_nodes: BTreeMap<(u32, u32), u32>,
    /// The face ids at each outer edge.
    boundary_faces: BTreeMap<(u32, u32), BTreeSet<u32>>,
}

impl QuadraticCells {
    /// Adds straight mid-edge nodes to the linear cells and locks the outer ones to the geometry.
    /// `linear_prisms` have their outer face on the part surface. `inner_prisms` have no outer face.
    /// `quads` are the other outer faces.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        linear_tets: &[[u32; 4]],
        linear_prisms: &[[u32; 6]],
        inner_prisms: &[[u32; 6]],
        linear_pyramids: &[[u32; 5]],
        face_ids: &[u32],
        quads: &[[u32; 4]],
        quad_ids: &[u32],
        nodes: &mut Vec<Point>,
        locks: &mut Vec<Lock>,
        geometry: &Geometry,
    ) -> Self {
        const PYRAMID_EDGES: [[usize; 2]; 8] = [
            [0, 1],
            [1, 2],
            [2, 3],
            [3, 0],
            [0, 4],
            [1, 4],
            [2, 4],
            [3, 4],
        ];
        let mut edge_nodes = BTreeMap::new();
        let tets: Vec<[u32; 10]> = linear_tets
            .iter()
            .map(|source| quadratic_cell(source, &TET_EDGES, nodes, locks, &mut edge_nodes))
            .collect();
        let prisms: Vec<[u32; 15]> = linear_prisms
            .iter()
            .filter(|prism| collapsed_count(prism) == 0)
            .chain(inner_prisms)
            .map(|source| quadratic_cell(source, &PRISM_EDGES, nodes, locks, &mut edge_nodes))
            .collect();
        let pyramids: Vec<[u32; 13]> = linear_pyramids
            .iter()
            .map(|source| quadratic_cell(source, &PYRAMID_EDGES, nodes, locks, &mut edge_nodes))
            .collect();
        let pyramid_tets: Vec<[[u32; 10]; 2]> = linear_pyramids
            .iter()
            .map(|source| {
                pyramid_tets(nodes, source).map(|source_tet| {
                    quadratic_cell(&source_tet, &TET_EDGES, nodes, locks, &mut edge_nodes)
                })
            })
            .collect();
        let mut boundary_faces: BTreeMap<(u32, u32), BTreeSet<u32>> = BTreeMap::new();
        for (prism, &id) in linear_prisms.iter().zip(face_ids) {
            for (a, b) in [
                (prism[0], prism[1]),
                (prism[1], prism[2]),
                (prism[2], prism[0]),
            ] {
                boundary_faces.entry(edge_key(a, b)).or_default().insert(id);
            }
        }
        for (quad, &id) in quads.iter().zip(quad_ids) {
            for k in 0..4 {
                let key = edge_key(quad[k], quad[(k + 1) % 4]);
                boundary_faces.entry(key).or_default().insert(id);
            }
        }
        for (&(a, b), &node) in &edge_nodes {
            if boundary_faces.contains_key(&(a, b)) {
                locks[node as usize] = middle_lock(locks, geometry, &boundary_faces, a, b);
            }
        }
        Self {
            tets,
            prisms,
            pyramids,
            pyramid_tets,
            edge_nodes,
            boundary_faces,
        }
    }
}

/// Projects the outer mid-edge nodes to the geometry. Each follower `(node, weight)` in
/// `followers[outer]` moves by `weight` times the move of the outer node. A move that makes an
/// incident cell invalid is undone. Returns the count of undone moves and
/// the straight node positions.
pub(super) fn curve_mid_edge_nodes(
    geometry: &Geometry,
    bvh: &Bvh,
    cells: &QuadraticCells,
    nodes: &mut [Point],
    locks: &[Lock],
    followers: &[Vec<(u32, f64)>],
) -> (usize, Vec<Point>) {
    let QuadraticCells {
        tets,
        prisms,
        pyramids,
        pyramid_tets,
        edge_nodes,
        boundary_faces,
    } = cells;
    let tet_references = par_map(tets.len(), 1024, |index| {
        det_j_samples(&cell_points(nodes, &tets[index]))
    });
    let prism_references = par_map(prisms.len(), 512, |index| {
        prism_det_j_samples(&cell_points(nodes, &prisms[index]))
    });
    let pyramid_references = par_map(pyramid_tets.len(), 512, |index| {
        pyramid_tets[index].map(|tet| det_j_samples(&cell_points(nodes, &tet)))
    });
    let mut incident_tets = vec![Vec::new(); nodes.len()];
    let mut incident_prisms = vec![Vec::new(); nodes.len()];
    let mut incident_pyramids = vec![Vec::new(); nodes.len()];
    for (i, tet) in tets.iter().enumerate() {
        for &node in tet {
            incident_tets[node as usize].push(i);
        }
    }
    for (i, prism) in prisms.iter().enumerate() {
        for &node in prism {
            incident_prisms[node as usize].push(i);
        }
    }
    for (i, tets) in pyramid_tets.iter().enumerate() {
        for (j, tet) in tets.iter().enumerate() {
            for &node in tet {
                incident_pyramids[node as usize].push((i, j));
            }
        }
    }
    let straight = nodes.to_vec();
    let outer_middle: Vec<u32> = edge_nodes
        .iter()
        .filter(|(edge, _)| boundary_faces.contains_key(*edge))
        .map(|(_, &node)| node)
        .collect();
    let candidates = crate::util::par::map_reduce(
        outer_middle.len(),
        4096,
        |range| {
            outer_middle[range]
                .iter()
                .map(|&node| match locks[node as usize] {
                    Lock::Face(id) => project_face(geometry, bvh, id, straight[node as usize])
                        .map(|(point, _)| point),
                    Lock::Edge(id) => {
                        project_edge(geometry, id, straight[node as usize]).map(|(point, _)| point)
                    }
                    Lock::Free | Lock::Inner | Lock::Corner(_) => None,
                })
                .collect::<Vec<_>>()
        },
        |mut a, mut b| {
            a.append(&mut b);
            a
        },
    )
    .unwrap_or_default();
    let valid_node = |nodes: &[Point], node: usize| {
        incident_tets[node].iter().all(|&cell| {
            valid_tet(
                &cell_points(nodes, &tets[cell]),
                Some(&tet_references[cell]),
            )
        }) && incident_prisms[node].iter().all(|&cell| {
            valid_prism(
                &cell_points(nodes, &prisms[cell]),
                Some(&prism_references[cell]),
            )
        }) && incident_pyramids[node].iter().all(|&(i, j)| {
            valid_tet(
                &cell_points(nodes, &pyramid_tets[i][j]),
                Some(&pyramid_references[i][j]),
            ) && PYRA13_POINTS
                .iter()
                .all(|&natural| pyra13_det_j(&cell_points(nodes, &pyramids[i]), natural) > 0.0)
        })
    };
    let mut rejected = 0;
    for (node, candidate) in outer_middle.into_iter().zip(candidates) {
        let Some(candidate) = candidate else {
            continue;
        };
        let shift = sub(candidate, straight[node as usize]);
        let followers = followers.get(node as usize).map_or(&[][..], Vec::as_slice);
        let before: Vec<Point> = followers.iter().map(|&(f, _)| nodes[f as usize]).collect();
        nodes[node as usize] = candidate;
        for &(f, weight) in followers {
            nodes[f as usize] = [0, 1, 2].map(|k| nodes[f as usize][k] + weight * shift[k]);
        }
        if !valid_node(nodes, node as usize)
            || !followers
                .iter()
                .all(|&(f, _)| valid_node(nodes, f as usize))
        {
            nodes[node as usize] = straight[node as usize];
            for (&(f, _), p) in followers.iter().zip(before) {
                nodes[f as usize] = p;
            }
            rejected += 1;
        }
    }
    (rejected, straight)
}

/// Makes the mid-edge nodes of each invalid quadratic tet straight again, for at most 24 rounds.
pub(super) fn straighten_invalid_tets(
    cells: &QuadraticCells,
    nodes: &mut [Point],
    straight: &[Point],
) -> Result<(), FeatureError> {
    let QuadraticCells {
        tets,
        prisms,
        pyramid_tets,
        ..
    } = cells;
    let any_invalid_tet = |nodes: &[Point]| {
        crate::util::par::map_reduce(
            tets.len(),
            1024,
            |range| {
                tets[range]
                    .iter()
                    .any(|tet| !valid_tet(&cell_points(nodes, tet), None))
            },
            |a, b| a || b,
        )
        .unwrap_or(false)
    };
    for _ in 0..24 {
        if !any_invalid_tet(nodes) {
            break;
        }
        for tet in tets {
            if !valid_tet(&cell_points(nodes, tet), None) {
                for &node in &tet[4..] {
                    nodes[node as usize] = straight[node as usize];
                }
            }
        }
    }
    if any_invalid_tet(nodes) {
        return Err(FeatureError::UnrecoveredInner {
            missing_edges: 0,
            missing_faces: 0,
        });
    }
    assert!(
        crate::util::par::map_reduce(
            prisms.len(),
            512,
            |range| {
                prisms[range]
                    .iter()
                    .all(|prism| valid_prism(&cell_points(nodes, prism), None))
            },
            |a, b| a && b,
        )
        .unwrap_or(true),
        "the layered mesh has a non-positive quadratic prism"
    );
    assert!(
        pyramid_tets.iter().flatten().all(|tet| {
            volume([tet[0], tet[1], tet[2], tet[3]].map(|node| nodes[node as usize])) > 0.0
                && valid_tet(&cell_points(nodes, tet), None)
        }),
        "the layered mesh has a non-positive pyramid split"
    );
    Ok(())
}

/// The wall and infill volumes. Without flags, the prisms and pyramids are wall.
pub(super) fn layer_volumes(
    cells: &QuadraticCells,
    nodes: &[Point],
    raw_tets: &[bool],
    raw_prisms: &[bool],
    raw_pyramids: &[bool],
) -> (f64, f64) {
    let tet_volume = |tet: &[u32; 10]| {
        let points = cell_points(nodes, tet);
        TET10_POINTS
            .iter()
            .zip(TET10_WEIGHTS)
            .map(|(&natural, weight)| weight * tet10_det_j(&points, natural))
            .sum::<f64>()
    };
    let prism_volumes = par_map(cells.prisms.len(), 512, |index| {
        let points = cell_points(nodes, &cells.prisms[index]);
        PENTA15_POINTS
            .iter()
            .zip(PENTA15_WEIGHTS)
            .map(|(&natural, weight)| weight * penta15_det_j(&points, natural))
            .sum::<f64>()
    });
    let tet_volumes = par_map(cells.tets.len(), 1024, |index| {
        tet_volume(&cells.tets[index])
    });
    let mut wall_volume = 0.0;
    let mut core_volume = 0.0;
    let mut add = |raw: Option<&bool>, cell_volume: f64| {
        if raw.copied().unwrap_or(true) {
            wall_volume += cell_volume;
        } else {
            core_volume += cell_volume;
        }
    };
    for (index, cell_volume) in prism_volumes.into_iter().enumerate() {
        add(raw_prisms.get(index), cell_volume);
    }
    for (index, pyramid) in cells.pyramids.iter().enumerate() {
        let points = cell_points(nodes, pyramid);
        add(
            raw_pyramids.get(index),
            PYRA13_POINTS
                .iter()
                .zip(PYRA13_WEIGHTS)
                .map(|(&natural, weight)| weight * pyra13_det_j(&points, natural))
                .sum::<f64>(),
        );
    }
    for (cell_volume, &raw) in tet_volumes.into_iter().zip(raw_tets) {
        if raw {
            wall_volume += cell_volume;
        } else {
            core_volume += cell_volume;
        }
    }
    (wall_volume, core_volume)
}

/// Drops the unused nodes and frees the inner locks. The caller sets the raw tets, the face ids,
/// the volumes and the warnings.
pub(super) fn compact_layer_mesh(
    cells: QuadraticCells,
    linear_prisms: &[[u32; 6]],
    linear_quads: &[[u32; 4]],
    nodes: &[Point],
    locks: &[Lock],
) -> LayerMesh {
    let QuadraticCells {
        tets,
        prisms,
        pyramids,
        edge_nodes,
        ..
    } = cells;
    let (prisms_len, pyramids_len) = (prisms.len(), pyramids.len());
    let faces: Vec<[u32; 6]> = linear_prisms
        .iter()
        .map(|source| {
            [
                source[0],
                source[1],
                source[2],
                edge_nodes[&edge_key(source[0], source[1])],
                edge_nodes[&edge_key(source[1], source[2])],
                edge_nodes[&edge_key(source[2], source[0])],
            ]
        })
        .collect();
    let quads: Vec<[u32; 8]> = linear_quads
        .iter()
        .map(|&q| {
            std::array::from_fn(|k| {
                if k < 4 {
                    q[k]
                } else {
                    edge_nodes[&edge_key(q[k - 4], q[(k - 3) % 4])]
                }
            })
        })
        .collect();
    let mut used = vec![false; nodes.len()];
    for &node in tets
        .iter()
        .flatten()
        .chain(prisms.iter().flatten())
        .chain(pyramids.iter().flatten())
        .chain(faces.iter().flatten())
        .chain(quads.iter().flatten())
    {
        used[node as usize] = true;
    }
    let mut remap = vec![u32::MAX; nodes.len()];
    let mut compact_nodes = Vec::with_capacity(nodes.len());
    let mut compact_locks = Vec::with_capacity(locks.len());
    for (old, (&point, &lock)) in nodes.iter().zip(locks).enumerate() {
        if used[old] {
            remap[old] = compact_nodes.len() as u32;
            compact_nodes.push(point);
            compact_locks.push(if lock == Lock::Inner {
                Lock::Free
            } else {
                lock
            });
        }
    }
    LayerMesh {
        nodes: compact_nodes,
        locks: compact_locks,
        tets: tets
            .into_iter()
            .map(|tet| tet.map(|node| remap[node as usize]))
            .collect(),
        prisms: prisms
            .into_iter()
            .map(|prism| prism.map(|node| remap[node as usize]))
            .collect(),
        pyramids: pyramids
            .into_iter()
            .map(|pyramid| pyramid.map(|node| remap[node as usize]))
            .collect(),
        raw_tets: Vec::new(),
        raw_prisms: vec![true; prisms_len],
        raw_pyramids: vec![true; pyramids_len],
        faces: faces
            .into_iter()
            .map(|face| face.map(|node| remap[node as usize]))
            .collect(),
        face_ids: Vec::new(),
        quads: quads
            .into_iter()
            .map(|quad| quad.map(|node| remap[node as usize]))
            .collect(),
        wall_volume: 0.0,
        core_volume: 0.0,
        warnings: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_layer_attempt(
    mut surface: SurfaceMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    solid: Solid,
    h: &(dyn Fn(Point) -> f64 + Sync),
    params: &Params,
    thickness: f64,
    warnings: &mut Vec<String>,
    progress: &mut dyn FnMut(&str, u32),
    collapsed: &mut BTreeSet<[u64; 3]>,
    seen: &mut BTreeSet<Vec<[u32; 3]>>,
    split_counts: &mut BTreeMap<[u64; 3], u32>,
    local_repairs: bool,
    nearest_collapse: bool,
    collapse_position: &mut Option<Point>,
    collapse_rings: &mut usize,
    envelopes: &mut EnvelopeMemo,
    cores: &mut CoreMemo,
    open: u32,
) -> Result<Result<Built, LayerRetry>, FeatureError> {
    assert!(
        thickness > 0.0,
        "the layer step requires a positive thickness"
    );
    let input = LayerInput {
        geometry,
        bvh,
        h,
        params,
        thickness,
        solid,
        open,
    };
    let outer_count = surface.nodes.len();
    // The nodes with only open faces around them get no wall.
    let mut closed = vec![false; outer_count];
    for (triangle, &id) in surface.triangles.iter().zip(&surface.face_ids) {
        if id < open {
            for &node in triangle {
                closed[node as usize] = true;
            }
        }
    }
    let open_nodes: Vec<usize> = (0..outer_count).filter(|&node| !closed[node]).collect();
    collapsed.extend(
        open_nodes
            .iter()
            .map(|&node| surface.nodes[node].map(f64::to_bits)),
    );
    let (mut nodes, mut locks, mut linear_prisms, heights) =
        inflate_envelope(input, &mut surface, collapsed, envelopes, progress);
    if heights.iter().all(|&height| height == 0.0) {
        return Ok(Ok(Built::Collapse(std::mem::take(warnings))));
    }
    let mut output_face_ids = surface.face_ids.clone();
    let mut split = par_map(linear_prisms.len(), 256, |index| {
        split_prism(&nodes, &linear_prisms[index])
    });
    let topology_tets: Vec<_> = split.iter().flatten().copied().collect();
    let (residual, residual_combined) = residual_boundary(
        &nodes,
        &locks,
        &linear_prisms,
        &output_face_ids,
        &topology_tets,
    );
    let mut linear_tets = Vec::new();
    if !residual.triangles.is_empty() {
        let mut inner_position = BTreeMap::new();
        for (&combined, &point) in residual_combined.iter().zip(&residual.nodes) {
            inner_position.insert(point.map(f64::to_bits), combined);
        }
        let mut core_outer = Vec::new();
        for component in split_surface_components(&residual) {
            progress("boundary recovery", 1);
            let (core, failure) = recover_core(input, &component, residual.nodes.len(), cores);
            let mut core = match core {
                Ok(core) => core,
                Err(error) => {
                    let repair = LayerRepair {
                        geometry,
                        bvh,
                        surface: &surface,
                        heights: &heights,
                        inner_position: &inner_position,
                        outer_count,
                        local_repairs,
                        nearest_collapse,
                        collapsed,
                        seen,
                        split_counts,
                        collapse_position,
                        collapse_rings,
                    };
                    return Ok(Err(repair.retry(error, failure, &component)));
                }
            };
            warnings.append(&mut core.warnings);
            merge_core(
                core,
                &inner_position,
                &mut nodes,
                &mut locks,
                &mut linear_tets,
                &mut core_outer,
            );
        }
        let cells = linear_prisms.into_iter().zip(output_face_ids).zip(split);
        ((linear_prisms, output_face_ids), split) = cells
            .filter(|((prism, _), _)| collapsed_count(prism) != 3)
            .chain(core_outer.into_iter().map(|cell| (cell, Vec::new())))
            .unzip();
    }
    for prism in &linear_prisms {
        assert!(
            collapsed_count(prism) != 0 || valid_prism(&linear_prism_points(&nodes, prism), None),
            "the layered mesh has a non-positive linear prism"
        );
    }
    // A core tet on an open face is not on the part surface.
    for &node in &open_nodes {
        locks[node] = Lock::Inner;
    }
    let (linear_tets, core_infill) = cut_at_infill(
        linear_tets,
        &mut nodes,
        &mut locks,
        2 * outer_count,
        solid,
        thickness,
    );
    let linear_pyramids: Vec<[u32; 5]> = linear_prisms
        .iter()
        .filter(|prism| collapsed_count(prism) == 1)
        .map(|prism| {
            linear_pyramid(&nodes, prism).expect("the envelope check accepted an invalid pyramid")
        })
        .collect();
    let (linear_tets, raw_tets) =
        classify_tets(linear_tets, &core_infill, &linear_prisms, &split, &nodes)?;
    Ok(Ok(Built::Layer(LinearLayer {
        nodes,
        locks,
        tets: linear_tets,
        raw_tets,
        prisms: linear_prisms,
        face_ids: output_face_ids,
        pyramids: linear_pyramids,
        warnings: std::mem::take(warnings),
    })))
}

/// The quadratic layered mesh of the linear `layer` on `geometry`.
fn quadratic_layer(
    layer: LinearLayer,
    geometry: &Geometry,
    bvh: &Bvh,
) -> Result<LayerMesh, FeatureError> {
    let LinearLayer {
        mut nodes,
        mut locks,
        tets: linear_tets,
        raw_tets,
        prisms: linear_prisms,
        face_ids: output_face_ids,
        pyramids: linear_pyramids,
        mut warnings,
    } = layer;
    let cells = QuadraticCells::new(
        &linear_tets,
        &linear_prisms,
        &[],
        &linear_pyramids,
        &output_face_ids,
        &[],
        &[],
        &mut nodes,
        &mut locks,
        geometry,
    );
    let (rejected, straight) = curve_mid_edge_nodes(geometry, bvh, &cells, &mut nodes, &locks, &[]);
    straighten_invalid_tets(&cells, &mut nodes, &straight)?;
    if rejected * 100 > cells.edge_nodes.len() {
        warnings.push(format!(
            "{} of {} mid-edge nodes stayed straight. The wall surface can be inaccurate.",
            group(rejected),
            group(cells.edge_nodes.len())
        ));
    }
    let (wall_volume, core_volume) = layer_volumes(&cells, &nodes, &raw_tets, &[], &[]);
    Ok(LayerMesh {
        raw_tets,
        face_ids: output_face_ids,
        wall_volume,
        core_volume,
        warnings,
        ..compact_layer_mesh(cells, &linear_prisms, &[], &nodes, &locks)
    })
}

#[cfg(test)]
mod tests {
    use super::{OffsetField, linear_pyramid, pyramid_tets, split_prism, volume};
    use crate::geometry::{Geometry, bvh::Bvh};
    use crate::io::stl::Mesh;
    use crate::mesh::{Lock, surface::SurfaceMesh};

    #[test]
    fn uncollapsed_height_is_exact_and_a_rebuild_cannot_reduce_it() {
        let surface = SurfaceMesh {
            nodes: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            locks: vec![Lock::Face(0); 3],
            triangles: vec![[0, 1, 2]],
            face_ids: vec![0],
        };
        let far = Geometry::from_mesh(Mesh {
            vertices: vec![
                [9.0, 9.0, 9.0],
                [10.0, 9.0, 9.0],
                [9.0, 10.0, 9.0],
                [9.0, 9.0, 10.0],
            ],
            triangles: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
        });
        let bvh = Bvh::new(&far.mesh);
        let first = OffsetField::new(
            &surface,
            0.2,
            &|_| 0.1,
            (&far, &bvh),
            &mut super::SmoothMemo::default(),
        );
        let rebuilt = OffsetField::new(
            &surface,
            0.2,
            &|_| 0.1,
            (&far, &bvh),
            &mut super::SmoothMemo::default(),
        );
        assert_eq!(first.heights, [0.2; 3]);
        assert_eq!(rebuilt.heights, first.heights);
    }

    #[test]
    fn prism_split_preserves_volume_and_drops_collapsed_tets() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, -1.0],
            [0.0, 1.0, -1.0],
        ];
        let tets = split_prism(&nodes, &[5, 4, 3, 2, 1, 0]);
        assert_eq!(tets.len(), 3, "{tets:?}");
        let split_volume = tets
            .into_iter()
            .map(|tet| volume(tet.map(|node| nodes[node as usize])))
            .sum::<f64>();
        assert!((split_volume - 3.0).abs() < 1e-12);

        let collapsed = split_prism(&nodes, &[2, 4, 3, 2, 1, 0]);
        assert_eq!(collapsed.len(), 2);
        for tet in collapsed {
            for i in 0..4 {
                assert!((i + 1..4).all(|j| tet[i] != tet[j]));
            }
        }
        assert_eq!(split_prism(&nodes, &[2, 4, 3, 2, 4, 0]).len(), 1);
        assert!(split_prism(&nodes, &[2, 4, 3, 2, 4, 3]).is_empty());
    }

    #[test]
    fn one_collapsed_vertex_is_a_positive_pyramid() {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, -1.0],
            [0.0, 1.0, -1.0],
        ];
        let prism = [0, 1, 2, 0, 4, 5];
        let pyramid = linear_pyramid(&nodes, &prism).unwrap();
        assert_eq!({ pyramid[4] }, 0);
        assert_eq!(&pyramid[..4], &[1, 2, 5, 4]);
        for tet in pyramid_tets(&nodes, &pyramid) {
            assert!(volume(tet.map(|node| nodes[node as usize])) > 0.0);
        }
    }
}
