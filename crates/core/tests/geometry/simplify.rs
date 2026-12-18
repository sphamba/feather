use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use feather_core::fem::model::loads::Load;
use feather_core::fem::model::supports::Supports;
use feather_core::fem::{Faces, solve_linear};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::geometry::simplify::{delete_faces, face_sizes, simplify};
use feather_core::io::stl::{Mesh, orient, parse};
use feather_core::mesh::quality::report;
use feather_core::mesh::surface::features::{FeatureError, check};
use feather_core::mesh::tet10::tet10;
use feather_core::mesh::{
    Params, TetMesh, boundary_triangles, mesh as make_mesh, volume as tet_volume,
};

fn polyhedron(faces: Vec<Vec<[f64; 3]>>) -> Geometry {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut ids = HashMap::new();
    for face in faces {
        let face_ids: Vec<u32> = face
            .into_iter()
            .map(|p| {
                *ids.entry(p.map(f64::to_bits)).or_insert_with(|| {
                    vertices.push(p);
                    vertices.len() as u32 - 1
                })
            })
            .collect();
        for i in 1..face_ids.len() - 1 {
            triangles.push([face_ids[0], face_ids[i], face_ids[i + 1]]);
        }
    }
    let mut mesh = Mesh {
        vertices,
        triangles,
    };
    orient(&mut mesh);
    Geometry::from_mesh(mesh)
}

fn cuboid(x: f64, y: f64, z: f64) -> Geometry {
    let p = |i, j, k| [i as f64 * x, j as f64 * y, k as f64 * z];
    let v: Vec<_> = (0..8)
        .map(|i| p(i & 1, (i >> 1) & 1, (i >> 2) & 1))
        .collect();
    polyhedron(vec![
        vec![v[0], v[4], v[6], v[2]],
        vec![v[1], v[3], v[7], v[5]],
        vec![v[0], v[1], v[5], v[4]],
        vec![v[2], v[6], v[7], v[3]],
        vec![v[0], v[2], v[3], v[1]],
        vec![v[4], v[5], v[7], v[6]],
    ])
}

fn thin_chamfer_cube() -> Geometry {
    let w = 0.001 * 3.0_f64.sqrt();
    let (a, b, c, d, e) = (
        [w, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, w, 0.0],
    );
    let (f, g, h, i, j) = (
        [w, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
        [0.0, w, 1.0],
    );
    polyhedron(vec![
        vec![a, e, d, c, b],
        vec![f, g, h, i, j],
        vec![a, b, g, f],
        vec![b, c, h, g],
        vec![c, d, i, h],
        vec![e, j, i, d],
        vec![a, f, j, e],
    ])
}

fn chamfered_cylinder(n: usize, w: f64) -> Geometry {
    let ring = |r: f64, z: f64| -> Vec<[f64; 3]> {
        (0..n)
            .map(|i| {
                let angle = i as f64 * std::f64::consts::TAU / n as f64;
                [r * angle.cos(), r * angle.sin(), z]
            })
            .collect()
    };
    let rings = [ring(1.0, 0.0), ring(1.0, 1.0 - w), ring(1.0 - w, 1.0)];
    let mut faces = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        faces.push(vec![[0.0; 3], rings[0][j], rings[0][i]]);
        faces.push(vec![[0.0, 0.0, 1.0], rings[2][i], rings[2][j]]);
        for k in 0..2 {
            faces.push(vec![
                rings[k][i],
                rings[k][j],
                rings[k + 1][j],
                rings[k + 1][i],
            ]);
        }
    }
    polyhedron(faces)
}

fn cut_corner_cube() -> Geometry {
    let w = 0.001 * 3.0_f64.sqrt();
    let (a, b, c) = ([w, 0.0, 0.0], [0.0, w, 0.0], [0.0, 0.0, w]);
    let (d, e, f) = ([1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]);
    let (g, h, i) = ([1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]);
    let z = [0.0, 0.0, 1.0];
    polyhedron(vec![
        vec![a, b, c],
        vec![a, d, e, f, b],
        vec![a, d, g, z, c],
        vec![d, e, h, g],
        vec![e, f, i, h],
        vec![b, f, i, z, c],
        vec![z, g, h, i],
    ])
}

fn plate_with_hole() -> Geometry {
    const N: usize = 32;
    let radius = 0.0025 * 2.01_f64.sqrt();
    let outer = |i: usize| {
        let angle = i as f64 * std::f64::consts::TAU / N as f64;
        let (x, y) = (angle.cos(), angle.sin());
        let scale = 1.0 / x.abs().max(y.abs());
        [x * scale, y * scale]
    };
    let inner = |i: usize| {
        let angle = i as f64 * std::f64::consts::TAU / N as f64;
        [radius * angle.cos(), radius * angle.sin()]
    };
    let mut vertices = Vec::new();
    for z in [-0.05, 0.05] {
        for i in 0..N {
            vertices.push([outer(i)[0], outer(i)[1], z]);
        }
        for i in 0..N {
            vertices.push([inner(i)[0], inner(i)[1], z]);
        }
    }
    let id =
        |z: usize, inner: bool, i: usize| (2 * N * z + if inner { N } else { 0 } + i % N) as u32;
    let mut triangles = Vec::new();
    for i in 0..N {
        let next = i + 1;
        triangles.extend([
            [id(0, false, next), id(0, false, i), id(0, true, i)],
            [id(0, false, next), id(0, true, i), id(0, true, next)],
            [id(1, false, i), id(1, false, next), id(1, true, next)],
            [id(1, false, i), id(1, true, next), id(1, true, i)],
            [id(0, false, i), id(0, false, next), id(1, false, next)],
            [id(0, false, i), id(1, false, next), id(1, false, i)],
            [id(0, true, next), id(0, true, i), id(1, true, i)],
            [id(0, true, next), id(1, true, i), id(1, true, next)],
        ]);
    }
    Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn triangle_quality(geometry: &Geometry) -> (f64, f64) {
    let mut min_angle = f64::INFINITY;
    let mut min_area = f64::INFINITY;
    for tri in &geometry.mesh.triangles {
        let p = tri.map(|i| geometry.mesh.vertices[i as usize]);
        let n = cross(
            [0, 1, 2].map(|k| p[1][k] - p[0][k]),
            [0, 1, 2].map(|k| p[2][k] - p[0][k]),
        );
        min_area = min_area.min(dot(n, n).sqrt() / 2.0);
        for k in 0..3 {
            let u = [0, 1, 2].map(|j| p[(k + 1) % 3][j] - p[k][j]);
            let v = [0, 1, 2].map(|j| p[(k + 2) % 3][j] - p[k][j]);
            let angle = dot(cross(u, v), cross(u, v))
                .sqrt()
                .atan2(dot(u, v))
                .to_degrees();
            min_angle = min_angle.min(angle);
        }
    }
    (min_angle, min_area)
}

fn volume(geometry: &Geometry) -> f64 {
    geometry
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| geometry.mesh.vertices[i as usize]);
            dot(a, cross(b, c)) / 6.0
        })
        .sum()
}

type Topology = (Vec<Vec<u32>>, Vec<(Vec<u32>, Vec<u32>)>, Vec<u32>);

fn topology(geometry: &Geometry) -> Topology {
    (
        geometry.faces.iter().map(|f| f.triangles.clone()).collect(),
        geometry
            .edges
            .iter()
            .map(|e| (e.points.clone(), e.faces.clone()))
            .collect(),
        geometry.vertices.iter().map(|v| v.point).collect(),
    )
}

#[test]
fn close_edges_remove_thin_chamfer() {
    let simplified = simplify(&thin_chamfer_cube(), 0.01).unwrap();
    assert_eq!(
        (
            simplified.faces.len(),
            simplified.edges.len(),
            simplified.vertices.len()
        ),
        (6, 12, 8)
    );
    assert!(check(&simplified).is_ok());
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn fine_thin_chamfer_simplifies_quickly() {
    let geometry = chamfered_cylinder(4000, 0.005);
    let started = Instant::now();
    let simplified = simplify(&geometry, 0.01);
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "simplify took {elapsed:?}"
    );
    assert!(check(&simplified.unwrap()).is_ok());
}

#[test]
fn thin_chamfer_original_meshes() {
    let original = thin_chamfer_cube();
    let mesh = make_mesh(&original, &Params::default(), None, &mut |_, _| {}).unwrap();
    check_mesh("thin_chamfer_cube original", &original, &mesh);
    assert!(mesh.warnings.is_empty(), "{:?}", mesh.warnings);
}

#[test]
fn small_hole_only_changes_face_ids() {
    let original = plate_with_hole();
    assert!(
        original
            .edges
            .iter()
            .any(|e| e.points[0] == *e.points.last().unwrap())
    );
    let simplified = simplify(&original, 0.01).unwrap();
    assert!(simplified.faces.len() < original.faces.len());
    assert_eq!(closed_loops(&simplified), closed_loops(&original));
    assert_eq!(simplified.mesh.triangles, original.mesh.triangles);
    assert_eq!(simplified.mesh.vertices, original.mesh.vertices);
}

#[test]
fn short_edges_remove_cut_corner() {
    let original = cut_corner_cube();
    let simplified = simplify(&original, 0.01).unwrap();
    assert_eq!(original.vertices.len(), 10);
    assert_eq!(
        (
            simplified.faces.len(),
            simplified.edges.len(),
            simplified.vertices.len()
        ),
        (6, 12, 8)
    );
    assert!(check(&simplified).is_ok());
}

#[test]
fn thin_wall_does_not_close() {
    let thickness = (0.00005_f64 / (1.0 - 0.000025)).sqrt();
    let original = cuboid(1.0, 1.0, thickness);
    let simplified = simplify(&original, 0.01).unwrap();
    assert!((volume(&simplified) / volume(&original) - 1.0).abs() < 0.01);
    assert_eq!(simplified.mesh.triangles, original.mesh.triangles);
    assert_eq!(simplified.mesh.vertices, original.mesh.vertices);
}

#[test]
fn zero_size_keeps_original() {
    let original = thin_chamfer_cube();
    let simplified = simplify(&original, 0.0).unwrap();
    assert_eq!(simplified.triangle_face, original.triangle_face);
    assert_eq!(topology(&simplified), topology(&original));
    assert_eq!(simplified.mesh.triangles, original.mesh.triangles);
    assert_eq!(simplified.mesh.vertices, original.mesh.vertices);
}

fn prism(profile: &[[f64; 2]]) -> Geometry {
    let at = |p: [f64; 2], z: f64| [p[0], p[1], z];
    let n = profile.len();
    let mut faces = vec![
        profile.iter().map(|&p| at(p, 0.0)).collect(),
        profile.iter().map(|&p| at(p, 1.0)).collect(),
    ];
    for i in 0..n {
        let (p, q) = (profile[i], profile[(i + 1) % n]);
        faces.push(vec![at(p, 0.0), at(q, 0.0), at(q, 1.0), at(p, 1.0)]);
    }
    polyhedron(faces)
}

fn arc(center: [f64; 2], r: f64, from: f64, to: f64, segments: usize) -> Vec<[f64; 2]> {
    (1..segments)
        .map(|k| {
            let angle = from + (to - from) * k as f64 / segments as f64;
            [center[0] + r * angle.cos(), center[1] + r * angle.sin()]
        })
        .collect()
}

fn counts(geometry: &Geometry) -> (usize, usize, usize) {
    (
        geometry.faces.len(),
        geometry.edges.len(),
        geometry.vertices.len(),
    )
}

fn diagonal(geometry: &Geometry) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &geometry.mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
}

fn assert_sharp(
    geometry: &Geometry,
    near: impl Fn([f64; 3]) -> bool,
    on: impl Fn([f64; 3]) -> f64,
) {
    let tolerance = 1e-6 * diagonal(geometry);
    for &p in &geometry.mesh.vertices {
        if near(p) {
            assert!(on(p) < tolerance, "{p:?} is {} from the sharp edge", on(p));
        }
    }
}

fn assert_sharp_cube_edge(original: &Geometry) {
    let simplified = simplify(original, 0.01).unwrap();
    assert_eq!(counts(&simplified), (6, 12, 8));
    assert!(check(&simplified).is_ok());
    assert_sharp(
        &simplified,
        |p| p[0] < 0.1 && p[1] < 0.1,
        |p| p[0].abs().max(p[1].abs()),
    );
    assert!((volume(&simplified) - 1.0).abs() < 1e-6);
}

#[test]
fn thin_chamfer_becomes_sharp_edge() {
    assert_sharp_cube_edge(&thin_chamfer_cube());
}

#[test]
fn tangent_fillet_becomes_sharp_edge() {
    let r = 0.002 * 3.0_f64.sqrt();
    let mut profile = vec![[r, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, r]];
    profile.extend(arc(
        [r, r],
        r,
        std::f64::consts::PI,
        1.5 * std::f64::consts::PI,
        4,
    ));
    assert_sharp_cube_edge(&prism(&profile));
}

fn rounded_edge(r: f64, segments: usize) -> Geometry {
    let pi = std::f64::consts::PI;
    let mut profile = vec![[r, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, r]];
    profile.extend(arc([r, r], r, pi, 1.5 * pi, segments));
    prism(&profile)
}

#[test]
fn rounded_edge_becomes_sharp_edge() {
    for segments in [3, 12] {
        assert_sharp_cube_edge(&rounded_edge(0.005, segments));
    }
}

#[test]
fn wide_fillet_stays() {
    let original = rounded_edge(0.05, 12);
    let simplified = simplify(&original, 0.01).unwrap();
    assert_eq!(counts(&simplified), counts(&original));
    assert!(
        simplified
            .mesh
            .vertices
            .iter()
            .all(|p| p[0].hypot(p[1]) > 0.01)
    );
}

#[test]
fn chamfer_and_fillet_chain_becomes_sharp_edge() {
    let (r, w) = (0.004, 0.003);
    let c = w + r / 2f64.sqrt();
    let b = c + r - r * 2f64.sqrt();
    let pi = std::f64::consts::PI;
    let mut profile = vec![[c, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, b]];
    profile.push([w, b - w]);
    profile.extend(arc([c, r], r, 1.25 * pi, 1.5 * pi, 4));
    let original = prism(&profile);
    assert!(original.faces.len() >= 7);
    assert_sharp_cube_edge(&original);
}

#[test]
fn rounded_corner_becomes_sharp_corner() {
    let (r, n) = (0.004, 4);
    let sphere = |u: [usize; 3]| {
        let u = u.map(|x| x as f64);
        u.map(|x| r - r * x / dot(u, u).sqrt())
    };
    let mut faces = Vec::new();
    for a in 0..n {
        for b in 0..n - a {
            let c = n - 1 - a - b;
            faces.push(vec![
                sphere([a + 1, b, c]),
                sphere([a, b + 1, c]),
                sphere([a, b, c + 1]),
            ]);
            if c > 0 {
                faces.push(vec![
                    sphere([a + 1, b + 1, c - 1]),
                    sphere([a + 1, b, c]),
                    sphere([a, b + 1, c]),
                ]);
            }
        }
    }
    for k in 0..3 {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let at = |mut p: [f64; 3], x: f64| {
            p[k] = x;
            p
        };
        let plane = |x: f64, pi: f64, pj: f64| {
            let mut p = [x; 3];
            (p[i], p[j]) = (pi, pj);
            p
        };
        let ring: Vec<_> = (0..=n)
            .map(|m| {
                let mut u = [0; 3];
                (u[i], u[j]) = (m, n - m);
                sphere(u)
            })
            .collect();
        for m in 0..n {
            let (p, q) = (ring[m], ring[m + 1]);
            faces.push(vec![p, q, at(q, 1.0), at(p, 1.0)]);
        }
        faces.push(vec![
            plane(0.0, r, r),
            plane(0.0, 1.0, r),
            plane(0.0, 1.0, 1.0),
            plane(0.0, r, 1.0),
        ]);
        let mut far = vec![plane(1.0, 1.0, 1.0), plane(1.0, 1.0, 0.0)];
        far.extend(ring.iter().map(|&p| at(p, 1.0)));
        far.push(plane(1.0, 0.0, 1.0));
        faces.push(far);
    }
    let original = polyhedron(faces);
    assert!(check(&original).is_ok());
    let simplified = simplify(&original, 0.01).unwrap();
    for f in &simplified.faces {
        let c: Vec<_> = f
            .triangles
            .iter()
            .flat_map(|&t| simplified.mesh.triangles[t as usize])
            .map(|v| simplified.mesh.vertices[v as usize])
            .collect();
        let n = c.len() as f64;
        eprintln!(
            "face tris={} c={:?}",
            f.triangles.len(),
            [0, 1, 2].map(|k| c.iter().map(|p| p[k]).sum::<f64>() / n)
        );
    }
    assert_eq!(counts(&simplified), (6, 12, 8));
    assert!(check(&simplified).is_ok());
    assert_sharp(
        &simplified,
        |p| p.iter().filter(|&&x| x < 0.1).count() >= 2,
        |p| {
            let mut sorted = p;
            sorted.sort_by(f64::total_cmp);
            sorted[1].abs()
        },
    );
    assert!((volume(&simplified) - 1.0).abs() < 1e-6);
}

#[test]
fn concave_tangent_fillet_becomes_sharp_corner() {
    let r = 0.006;
    let pi = std::f64::consts::PI;
    let mut profile = vec![[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0 + r, 1.0]];
    profile.extend(arc([1.0 + r, 1.0 + r], r, -0.5 * pi, -pi, 4));
    profile.extend([[1.0, 1.0 + r], [1.0, 2.0], [0.0, 2.0]]);
    let simplified = simplify(&prism(&profile), 0.01).unwrap();
    assert_eq!(counts(&simplified), (8, 18, 12));
    assert!(check(&simplified).is_ok());
    assert_sharp(
        &simplified,
        |p| (p[0] - 1.0).abs() < 0.1 && (p[1] - 1.0).abs() < 0.1,
        |p| (p[0] - 1.0).abs().max((p[1] - 1.0).abs()),
    );
    assert!((volume(&simplified) - 3.0).abs() < 1e-6);
}

#[test]
fn three_chamfers_become_sharp_corner() {
    let w = 0.003;
    let c = [w / 2.0; 3];
    let original = polyhedron(vec![
        vec![[1.0, w, 0.0], [w, w, 0.0], c, [w, 0.0, w], [1.0, 0.0, w]],
        vec![[w, 1.0, 0.0], [w, w, 0.0], c, [0.0, w, w], [0.0, 1.0, w]],
        vec![[w, 0.0, 1.0], [w, 0.0, w], c, [0.0, w, w], [0.0, w, 1.0]],
        vec![[w, w, 0.0], [1.0, w, 0.0], [1.0, 1.0, 0.0], [w, 1.0, 0.0]],
        vec![[0.0, w, w], [0.0, 1.0, w], [0.0, 1.0, 1.0], [0.0, w, 1.0]],
        vec![[w, 0.0, w], [1.0, 0.0, w], [1.0, 0.0, 1.0], [w, 0.0, 1.0]],
        vec![
            [1.0, w, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 0.0, w],
        ],
        vec![
            [w, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, 1.0, w],
        ],
        vec![
            [w, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
            [0.0, w, 1.0],
        ],
    ]);
    assert_eq!(original.faces.len(), 9);
    let simplified = simplify(&original, 0.01).unwrap();
    assert_eq!(counts(&simplified), (6, 12, 8));
    assert!(check(&simplified).is_ok());
    assert_sharp(
        &simplified,
        |p| p.iter().filter(|&&x| x < 0.1).count() >= 2,
        |p| {
            let mut sorted = p;
            sorted.sort_by(f64::total_cmp);
            sorted[1].abs()
        },
    );
    assert!((volume(&simplified) - 1.0).abs() < 1e-6);
}

fn closed_loops(geometry: &Geometry) -> Vec<Vec<[f64; 3]>> {
    geometry
        .edges
        .iter()
        .filter(|e| e.points[0] == *e.points.last().unwrap())
        .map(|e| {
            e.points
                .iter()
                .map(|&p| geometry.mesh.vertices[p as usize])
                .collect()
        })
        .collect()
}

fn assert_one_sharp_loop(simplified: &Geometry, z: f64, radius: f64, chord: f64) {
    assert!(check(simplified).is_ok());
    let top: Vec<_> = closed_loops(simplified)
        .into_iter()
        .filter(|points| points.iter().all(|p| p[2] > z / 2.0))
        .collect();
    assert_eq!(top.len(), 1);
    for p in &top[0] {
        assert!((p[2] - z).abs() < 1e-9, "{p:?} is not on the top plane");
        let r = p[0].hypot(p[1]);
        assert!((r - radius).abs() <= chord, "{p:?} is not on the cylinder");
    }
}

#[test]
fn chamfered_boss_loop_becomes_sharp() {
    let n = 32;
    let simplified = simplify(&chamfered_cylinder(n, 0.01), 0.01).unwrap();
    assert_eq!(counts(&simplified).1, 2);
    let chord = 1.0 - (std::f64::consts::PI / n as f64).cos();
    assert_one_sharp_loop(&simplified, 1.0, 1.0, chord);
}

/// Square plate from -1 to 1 with a through hole. `outline(angle, offset)` gives the hole
/// outline offset by `offset`, `profile` the (offset, z) rings from the bottom to the top.
fn holed_plate(n: usize, outline: impl Fn(f64, f64) -> [f64; 2], profile: &[[f64; 2]]) -> Geometry {
    let angles = (0..n).map(|i| i as f64 * std::f64::consts::TAU / n as f64);
    let square = |z: f64| -> Vec<[f64; 3]> {
        angles
            .clone()
            .map(|angle| {
                let (x, y) = (angle.cos(), angle.sin());
                let scale = 1.0 / x.abs().max(y.abs());
                [x * scale, y * scale, z]
            })
            .collect()
    };
    let mut rings = vec![square(profile[0][1])];
    rings.extend(profile.iter().map(|&[offset, z]| {
        angles
            .clone()
            .map(|angle| {
                let [x, y] = outline(angle, offset);
                [x, y, z]
            })
            .collect()
    }));
    rings.push(square(profile.last().unwrap()[1]));
    let mut faces = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        for k in 0..rings.len() {
            let l = (k + 1) % rings.len();
            faces.push(vec![rings[k][i], rings[k][j], rings[l][j], rings[l][i]]);
        }
    }
    polyhedron(faces)
}

fn round_hole(radius: f64) -> impl Fn(f64, f64) -> [f64; 2] {
    move |angle, offset| {
        [
            (radius + offset) * angle.cos(),
            (radius + offset) * angle.sin(),
        ]
    }
}

fn slot_hole(half: f64, radius: f64) -> impl Fn(f64, f64) -> [f64; 2] {
    move |angle, offset| {
        let (x, y) = (angle.cos(), angle.sin());
        [
            (half - radius) * x.signum() + (radius + offset) * x,
            (radius + offset) * y,
        ]
    }
}

#[test]
fn chamfered_hole_loop_becomes_sharp() {
    const N: usize = 64;
    let (radius, t, c) = (0.3, 0.3, 0.01);
    let original = holed_plate(N, round_hole(radius), &[[0.0, 0.0], [0.0, t - c], [c, t]]);
    assert_eq!(closed_loops(&original).len(), 3);
    let simplified = simplify(&original, 0.01).unwrap();
    assert_eq!(closed_loops(&simplified).len(), 2);
    let chord = radius * (1.0 - (std::f64::consts::PI / N as f64).cos());
    assert_one_sharp_loop(&simplified, t, radius, chord);
}

#[test]
fn larger_size_removes_the_same_features() {
    let (t, c) = (0.3, 0.03);
    let original = holed_plate(
        64,
        round_hole(0.3),
        &[[c, 0.0], [0.0, c], [0.0, t - c], [c, t]],
    );
    let mut previous = (counts(&original).0, closed_loops(&original).len());
    for size in [0.02, 0.05, 0.09, 0.2, 0.4] {
        let simplified = simplify(&original, size).unwrap();
        let current = (counts(&simplified).0, closed_loops(&simplified).len());
        assert!(
            current.0 <= previous.0 && current.1 <= previous.1,
            "size {size}: {current:?} faces and loops, more than {previous:?} at a smaller size"
        );
        previous = current;
    }
}

#[test]
fn slot_and_round_hole_edges_become_sharp() {
    let (t, c) = (0.3, 0.005);
    let (round, slot) = (round_hole(0.3), slot_hole(0.3, 0.015));
    type Outline = dyn Fn(f64, f64) -> [f64; 2];
    let outlines: [(&str, &Outline); 2] = [("round", &round), ("slot", &slot)];
    for (name, outline) in outlines {
        let plain = simplify(&holed_plate(64, outline, &[[0.0, 0.0], [0.0, t]]), 0.01).unwrap();
        let original = holed_plate(64, outline, &[[0.0, 0.0], [0.0, t - c], [c, t]]);
        let simplified = simplify(&original, 0.01).unwrap();
        assert!(check(&simplified).is_ok(), "{name}");
        assert_eq!(counts(&simplified), counts(&plain), "{name} hole");
        assert!(
            (volume(&simplified) / volume(&plain) - 1.0).abs() < 1e-4,
            "{name}"
        );
    }
}

#[test]
fn merged_hole_keeps_sharp_rim_and_meshes() {
    let original = holed_plate(32, round_hole(0.2), &[[0.0, 0.0], [0.0, 0.1]]);
    let simplified = simplify(&original, 0.3).unwrap();
    assert!(simplified.faces.len() < original.faces.len());
    assert_eq!(closed_loops(&simplified), closed_loops(&original));
    let mesh = make_mesh(&simplified, &Params::default(), None, &mut |_, _| {}).unwrap();
    check_mesh("merged hole", &simplified, &mesh);
}

fn shoulder_bar() -> Geometry {
    let p = [
        [0.0, -4.0],
        [40.0, -4.0],
        [40.0, 0.0],
        [0.7, 0.0],
        [0.7, 1.0],
        [0.6, 1.0],
        [0.6, 0.0],
        [0.0, 0.0],
    ];
    let at = |i: usize, z: f64| [p[i][0], p[i][1], z];
    let mut faces = Vec::new();
    for z in [0.0, 1.0] {
        faces.push([0, 1, 2, 3, 6, 7].map(|i| at(i, z)).to_vec());
        faces.push([6, 3, 4, 5].map(|i| at(i, z)).to_vec());
    }
    for i in 0..p.len() {
        let j = (i + 1) % p.len();
        faces.push(vec![at(j, 0.0), at(i, 0.0), at(i, 1.0), at(j, 1.0)]);
    }
    polyhedron(faces)
}

#[test]
fn narrow_shoulder_beside_bar_stays_manifold() {
    let simplified = simplify(&shoulder_bar(), 0.06).unwrap();
    check_surface("shoulder bar", &simplified);
    let mesh = make_mesh(&simplified, &Params::default(), None, &mut |_, _| {}).unwrap();
    check_mesh("shoulder bar", &simplified, &mesh);
}

#[test]
fn simplified_parts_mesh() {
    let parts = [
        ("thin chamfer cube", thin_chamfer_cube()),
        ("cut corner cube", cut_corner_cube()),
        ("plate with hole", plate_with_hole()),
        ("rounded edge", rounded_edge(0.005, 12)),
        ("shoulder bar", shoulder_bar()),
        (
            "chamfered hole",
            holed_plate(32, round_hole(0.3), &[[0.0, 0.0], [0.0, 0.29], [0.01, 0.3]]),
        ),
    ];
    for (name, part) in &parts {
        for size in [0.02, 0.05, 0.1, 0.2, 0.4] {
            let name = format!("{name} at {size}");
            let simplified = simplify(part, size).unwrap();
            check_surface(&name, &simplified);
            let mesh = make_mesh(&simplified, &Params::default(), None, &mut |_, _| {}).unwrap();
            assert!(mesh.warnings.is_empty(), "{name}: {:?}", mesh.warnings);
            check_mesh(&name, &simplified, &mesh);
        }
    }
}

#[test]
fn near_tangent_step_keeps_original() {
    let length = 0.01;
    let h = length * 10f64.to_radians().tan();
    let original = prism(&[
        [0.0, 0.0],
        [2.0, 0.0],
        [2.0, 1.0],
        [1.0 + length, 1.0],
        [1.0, 1.0 + h],
        [0.0, 1.0 + h],
    ]);
    let simplified = simplify(&original, 0.01).unwrap();
    assert_eq!(simplified.mesh.triangles, original.mesh.triangles);
    assert_eq!(simplified.mesh.vertices, original.mesh.vertices);
}

fn bracket_mesh(geometry: &Geometry) -> Result<TetMesh, FeatureError> {
    feather_core::mesh::mesh(
        geometry,
        &Params {
            follow_curvature: true,
            ..Params::default()
        },
        None,
        &mut |_, _| {},
    )
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bracket_simplifies_and_meshes() {
    let original =
        Geometry::from_mesh(parse(include_bytes!("../../../../assets/bracket.stl")).unwrap());
    let before = bracket_mesh(&original).unwrap();
    assert!(!before.tets.is_empty());
    eprintln!(
        "bracket original: {} feature edges, {} vertices, {} tets, quality {:?}",
        original.edges.len(),
        original.vertices.len(),
        before.tets.len(),
        triangle_quality(&original)
    );
    let mut previous = (original.edges.len(), original.vertices.len());
    for size in [0.01, 0.03, 0.1] {
        let simplified = simplify(&original, size).unwrap();
        let counts = (simplified.edges.len(), simplified.vertices.len());
        assert!(counts.0 <= previous.0 && counts.1 <= previous.1);
        previous = counts;
        assert!(check(&simplified).is_ok());
        assert!((volume(&simplified) / volume(&original) - 1.0).abs() < 0.01);
        eprintln!(
            "bracket size {size}: {} feature edges, {} vertices, quality {:?}",
            simplified.edges.len(),
            simplified.vertices.len(),
            triangle_quality(&simplified)
        );
        let after = bracket_mesh(&simplified).unwrap();
        assert!(!after.tets.is_empty());
        eprintln!("bracket size {size}: {} tets", after.tets.len());
    }
}

fn check_oriented_closed_edges(name: &str, triangles: &[[u32; 3]]) {
    let mut edges: BTreeMap<(u32, u32), Vec<bool>> = BTreeMap::new();
    for tri in triangles {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            edges.entry((a.min(b), a.max(b))).or_default().push(a < b);
        }
    }
    for (edge, directions) in edges {
        assert_eq!(
            directions.len(),
            2,
            "{name}: surface edge {edge:?} does not have two incident triangles"
        );
        assert_ne!(
            directions[0], directions[1],
            "{name}: surface edge {edge:?} has inconsistent orientation"
        );
    }
}

// Coverage ceiling: adjacent-triangle overlap needs exact predicates as the upgrade path.
fn check_self_intersections(name: &str, geometry: &Geometry) {
    let bvh = Bvh::new(&geometry.mesh);
    for (id, source) in geometry.mesh.triangles.iter().enumerate() {
        for k in 0..3 {
            let a = geometry.mesh.vertices[source[k] as usize];
            let b = geometry.mesh.vertices[source[(k + 1) % 3] as usize];
            for (_, hit) in bvh.segment_hits(&geometry.mesh, a, b) {
                let target = geometry.mesh.triangles[hit as usize];
                if source.iter().any(|node| target.contains(node)) {
                    continue;
                }
                panic!(
                    "{name}: triangle intersection, edge of {id} {source:?} hits {hit} {target:?}"
                );
            }
        }
    }
}

fn check_surface(name: &str, geometry: &Geometry) {
    check_oriented_closed_edges(name, &geometry.mesh.triangles);
    check_self_intersections(name, geometry);
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|text| (*text).into()))
        .unwrap_or_else(|| "unknown panic".into())
}

#[test]
fn self_intersection_check_rejects_crossing_triangles() {
    let geometry = Geometry::from_mesh(Mesh {
        vertices: vec![
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.5, 0.5, -1.0],
            [0.5, 0.5, 1.0],
            [0.5, 2.0, 0.0],
        ],
        triangles: vec![[0, 1, 2], [3, 4, 5]],
    });
    let result = catch_unwind(AssertUnwindSafe(|| {
        check_self_intersections("negative control", &geometry);
    }));
    let message = panic_message(result.expect_err("crossing triangles must be rejected"));
    assert!(message.contains("triangle intersection"), "{message}");
}

fn check_mesh(name: &str, geometry: &Geometry, mesh: &TetMesh) {
    assert!(!mesh.tets.is_empty(), "{name}: mesh has no tets");
    for tet in &mesh.tets {
        assert!(
            tet_volume(tet.map(|node| mesh.nodes[node as usize])) > 0.0,
            "{name}: nonpositive tet {tet:?}"
        );
    }
    let params = Params::default();
    let quality = report(&mesh.nodes, &mesh.tets);
    let stl_volume = volume(geometry).abs();
    let volume_error = (quality.volume - stl_volume).abs() / stl_volume;
    eprintln!(
        "{name}: nodes={} tets={} dihedral={:.6}..{:.6} volume_error={:.6}%",
        mesh.nodes.len(),
        mesh.tets.len(),
        quality.min_dihedral,
        quality.max_dihedral,
        100.0 * volume_error
    );
    assert!(
        quality.min_dihedral > params.theta_reject,
        "{name}: min dihedral {} <= {}",
        quality.min_dihedral,
        params.theta_reject
    );
    assert!(
        quality.max_dihedral < 180.0 - params.theta_reject,
        "{name}: max dihedral {} >= {}",
        quality.max_dihedral,
        180.0 - params.theta_reject
    );

    assert!(stl_volume > 0.0, "{name}: nonpositive STL volume");
    assert!(
        volume_error <= 0.01,
        "{name}: mesh volume error {:.6}% > 1%",
        100.0 * volume_error
    );

    let mut incidence: BTreeMap<[u32; 3], Vec<[u32; 3]>> = BTreeMap::new();
    for &[a, b, c, d] in &mesh.tets {
        for face in [[a, c, b], [a, b, d], [b, c, d], [a, d, c]] {
            let mut key = face;
            key.sort_unstable();
            incidence.entry(key).or_default().push(face);
        }
    }
    let mut boundary = Vec::new();
    for (key, faces) in incidence {
        assert!(
            faces.len() == 1 || faces.len() == 2,
            "{name}: tet face {key:?} has {} incident tets",
            faces.len()
        );
        if faces.len() == 2 {
            for k in 0..3 {
                let (a, b) = (faces[0][k], faces[0][(k + 1) % 3]);
                assert!(
                    (0..3).any(|j| faces[1][j] == b && faces[1][(j + 1) % 3] == a),
                    "{name}: internal tet face {key:?} has inconsistent orientation"
                );
            }
        } else {
            boundary.push(faces[0]);
        }
    }
    check_oriented_closed_edges(name, &boundary);
    assert_eq!(boundary, boundary_triangles(&mesh.tets));

    assert_eq!(mesh.boundary_face_ids.len(), boundary.len());
    let present: BTreeSet<u32> = mesh.boundary_face_ids.iter().copied().collect();
    for face in 0..geometry.faces.len() as u32 {
        assert!(
            present.contains(&face),
            "{name}: Geometry face {face} is absent"
        );
    }
    let bvh = Bvh::new(&geometry.mesh);
    for (triangle, &id) in boundary.iter().zip(&mesh.boundary_face_ids) {
        assert!((id as usize) < geometry.faces.len());
        let center = [0, 1, 2].map(|axis| {
            triangle
                .iter()
                .map(|&node| mesh.nodes[node as usize][axis])
                .sum::<f64>()
                / 3.0
        });
        let closest = bvh.closest(&geometry.mesh, center);
        assert_eq!(
            id, geometry.triangle_face[closest.2 as usize],
            "{name}: closest-triangle tag mismatch"
        );
    }
    eprintln!("{name}: closest tags cover all {} faces", present.len());
}

fn diagnose_case(
    name: &str,
    original: &Geometry,
    size: f64,
) -> Option<(Geometry, TetMesh, TetMesh)> {
    check_surface(&format!("{name} original surface"), original);
    let simplified = simplify(original, size).unwrap();
    check_surface(&format!("{name} simplified surface"), &simplified);
    assert!(
        check(&simplified).is_ok(),
        "{name}: invalid simplified features"
    );
    assert!(
        simplified.faces.len() <= original.faces.len(),
        "{name}: faces increased {} -> {}",
        original.faces.len(),
        simplified.faces.len()
    );
    assert!(
        simplified.edges.len() <= original.edges.len(),
        "{name}: edges increased {} -> {}",
        original.edges.len(),
        simplified.edges.len()
    );
    assert!(
        simplified.vertices.len() <= original.vertices.len(),
        "{name}: vertices increased {} -> {}",
        original.vertices.len(),
        simplified.vertices.len()
    );
    let geometry_error = (volume(&simplified) / volume(original) - 1.0).abs();
    assert!(
        geometry_error <= 0.01,
        "{name}: Geometry volume error {:.6}% > 1%",
        100.0 * geometry_error
    );
    eprintln!(
        "{name}: features faces={}->{} edges={}->{} vertices={}->{} Geometry_volume_error={:.6}%",
        original.faces.len(),
        simplified.faces.len(),
        original.edges.len(),
        simplified.edges.len(),
        original.vertices.len(),
        simplified.vertices.len(),
        100.0 * geometry_error
    );

    let before_result = make_mesh(original, &Params::default(), None, &mut |_, _| {});
    let after_result = make_mesh(&simplified, &Params::default(), None, &mut |_, _| {});
    let mut failures = Vec::new();
    let before = match before_result {
        Ok(mesh) => Some(mesh),
        Err(error) => {
            failures.push(format!("{name}: original meshing failed: {error}"));
            None
        }
    };
    let after = match after_result {
        Ok(mesh) => Some(mesh),
        Err(error) => {
            failures.push(format!("{name}: simplified meshing failed: {error}"));
            None
        }
    };
    if let Some(mesh) = &before
        && let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            check_mesh(&format!("{name} original mesh"), original, mesh);
        }))
    {
        failures.push(panic_message(payload));
    }
    if let Some(mesh) = &after
        && let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            check_mesh(&format!("{name} simplified mesh"), &simplified, mesh);
        }))
    {
        failures.push(panic_message(payload));
    }
    if let (Some(before), Some(after)) = (&before, &after) {
        let surface_changed = simplified.mesh.vertices != original.mesh.vertices
            || simplified.mesh.triangles != original.mesh.triangles;
        if surface_changed && after.nodes.len() > before.nodes.len() {
            failures.push(format!(
                "{name}: surface changed and mesh nodes increased {} -> {}",
                before.nodes.len(),
                after.nodes.len()
            ));
        } else if !surface_changed {
            eprintln!(
                "{name}: unchanged STL mesh nodes {} -> {}. Changed face IDs and unstructured refinement do not make node count monotonic",
                before.nodes.len(),
                after.nodes.len()
            );
        }
    }
    assert!(
        failures.is_empty(),
        "{name}: mesh diagnosis failed:\n{}",
        failures.join("\n")
    );
    Some((simplified, before?, after?))
}

fn solve(name: &str, geometry: &Geometry, linear: &TetMesh) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in &geometry.mesh.vertices {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(point[axis]);
            hi[axis] = hi[axis].max(point[axis]);
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
        .unwrap();
    let centers: Vec<[f64; 3]> = geometry
        .faces
        .iter()
        .map(|face| {
            let mut center = [0.0; 3];
            let mut count = 0;
            for &triangle in &face.triangles {
                for point in geometry.mesh.triangles[triangle as usize]
                    .map(|node| geometry.mesh.vertices[node as usize])
                {
                    for component in 0..3 {
                        center[component] += point[component];
                    }
                    count += 1;
                }
            }
            center.map(|value| value / count as f64)
        })
        .collect();
    let fixed = (0..centers.len())
        .min_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let loaded = (0..centers.len())
        .max_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let mut force = [0.0; 3];
    force[axis] = 10.0;
    let fe = tet10(linear, geometry, &Bvh::new(&geometry.mesh));
    let displacement = solve_linear(
        &fe.nodes,
        &fe.tets,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(geometry),
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &Supports {
            fixed_faces: vec![fixed],
            ..Supports::default()
        },
        &[Load::Force {
            faces: vec![loaded],
            f: force,
        }],
        &mut |_, _, _| {},
    )
    .unwrap_or_else(|error| panic!("{name}: solve failed: {error}"));
    assert!(
        displacement.iter().all(|value| value.is_finite()),
        "{name}: nonfinite displacement"
    );
    eprintln!(
        "{name}: solve passed, axis={axis} fixed={fixed} loaded={loaded} max_u={:.6e}",
        displacement
            .iter()
            .map(|value| value.abs())
            .fold(0.0, f64::max)
    );
}

#[test]
fn cube_ascii_original_and_simplified_mesh_and_solve() {
    let original = Geometry::from_mesh(parse(include_bytes!("../data/cube_ascii.stl")).unwrap());
    let (simplified, before, after) =
        diagnose_case("cube_ascii 0.01", &original, 0.01).expect("cube meshes");
    solve("cube_ascii original", &original, &before);
    solve("cube_ascii simplified", &simplified, &after);
}

fn asset(name: &str) -> &'static [u8] {
    match name {
        "bracket" => include_bytes!("../../../../assets/bracket.stl"),
        "cube_ascii" => include_bytes!("../data/cube_ascii.stl"),
        "cylinder" => include_bytes!("../data/cylinder.stl"),
        "thin_plate" => include_bytes!("../../../../assets/thin_plate.stl"),
        "wedge" => include_bytes!("../data/wedge.stl"),
        "teardrop" => include_bytes!("../../../../assets/teardrop.stl"),
        _ => unreachable!(),
    }
}

// Run: cargo test -p feather-core --release --test geometry exhaustive_diagnostics -- --ignored --nocapture
#[test]
#[ignore = "release diagnostics include large meshes"]
fn exhaustive_diagnostics() {
    let mut cases = Vec::new();
    for name in [
        "bracket",
        "cube_ascii",
        "cylinder",
        "thin_plate",
        "wedge",
        "teardrop",
    ] {
        let original = Geometry::from_mesh(parse(asset(name)).unwrap());
        for size in [0.01, 0.1] {
            cases.push((format!("{name} {size}"), original.clone(), size));
        }
    }
    cases.extend([
        ("thin_chamfer_cube 0.01".into(), thin_chamfer_cube(), 0.01),
        ("cut_corner_cube 0.01".into(), cut_corner_cube(), 0.01),
        ("plate_with_hole 0.01".into(), plate_with_hole(), 0.01),
        ("cuboid 0.01".into(), cuboid(2.0, 1.0, 0.5), 0.01),
        (
            "thin_wall 0.01".into(),
            cuboid(1.0, 1.0, (0.00005_f64 / (1.0 - 0.000025)).sqrt()),
            0.01,
        ),
    ]);
    let mut failures = Vec::new();
    for (name, original, size) in cases {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            diagnose_case(&name, &original, size);
        }));
        match outcome {
            Ok(_) => eprintln!("CASE PASS {name}"),
            Err(payload) => {
                let message = panic_message(payload);
                eprintln!("CASE FAIL {name}: {message}");
                failures.push(format!("{name}: {message}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "diagnostic failures:\n{}",
        failures.join("\n")
    );
}

/// A square plate with a cone on the top face. The cone is one face with one neighbour face.
fn plate_with_cone(r: f64, h: f64) -> Geometry {
    const N: usize = 32;
    let at = |i: usize| i as f64 * std::f64::consts::TAU / N as f64;
    let mut vertices = vec![[0.0, 0.0, 0.05 + h], [0.0, 0.0, -0.05]];
    for z in [-0.05, 0.05] {
        vertices.extend((0..N).map(|i| {
            let (x, y) = (at(i).cos(), at(i).sin());
            let scale = 1.0 / x.abs().max(y.abs());
            [x * scale, y * scale, z]
        }));
    }
    vertices.extend((0..N).map(|i| [r * at(i).cos(), r * at(i).sin(), 0.05]));
    let (bottom, top, base) = (2, 2 + N as u32, 2 + 2 * N as u32);
    let mut triangles = Vec::new();
    for i in 0..N as u32 {
        let j = (i + 1) % N as u32;
        triangles.extend([
            [1, bottom + j, bottom + i],
            [bottom + i, bottom + j, top + j],
            [bottom + i, top + j, top + i],
            [top + i, top + j, base + j],
            [top + i, base + j, base + i],
            [base + i, base + j, 0],
        ]);
    }
    let mut mesh = Mesh {
        vertices,
        triangles,
    };
    orient(&mut mesh);
    Geometry::from_mesh(mesh)
}

fn smallest_face(geometry: &Geometry) -> u32 {
    let sizes = face_sizes(geometry);
    (0..sizes.len())
        .min_by(|&a, &b| sizes[a].total_cmp(&sizes[b]))
        .unwrap() as u32
}

#[test]
fn deleted_strip_becomes_sharp_edge() {
    let original = thin_chamfer_cube();
    let deleted = delete_faces(&original, &[smallest_face(&original)]).unwrap();
    assert_eq!(counts(&deleted), (6, 12, 8));
    assert!(check(&deleted).is_ok());
    assert_sharp(
        &deleted,
        |p| p[0] < 0.1 && p[1] < 0.1,
        |p| p[0].abs().max(p[1].abs()),
    );
}

#[test]
fn deleted_small_face_merges_into_neighbour() {
    let original = plate_with_cone(0.05, 0.05);
    let cone = original.triangle_face[5];
    assert_ne!(original.triangle_face[3], cone);
    let deleted = delete_faces(&original, &[cone]).unwrap();
    assert_eq!(deleted.faces.len(), original.faces.len() - 1);
    assert_eq!(deleted.mesh.vertices, original.mesh.vertices);
    assert_eq!(deleted.mesh.triangles, original.mesh.triangles);
    assert_eq!(deleted.triangle_face[5], deleted.triangle_face[3]);
    assert!(check(&deleted).is_ok());
}

#[test]
fn deleted_large_face_merges_into_neighbour() {
    let original = cuboid(1.0, 2.0, 3.0);
    let deleted = delete_faces(&original, &[0]).unwrap();
    assert_eq!(deleted.faces.len(), 5);
    assert_eq!(deleted.mesh.vertices, original.mesh.vertices);
    assert!(check(&deleted).is_ok());
}

#[test]
fn deletions_stack() {
    let once = delete_faces(&cuboid(1.0, 2.0, 3.0), &[0]).unwrap();
    let twice = delete_faces(&once, &[0]).unwrap();
    assert_eq!(twice.faces.len(), 4);
    assert!(delete_faces(&twice, &[99]).is_err());
}

#[test]
fn face_sizes_are_the_removal_measures() {
    let chamfer = thin_chamfer_cube();
    let sizes = face_sizes(&chamfer);
    let strip = smallest_face(&chamfer) as usize;
    assert!((sizes[strip] - 0.001 * 6.0_f64.sqrt()).abs() < 1e-12);
    let size = 0.01;
    let small = sizes
        .iter()
        .filter(|&&s| s < size * diagonal(&chamfer))
        .count();
    let simplified = simplify(&chamfer, size).unwrap();
    assert_eq!(chamfer.faces.len() - simplified.faces.len(), small);

    let (r, h) = (0.05, 0.05);
    let plate = plate_with_cone(r, h);
    let cone = plate.triangle_face[5] as usize;
    let expected = (8.0 * r * r + h * h).sqrt();
    assert!((face_sizes(&plate)[cone] - expected).abs() < 1e-12);
}
