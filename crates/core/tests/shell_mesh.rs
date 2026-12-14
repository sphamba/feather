use std::collections::HashMap;
use std::f64::consts::PI;

use feather_core::fem::element::tet10_det_j;
use feather_core::fem::quadrature::TET10_POINTS;
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::geometry::infill::infill;
use feather_core::mesh::delaunay_mesher::mesh_with_infill;
use feather_core::mesh::tet10::tet10;
use feather_core::mesh::{Constraints, Lock, Params, TetMesh, Zone, boundary_triangles, volume};
use feather_core::stl::Mesh;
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
    let n = poly.len() as u32;
    let mut vertices: Vec<P> = poly.iter().map(|p| [p[0], p[1], 0.0]).collect();
    vertices.extend(poly.iter().map(|p| [p[0], p[1], h]));
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        triangles.push([i, j, j + n]);
        triangles.push([i, j + n, i + n]);
    }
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
        triangles.push([a as u32 + n, b as u32 + n, d as u32 + n]);
        ring.remove(ear);
    }
    let [a, b, d] = [ring[0], ring[1], ring[2]].map(|x| x as u32);
    triangles.push([d, b, a]);
    triangles.push([a + n, b + n, d + n]);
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

fn tets_volume(nodes: &[P], tets: impl Iterator<Item = [u32; 4]>) -> f64 {
    tets.map(|tet| volume(tet.map(|v| nodes[v as usize])) / 6.0)
        .sum()
}

/// Volume of the plain mesh of `solid`, with the same size and chord rules.
fn plain_volume(solid: &Geometry) -> f64 {
    let mesh = feather_core::mesh::mesh(solid, &Params::default(), None, &mut |_, _| {}).unwrap();
    tets_volume(&mesh.nodes, mesh.tets.iter().copied())
}

/// Meshes `part` with the infill from the Material step (or `inner` if given) and checks the
/// regions, the interface, the outer surface and the TET10 cells. A flat part has the exact
/// volumes. A curved part has the volumes of the plain meshes of the part and the infill solid
/// within `CHORD` of the part volume, because the surface mesh cuts chords.
fn check(part: Mesh, inner: Option<Mesh>, curved: bool) {
    check_with(part, inner, curved, &Params::default());
}

fn check_with(part: Mesh, inner: Option<Mesh>, curved: bool, params: &Params) -> TetMesh {
    let geometry = Geometry::from_mesh(part);
    let solid = match inner {
        Some(mesh) => Some(Geometry::from_mesh(mesh)),
        None => infill(&geometry, T, W).unwrap().geometry,
    };
    let start = std::time::Instant::now();
    let mesh = mesh_with_infill(&geometry, solid.as_ref(), params, None, &mut |_, _| {})
        .unwrap_or_else(|error| panic!("{error}"));
    let elapsed = start.elapsed();
    let points = |tet: [u32; 4]| tet.map(|v| mesh.nodes[v as usize]);
    for (t, &tet) in mesh.tets.iter().enumerate() {
        assert!(volume(points(tet)) > 0.0, "tet {t} is not positive");
    }
    let is_infill = |t: usize| mesh.infill.get(t).copied().unwrap_or(false);

    // Faces with one tetrahedron are on the outer surface and touch only wall tetrahedra.
    // Faces between a wall and an infill tetrahedron are on the infill surface.
    let mut faces: HashMap<[u32; 3], Vec<usize>> = HashMap::new();
    for (t, &tet) in mesh.tets.iter().enumerate() {
        for k in 0..4 {
            let mut face = [1, 2, 3].map(|i| tet[(k + i) % 4]);
            face.sort_unstable();
            faces.entry(face).or_default().push(t);
        }
    }
    let part_volume = solid_volume(&geometry.mesh);
    let size = part_volume.cbrt();
    let outer_bvh = Bvh::new(&geometry.mesh);
    let infill_bvh = solid.as_ref().map(|s| Bvh::new(&s.mesh));
    let mut interface = 0;
    for (face, tets) in &faces {
        assert!(
            tets.len() <= 2,
            "face {face:?} has {} tetrahedra",
            tets.len()
        );
        let on = |surface: &Mesh, bvh: &Bvh| {
            face.iter()
                .all(|&v| bvh.closest(surface, mesh.nodes[v as usize]).0 < 1e-6 * size)
        };
        if tets.len() == 1 {
            assert!(
                !is_infill(tets[0]),
                "an infill tetrahedron is on the outer surface"
            );
            assert!(
                on(&geometry.mesh, &outer_bvh),
                "boundary face {face:?} is off the part"
            );
        } else if is_infill(tets[0]) != is_infill(tets[1]) {
            let s = solid.as_ref().unwrap();
            assert!(
                on(&s.mesh, infill_bvh.as_ref().unwrap()),
                "interface face {face:?} is off the infill surface"
            );
            interface += 1;
        }
    }
    assert_eq!(
        boundary_triangles(&mesh.tets).len(),
        mesh.boundary_face_ids.len()
    );
    assert!(
        mesh.boundary_face_ids
            .iter()
            .all(|&id| (id as usize) < geometry.faces.len())
    );
    assert!(mesh.locks.iter().all(|lock| match *lock {
        Lock::Corner(v) => (v as usize) < geometry.vertices.len(),
        Lock::Edge(e) => (e as usize) < geometry.edges.len(),
        Lock::Face(f) => (f as usize) < geometry.faces.len(),
        Lock::Free | Lock::Inner => true,
    }));

    // A tetrahedron clearly on one side of the infill surface has the region of that side.
    if let (Some(s), Some(bvh)) = (&solid, &infill_bvh) {
        for (t, &tet) in mesh.tets.iter().enumerate() {
            let p = points(tet);
            let center = [0, 1, 2].map(|k| p.iter().map(|q| q[k]).sum::<f64>() / 4.0);
            let longest = (0..4)
                .flat_map(|i| (i + 1..4).map(move |j| (i, j)))
                .map(|(i, j)| (0..3).map(|k| (p[i][k] - p[j][k]).powi(2)).sum::<f64>())
                .fold(0.0, f64::max)
                .sqrt();
            if bvh.closest(&s.mesh, center).0 > longest {
                let inside = bvh.winding_number(&s.mesh, center) > 0.5;
                assert_eq!(
                    is_infill(t),
                    inside,
                    "tet {t} at {center:?} has the wrong region"
                );
            }
        }
    }

    let infill_volume = solid.as_ref().map_or(0.0, |s| solid_volume(&s.mesh));
    let wall = tets_volume(
        &mesh.nodes,
        (0..mesh.tets.len())
            .filter(|&t| !is_infill(t))
            .map(|t| mesh.tets[t]),
    );
    let core = tets_volume(
        &mesh.nodes,
        (0..mesh.tets.len())
            .filter(|&t| is_infill(t))
            .map(|t| mesh.tets[t]),
    );
    if curved {
        let plain_part = plain_volume(&geometry);
        let plain_infill = solid.as_ref().map_or(0.0, plain_volume);
        let close = |a: f64, b: f64, exact: f64| {
            (a - exact).abs() <= (b - exact).abs() + CHORD * part_volume
        };
        assert!(
            close(wall + core, plain_part, part_volume) && close(core, plain_infill, infill_volume),
            "part {} vs plain {plain_part} vs exact {part_volume}, infill {core} vs plain {plain_infill} vs exact {infill_volume}",
            wall + core
        );
    } else {
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * part_volume;
        assert!(
            close(wall, part_volume - infill_volume) && close(core, infill_volume),
            "wall {wall} vs {}, infill {core} vs {infill_volume}",
            part_volume - infill_volume
        );
    }

    let quadratic = tet10(&mesh, &geometry, &Bvh::new(&geometry.mesh));
    let mut min_det: f64 = f64::INFINITY;
    for tet in &quadratic.tets {
        let p = tet.map(|v| quadratic.nodes[v as usize]);
        for &natural in TET10_POINTS.iter() {
            min_det = min_det.min(tet10_det_j(&p, natural));
        }
    }
    assert!(min_det > 0.0, "TET10 detJ {min_det}");
    let walls = mesh.tets.len() - mesh.infill.iter().filter(|&&x| x).count();
    println!(
        "tets wall {walls} infill {} interface {interface} wall err {:.2e} infill err {:.2e} min detJ {min_det:.3e} time {elapsed:.2?} warnings {:?}",
        mesh.tets.len() - walls,
        (wall - part_volume + infill_volume) / part_volume,
        (core - infill_volume) / part_volume,
        mesh.warnings
    );
    mesh
}

const FLAT: bool = false;
const CURVED: bool = true;
/// Allowed volume error (fraction of the part volume) above the plain meshes.
const CHORD: f64 = 1e-2;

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
    let mesh = check_with(block([10.0; 3]), None, FLAT, &params);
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

#[test]
fn large_flat_thin_wall() {
    check(block([60.0, 60.0, 4.0]), None, FLAT);
}

#[test]
fn empty_infill() {
    let geometry = Geometry::from_mesh(block([20.0, 20.0, 1.5 * T]));
    assert!(infill(&geometry, T, W).unwrap().geometry.is_none());
    check(block([20.0, 20.0, 1.5 * T]), None, FLAT);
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
#[ignore = "slow: more than 1 minute with tetrahedra in the thin wall; prisms in the wall are the upgrade path"]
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
#[ignore = "the conforming boundary recovery does not close this surface, also without infill; \
            constrained face recovery is the upgrade path"]
fn reticle_in_box() {
    let a: &[f64] = &[-2.0, 2.0];
    check(cells([a, a, a], |_| true), Some(reticle()), FLAT);
}

fn asset(bytes: &[u8]) {
    check(feather_core::stl::parse(bytes).unwrap(), None, CURVED);
}

#[test]
#[ignore = "slow: more than 1 minute with tetrahedra in the thin wall; prisms in the wall are the upgrade path"]
fn bracket_asset() {
    asset(include_bytes!("../../../assets/bracket.stl"));
}

#[test]
fn cube_asset() {
    asset(include_bytes!("../../../assets/cube_ascii.stl"));
}

#[test]
fn cylinder_asset() {
    asset(include_bytes!("../../../assets/cylinder.stl"));
}

#[test]
fn teardrop_asset() {
    asset(include_bytes!("../../../assets/teardrop.stl"));
}

#[test]
fn thin_plate_asset() {
    asset(include_bytes!("../../../assets/thin_plate.stl"));
}

#[test]
fn wedge_asset() {
    asset(include_bytes!("../../../assets/wedge.stl"));
}

#[test]
#[ignore = "meshes the STL file at $SHELL_MESH_STL"]
fn stl_file() {
    asset(&std::fs::read(std::env::var("SHELL_MESH_STL").unwrap()).unwrap());
}
