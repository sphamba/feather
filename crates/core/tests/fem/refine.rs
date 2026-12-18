use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use feather_core::fem::model::loads::Load;
use feather_core::fem::model::supports::Supports;
use feather_core::fem::post::{Post, post_process};
use feather_core::fem::refine::{indicator, refine_mesh};
use feather_core::fem::{Faces, solve_linear};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::{Mesh as StlMesh, orient, parse};
use feather_core::mesh::delaunay::recover::recover;
use feather_core::mesh::delaunay::refine::{Refined, refine};
use feather_core::mesh::quality;
use feather_core::mesh::size::SizeField;
use feather_core::mesh::surface::features::delaunay_feature_nodes;
use feather_core::mesh::surface::remesh;
use feather_core::mesh::tet10::{Tet10Mesh, tet10};
use feather_core::mesh::{Lock, Params, Point, mesh, volume};

const CUBE: &[u8] = include_bytes!("../data/cube_ascii.stl");
const CYLINDER: &[u8] = include_bytes!("../data/cylinder.stl");
const BRACKET: &[u8] = include_bytes!("../../../../assets/bracket.stl");
const TEARDROP: &[u8] = include_bytes!("../../../../assets/teardrop.stl");
const THIN_PLATE: &[u8] = include_bytes!("../../../../assets/thin_plate.stl");
const WEDGE: &[u8] = include_bytes!("../data/wedge.stl");
const B: f64 = 2.0;

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn face_key(mut face: [u32; 3]) -> [u32; 3] {
    face.sort_unstable();
    face
}

fn measure(nodes: &[Point], tet: [u32; 4]) -> (Point, f64, f64) {
    let p = tet.map(|node| nodes[node as usize]);
    let u = [0, 1, 2].map(|k| p[1][k] - p[0][k]);
    let v = [0, 1, 2].map(|k| p[2][k] - p[0][k]);
    let w = [0, 1, 2].map(|k| p[3][k] - p[0][k]);
    let denominator = 2.0 * dot(u, cross(v, w));
    let a = cross(v, w).map(|x| x * dot(u, u));
    let b = cross(w, u).map(|x| x * dot(v, v));
    let c = cross(u, v).map(|x| x * dot(w, w));
    let offset = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / denominator);
    let center = [0, 1, 2].map(|k| p[0][k] + offset[k]);
    let shortest = (0..4)
        .flat_map(|i| (i + 1..4).map(move |j| (i, j)))
        .map(|(i, j)| {
            let d = [0, 1, 2].map(|k| p[i][k] - p[j][k]);
            dot(d, d)
        })
        .fold(f64::INFINITY, f64::min)
        .sqrt();
    let radius = dot(offset, offset).sqrt();
    (center, radius, radius / shortest)
}

fn check(name: &str, refined: &Refined, h: &SizeField) {
    let boundary: BTreeSet<_> = refined.boundary.iter().copied().map(face_key).collect();
    assert_eq!(boundary.len(), refined.boundary.len());
    assert_eq!(refined.boundary.len(), refined.face_ids.len());
    assert_eq!(refined.nodes.len(), refined.locks.len());

    let mut faces = BTreeMap::<[u32; 3], Vec<([u32; 3], u32)>>::new();
    for &tet in &refined.tets {
        assert!(
            volume(tet.map(|node| refined.nodes[node as usize])) > 0.0,
            "{name}: nonpositive tetrahedron {tet:?}"
        );
        for (face, opposite) in [
            ([tet[1], tet[3], tet[2]], tet[0]),
            ([tet[0], tet[2], tet[3]], tet[1]),
            ([tet[0], tet[3], tet[1]], tet[2]),
            ([tet[0], tet[1], tet[2]], tet[3]),
        ] {
            faces
                .entry(face_key(face))
                .or_default()
                .push((face, opposite));
        }
    }
    for tri in &refined.boundary {
        let incidents = faces.get(&face_key(*tri)).unwrap_or_else(|| {
            panic!("{name}: boundary triangle {tri:?} has no incident tetrahedron")
        });
        assert_eq!(
            incidents.len(),
            1,
            "{name}: boundary triangle {tri:?} has incidents {incidents:?}"
        );
        let &(incident_face, opposite) = &incidents[0];
        let [a, b, c] = tri.map(|node| refined.nodes[node as usize]);
        let normal = cross(
            [0, 1, 2].map(|k| b[k] - a[k]),
            [0, 1, 2].map(|k| c[k] - a[k]),
        );
        let opposite_point = refined.nodes[opposite as usize];
        let side = dot(normal, [0, 1, 2].map(|k| opposite_point[k] - a[k]));
        assert!(
            side < 0.0,
            "{name}: boundary triangle {tri:?} is not outward; incident face {incident_face:?}, opposite node {opposite}, signed side {side}, incidents {incidents:?}"
        );
    }
    for (face, incidents) in &faces {
        let expected = if boundary.contains(face) { 1 } else { 2 };
        assert_eq!(
            incidents.len(),
            expected,
            "{name}: face {face:?} has incidents {incidents:?}"
        );
    }

    let report = quality::report(&refined.nodes, &refined.tets);
    let surface_volume: f64 = refined
        .boundary
        .iter()
        .map(|tri| {
            let p = tri.map(|node| refined.nodes[node as usize]);
            dot(p[0], cross(p[1], p[2])) / 6.0
        })
        .sum();
    let volume_error = (report.volume - surface_volume).abs() / surface_volume.abs();
    assert!(
        volume_error <= 1.0e-9,
        "{name}: tetrahedron volume {}, surface volume {surface_volume}, relative error {volume_error}",
        report.volume
    );

    let mut maximum_ratio = 0.0_f64;
    let mut good_size = 0;
    for &tet in &refined.tets {
        let points = tet.map(|node| refined.nodes[node as usize]);
        let (center, radius, ratio) = measure(&refined.nodes, tet);
        let centroid = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / 4.0);
        good_size += usize::from(radius <= 1.5 * h.at(centroid));
        if tet
            .iter()
            .all(|&node| refined.locks[node as usize] == Lock::Free)
        {
            maximum_ratio = maximum_ratio.max(ratio);
            assert!(
                ratio <= B * (1.0 + 1.0e-10),
                "{name}: interior tetrahedron {tet:?} has radius-edge ratio {ratio} at {center:?}"
            );
        }
    }
    let size_fraction = good_size as f64 / refined.tets.len() as f64;
    assert!(
        size_fraction > 0.5,
        "{name}: only {:.1} % of tetrahedra meet the relaxed size limit",
        100.0 * size_fraction
    );
    println!(
        "{name}: {} nodes, {} tetrahedra, {} interior points, {} surface points, maximum free radius-edge ratio {maximum_ratio:.4}, size fraction {:.2} %, dihedral angles {:.3} to {:.3} degrees, volume error {:.3e}, warnings {:?}",
        refined.nodes.len(),
        refined.tets.len(),
        refined.interior_inserted,
        refined.surface_inserted,
        100.0 * size_fraction,
        report.min_dihedral,
        report.max_dihedral,
        volume_error,
        refined.warnings
    );
}

fn run(name: &str, bytes: &[u8]) {
    let geometry = Geometry::from_mesh(parse(bytes).unwrap());
    let bvh = Bvh::new(&geometry.mesh);
    let params = Params::default();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &geometry.mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let h_global = dot(
        [0, 1, 2].map(|k| hi[k] - lo[k]),
        [0, 1, 2].map(|k| hi[k] - lo[k]),
    )
    .sqrt()
        / 4.0;
    let size = SizeField::new(
        &geometry,
        &bvh,
        h_global,
        params.k_curv,
        true,
        0.0,
        params.g,
        None,
    );
    let (nodes, segments) = delaunay_feature_nodes(
        &geometry,
        |p| size.at(p),
        params.delaunay_theta_max.to_radians(),
        &[],
    );
    let surface = remesh(&geometry, &bvh, |p| size.at(p), &nodes, &segments, 5).unwrap();
    let max_steiner = 4 * surface.nodes.len();
    let recovered = recover(surface, &geometry, &bvh, max_steiner);
    let start = Instant::now();
    let refined = refine(recovered, |p| size.at(p), &geometry, &bvh, B, 200_000);
    let elapsed = start.elapsed();
    check(name, &refined, &size);
    if name == "Cube" {
        assert!(
            refined.tets.len() <= 500,
            "the first cube mesh has {} tetrahedra, expected at most 500",
            refined.tets.len()
        );
    }
    println!("{name}: refinement {elapsed:?}");
}

#[test]
fn cube() {
    run("Cube", CUBE);
}

#[test]
fn cylinder() {
    run("Cylinder", CYLINDER);
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bracket() {
    run("Bracket", BRACKET);
}

fn cuboid(x: f64, y: f64, z: f64) -> Geometry {
    let point = |i, j, k| [i as f64 * x, j as f64 * y, k as f64 * z];
    let vertices: Vec<_> = (0..8)
        .map(|i| point(i & 1, (i >> 1) & 1, (i >> 2) & 1))
        .collect();
    let quads = [
        [0, 4, 6, 2],
        [1, 3, 7, 5],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 2, 3, 1],
        [4, 5, 7, 6],
    ];
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    let mut ids = BTreeMap::new();
    for quad in quads {
        let face = quad.map(|i| {
            *ids.entry(vertices[i].map(f64::to_bits)).or_insert_with(|| {
                positions.push(vertices[i]);
                positions.len() as u32 - 1
            })
        });
        triangles.extend([[face[0], face[1], face[2]], [face[0], face[2], face[3]]]);
    }
    let mut mesh = StlMesh {
        vertices: positions,
        triangles,
    };
    orient(&mut mesh);
    Geometry::from_mesh(mesh)
}

fn extreme_face(geometry: &Geometry, axis: usize, maximum: bool) -> u32 {
    let center = |face: &feather_core::geometry::Face| {
        let mut center = [0.0; 3];
        let mut count = 0;
        for &triangle in &face.triangles {
            for vertex in geometry.mesh.triangles[triangle as usize] {
                for component in 0..3 {
                    center[component] += geometry.mesh.vertices[vertex as usize][component];
                }
                count += 1;
            }
        }
        center.map(|value| value / count as f64)
    };
    (0..geometry.faces.len())
        .map(|face| {
            let center = center(&geometry.faces[face])[axis];
            (face as u32, center)
        })
        .reduce(|a, b| {
            if (maximum && b.1 > a.1) || (!maximum && b.1 < a.1) {
                b
            } else {
                a
            }
        })
        .unwrap()
        .0
}

fn diagonal(geometry: &Geometry) -> f64 {
    (0..3)
        .map(|component| {
            let low = geometry
                .mesh
                .vertices
                .iter()
                .map(|point| point[component])
                .fold(f64::INFINITY, f64::min);
            let high = geometry
                .mesh
                .vertices
                .iter()
                .map(|point| point[component])
                .fold(f64::NEG_INFINITY, f64::max);
            (high - low).powi(2)
        })
        .sum::<f64>()
        .sqrt()
}

fn solve_case(
    geometry: &Geometry,
    fe: &Tet10Mesh,
    fixed: u32,
    loaded: u32,
    force: [f64; 3],
) -> (Vec<f64>, Post) {
    let supports = Supports {
        fixed_faces: vec![fixed],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![loaded],
        f: force,
    }];
    let displacement = solve_linear(
        &fe.nodes,
        &fe.tets,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(geometry),
        [2000.0, 0.3, 0.0],
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    let result = post_process(&fe.nodes, &fe.tets, &displacement, [2000.0, 0.3, 0.0]);
    (displacement, result)
}

fn centroid(fe: &Tet10Mesh, tet: &[u32; 10]) -> Point {
    [0, 1, 2].map(|component| {
        tet[..4]
            .iter()
            .map(|&node| fe.nodes[node as usize][component])
            .sum::<f64>()
            / 4.0
    })
}

fn tip_displacement(fe: &Tet10Mesh, displacement: &[f64], loaded: u32) -> f64 {
    let nodes: BTreeSet<_> = fe
        .faces
        .iter()
        .zip(&fe.face_ids)
        .filter(|(_, id)| **id == loaded)
        .flat_map(|(face, _)| face.iter().copied())
        .collect();
    -nodes
        .iter()
        .map(|&node| displacement[3 * node as usize + 2])
        .sum::<f64>()
        / nodes.len() as f64
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn zz_cantilever_refinement_reduces_tip_error() {
    let geometry = cuboid(100.0, 20.0, 20.0);
    let fixed = extreme_face(&geometry, 0, false);
    let loaded = extreme_face(&geometry, 0, true);
    let params = Params {
        h_global: 6.0,
        ..Params::default()
    };
    let linear = mesh(&geometry, &params, None, &mut |_, _| {}).unwrap();
    let initial_nodes = linear.nodes.len();
    let bvh = Bvh::new(&geometry.mesh);
    let fe = tet10(&linear, &geometry, &bvh);
    let (displacement, _) = solve_case(&geometry, &fe, fixed, loaded, [0.0, 0.0, -10.0]);
    let initial_tip = tip_displacement(&fe, &displacement, loaded);
    let (h, error) = indicator(&fe, &displacement, [2000.0, 0.3, 0.0], None, None);
    let largest = error
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .unwrap()
        .0;
    let largest_position = centroid(&fe, &fe.tets[largest]);
    assert!(
        largest_position[0] < 25.0,
        "largest error is at {largest_position:?}"
    );

    let (refined_linear, limited) =
        refine_mesh(&geometry, &fe, &h, &error, &params, &mut |_, _| {}).unwrap();
    assert!(!limited);
    let ratio = refined_linear.nodes.len() as f64 / initial_nodes as f64;
    assert!((1.5..=2.8).contains(&ratio), "corner node ratio {ratio}");
    let refined = tet10(&refined_linear, &geometry, &bvh);
    let (refined_displacement, _) =
        solve_case(&geometry, &refined, fixed, loaded, [0.0, 0.0, -10.0]);
    let refined_tip = tip_displacement(&refined, &refined_displacement, loaded);
    let elastic_modulus = 2000.0;
    let poisson_ratio = 0.3;
    let shear_modulus = elastic_modulus / (2.0 * (1.0 + poisson_ratio));
    let kappa = 10.0 * (1.0 + poisson_ratio) / (12.0 + 11.0 * poisson_ratio);
    let inertia = 20.0_f64.powi(4) / 12.0;
    let area = 20.0_f64.powi(2);
    let reference = 10.0 * 100.0_f64.powi(3) / (3.0 * elastic_modulus * inertia)
        + 10.0 * 100.0 / (kappa * shear_modulus * area);
    let before = (initial_tip - reference).abs() / reference;
    let after = (refined_tip - reference).abs() / reference;
    assert!(
        after < before,
        "tip error {before} did not decrease to {after}"
    );
    assert!(after < 0.05, "refined tip error {after} is not below 5%");
    eprintln!(
        "cantilever refinement: nodes {initial_nodes} -> {}, ratio {ratio:.4}, tip {initial_tip:.9} -> {refined_tip:.9} mm, Timoshenko error {:.4}% -> {:.4}%, max indicator at x={:.4}",
        refined_linear.nodes.len(),
        100.0 * before,
        100.0 * after,
        largest_position[0]
    );
}

#[ignore = "slow: more than 1 minute in release"]
#[test]
fn zz_bracket_refinement_is_local_and_converges() {
    let geometry = Geometry::from_mesh(parse(BRACKET).expect("valid bracket STL"));
    let axis = (0..3)
        .max_by(|&a, &b| {
            let extent = |axis| {
                geometry
                    .mesh
                    .vertices
                    .iter()
                    .map(|point| point[axis])
                    .fold(f64::NEG_INFINITY, f64::max)
                    - geometry
                        .mesh
                        .vertices
                        .iter()
                        .map(|point| point[axis])
                        .fold(f64::INFINITY, f64::min)
            };
            extent(a).total_cmp(&extent(b))
        })
        .unwrap();
    let fixed = extreme_face(&geometry, axis, false);
    let loaded = extreme_face(&geometry, axis, true);
    let mut force = [0.0; 3];
    force[axis] = 10.0;
    let params = Params {
        h_global: diagonal(&geometry),
        follow_curvature: true,
        ..Params::default()
    };
    let bvh = Bvh::new(&geometry.mesh);
    let mut linear = mesh(&geometry, &params, None, &mut |_, _| {}).unwrap();
    let mut fe = tet10(&linear, &geometry, &bvh);
    let mut corner_counts = vec![linear.nodes.len()];
    let mut sizes = Vec::new();
    let mut centers: Vec<Vec<Point>> = Vec::new();
    let mut maximum_stress = Vec::new();
    let mut stress_positions = Vec::new();

    for step in 0..3 {
        let (displacement, result) = solve_case(&geometry, &fe, fixed, loaded, force);
        let (h, error) = indicator(&fe, &displacement, [2000.0, 0.3, 0.0], None, None);
        centers.push(fe.tets.iter().map(|tet| centroid(&fe, tet)).collect());
        maximum_stress.push(result.max_von_mises);
        stress_positions.push(result.max_von_mises_at);
        sizes.push(h);
        if step == 2 {
            break;
        }
        let old_fe = fe;
        let old_sizes = sizes.last().unwrap();
        let (new_linear, limited) = refine_mesh(
            &geometry,
            &old_fe,
            old_sizes,
            &error,
            &params,
            &mut |_, _| {},
        )
        .unwrap();
        assert!(!limited);
        linear = new_linear;
        corner_counts.push(linear.nodes.len());
        fe = tet10(&linear, &geometry, &bvh);
    }

    let node_ratios = [
        corner_counts[1] as f64 / corner_counts[0] as f64,
        corner_counts[2] as f64 / corner_counts[1] as f64,
    ];
    assert!((1.5..=2.6).contains(&node_ratios[0]));
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let radius = 0.1 * diagonal(&geometry);
    let near_mean = |step: usize| {
        let near: Vec<_> = centers[step]
            .iter()
            .zip(&sizes[step])
            .filter(|(center, _)| {
                (0..3)
                    .map(|k| (center[k] - stress_positions[0][k]).powi(2))
                    .sum::<f64>()
                    .sqrt()
                    < radius
            })
            .map(|(_, &h)| h)
            .collect();
        assert!(!near.is_empty());
        mean(&near)
    };
    let global_before = mean(&sizes[0]);
    let global_after = mean(&sizes[1]);
    let local_before = near_mean(0);
    let local_after = near_mean(1);
    assert!(
        local_before - local_after > global_before - global_after,
        "local h reduction {} is not above global reduction {}",
        local_before - local_after,
        global_before - global_after
    );
    let first_change = (maximum_stress[1] - maximum_stress[0]).abs();
    let second_change = (maximum_stress[2] - maximum_stress[1]).abs();
    assert!(
        second_change < first_change,
        "stress change {first_change} then {second_change}"
    );
    eprintln!(
        "bracket refinement: nodes {corner_counts:?}, ratios {node_ratios:?}, near h {local_before:.6} -> {local_after:.6}, mean h {global_before:.6} -> {global_after:.6} -> {:.6}, max Mises {maximum_stress:?}, changes {first_change:.6} -> {second_change:.6}",
        mean(&sizes[2])
    );
}

#[test]
#[ignore = "run with --release"]
fn asset_meshes_stay_unchanged_through_two_refinements() {
    let cases = [
        (
            "bracket",
            BRACKET,
            [
                (15416, 9.540, 164.977),
                (36027, 15.015, 159.736),
                (88248, 12.238, 166.934),
            ],
        ),
        (
            "cube_ascii",
            CUBE,
            [
                (149, 15.709, 142.792),
                (370, 15.064, 153.931),
                (810, 16.147, 155.583),
            ],
        ),
        (
            "cylinder",
            CYLINDER,
            [
                (233, 15.993, 151.370),
                (458, 15.239, 155.421),
                (1033, 15.107, 156.580),
            ],
        ),
        (
            "teardrop",
            TEARDROP,
            [
                (725, 11.001, 155.862),
                (1591, 14.151, 155.039),
                (2799, 15.005, 156.642),
            ],
        ),
        (
            "thin_plate",
            THIN_PLATE,
            [
                (3952, 11.984, 155.486),
                (19714, 15.018, 163.228),
                (42844, 15.002, 157.596),
            ],
        ),
        (
            "wedge",
            WEDGE,
            [
                (96, 10.000, 161.155),
                (298, 10.000, 160.844),
                (738, 10.000, 159.450),
            ],
        ),
    ];
    for (name, bytes, expected) in cases {
        let geometry = Geometry::from_mesh(parse(bytes).unwrap());
        let bvh = Bvh::new(&geometry.mesh);
        let params = Params::default();
        let mut linear = mesh(&geometry, &params, None, &mut |_, _| {}).unwrap();
        for (level, (tets, min_dihedral, max_dihedral)) in expected.into_iter().enumerate() {
            let report = quality::report(&linear.nodes, &linear.tets);
            eprintln!(
                "{name} level {level}: {} nodes, {} tets, dihedral {:.6}..{:.6}, warnings {:?}",
                linear.nodes.len(),
                linear.tets.len(),
                report.min_dihedral,
                report.max_dihedral,
                linear.warnings
            );
            assert_eq!(linear.tets.len(), tets, "{name} level {level}");
            assert!(
                (report.min_dihedral - min_dihedral).abs() < 0.0005,
                "{name} level {level}: minimum {}",
                report.min_dihedral
            );
            assert!(
                (report.max_dihedral - max_dihedral).abs() < 0.0005,
                "{name} level {level}: maximum {}",
                report.max_dihedral
            );
            assert!(linear.warnings.is_empty(), "{name} level {level}");
            if level < 2 {
                let fe = tet10(&linear, &geometry, &bvh);
                let displacement = vec![0.0; 3 * fe.nodes.len()];
                let (h, error) = indicator(&fe, &displacement, [2000.0, 0.3, 0.0], None, None);
                (linear, _) =
                    refine_mesh(&geometry, &fe, &h, &error, &params, &mut |_, _| {}).unwrap();
            }
        }
    }
}
