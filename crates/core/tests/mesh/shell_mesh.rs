use std::collections::HashMap;
use std::f64::consts::PI;

use feather_core::fem::element::prism::penta15_det_j;
use feather_core::fem::element::pyramid::pyra13_det_j;
use feather_core::fem::element::quadrature::{PENTA15_POINTS, PYRA13_POINTS, TET10_POINTS};
use feather_core::fem::element::tet10_det_j;
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::geometry::infill::infill;
use feather_core::io::stl::Mesh;
use feather_core::mesh::layer::sweep::{swept_mesh, swept_surface};
use feather_core::mesh::layer::thin::{cut_edges, cut_thin_areas, thin_pairs};
use feather_core::mesh::layer::{LayerMesh, layered_mesh};
use feather_core::mesh::{Constraints, Lock, Params, Zone, volume};
use robust::{Coord, orient2d};

const T: f64 = 0.8;
const W: f64 = 0.4;

type P = [f64; 3];

/// Closed surface of the union of the cells of a grid with the node coordinates `axes`.
fn cells(axes: [&[f64]; 3], filled: impl Fn([usize; 3]) -> bool) -> Mesh {
    let n = axes.map(|a| a.len() - 1);
    let full = |c: [isize; 3]| {
        (0..3).all(|k| c[k] >= 0 && (c[k] as usize) < n[k]) && filled(c.map(|x| x as usize))
    };
    let mut index = HashMap::new();
    let mut vertices = Vec::new();
    let mut node = |p: [usize; 3]| {
        *index.entry(p).or_insert_with(|| {
            vertices.push([axes[0][p[0]], axes[1][p[1]], axes[2][p[2]]]);
            vertices.len() as u32 - 1
        })
    };
    let mut triangles = Vec::new();
    for i in 0..n[0] {
        for j in 0..n[1] {
            for k in 0..n[2] {
                let c = [i, j, k];
                if !filled(c) {
                    continue;
                }
                for axis in 0..3 {
                    for dir in [-1isize, 1] {
                        let mut o = c.map(|x| x as isize);
                        o[axis] += dir;
                        if full(o) {
                            continue;
                        }
                        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                        let mut base = c;
                        base[axis] += usize::from(dir > 0);
                        let corner = |du: usize, dv: usize| {
                            let mut p = base;
                            p[u] += du;
                            p[v] += dv;
                            p
                        };
                        let mut q =
                            [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)].map(&mut node);
                        if dir < 0 {
                            q.reverse();
                        }
                        triangles.push([q[0], q[1], q[2]]);
                        triangles.push([q[0], q[2], q[3]]);
                    }
                }
            }
        }
    }
    Mesh {
        vertices,
        triangles,
    }
}

fn block(size: P) -> Mesh {
    cells([&[0.0, size[0]], &[0.0, size[1]], &[0.0, size[2]]], |_| {
        true
    })
}

/// Counterclockwise polygon in the xy plane, extruded from z = 0 to `h`.
fn extrude(poly: &[[f64; 2]], h: f64) -> Mesh {
    extrude_rings(&[(poly.to_vec(), 0.0), (poly.to_vec(), h)])
}

/// Same as `extrude`, with a 45 degree chamfer of width `c` on the cap edges. The vertices move
/// along the bisectors, so the polygon has no acute corners.
fn chamfered_extrude(poly: &[[f64; 2]], h: f64, c: f64) -> Mesh {
    let n = poly.len();
    let normal = |i: usize| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        [(a[1] - b[1]) / length, (b[0] - a[0]) / length]
    };
    let inset: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let (p, q) = (normal((i + n - 1) % n), normal(i));
            let scale = c / (1.0 + p[0] * q[0] + p[1] * q[1]);
            [
                poly[i][0] + scale * (p[0] + q[0]),
                poly[i][1] + scale * (p[1] + q[1]),
            ]
        })
        .collect();
    extrude_rings(&[
        (inset.clone(), 0.0),
        (poly.to_vec(), c),
        (poly.to_vec(), h - c),
        (inset, h),
    ])
}

/// Rings of the same vertex count at increasing heights, joined by quads, with flat caps.
fn extrude_rings(rings: &[(Vec<[f64; 2]>, f64)]) -> Mesh {
    let n = rings[0].0.len() as u32;
    let top = n * (rings.len() as u32 - 1);
    let vertices: Vec<P> = rings
        .iter()
        .flat_map(|(ring, z)| ring.iter().map(|p| [p[0], p[1], *z]))
        .collect();
    let mut triangles = Vec::new();
    for base in (0..top).step_by(n as usize) {
        for i in 0..n {
            let j = (i + 1) % n;
            triangles.push([base + i, base + j, base + j + n]);
            triangles.push([base + i, base + j + n, base + i + n]);
        }
    }
    let poly = &rings[0].0;
    let c = |i: usize| Coord {
        x: poly[i][0],
        y: poly[i][1],
    };
    let mut ring: Vec<usize> = (0..poly.len()).collect();
    while ring.len() > 3 {
        let m = ring.len();
        let ear = (0..m)
            .find(|&i| {
                let (a, b, d) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
                orient2d(c(a), c(b), c(d)) > 0.0
                    && ring.iter().all(|&x| {
                        x == a
                            || x == b
                            || x == d
                            || !(orient2d(c(a), c(b), c(x)) >= 0.0
                                && orient2d(c(b), c(d), c(x)) >= 0.0
                                && orient2d(c(d), c(a), c(x)) >= 0.0)
                    })
            })
            .unwrap();
        let (a, b, d) = (ring[(ear + m - 1) % m], ring[ear], ring[(ear + 1) % m]);
        triangles.push([d as u32, b as u32, a as u32]);
        triangles.push([a as u32 + top, b as u32 + top, d as u32 + top]);
        ring.remove(ear);
    }
    let [a, b, d] = [ring[0], ring[1], ring[2]].map(|x| x as u32);
    triangles.push([d, b, a]);
    triangles.push([a + top, b + top, d + top]);
    Mesh {
        vertices,
        triangles,
    }
}

/// Regular `n`-gon of circumradius `r` at z = 0, closed by an apex at height `h` (cone) or by a
/// copy at height `h` (cylinder).
fn revolve(n: usize, r: f64, h: f64, cylinder: bool) -> Mesh {
    let ring = |z: f64| {
        (0..n).map(move |i| {
            let a = 2.0 * PI * i as f64 / n as f64;
            [r * a.cos(), r * a.sin(), z]
        })
    };
    let mut vertices: Vec<P> = vec![[0.0, 0.0, 0.0], [0.0, 0.0, h]];
    vertices.extend(ring(0.0));
    if cylinder {
        vertices.extend(ring(h));
    }
    let n32 = n as u32;
    let mut triangles = Vec::new();
    for i in 0..n32 {
        let (a, b) = (2 + i, 2 + (i + 1) % n32);
        triangles.push([0, b, a]);
        if cylinder {
            triangles.push([a, b, b + n32]);
            triangles.push([a, b + n32, a + n32]);
            triangles.push([1, a + n32, b + n32]);
        } else {
            triangles.push([a, b, 1]);
        }
    }
    Mesh {
        vertices,
        triangles,
    }
}

/// Regular `n`-gon tube with the radii `outer` and `inner`, from z = 0 to `h`.
fn tube(n: usize, outer: f64, inner: f64, h: f64) -> Mesh {
    let n32 = n as u32;
    let mut vertices = Vec::new();
    for (r, z) in [(outer, 0.0), (outer, h), (inner, 0.0), (inner, h)] {
        vertices.extend((0..n).map(|i| {
            let a = 2.0 * PI * i as f64 / n as f64;
            [r * a.cos(), r * a.sin(), z]
        }));
    }
    let mut triangles = Vec::new();
    for i in 0..n32 {
        let j = (i + 1) % n32;
        let [ob, ot, ib, it] = [0, 1, 2, 3].map(|ring| ring * n32);
        triangles.extend([[ob + i, ob + j, ot + j], [ob + i, ot + j, ot + i]]);
        triangles.extend([[ib + j, ib + i, it + i], [ib + j, it + i, it + j]]);
        triangles.extend([[ob + j, ob + i, ib + i], [ob + j, ib + i, ib + j]]);
        triangles.extend([[ot + i, ot + j, it + j], [ot + i, it + j, it + i]]);
    }
    Mesh {
        vertices,
        triangles,
    }
}

/// Closed triangle surface from the vertices and faces of a convex polyhedron around the origin,
/// with each face turned outward.
fn convex(vertices: Vec<P>, triangles: Vec<[u32; 3]>) -> Mesh {
    let mut mesh = Mesh {
        vertices,
        triangles,
    };
    for t in &mut mesh.triangles {
        let [a, b, c] = t.map(|v| mesh.vertices[v as usize]);
        if volume([[0.0; 3], a, b, c]) < 0.0 {
            t.swap(1, 2);
        }
    }
    mesh
}

fn tetrahedron(edge: f64) -> Mesh {
    let s = edge / 8f64.sqrt();
    convex(
        vec![[s, s, s], [s, -s, -s], [-s, s, -s], [-s, -s, s]],
        vec![[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]],
    )
}

fn octahedron(r: f64) -> Mesh {
    let mut triangles = Vec::new();
    for x in [0, 1] {
        for y in [2, 3] {
            for z in [4, 5] {
                triangles.push([x, y, z]);
            }
        }
    }
    convex(
        vec![
            [r, 0.0, 0.0],
            [-r, 0.0, 0.0],
            [0.0, r, 0.0],
            [0.0, -r, 0.0],
            [0.0, 0.0, r],
            [0.0, 0.0, -r],
        ],
        triangles,
    )
}

/// Octahedron subdivided `levels` times, with the vertices on the sphere of radius `r`.
fn sphere(r: f64, levels: usize) -> Mesh {
    let mut mesh = octahedron(1.0);
    for _ in 0..levels {
        let mut middle = HashMap::new();
        let mut triangles = Vec::new();
        for t in mesh.triangles.clone() {
            let mut mid = |a: u32, b: u32| {
                *middle.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let [p, q] = [a, b].map(|v| mesh.vertices[v as usize]);
                    mesh.vertices.push([0, 1, 2].map(|k| (p[k] + q[k]) / 2.0));
                    mesh.vertices.len() as u32 - 1
                })
            };
            let [ab, bc, ca] = [mid(t[0], t[1]), mid(t[1], t[2]), mid(t[2], t[0])];
            triangles.extend([[t[0], ab, ca], [ab, t[1], bc], [ca, bc, t[2]], [ab, bc, ca]]);
        }
        mesh.triangles = triangles;
    }
    for p in &mut mesh.vertices {
        let n = p.iter().map(|x| x * x).sum::<f64>().sqrt();
        *p = p.map(|x| r * x / n);
    }
    mesh
}

fn transform(mut mesh: Mesh, f: impl Fn(P) -> P) -> Mesh {
    for p in &mut mesh.vertices {
        *p = f(*p);
    }
    mesh
}

/// Small closed surface from a reduced bracket infill, inside the box [-2, 2]^3.
fn reticle() -> Mesh {
    let cap = [
        [135.0, 1.0, -12.8398028392982],
        [132.71278357985128, 4.145979097640456, -14.6],
        [139.7677726972908, 0.0, -14.6],
        [134.0, -0.5, -12.835404890449443],
        [132.78374557713795, -4.183222695018771, -14.6],
        [136.0, 0.0, -12.833681862621413],
        [137.0, 1.5, -12.833752656705204],
    ];
    let mut vertices = cap.to_vec();
    vertices.extend(cap.map(|point| [point[0], point[1], point[2] - 1.0]));
    for point in &mut vertices {
        point[0] = (point[0] - 135.0) / 4.0;
        point[1] /= 4.0;
        point[2] = (point[2] + 14.6) / 4.0;
    }
    let upper = [
        [0, 1, 2],
        [1, 0, 3],
        [1, 3, 4],
        [2, 4, 5],
        [5, 6, 2],
        [3, 5, 4],
        [6, 0, 2],
    ];
    let mut triangles = Vec::new();
    for triangle in upper {
        triangles.push(triangle);
        triangles.push([triangle[0] + 7, triangle[2] + 7, triangle[1] + 7]);
    }
    for boundary in [[0, 3, 5, 6].as_slice(), &[1, 2, 4]] {
        for (offset, &a) in boundary.iter().enumerate() {
            let b = boundary[(offset + 1) % boundary.len()];
            triangles.extend([[a + 7, b + 7, b], [a + 7, b, a]]);
        }
    }
    let mut mesh = Mesh {
        vertices,
        triangles,
    };
    if solid_volume(&mesh) < 0.0 {
        for t in &mut mesh.triangles {
            t.swap(1, 2);
        }
    }
    mesh
}

fn solid_volume(mesh: &Mesh) -> f64 {
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|v| mesh.vertices[v as usize]);
            volume([[0.0; 3], a, b, c]) / 6.0
        })
        .sum()
}

/// Meshes `part` with the infill from the Material step (or `inner` if given) and checks the
/// regions, the outer surface, the quadratic cells and the volumes. A flat part has the exact
/// part volume. A curved part has it within `CHORD` of the plain mesh, because the surface mesh
/// cuts chords. The interface faces off the infill surface are counted.
fn check(part: Mesh, inner: Option<Mesh>, curved: bool) {
    check_with(part, inner, curved, &Params::default(), T);
}

fn check_with(
    part: Mesh,
    inner: Option<Mesh>,
    curved: bool,
    params: &Params,
    thickness: f64,
) -> LayerMesh {
    let geometry = Geometry::from_mesh(part);
    let solid = match inner {
        Some(mesh) => Geometry::from_mesh(mesh),
        None => infill(&geometry, thickness, W)
            .unwrap()
            .geometry
            .expect("the part has infill"),
    };
    let start = std::time::Instant::now();
    let mesh = layered_mesh(&geometry, &solid, params, None, thickness, &mut |_, _| {})
        .unwrap_or_else(|error| panic!("{error}"));
    let elapsed = start.elapsed();
    check_layer_mesh(&geometry, Some(&solid), &mesh, curved, thickness, elapsed);
    mesh
}

/// Checks a layered mesh: conforming cells on the part surface, the region of each cell next to
/// the infill surface `solid`, the volumes and positive Jacobians. Without `solid`, only the part
/// volume is checked.
fn check_layer_mesh(
    geometry: &Geometry,
    solid: Option<&Geometry>,
    mesh: &LayerMesh,
    curved: bool,
    thickness: f64,
    elapsed: std::time::Duration,
) -> f64 {
    // Linear cells as (corners, faces, infill).
    let mut cells: Vec<(Vec<u32>, Vec<Vec<u32>>, bool)> = Vec::new();
    let faces_of = |corners: &[u32], local: &[&[usize]]| -> Vec<Vec<u32>> {
        local
            .iter()
            .map(|face| face.iter().map(|&i| corners[i]).collect())
            .collect()
    };
    for (tet, &raw) in mesh.tets.iter().zip(&mesh.raw_tets) {
        let c = &tet[..4];
        let faces = faces_of(c, &[&[1, 2, 3], &[0, 3, 2], &[0, 1, 3], &[0, 2, 1]]);
        cells.push((c.to_vec(), faces, !raw));
    }
    for (prism, &raw) in mesh.prisms.iter().zip(&mesh.raw_prisms) {
        let c = &prism[..6];
        let faces = faces_of(
            c,
            &[
                &[0, 1, 2],
                &[3, 4, 5],
                &[0, 1, 4, 3],
                &[1, 2, 5, 4],
                &[2, 0, 3, 5],
            ],
        );
        cells.push((c.to_vec(), faces, !raw));
    }
    for (pyramid, &raw) in mesh.pyramids.iter().zip(&mesh.raw_pyramids) {
        let c = &pyramid[..5];
        let faces = faces_of(
            c,
            &[
                &[0, 1, 2, 3],
                &[0, 1, 4],
                &[1, 2, 4],
                &[2, 3, 4],
                &[3, 0, 4],
            ],
        );
        cells.push((c.to_vec(), faces, !raw));
    }
    let mut faces: HashMap<Vec<u32>, Vec<usize>> = HashMap::new();
    for (c, (_, cell_faces, _)) in cells.iter().enumerate() {
        for face in cell_faces {
            let mut key = face.clone();
            key.sort_unstable();
            key.dedup();
            if key.len() >= 3 {
                faces.entry(key).or_default().push(c);
            }
        }
    }
    let part_volume = solid_volume(&geometry.mesh);
    let size = part_volume.cbrt();
    let outer_bvh = Bvh::new(&geometry.mesh);
    // On a curved part the surface nodes are on the smooth surface, off the flat facets.
    let plain = curved.then(|| {
        feather_core::mesh::mesh(geometry, &Params::default(), None, &mut |_, _| {}).unwrap()
    });
    let off_part = 1e-6 * size
        + plain.as_ref().map_or(0.0, |plain| {
            2.0 * plain
                .nodes
                .iter()
                .zip(&plain.locks)
                .filter(|(_, lock)| !matches!(lock, Lock::Free | Lock::Inner))
                .map(|(&p, _)| outer_bvh.closest(&geometry.mesh, p).0)
                .fold(0.0, f64::max)
        });
    let infill_bvh = solid.map(|solid| Bvh::new(&solid.mesh));
    // Each boundary face of a cell is one TRI6 or QUAD8 face of the mesh.
    let mut outer: Vec<Vec<u32>> = mesh
        .faces
        .iter()
        .map(|face| face[..3].to_vec())
        .chain(mesh.quads.iter().map(|quad| quad[..4].to_vec()))
        .map(|mut key| {
            key.sort_unstable();
            key
        })
        .collect();
    outer.sort_unstable();
    let mut single: Vec<Vec<u32>> = faces
        .iter()
        .filter(|(_, adjacent)| adjacent.len() == 1)
        .map(|(face, _)| face.clone())
        .collect();
    single.sort_unstable();
    let extra: Vec<_> = outer.iter().filter(|f| !single.contains(f)).collect();
    let missing: Vec<_> = single.iter().filter(|f| !outer.contains(f)).collect();
    assert!(
        extra.is_empty() && missing.is_empty() && outer.len() == single.len(),
        "boundary faces off the cells {extra:?}, cell faces off the boundary {missing:?}"
    );
    assert_eq!(mesh.face_ids.len(), mesh.faces.len() + mesh.quads.len());
    // Each boundary face turns its normal (Newell) away from the center of its cell.
    let corners =
        (mesh.faces.iter().map(|face| &face[..3])).chain(mesh.quads.iter().map(|quad| &quad[..4]));
    for corners in corners {
        let p: Vec<P> = corners.iter().map(|&v| mesh.nodes[v as usize]).collect();
        let normal: P = std::array::from_fn(|k| {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            (0..p.len())
                .map(|a| {
                    let (u, v) = (p[a], p[(a + 1) % p.len()]);
                    u[i] * v[j] - u[j] * v[i]
                })
                .sum()
        });
        let mut key = corners.to_vec();
        key.sort_unstable();
        let cell = &cells[faces[&key][0]].0;
        let inward: f64 = (0..3)
            .map(|k| {
                let center = |nodes: &[u32]| {
                    nodes
                        .iter()
                        .map(|&v| mesh.nodes[v as usize][k])
                        .sum::<f64>()
                        / nodes.len() as f64
                };
                normal[k] * (center(cell) - center(corners))
            })
            .sum();
        assert!(
            inward < 0.0,
            "boundary face {corners:?} turns into its cell"
        );
    }
    let (mut interface, mut off, mut off_max) = (0, 0, 0.0_f64);
    for (face, adjacent) in &faces {
        assert!(
            adjacent.len() <= 2,
            "face {face:?} has {} cells",
            adjacent.len()
        );
        let distance = |surface: &Mesh, bvh: &Bvh| {
            face.iter()
                .map(|&v| bvh.closest(surface, mesh.nodes[v as usize]).0)
                .fold(0.0, f64::max)
        };
        if adjacent.len() == 1 {
            assert!(
                solid.is_none() || !cells[adjacent[0]].2,
                "an infill tetrahedron is on the outer surface"
            );
            assert!(
                distance(&geometry.mesh, &outer_bvh) < off_part,
                "boundary face {face:?} is off the part"
            );
        } else if let (Some(solid), Some(infill_bvh)) = (solid, &infill_bvh)
            && cells[adjacent[0]].2 != cells[adjacent[1]].2
        {
            let d = distance(&solid.mesh, infill_bvh);
            interface += 1;
            if d > 1e-6 * size {
                off += 1;
                off_max = off_max.max(d);
            }
        }
    }
    assert!(mesh.locks.iter().all(|lock| match *lock {
        Lock::Corner(v) => (v as usize) < geometry.vertices.len(),
        Lock::Edge(e) => (e as usize) < geometry.edges.len(),
        Lock::Face(f) => (f as usize) < geometry.faces.len(),
        Lock::Free | Lock::Inner => true,
    }));

    // A cell clearly on one side of the infill surface has the region of that side.
    for (corners, _, is_infill) in cells.iter().filter(|_| solid.is_some()) {
        let (solid, infill_bvh) = (solid.unwrap(), infill_bvh.as_ref().unwrap());
        let p: Vec<P> = corners.iter().map(|&v| mesh.nodes[v as usize]).collect();
        let n = p.len() as f64;
        let center = [0, 1, 2].map(|k| p.iter().map(|q| q[k]).sum::<f64>() / n);
        let longest = p
            .iter()
            .flat_map(|a| {
                p.iter()
                    .map(move |b| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>())
            })
            .fold(0.0, f64::max)
            .sqrt();
        if infill_bvh.closest(&solid.mesh, center).0 > longest {
            let inside = infill_bvh.winding_number(&solid.mesh, center) > 0.5;
            assert_eq!(
                *is_infill,
                inside,
                "cell with {} nodes at {center:?} has the wrong region",
                corners.len()
            );
        }
    }

    let infill_volume = solid.map_or(mesh.core_volume, |solid| solid_volume(&solid.mesh));
    let (wall, core) = (mesh.wall_volume, mesh.core_volume);
    let wall_error = (wall - part_volume + infill_volume) / part_volume;
    let infill_error = (core - infill_volume) / part_volume;
    let total_error = (wall + core - part_volume) / part_volume;
    let allowed = plain.map_or(1e-6, |plain| {
        let plain = plain
            .tets
            .iter()
            .map(|tet| volume(tet.map(|v| plain.nodes[v as usize])) / 6.0)
            .sum::<f64>();
        ((plain - part_volume) / part_volume).abs() + CHORD
    });
    assert!(
        total_error.abs() <= allowed,
        "part volume error {total_error:.2e}"
    );
    assert!(
        infill_error.abs() <= INTERFACE,
        "infill volume error {infill_error:.2e}"
    );

    let mut min_det: f64 = f64::INFINITY;
    for tet in &mesh.tets {
        let p = tet.map(|v| mesh.nodes[v as usize]);
        for &natural in TET10_POINTS.iter() {
            min_det = min_det.min(tet10_det_j(&p, natural));
        }
    }
    for prism in &mesh.prisms {
        let p = prism.map(|v| mesh.nodes[v as usize]);
        for &natural in PENTA15_POINTS.iter() {
            min_det = min_det.min(penta15_det_j(&p, natural));
        }
    }
    for pyramid in &mesh.pyramids {
        let p = pyramid.map(|v| mesh.nodes[v as usize]);
        for &natural in PYRA13_POINTS.iter() {
            min_det = min_det.min(pyra13_det_j(&p, natural));
        }
    }
    assert!(min_det > 0.0, "detJ {min_det}");
    let infill_tets = mesh.raw_tets.iter().filter(|&&raw| !raw).count();
    println!(
        "STAT tets wall {} infill {infill_tets} prisms {} pyramids {} quads {} interface {interface} off {off} max {:.2e} wall err {wall_error:.2e} infill err {infill_error:.2e} min detJ {min_det:.3e} time {elapsed:.2?} warnings {:?}",
        mesh.tets.len() - infill_tets,
        mesh.prisms.len(),
        mesh.pyramids.len(),
        mesh.quads.len(),
        off_max / thickness,
        mesh.warnings
    );
    min_det
}

const FLAT: bool = false;
const CURVED: bool = true;
/// Allowed error of the part volume (fraction of the part volume) above the plain mesh on a
/// curved part.
const CHORD: f64 = 1e-2;
/// Allowed error of the infill volume (fraction of the part volume). Where the wall layer
/// collapses, the tetrahedra take the region of their centroid.
const INTERFACE: f64 = 5e-2;

#[test]
fn cube() {
    check(block([10.0; 3]), None, FLAT);
}

#[test]
fn cube_with_support_point_and_zone() {
    let point = [3.0, 4.0, 10.0];
    let centre = [6.0, 6.0, 10.0];
    let params = Params {
        constraints: Constraints {
            points: vec![point],
            zones: vec![Zone {
                polylines: vec![vec![centre]],
                radius: 2.0,
                clip: true,
            }],
            edges: Vec::new(),
        },
        ..Params::default()
    };
    let mesh = check_with(block([10.0; 3]), None, FLAT, &params, T);
    assert!(mesh.nodes.contains(&point));
    let on_circle = mesh
        .nodes
        .iter()
        .filter(|p| p[2] == 10.0 && ((p[0] - 6.0).hypot(p[1] - 6.0) - 2.0).abs() < 0.1)
        .count();
    assert!(on_circle >= 12, "{on_circle} nodes on the zone boundary");
}

#[test]
fn translated_cube() {
    check(
        transform(block([10.0; 3]), |p| {
            [p[0] + 100.0, p[1] - 50.0, p[2] + 30.0]
        }),
        None,
        FLAT,
    );
}

#[test]
fn sheared_box() {
    check(
        transform(block([10.0, 8.0, 6.0]), |p| [p[0] + 0.5 * p[2], p[1], p[2]]),
        None,
        FLAT,
    );
}

#[test]
fn triangular_prism() {
    check(
        extrude(&[[0.0, 0.0], [12.0, 0.0], [3.0, 9.0]], 6.0),
        None,
        FLAT,
    );
}

#[test]
fn polygonal_prism() {
    let poly: Vec<_> = (0..7)
        .map(|i| {
            let a = 2.0 * PI * i as f64 / 7.0;
            [6.0 * a.cos(), 6.0 * a.sin()]
        })
        .collect();
    check(extrude(&poly, 5.0), None, FLAT);
}

#[test]
fn flat_chamfer() {
    check(
        extrude(
            &[
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 7.0],
                [7.0, 10.0],
                [0.0, 10.0],
            ],
            10.0,
        ),
        None,
        FLAT,
    );
}

#[test]
fn thin_chamfer() {
    check(
        extrude(
            &[
                [0.0, 0.0],
                [10.0, 0.0],
                [10.0, 9.7],
                [9.7, 10.0],
                [0.0, 10.0],
            ],
            10.0,
        ),
        None,
        FLAT,
    );
}

/// A chamfer narrower than the infill offset of its edges leaves a narrow infill face.
#[test]
fn chamfered_bar() {
    check(
        extrude(
            &[
                [0.5, 0.0],
                [5.5, 0.0],
                [6.0, 0.5],
                [6.0, 5.5],
                [5.5, 6.0],
                [0.5, 6.0],
                [0.0, 5.5],
                [0.0, 0.5],
            ],
            20.0,
        ),
        None,
        FLAT,
    );
}

/// A plate and a strut at 15 degrees over it, with a finely faceted fillet in the wedge between
/// them and chamfered ends, as on a printed truss bracket. A split that makes the recovery worse
/// is undone, so the wall layer does not drift through many attempts.
#[test]
fn chamfered_wedge_strut() {
    let (thickness, angle, radius, length, start) = (3.0, 15f64.to_radians(), 0.5, 20.0, 3.0);
    let half = 0.5 * angle;
    let center = [start + radius / half.tan(), thickness + radius];
    let mut poly = vec![[0.0, 0.0], [length, 0.0], [length, thickness]];
    poly.extend((0..=48).map(|k| {
        let turn = 1.5 * PI - (PI - angle) * k as f64 / 48.0;
        [
            center[0] + radius * turn.cos(),
            center[1] + radius * turn.sin(),
        ]
    }));
    let reach = length - start - 2.0;
    let end = [start + reach * angle.cos(), thickness + reach * angle.sin()];
    let top = [
        start - thickness * angle.sin(),
        thickness + thickness * angle.cos(),
    ];
    poly.extend([
        end,
        [
            end[0] - thickness * angle.sin(),
            end[1] + thickness * angle.cos(),
        ],
        [0.0, top[1] - top[0] * angle.tan()],
    ]);
    feather_core::util::par::take_counts();
    let mesh = check_with(
        chamfered_extrude(&poly, 15.0, 0.5),
        None,
        CURVED,
        &Params::default(),
        1.2,
    );
    let attempts = feather_core::util::par::take_counts()
        .into_iter()
        .find(|(name, _)| *name == "layer attempts")
        .map_or(0, |(_, count)| count);
    assert!(attempts <= 25, "{attempts} wall layer attempts");
    assert!(!mesh.prisms.is_empty(), "the wall layer has prisms");
}

#[test]
fn l_bracket() {
    let poly = [
        [0.0, 0.0],
        [12.0, 0.0],
        [12.0, 4.0],
        [4.0, 4.0],
        [4.0, 12.0],
        [0.0, 12.0],
    ];
    check(extrude(&poly, 8.0), None, FLAT);
}

#[test]
fn c_shape() {
    let poly = [
        [0.0, 0.0],
        [12.0, 0.0],
        [12.0, 4.0],
        [4.0, 4.0],
        [4.0, 8.0],
        [12.0, 8.0],
        [12.0, 12.0],
        [0.0, 12.0],
    ];
    check(extrude(&poly, 6.0), None, FLAT);
}

#[test]
fn knife() {
    let half = 15f64.to_radians();
    check(
        extrude(
            &[
                [0.0, 0.0],
                [30.0, -30.0 * half.tan()],
                [30.0, 30.0 * half.tan()],
            ],
            6.0,
        ),
        None,
        FLAT,
    );
}

#[test]
fn notch() {
    let half = 22.5f64.to_radians();
    let poly = [
        [-10.0, 0.0],
        [10.0, 0.0],
        [10.0, 12.0],
        [8.0 * half.tan(), 12.0],
        [0.0, 4.0],
        [-8.0 * half.tan(), 12.0],
        [-10.0, 12.0],
    ];
    check(extrude(&poly, 6.0), None, FLAT);
}

#[test]
fn box_with_hole() {
    let a: &[f64] = &[0.0, 4.0, 8.0, 12.0];
    check(cells([a, a, &[0.0, 6.0]], |c| c != [1, 1, 0]), None, FLAT);
}

#[test]
fn subdivided_cube() {
    let a: &[f64] = &[0.0, 3.0, 7.0, 10.0];
    check(cells([a, a, a], |_| true), None, FLAT);
}

#[test]
fn dumbbell() {
    let x: &[f64] = &[0.0, 8.0, 14.0, 22.0];
    let y: &[f64] = &[0.0, 3.0, 3.0 + 1.5 * T, 8.0];
    check(
        cells([x, y, &[0.0, 8.0]], |[i, j, _]| i != 1 || j == 1),
        None,
        FLAT,
    );
}

#[test]
fn plate_with_thin_area() {
    let a: &[f64] = &[0.0, 6.0, 12.0, 18.0];
    check(
        cells([a, a, &[0.0, 1.5 * T, 6.0]], |c| c != [1, 1, 1]),
        None,
        FLAT,
    );
}

#[test]
fn thin_infill_plate() {
    check(block([20.0, 20.0, 2.0 * T + 2.0 * W]), None, FLAT);
}

/// Walls of 1.2 mm in a plate of 2.5 mm leave an infill slab of 0.1 mm. The core is not refined
/// below one line width to fit the slab.
#[test]
fn infill_slab_thinner_than_a_line() {
    let slab = transform(block([17.6, 17.6, 0.1]), |p| {
        [p[0] + 1.2, p[1] + 1.2, p[2] + 1.2]
    });
    let mesh = check_with(
        block([20.0, 20.0, 2.5]),
        Some(slab),
        FLAT,
        &Params::default(),
        1.2,
    );
    assert!(mesh.tets.len() < 18_000, "{} tets", mesh.tets.len());
}

/// A round with R < t and a full sag of at most t/8 gets the wall size, not the size R.
#[test]
fn small_rounds_get_the_wall_size() {
    let (size, radius, segments) = (20.0, 0.2, 6);
    let corners = [
        (size - radius, radius),
        (size - radius, size - radius),
        (radius, size - radius),
        (radius, radius),
    ];
    let ring: Vec<[f64; 2]> = (0..4)
        .flat_map(|corner| {
            let (x, y) = corners[corner];
            (0..=segments).map(move |k| {
                let angle = (corner as f64 - 1.0 + k as f64 / segments as f64)
                    * std::f64::consts::FRAC_PI_2;
                [x + radius * angle.cos(), y + radius * angle.sin()]
            })
        })
        .collect();
    let mesh = check_with(extrude(&ring, 5.0), None, CURVED, &Params::default(), 1.2);
    assert!(mesh.tets.len() < 8_000, "{} tets", mesh.tets.len());
}

#[test]
fn large_flat_thin_wall() {
    check(block([60.0, 60.0, 4.0]), None, FLAT);
}

#[test]
fn empty_infill() {
    let geometry = Geometry::from_mesh(block([20.0, 20.0, 1.5 * T]));
    assert!(infill(&geometry, T, W).unwrap().geometry.is_none());
}

#[test]
fn tetrahedron_part() {
    check(tetrahedron(20.0), None, FLAT);
}

#[test]
fn octahedron_part() {
    check(octahedron(10.0), None, FLAT);
}

#[test]
fn pyramid() {
    check(revolve(4, 8.0, 12.0, false), None, FLAT);
}

#[test]
fn cone() {
    check(revolve(64, 8.0, 12.0, false), None, CURVED);
}

#[test]
fn cylinder_12() {
    check(revolve(12, 6.0, 10.0, true), None, CURVED);
}

#[test]
fn cylinder_48() {
    check(revolve(48, 6.0, 10.0, true), None, CURVED);
}

#[test]
fn large_cylinder() {
    check(revolve(64, 30.0, 20.0, true), None, CURVED);
}

#[test]
fn hollow_cylinder() {
    check(tube(8, 8.0, 4.0, 6.0), None, FLAT);
}

#[test]
fn annular_cylinder() {
    check(tube(12, 8.0, 4.0, 6.0), None, CURVED);
}

#[test]
fn sphere_part() {
    check(sphere(8.0, 3), None, CURVED);
}

#[test]
fn reticle_in_box() {
    let a: &[f64] = &[-2.0, 2.0];
    check(cells([a, a, a], |_| true), Some(reticle()), FLAT);
}

fn asset(bytes: &[u8]) {
    check(feather_core::io::stl::parse(bytes).unwrap(), None, CURVED);
}

#[test]
fn bracket_asset() {
    asset(include_bytes!("../../../../assets/bracket.stl"));
}

#[test]
fn cube_asset() {
    asset(include_bytes!("../../../../assets/cube_ascii.stl"));
}

#[test]
fn cylinder_asset() {
    asset(include_bytes!("../../../../assets/cylinder.stl"));
}

#[test]
fn teardrop_asset() {
    asset(include_bytes!("../../../../assets/teardrop.stl"));
}

#[test]
fn thin_plate_asset() {
    let part =
        feather_core::io::stl::parse(include_bytes!("../../../../assets/thin_plate.stl")).unwrap();
    let geometry = Geometry::from_mesh(part);
    assert!(infill(&geometry, T, W).unwrap().geometry.is_none());
}

#[test]
fn wedge_asset() {
    let wedge =
        || feather_core::io::stl::parse(include_bytes!("../../../../assets/wedge.stl")).unwrap();
    for walls in [1.0, 2.0, 3.0] {
        check_with(wedge(), None, CURVED, &Params::default(), walls * W);
    }
    // Without walls there is no infill solid, so the part has the plain mesh.
    let geometry = Geometry::from_mesh(wedge());
    let plain =
        feather_core::mesh::mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let meshed: f64 = plain
        .tets
        .iter()
        .map(|tet| volume(tet.map(|v| plain.nodes[v as usize])) / 6.0)
        .sum();
    let part = solid_volume(&geometry.mesh);
    assert!(((meshed - part) / part).abs() <= CHORD);
}

#[test]
#[ignore = "meshes the STL file at $SHELL_MESH_STL"]
fn stl_file() {
    asset(&std::fs::read(std::env::var("SHELL_MESH_STL").unwrap()).unwrap());
}

/// Outer-surface edge lengths (mean, max), prism heights (min, max) and the count of nodes off the
/// outer and inner surfaces of a shell of thickness `d`. `depth` is the distance of a point from the
/// inner surface.
fn shell_stats(
    nodes: &[P],
    cells: &[&[u32]],
    prisms: &[[u32; 15]],
    d: f64,
    depth: &dyn Fn(P) -> f64,
) -> String {
    let tolerance = 0.05 * d;
    let outer = |p: P| (depth(p) - d).abs() < tolerance;
    let distance = |p: P, q: P| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt();
    let (mut sum, mut count, mut longest) = (0.0, 0, 0.0f64);
    for cell in cells {
        for (i, &a) in cell.iter().enumerate() {
            for &b in &cell[i + 1..] {
                let [p, q] = [a, b].map(|v| nodes[v as usize]);
                if a < b && outer(p) && outer(q) {
                    let length = distance(p, q);
                    (sum, count, longest) = (sum + length, count + 1, longest.max(length));
                }
            }
        }
    }
    let heights: Vec<f64> = prisms
        .iter()
        .flat_map(|p| (0..3).map(|i| distance(nodes[p[i] as usize], nodes[p[i + 3] as usize])))
        .collect();
    let mut used: Vec<u32> = cells.iter().flat_map(|cell| cell.iter().copied()).collect();
    used.sort_unstable();
    used.dedup();
    let interior = used
        .iter()
        .filter(|&&v| (tolerance..d - tolerance).contains(&depth(nodes[v as usize])))
        .count();
    format!(
        "outer edges mean {:.3} max {longest:.3}, prism height {:.3}..{:.3}, {interior} of {} nodes inside",
        sum / count.max(1) as f64,
        heights.iter().copied().fold(f64::INFINITY, f64::min),
        heights.iter().copied().fold(0.0, f64::max),
        used.len()
    )
}

/// Meshes a shell of thickness `d` with all infill (no walls), wall-infill-wall, and all wall, at
/// 20 %, 50 % and 100 % infill, and checks the volume of each region. The mesh choice is the same
/// as in the app: no walls or 100 % infill, or infill thinner than the line width, give the plain
/// mesh of one region. `joints` tells if the thin areas of the part join thick areas, then only
/// the parts without walls and infill get the column mesh.
fn shell_regions(
    name: &str,
    part: impl Fn() -> Mesh,
    d: f64,
    depth: impl Fn(P) -> f64,
    curved: bool,
) {
    let part_volume = solid_volume(&part());
    println!(
        "SHELL {name} h {:.3}",
        feather_core::mesh::default_size(&part().vertices)
    );
    for fraction in [0.2, 0.5, 1.0] {
        for t in [0.0, 0.4, 0.6, 1.0] {
            let geometry = Geometry::from_mesh(part());
            let solid = (t > 0.0 && fraction < 1.0)
                .then(|| infill(&geometry, t, W).unwrap().geometry)
                .flatten();
            let case = format!("{name} infill {fraction} wall {t}");
            let start = std::time::Instant::now();
            let columns = swept_mesh(&geometry, solid.as_ref(), &Params::default(), t)
                .unwrap_or_else(|error| panic!("{case}: {error}"));
            let elapsed = start.elapsed();
            let swept = columns.unwrap_or_else(|| panic!("{case}: no column mesh"));
            check_layer_mesh(&geometry, solid.as_ref(), &swept, curved, t, elapsed);
            let count = |raw: &[bool], wall: bool| raw.iter().filter(|&&r| r == wall).count();
            let cells: Vec<&[u32]> = swept
                .tets
                .iter()
                .map(|tet| &tet[..4])
                .chain(swept.prisms.iter().map(|prism| &prism[..6]))
                .chain(swept.pyramids.iter().map(|pyramid| &pyramid[..5]))
                .collect();
            println!(
                "SWEEP {case}: prisms wall {} infill {}, pyramids wall {} infill {}, tets wall {} infill {}, wall volume {:.3}, infill volume {:.3}, {}",
                count(&swept.raw_prisms, true),
                count(&swept.raw_prisms, false),
                count(&swept.raw_pyramids, true),
                count(&swept.raw_pyramids, false),
                count(&swept.raw_tets, true),
                count(&swept.raw_tets, false),
                swept.wall_volume,
                swept.core_volume,
                shell_stats(&swept.nodes, &cells, &swept.prisms, d, &depth)
            );
            let Some(solid) = solid else {
                let plain =
                    feather_core::mesh::mesh(&geometry, &Params::default(), None, &mut |_, _| {})
                        .unwrap();
                let meshed: f64 = plain
                    .tets
                    .iter()
                    .map(|tet| volume(tet.map(|v| plain.nodes[v as usize])) / 6.0)
                    .sum();
                let error = (meshed - part_volume) / part_volume;
                let region = if t > 0.0 || fraction >= 1.0 {
                    "wall"
                } else {
                    "infill"
                };
                let cells: Vec<&[u32]> = plain.tets.iter().map(|tet| &tet[..]).collect();
                println!(
                    "SHELL {case}: plain, all {region}, {} tets, volume err {error:.2e}, {}",
                    plain.tets.len(),
                    shell_stats(&plain.nodes, &cells, &[], d, &depth)
                );
                let allowed = if curved { CHORD } else { 1e-9 };
                assert!(error.abs() <= allowed, "{case}: volume error {error:.2e}");
                continue;
            };
            let infill_volume = solid_volume(&solid.mesh);
            let mesh = check_with(part(), None, curved, &Params::default(), t);
            let wall_error = (mesh.wall_volume - part_volume + infill_volume) / part_volume;
            let infill_error = (mesh.core_volume - infill_volume) / part_volume;
            let infill_tets = mesh.raw_tets.iter().filter(|&&raw| !raw).count();
            let cells: Vec<&[u32]> = mesh
                .tets
                .iter()
                .map(|tet| &tet[..4])
                .chain(mesh.prisms.iter().map(|prism| &prism[..6]))
                .chain(mesh.pyramids.iter().map(|pyramid| &pyramid[..5]))
                .collect();
            println!(
                "SHELL {case}: layered, infill {:.3} mm, tets wall {} infill {infill_tets}, prisms {}, pyramids {}, wall err {wall_error:.2e} ({:.2e} of wall), infill err {infill_error:.2e} ({:.2e} of infill), {}",
                d - 2.0 * t,
                mesh.tets.len() - infill_tets,
                mesh.prisms.len(),
                mesh.pyramids.len(),
                wall_error * part_volume / (part_volume - infill_volume),
                infill_error * part_volume / infill_volume,
                shell_stats(&mesh.nodes, &cells, &mesh.prisms, d, &depth)
            );
            assert!(
                wall_error.abs() <= INTERFACE,
                "{case}: wall volume error {wall_error:.2e}"
            );
            assert!(
                infill_error.abs() <= INTERFACE,
                "{case}: infill volume error {infill_error:.2e}"
            );
        }
    }
}

/// `n + 1` values from `-half` to `half`.
fn span(half: f64, n: usize) -> Vec<f64> {
    (0..=n)
        .map(|i| half * (2.0 * i as f64 / n as f64 - 1.0))
        .collect()
}

#[test]
fn thin_plate_regions() {
    shell_regions("plate", || block([20.0, 20.0, 2.0]), 2.0, |p| p[2], FLAT);
}

/// A 90 degree sector of a tube with inner radius 20 mm, 2 mm thick and 20 mm long.
fn cylindrical_shell() -> Mesh {
    let angles = span(PI / 4.0, 24);
    transform(
        cells([&angles, &[0.0, 20.0], &[0.0, 2.0]], |_| true),
        |[a, y, w]| [(20.0 + w) * a.cos(), (20.0 + w) * a.sin(), y],
    )
}

/// A 60 by 60 degree patch of a sphere with inner radius 20 mm, 2 mm thick.
fn spherical_shell() -> Mesh {
    let angles = span(PI / 6.0, 16);
    transform(
        cells([&angles, &angles, &[0.0, 2.0]], |_| true),
        |[a, b, w]| {
            let r = 20.0 + w;
            [r * b.cos() * a.cos(), r * b.cos() * a.sin(), r * b.sin()]
        },
    )
}

#[test]
fn thin_cylindrical_shell_regions() {
    shell_regions(
        "cylinder",
        cylindrical_shell,
        2.0,
        |p| p[0].hypot(p[1]) - 20.0,
        CURVED,
    );
}

#[test]
fn thin_spherical_shell_regions() {
    let depth = |p: P| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() - 20.0;
    shell_regions("sphere", spherical_shell, 2.0, depth, CURVED);
}

/// An L-bracket with 2 mm thick legs, 40 mm long and 20 mm wide.
fn thin_l_bracket() -> Mesh {
    let poly = [
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 2.0],
        [2.0, 2.0],
        [2.0, 40.0],
        [0.0, 40.0],
    ];
    extrude(&poly, 20.0)
}

/// A 40 by 40 mm plate, 2 mm thick, with a rib 2 mm wide and 10 mm high across its middle.
fn ribbed_plate() -> Mesh {
    cells(
        [&[0.0, 19.0, 21.0, 40.0], &[0.0, 40.0], &[0.0, 2.0, 12.0]],
        |[i, _, k]| k == 0 || i == 1,
    )
}

#[test]
fn thin_l_bracket_regions() {
    let depth = |p: P| p[0].min(p[1]);
    shell_regions("l-bracket", thin_l_bracket, 2.0, depth, FLAT);
}

#[test]
fn ribbed_plate_regions() {
    shell_regions("ribbed plate", ribbed_plate, 2.0, |p| p[2], FLAT);
}

/// A 10 mm block, 20 mm wide, with a fin 2 mm thick and 30 mm long at its bottom.
fn finned_block() -> Mesh {
    cells(
        [&[0.0, 10.0, 40.0], &[0.0, 20.0], &[0.0, 2.0, 10.0]],
        |[i, _, k]| i == 0 || k == 0,
    )
}

/// With walls thicker than half the fin, the fin has no infill. Its columns have 2 wall layers,
/// and the block gets the wall prism layer.
#[test]
fn finned_block_regions() {
    let t = 1.0;
    let geometry = Geometry::from_mesh(finned_block());
    let solid = infill(&geometry, t, W).unwrap().geometry.unwrap();
    let start = std::time::Instant::now();
    let mesh = swept_mesh(&geometry, Some(&solid), &Params::default(), t)
        .unwrap()
        .expect("columns in the fin");
    let min_det = check_layer_mesh(&geometry, Some(&solid), &mesh, FLAT, t, start.elapsed());
    assert!(!mesh.prisms.is_empty() && mesh.raw_prisms.iter().all(|&raw| raw));
    let in_block = |cell: &[u32]| {
        cell.iter()
            .all(|&v| mesh.nodes[v as usize][0] < 10.0 - 1e-9)
    };
    assert!(
        mesh.prisms.iter().any(|prism| in_block(prism)),
        "the block has no wall prisms"
    );
    assert!(min_det > 1e-2, "detJ {min_det}");
}

#[test]
fn thin_pairs_of_shells_and_assets() {
    let pairs = |mesh: Mesh| {
        let h = feather_core::mesh::default_size(&mesh.vertices);
        let geometry = Geometry::from_mesh(mesh);
        thin_pairs(&geometry, &Bvh::new(&geometry.mesh), h)
    };
    for (name, part) in [
        ("plate", block([20.0, 20.0, 2.0])),
        ("cylinder", cylindrical_shell()),
        ("sphere", spherical_shell()),
    ] {
        let found = pairs(part);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert!((found[0].thickness - 2.0).abs() < 0.01, "{name}: {found:?}");
        assert!(!found[0].partial, "{name}: {found:?}");
    }
    // Each leg of the L-bracket, each half of the ribbed plate and the rib are thin. The legs and
    // the halves are partial and end at one cut edge. The rib walls cover each other.
    for (name, part, partial) in [
        ("l-bracket", thin_l_bracket(), vec![true, true]),
        ("ribbed plate", ribbed_plate(), vec![false, true, true]),
    ] {
        let h = feather_core::mesh::default_size(&part.vertices);
        let geometry = Geometry::from_mesh(part);
        let mut found = thin_pairs(&geometry, &Bvh::new(&geometry.mesh), h);
        found.sort_by_key(|pair| pair.partial);
        assert_eq!(
            found.iter().map(|pair| pair.partial).collect::<Vec<_>>(),
            partial,
            "{name}: {found:?}"
        );
        for pair in &found {
            assert!((pair.thickness - 2.0).abs() < 1e-9, "{name}: {pair:?}");
            assert_eq!(cut_edges(&geometry, pair).len(), 1, "{name}: {pair:?}");
        }
    }
    for (name, bytes) in [
        (
            "bracket",
            &include_bytes!("../../../../assets/bracket.stl")[..],
        ),
        ("cube", include_bytes!("../../../../assets/cube_ascii.stl")),
        (
            "cylinder",
            include_bytes!("../../../../assets/cylinder.stl"),
        ),
        (
            "teardrop",
            include_bytes!("../../../../assets/teardrop.stl"),
        ),
        (
            "thin_plate",
            include_bytes!("../../../../assets/thin_plate.stl"),
        ),
        ("wedge", include_bytes!("../../../../assets/wedge.stl")),
    ] {
        println!(
            "PAIRS {name}: {:?}",
            pairs(feather_core::io::stl::parse(bytes).unwrap())
        );
    }
}

/// The cut at the ends of the thin areas keeps the part closed and its volume, and leaves pairs
/// that cover each other, each with one cut edge at the joint.
#[test]
fn thin_area_cuts() {
    for (name, part, count) in [
        ("l-bracket", thin_l_bracket(), 2),
        ("ribbed plate", ribbed_plate(), 3),
    ] {
        let h = feather_core::mesh::default_size(&part.vertices);
        let volume = solid_volume(&part);
        let geometry = Geometry::from_mesh(part);
        let cut = cut_thin_areas(&geometry, &Bvh::new(&geometry.mesh), h)
            .unwrap_or_else(|| panic!("{name}: no cut"))
            .geometry;
        feather_core::mesh::surface::features::check(&cut).unwrap();
        let error = (solid_volume(&cut.mesh) - volume) / volume;
        assert!(error.abs() < 1e-12, "{name}: volume error {error:.2e}");
        let pairs = thin_pairs(&cut, &Bvh::new(&cut.mesh), h);
        println!(
            "CUT {name}: {} faces from {}, pairs {pairs:?}",
            cut.faces.len(),
            geometry.faces.len()
        );
        assert_eq!(pairs.len(), count, "{name}: {pairs:?}");
        for pair in &pairs {
            assert!(!pair.partial, "{name}: {pair:?}");
            assert_eq!(cut_edges(&cut, pair).len(), 1, "{name}: {pair:?}");
        }
    }
}

/// The swept surface of the thin shells is closed, has the part volume, and has its nodes on the
/// part surface. Its flat triangles cut the curved faces, and the quadratic mesh removes most of
/// that volume error. A cube, the bracket and a wedge with a sharp edge are not swept parts.
#[test]
fn swept_surface_of_shells() {
    for (name, part) in [
        ("plate", block([20.0, 20.0, 2.0])),
        ("cylinder", cylindrical_shell()),
        ("sphere", spherical_shell()),
    ] {
        let geometry = Geometry::from_mesh(part);
        let bvh = Bvh::new(&geometry.mesh);
        let swept = swept_surface(&geometry, &bvh, &Params::default(), 0.4)
            .unwrap()
            .unwrap_or_else(|| panic!("{name} is a swept part"));
        let n = swept.source_count() as u32;
        let mut triangles = swept.triangles.clone();
        triangles.extend(
            swept
                .triangles
                .iter()
                .map(|&[a, b, c]| [a + n, c + n, b + n]),
        );
        for &([a, b], _) in &swept.sides {
            triangles.push([b, a, a + n]);
            triangles.push([b, a + n, b + n]);
        }
        let mut edges = HashMap::new();
        for t in &triangles {
            for k in 0..3 {
                *edges.entry([t[k], t[(k + 1) % 3]]).or_insert(0) += 1;
            }
        }
        assert!(
            edges
                .iter()
                .all(|(&[a, b], &count)| count == 1 && edges.get(&[b, a]) == Some(&1)),
            "{name}: the swept surface is not closed"
        );
        let closed = Mesh {
            vertices: swept.nodes.clone(),
            triangles,
        };
        let error =
            (solid_volume(&closed) - solid_volume(&geometry.mesh)) / solid_volume(&geometry.mesh);
        let off = swept
            .nodes
            .iter()
            .map(|&p| bvh.closest(&geometry.mesh, p).0)
            .fold(0.0, f64::max);
        println!(
            "SWEPT {name}: {} source nodes, {} triangles, {} sides, volume err {error:.2e}, off surface {off:.2e}",
            n,
            swept.triangles.len(),
            swept.sides.len()
        );
        assert!(error.abs() < 0.05, "{name}: volume error {error:.2e}");
        assert!(off < 1e-3, "{name}: a node is {off:.2e} off the surface");
    }
    for part in [
        block([10.0; 3]),
        feather_core::io::stl::parse(include_bytes!("../../../../assets/bracket.stl")).unwrap(),
        feather_core::io::stl::parse(include_bytes!("../../../../assets/wedge.stl")).unwrap(),
    ] {
        let geometry = Geometry::from_mesh(part);
        let bvh = Bvh::new(&geometry.mesh);
        assert!(
            swept_surface(&geometry, &bvh, &Params::default(), 0.4)
                .unwrap()
                .is_none()
        );
    }
    // A plate with a corner round of radius 0.2: the inner offset of a 0.4 wall folds there.
    let mut rounded = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0]];
    rounded.extend((0..=8).map(|i| {
        let a = std::f64::consts::FRAC_PI_2 * (1.0 + i as f64 / 8.0);
        [0.2 + 0.2 * a.cos(), 19.8 + 0.2 * a.sin()]
    }));
    let geometry = Geometry::from_mesh(extrude(&rounded, 2.0));
    let bvh = Bvh::new(&geometry.mesh);
    for (t, swept) in [(0.1, true), (0.4, false)] {
        let surface = swept_surface(&geometry, &bvh, &Params::default(), t).unwrap();
        assert_eq!(surface.is_some(), swept, "rounded plate, wall {t}");
    }
}
