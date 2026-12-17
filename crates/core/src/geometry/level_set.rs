//! The surface `ψ = 0` of a node field on a mesh of tetrahedra, prisms and pyramids.

use std::collections::{BTreeSet, HashMap};

use crate::geometry::{Face, Geometry, bodies, cross, dot, edge_triangles, sub};
use crate::mesh::Point;
use crate::stl::Mesh;

/// The linear tetrahedra of a cell mesh.
pub struct TetSplit {
    pub tets: Vec<[u32; 4]>,
    /// The cell of each tetrahedron: tetrahedra, then prisms, then pyramids.
    pub cells: Vec<u32>,
    /// The boundary triangles: tetrahedron, local index of the opposite corner, face id.
    pub boundary: Vec<(u32, u8, u32)>,
}

/// The two triangles of a quad. The diagonal starts at the node with the smallest index, thus two
/// cells that share the quad have the same triangles on it.
fn quad_triangles([a, b, c, d]: [u32; 4]) -> [[u32; 3]; 2] {
    if a.min(c) < b.min(d) {
        [[a, b, c], [a, c, d]]
    } else {
        [[a, b, d], [b, c, d]]
    }
}

fn split_pyramid([a, b, c, d, apex]: [u32; 5]) -> [[u32; 4]; 2] {
    quad_triangles([a, b, c, d]).map(|[p, q, r]| [p, q, r, apex])
}

/// Corners 0, 1, 2 and 3, 4, 5 are the two triangles, corner `i + 3` is above corner `i`.
fn split_prism(corners: [u32; 6]) -> [[u32; 4]; 3] {
    let first = (0..6)
        .min_by_key(|&index| corners[index])
        .expect("a prism has 6 corners");
    let (layer, shift) = (first / 3, first % 3);
    let a = |i: usize| corners[3 * layer + (shift + i) % 3];
    let b = |i: usize| corners[3 * (1 - layer) + (shift + i) % 3];
    let top = [a(0), b(0), b(1), b(2)];
    if a(1).min(b(2)) < a(2).min(b(1)) {
        [[a(0), a(1), a(2), b(2)], [a(0), a(1), b(2), b(1)], top]
    } else {
        [[a(0), a(1), a(2), b(1)], [a(0), b(1), a(2), b(2)], top]
    }
}

/// The volume of a tetrahedron, positive or negative by its orientation.
pub fn tet_volume([a, b, c, d]: [Point; 4]) -> f64 {
    dot(sub(b, a), cross(sub(c, a), sub(d, a))) / 6.0
}

fn sorted(mut face: [u32; 3]) -> [u32; 3] {
    face.sort_unstable();
    face
}

/// Splits each cell into linear tetrahedra (tetrahedron: 1, prism: 3, pyramid: 2) and finds the
/// boundary triangles with the face ids of the boundary faces (`faces`: TRI6, then `quads`: QUAD8).
pub fn split_cells(
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    faces: &[[u32; 6]],
    quads: &[[u32; 8]],
    face_ids: &[u32],
) -> TetSplit {
    let mut split = Vec::new();
    let mut cells = Vec::new();
    for (cell, tet) in tets.iter().enumerate() {
        split.push([tet[0], tet[1], tet[2], tet[3]]);
        cells.push(cell as u32);
    }
    for (index, prism) in prisms.iter().enumerate() {
        let corners = std::array::from_fn(|corner| prism[corner]);
        for tet in split_prism(corners) {
            split.push(tet);
            cells.push((tets.len() + index) as u32);
        }
    }
    for (index, pyramid) in pyramids.iter().enumerate() {
        let corners = std::array::from_fn(|corner| pyramid[corner]);
        for tet in split_pyramid(corners) {
            split.push(tet);
            cells.push((tets.len() + prisms.len() + index) as u32);
        }
    }
    let mut ids = HashMap::new();
    for (face, &id) in faces.iter().zip(face_ids) {
        ids.insert(sorted([face[0], face[1], face[2]]), id);
    }
    for (quad, &id) in quads.iter().zip(&face_ids[faces.len()..]) {
        for triangle in quad_triangles([quad[0], quad[1], quad[2], quad[3]]) {
            ids.insert(sorted(triangle), id);
        }
    }
    let mut count: HashMap<[u32; 3], (u32, u32, u8)> = HashMap::new();
    for (index, tet) in split.iter().enumerate() {
        for opposite in 0..4 {
            let face = sorted(std::array::from_fn(|k| tet[(opposite + 1 + k) % 4]));
            count
                .entry(face)
                .and_modify(|entry| entry.0 += 1)
                .or_insert((1, index as u32, opposite as u8));
        }
    }
    let mut boundary: Vec<(u32, u8, u32)> = count
        .into_iter()
        .filter(|(_, (count, _, _))| *count == 1)
        .filter_map(|(face, (_, tet, opposite))| Some((tet, opposite, *ids.get(&face)?)))
        .collect();
    boundary.sort_unstable();
    TetSplit {
        tets: split,
        cells,
        boundary,
    }
}

/// A closed triangle surface with a face id for each triangle. A vertex comes from a node
/// (`[node, node]`) or from the cut of a mesh edge (`[a, b]`, `a < b`).
pub struct Surface {
    pub mesh: Mesh,
    pub labels: Vec<u32>,
    pub sources: Vec<[u32; 2]>,
}

struct Builder<'a> {
    nodes: &'a [Point],
    psi: &'a [f64],
    /// The cut point on an edge stays in `[clamp, 1 - clamp]` of the edge.
    clamp: f64,
    ids: HashMap<[u32; 2], u32>,
    surface: Surface,
}

impl Builder<'_> {
    fn vertex(&mut self, a: u32, b: u32) -> u32 {
        let key = [a.min(b), a.max(b)];
        if let Some(&index) = self.ids.get(&key) {
            return index;
        }
        let [p, q] = key.map(|node| self.nodes[node as usize]);
        let position = if a == b {
            p
        } else {
            let [psi_p, psi_q] = key.map(|node| self.psi[node as usize]);
            // A cut near a node gives near-zero triangles that the mesher cannot recover. The clamp
            // keeps each cut point in the middle 60 % of its edge, at the cost of a shift of up to
            // 20 % of the edge. Upgrade: snap the cuts near a node to the node.
            let t = (psi_p / (psi_p - psi_q)).clamp(self.clamp, 1.0 - self.clamp);
            std::array::from_fn(|axis| p[axis] + t * (q[axis] - p[axis]))
        };
        let index = self.surface.mesh.vertices.len() as u32;
        self.surface.mesh.vertices.push(position);
        self.surface.sources.push(key);
        self.ids.insert(key, index);
        index
    }

    /// Adds the triangle with its normal away from `reference`.
    fn triangle(&mut self, [a, b, c]: [u32; 3], reference: Point, label: u32) {
        let p = [a, b, c].map(|v| self.surface.mesh.vertices[v as usize]);
        let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let centre = std::array::from_fn(|axis| (p[0][axis] + p[1][axis] + p[2][axis]) / 3.0);
        let triangle = if dot(normal, sub(centre, reference)) < 0.0 {
            [a, c, b]
        } else {
            [a, b, c]
        };
        self.surface.mesh.triangles.push(triangle);
        self.surface.labels.push(label);
    }

    fn polygon(&mut self, polygon: &[u32], reference: Point, label: u32) {
        for k in 1..polygon.len() - 1 {
            self.triangle([polygon[0], polygon[k], polygon[k + 1]], reference, label);
        }
    }
}

/// The cut of each tetrahedron at `ψ = 0` with the face id `new_face`. The cut points stay in
/// `[clamp, 1 - clamp]` of their edges.
fn cut<'a>(
    nodes: &'a [Point],
    split: &TetSplit,
    psi: &'a [f64],
    clamp: f64,
    new_face: u32,
) -> Builder<'a> {
    let mut builder = Builder {
        nodes,
        psi,
        clamp,
        ids: HashMap::new(),
        surface: Surface {
            mesh: Mesh {
                vertices: Vec::new(),
                triangles: Vec::new(),
            },
            labels: Vec::new(),
            sources: Vec::new(),
        },
    };
    let inside = |node: u32| psi[node as usize] > 0.0;
    let mean = |corners: &[u32]| -> Point {
        std::array::from_fn(|axis| {
            corners
                .iter()
                .map(|&node| nodes[node as usize][axis])
                .sum::<f64>()
                / corners.len() as f64
        })
    };
    for tet in &split.tets {
        let (inner, outer): (Vec<u32>, Vec<u32>) = tet.iter().partition(|&&node| inside(node));
        let reference = mean(&inner);
        let polygon: Vec<u32> = match (&inner[..], &outer[..]) {
            ([a], [b, c, d]) | ([b, c, d], [a]) => [b, c, d]
                .iter()
                .map(|&other| builder.vertex(*a, *other))
                .collect(),
            ([a, b], [c, d]) => vec![
                builder.vertex(*a, *c),
                builder.vertex(*a, *d),
                builder.vertex(*b, *d),
                builder.vertex(*b, *c),
            ],
            _ => continue,
        };
        builder.polygon(&polygon, reference, new_face);
    }
    builder
}

/// The triangles where the linear `ψ` of the tetrahedra is 0, with no clamp of the cut points.
pub fn cuts(nodes: &[Point], split: &TetSplit, psi: &[f64]) -> Mesh {
    cut(nodes, split, psi, 0.0, 0).surface.mesh
}

/// The surface of the region `ψ > 0`: the cut of each tetrahedron at `ψ = 0` (face id
/// `new_face`), and the parts of the boundary triangles where `ψ > 0` (their face ids). `psi` is
/// linear in each tetrahedron.
pub fn extract(nodes: &[Point], split: &TetSplit, psi: &[f64], new_face: u32) -> Surface {
    let mut builder = cut(nodes, split, psi, 0.2, new_face);
    let inside = |node: u32| psi[node as usize] > 0.0;
    for &(tet, opposite, label) in &split.boundary {
        let tet = split.tets[tet as usize];
        let corners: [u32; 3] = std::array::from_fn(|k| tet[(opposite as usize + 1 + k) % 4]);
        let reference = nodes[tet[opposite as usize] as usize];
        let mut polygon = Vec::new();
        for k in 0..3 {
            let (a, b) = (corners[k], corners[(k + 1) % 3]);
            if inside(a) {
                polygon.push(builder.vertex(a, a));
            }
            if inside(a) != inside(b) {
                polygon.push(builder.vertex(a, b));
            }
        }
        if polygon.len() >= 3 {
            builder.polygon(&polygon, reference, label);
        }
    }
    builder.surface
}

/// Removes the shells with a volume below `min_volume`, then the bodies with no vertex that
/// `keep` accepts, then the unused vertices.
pub fn clean(surface: Surface, min_volume: f64, keep: impl Fn([u32; 2]) -> bool) -> Surface {
    let Surface {
        mesh,
        labels,
        sources,
    } = surface;
    let mut parent: Vec<u32> = (0..mesh.vertices.len() as u32).collect();
    for triangle in &mesh.triangles {
        for &v in &triangle[1..] {
            crate::geometry::simplify::merge(&mut parent, triangle[0], v);
        }
    }
    let mut volume = vec![0.0; mesh.vertices.len()];
    for triangle in &mesh.triangles {
        let [a, b, c] = triangle.map(|v| mesh.vertices[v as usize]);
        let root = crate::geometry::simplify::root(&mut parent, triangle[0]);
        volume[root as usize] += dot(a, cross(b, c)) / 6.0;
    }
    let shells: Vec<usize> = (0..mesh.triangles.len())
        .filter(|&t| {
            let root = crate::geometry::simplify::root(&mut parent, mesh.triangles[t][0]);
            volume[root as usize].abs() >= min_volume
        })
        .collect();
    let triangles: Vec<[u32; 3]> = shells.iter().map(|&t| mesh.triangles[t]).collect();
    let body = bodies(&mesh.vertices, &triangles);
    let mut kept_body = vec![false; body.iter().max().map_or(0, |&b| b as usize + 1)];
    for (triangle, &b) in triangles.iter().zip(&body) {
        if triangle.iter().any(|&v| keep(sources[v as usize])) {
            kept_body[b as usize] = true;
        }
    }
    let mut map = vec![u32::MAX; mesh.vertices.len()];
    let mut result = Surface {
        mesh: Mesh {
            vertices: Vec::new(),
            triangles: Vec::new(),
        },
        labels: Vec::new(),
        sources: Vec::new(),
    };
    for ((triangle, &t), &b) in triangles.iter().zip(&shells).zip(&body) {
        if !kept_body[b as usize] {
            continue;
        }
        let triangle = triangle.map(|v| {
            if map[v as usize] == u32::MAX {
                map[v as usize] = result.mesh.vertices.len() as u32;
                result.mesh.vertices.push(mesh.vertices[v as usize]);
                result.sources.push(sources[v as usize]);
            }
            map[v as usize]
        });
        result.mesh.triangles.push(triangle);
        result.labels.push(labels[t]);
    }
    result
}

/// Taubin smoothing (λ = 0.5, μ = -0.53) of the new surfaces (`labels` is `new_face`). A vertex
/// with only new triangles moves with all its neighbours if none of them is on another face. A
/// vertex where a new surface meets one other face moves along that border line with its 2
/// neighbours on the line, and `project` puts it back on the face. The other vertices do not move. A vertex of a triangle that turns by 90° or
/// more goes back to its start position.
pub fn smooth(
    mesh: &mut Mesh,
    labels: &[u32],
    new_face: u32,
    steps: usize,
    project: impl Fn(Point) -> Point,
) {
    let count = mesh.vertices.len();
    let mut old_label = vec![None; count];
    let mut mixed = vec![false; count];
    let mut on_new = vec![false; count];
    for (triangle, &label) in mesh.triangles.iter().zip(labels) {
        for &v in triangle {
            if label == new_face {
                on_new[v as usize] = true;
            } else if old_label[v as usize].is_some_and(|old| old != label) {
                mixed[v as usize] = true;
            } else {
                old_label[v as usize] = Some(label);
            }
        }
    }
    let mut neighbours = vec![BTreeSet::new(); count];
    for (edge, triangles) in edge_triangles(&mesh.triangles) {
        let new = triangles
            .iter()
            .filter(|&&t| labels[t as usize] == new_face)
            .count();
        let (a, b) = (edge.0 as usize, edge.1 as usize);
        for (v, other) in [(a, edge.1), (b, edge.0)] {
            let border = on_new[v] && old_label[v].is_some();
            if (!border && new > 0) || (border && new == 1 && triangles.len() == 2) {
                neighbours[v].insert(other);
            }
        }
    }
    let border = |v: usize| on_new[v] && old_label[v].is_some();
    let moving: Vec<bool> = (0..count)
        .map(|v| {
            on_new[v]
                && !mixed[v]
                && if border(v) {
                    neighbours[v].len() == 2
                } else {
                    neighbours[v]
                        .iter()
                        .all(|&n| old_label[n as usize].is_none())
                }
        })
        .collect();
    let start = mesh.vertices.clone();
    for _ in 0..steps {
        for factor in [0.5, -0.53] {
            let moved: Vec<Point> = (0..count)
                .map(|v| {
                    let p = mesh.vertices[v];
                    if !moving[v] {
                        return p;
                    }
                    let around = &neighbours[v];
                    let q = std::array::from_fn(|axis| {
                        let mean = around
                            .iter()
                            .map(|&n| mesh.vertices[n as usize][axis])
                            .sum::<f64>()
                            / around.len() as f64;
                        p[axis] + factor * (mean - p[axis])
                    });
                    if border(v) { project(q) } else { q }
                })
                .collect();
            mesh.vertices = moved;
        }
    }
    let normal = |vertices: &[Point], [a, b, c]: [u32; 3]| {
        let [a, b, c] = [a, b, c].map(|v| vertices[v as usize]);
        cross(sub(b, a), sub(c, a))
    };
    loop {
        let mut reverted = false;
        for &triangle in &mesh.triangles {
            if dot(normal(&start, triangle), normal(&mesh.vertices, triangle)) <= 0.0 {
                for v in triangle {
                    reverted |= mesh.vertices[v as usize] != start[v as usize];
                    mesh.vertices[v as usize] = start[v as usize];
                }
            }
        }
        if !reverted {
            break;
        }
    }
}

/// The geometry of `mesh` with the face id `labels[t]` for triangle `t`, for ids below
/// `face_count`. A face id with no triangle gives an empty face. The edges are where the face id
/// changes. The `corners` stay geometry vertices.
pub fn labelled_geometry(
    mesh: Mesh,
    labels: Vec<u32>,
    face_count: usize,
    corners: &BTreeSet<u32>,
) -> Geometry {
    let smoothed = edge_triangles(&mesh.triangles)
        .into_iter()
        .filter(|(_, triangles)| {
            matches!(triangles[..], [a, b] if labels[a as usize] == labels[b as usize])
        })
        .map(|(edge, _)| edge)
        .collect();
    let present: Vec<u32> = labels
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut geometry =
        Geometry::from_faces_with_smoothed_edges(mesh, labels.clone(), smoothed, corners);
    let mut faces = vec![Face { triangles: vec![] }; face_count];
    for (triangle, &label) in labels.iter().enumerate() {
        faces[label as usize].triangles.push(triangle as u32);
    }
    for edge in &mut geometry.edges {
        for face in &mut edge.faces {
            *face = present[*face as usize];
        }
        edge.faces.sort_unstable();
    }
    geometry.triangle_face = labels;
    geometry.faces = faces;
    geometry
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The triangles of each cell on each of its faces, as sorted corner triples.
    fn cell_faces(split: &TetSplit, cell: u32) -> BTreeSet<[u32; 3]> {
        let mut faces = BTreeSet::new();
        for (tet, _) in split
            .tets
            .iter()
            .zip(&split.cells)
            .filter(|(_, c)| **c == cell)
        {
            for opposite in 0..4 {
                faces.insert(sorted(std::array::from_fn(|k| tet[(opposite + 1 + k) % 4])));
            }
        }
        faces
    }

    #[test]
    fn prisms_and_pyramids_split_with_matching_triangles_on_shared_quads() {
        // Prism 0..5 and pyramid on its quad 1, 2, 5, 4 with apex 6; prism 7..12 shares the
        // quad 0, 1, 4, 3. All index orders of the shared quads are tried.
        for order in 0..24_u32 {
            let mut ids: Vec<u32> = (0..13).collect();
            let quad = [1usize, 2, 5, 4];
            let mut rest: Vec<u32> = quad.iter().map(|&k| ids[k]).collect();
            let mut perm = order;
            for (slot, &k) in quad.iter().enumerate() {
                let pick = (perm % (4 - slot as u32)) as usize;
                perm /= 4 - slot as u32;
                ids[k] = rest.remove(pick);
            }
            let prism: [u32; 15] = std::array::from_fn(|k| if k < 6 { ids[k] } else { 100 });
            let pyramid: [u32; 13] = std::array::from_fn(|k| match k {
                0 => ids[1],
                1 => ids[2],
                2 => ids[5],
                3 => ids[4],
                4 => ids[6],
                _ => 100,
            });
            let other: [u32; 15] = std::array::from_fn(|k| match k {
                0 => ids[1],
                1 => ids[0],
                2 => 7,
                3 => ids[4],
                4 => ids[3],
                5 => 8,
                _ => 100,
            });
            let split = split_cells(&[], &[prism, other], &[pyramid], &[], &[], &[]);
            assert_eq!(split.tets.len(), 8);
            let [first, second, third] = [0, 1, 2].map(|cell| cell_faces(&split, cell));
            let shared = |quad: [u32; 4], a: &BTreeSet<[u32; 3]>, b: &BTreeSet<[u32; 3]>| {
                let inside = |face: &[u32; 3]| face.iter().all(|node| quad.contains(node));
                let a: BTreeSet<_> = a.iter().filter(|face| inside(face)).collect();
                let b: BTreeSet<_> = b.iter().filter(|face| inside(face)).collect();
                assert_eq!(a.len(), 2, "order {order}");
                assert_eq!(a, b, "order {order}");
            };
            shared([ids[1], ids[2], ids[5], ids[4]], &first, &third);
            shared([ids[0], ids[1], ids[4], ids[3]], &first, &second);
        }
    }

    #[test]
    fn a_prism_splits_into_three_tets_of_its_volume() {
        let nodes: Vec<Point> = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        for rotation in 0..6 {
            let corners: [u32; 6] = std::array::from_fn(|k| ((k + rotation) % 6) as u32);
            let positions: Vec<Point> = (0..6)
                .map(|k| nodes[corners.iter().position(|&c| c == k).unwrap()])
                .collect();
            let volume: f64 = split_prism([0, 1, 2, 3, 4, 5])
                .iter()
                .map(|tet| tet_volume(tet.map(|n| positions[n as usize])).abs())
                .sum();
            assert!(
                (volume - 0.5).abs() < 1e-12,
                "rotation {rotation}: {volume}"
            );
        }
    }
}
