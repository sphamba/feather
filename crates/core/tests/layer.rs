use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use feather_core::fem::element::{det3, tet10_det_j};
use feather_core::fem::prism::penta15_det_j;
use feather_core::fem::quadrature::{PENTA15_POINTS, TET10_POINTS, TET10_WEIGHTS};
use feather_core::fem::shape::tet10_derivatives;
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::layer::{LayerMesh, layered_mesh};
use feather_core::mesh::refine::{Refined, separate_features};
use feather_core::mesh::tet10::tet10;
use feather_core::mesh::{Lock, Params, TetMesh, mesh, volume};
use feather_core::stl::{Mesh, parse};

const TET_NATURAL_NODES: [[f64; 3]; 10] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.5, 0.0, 0.0],
    [0.5, 0.5, 0.0],
    [0.0, 0.5, 0.0],
    [0.0, 0.0, 0.5],
    [0.5, 0.0, 0.5],
    [0.0, 0.5, 0.5],
];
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

fn reference_wall_volume(geometry: &Geometry, thickness: f64) -> (f64, f64) {
    let bvh = Bvh::new(&geometry.mesh);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in &geometry.mesh.vertices {
        for axis in 0..3 {
            lo[axis] = lo[axis].min(point[axis]);
            hi[axis] = hi[axis].max(point[axis]);
        }
    }
    let bounds_volume = (0..3).map(|axis| hi[axis] - lo[axis]).product::<f64>();
    let mut state = 1_u64;
    let mut random = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 11) as f64 / (1_u64 << 53) as f64
    };
    let mut samples = 0_u64;
    let mut hits = 0_u64;
    loop {
        for _ in 0..65536 {
            let point = [0, 1, 2].map(|axis| lo[axis] + random() * (hi[axis] - lo[axis]));
            samples += 1;
            if bvh.winding_number(&geometry.mesh, point) > 0.5
                && bvh.closest(&geometry.mesh, point).0 < thickness
            {
                hits += 1;
            }
        }
        let sampling_error = if hits == 0 {
            f64::INFINITY
        } else {
            ((samples - hits) as f64 / (samples as f64 * hits as f64)).sqrt()
        };
        if sampling_error < 0.01 {
            return (bounds_volume * hits as f64 / samples as f64, sampling_error);
        }
    }
}

fn check_mesh(name: &str, geometry: &Geometry, linear: &TetMesh, mixed: &LayerMesh) {
    assert!(!mixed.locks.contains(&Lock::Inner));
    let bvh = Bvh::new(&geometry.mesh);
    let unlayered = tet10(linear, geometry, &bvh);
    let part_volume: f64 = unlayered
        .tets
        .iter()
        .map(|tet| {
            let points = tet.map(|node| unlayered.nodes[node as usize]);
            TET10_POINTS
                .iter()
                .zip(TET10_WEIGHTS)
                .map(|(&natural, weight)| weight * tet10_det_j(&points, natural))
                .sum::<f64>()
        })
        .sum();
    let total = mixed.wall_volume + mixed.core_volume;
    assert!(
        (total - part_volume).abs() < 1e-3 * part_volume,
        "{name}: {total} + 0 != {part_volume}"
    );
    assert!(mixed.core_volume >= 0.0 && mixed.wall_volume >= 0.0);
    assert!(mixed.prisms.len() + mixed.pyramids.len() <= mixed.faces.len());
    assert_eq!(mixed.face_ids.len(), mixed.faces.len());
    assert_eq!(mixed.raw_tets.len(), mixed.tets.len());
    for (face, &id) in mixed.faces.iter().zip(&mixed.face_ids) {
        let center = [0, 1, 2].map(|axis| {
            face[..3]
                .iter()
                .map(|&node| mixed.nodes[node as usize][axis])
                .sum::<f64>()
                / 3.0
        });
        assert_eq!(
            id,
            geometry.triangle_face[bvh.closest(&geometry.mesh, center).2 as usize]
        );
    }
    for (index, tet) in mixed.tets.iter().enumerate() {
        let linear_tet = [0, 1, 2, 3].map(|node| mixed.nodes[tet[node] as usize]);
        assert!(
            volume(linear_tet) > 0.0,
            "{name}: tet {index} has non-positive linear volume"
        );
    }

    for (cell, tet) in mixed.tets.iter().enumerate() {
        let points = tet.map(|node| mixed.nodes[node as usize]);
        for natural in TET_NATURAL_NODES.into_iter().chain(TET10_POINTS) {
            let derivatives = points
                .iter()
                .zip(tet10_derivatives(natural[0], natural[1], natural[2]));
            let mut j = [[0.0; 3]; 3];
            for (point, derivative) in derivatives {
                for physical in 0..3 {
                    for coordinate in 0..3 {
                        j[physical][coordinate] += point[physical] * derivative[coordinate];
                    }
                }
            }
            assert!(det3(j) > 0.0, "{name}: tet {cell} has nonpositive det J");
        }
    }
    for (cell, prism) in mixed.prisms.iter().enumerate() {
        let points = prism.map(|node| mixed.nodes[node as usize]);
        let mut linear = points;
        for (index, &[a, b]) in PRISM_EDGES.iter().enumerate() {
            linear[6 + index] = [0, 1, 2].map(|axis| 0.5 * (points[a][axis] + points[b][axis]));
        }
        for natural in PRISM_NATURAL_NODES.into_iter().chain(PENTA15_POINTS) {
            assert!(
                penta15_det_j(&linear, natural) > 0.0,
                "{name}: prism {cell} has non-positive linear det J"
            );
        }
        for natural in PRISM_NATURAL_NODES.into_iter().chain(PENTA15_POINTS) {
            assert!(
                penta15_det_j(&points, natural) > 0.0,
                "{name}: prism {cell} has nonpositive det J at {natural:?}"
            );
        }
    }

    let mut prism_sides = BTreeSet::new();
    for prism in &mixed.prisms {
        for i in 0..3 {
            let next = (i + 1) % 3;
            let mut side = [
                prism[i],
                prism[next],
                prism[next + 3],
                prism[i + 3],
                prism[6 + i],
                prism[12 + next],
                prism[9 + i],
                prism[12 + i],
            ];
            side.sort_unstable();
            prism_sides.insert(side);
        }
    }
    let mut pyramid_bases = BTreeSet::new();
    for pyramid in &mixed.pyramids {
        let mut base = [
            pyramid[0], pyramid[1], pyramid[2], pyramid[3], pyramid[5], pyramid[6], pyramid[7],
            pyramid[8],
        ];
        base.sort_unstable();
        pyramid_bases.insert(base);
    }
    for pyramid in &mixed.pyramids {
        let mut base = [
            pyramid[0], pyramid[1], pyramid[2], pyramid[3], pyramid[5], pyramid[6], pyramid[7],
            pyramid[8],
        ];
        base.sort_unstable();
        assert!(
            prism_sides.contains(&base) || pyramid_bases.contains(&base),
            "{name}: unmatched pyramid base"
        );
        let smallest = (0..4).min_by_key(|&i| pyramid[i]).unwrap();
        let tets = if smallest % 2 == 0 {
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
        for tet in tets {
            assert!(volume(tet.map(|node| mixed.nodes[node as usize])) > 0.0);
        }
    }

    let mut faces: BTreeMap<[u32; 6], usize> = BTreeMap::new();
    let mut add = |face: [u32; 6]| {
        let mut key = face;
        key.sort_unstable();
        *faces.entry(key).or_default() += 1;
    };
    for tet in &mixed.tets {
        for face in [
            [tet[0], tet[2], tet[1], tet[6], tet[5], tet[4]],
            [tet[0], tet[1], tet[3], tet[4], tet[8], tet[7]],
            [tet[1], tet[2], tet[3], tet[5], tet[9], tet[8]],
            [tet[0], tet[3], tet[2], tet[7], tet[9], tet[6]],
        ] {
            add(face);
        }
    }
    for prism in &mixed.prisms {
        add([prism[0], prism[1], prism[2], prism[6], prism[7], prism[8]]);
        add([prism[3], prism[4], prism[5], prism[9], prism[10], prism[11]]);
    }
    for pyramid in &mixed.pyramids {
        for face in [
            [
                pyramid[0],
                pyramid[1],
                pyramid[4],
                pyramid[5],
                pyramid[10],
                pyramid[9],
            ],
            [
                pyramid[1],
                pyramid[2],
                pyramid[4],
                pyramid[6],
                pyramid[11],
                pyramid[10],
            ],
            [
                pyramid[2],
                pyramid[3],
                pyramid[4],
                pyramid[7],
                pyramid[12],
                pyramid[11],
            ],
            [
                pyramid[3],
                pyramid[0],
                pyramid[4],
                pyramid[8],
                pyramid[9],
                pyramid[12],
            ],
        ] {
            add(face);
        }
    }
    for (face, count) in faces {
        if !mixed.faces.iter().any(|outer| {
            let mut key = *outer;
            key.sort_unstable();
            key == face
        }) {
            assert_eq!(count, 2, "{name}: interior TRI6 {face:?} has {count} cells");
        }
    }
}

fn run_asset(name: &str, bytes: &[u8], thickness: f64) -> (Geometry, LayerMesh) {
    let geometry = Geometry::from_mesh(parse(bytes).unwrap());
    let start = Instant::now();
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let meshing = start.elapsed();
    let start = Instant::now();
    let mixed = layered_mesh(
        &geometry,
        &Params::default(),
        None,
        thickness,
        &mut |_, _| {},
    )
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    eprintln!(
        "{name}: {} nodes, {} tets, {} prisms, layering {:?}, total {:?}",
        mixed.nodes.len(),
        mixed.tets.len(),
        mixed.prisms.len(),
        start.elapsed(),
        meshing + start.elapsed()
    );
    check_mesh(name, &geometry, &linear, &mixed);
    (geometry, mixed)
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn app_assets_targets() {
    let assets = [
        (
            "teardrop",
            include_bytes!("../../../assets/teardrop.stl") as &[u8],
        ),
        (
            "bracket",
            include_bytes!("../../../assets/bracket.stl") as &[u8],
        ),
        (
            "cube",
            include_bytes!("../../../assets/cube_ascii.stl") as &[u8],
        ),
        (
            "cylinder",
            include_bytes!("../../../assets/cylinder.stl") as &[u8],
        ),
        (
            "thin_plate",
            include_bytes!("../../../assets/thin_plate.stl") as &[u8],
        ),
        (
            "wedge",
            include_bytes!("../../../assets/wedge.stl") as &[u8],
        ),
    ];
    let thickness = 1.2;
    eprintln!(
        "| Example | Mesh (s) | Layered (s) | Ratio | Wall (mm^3) | Reference (mm^3) | Error (%) | Sampling (%) | Prisms | Pyramids |"
    );
    for (name, bytes) in assets {
        let geometry = Geometry::from_mesh(parse(bytes).unwrap());
        let (mut mesh_time, mut layered_time, mut total, mut runs) =
            (f64::INFINITY, f64::INFINITY, 0.0, 0);
        let mixed = loop {
            let start = Instant::now();
            mesh(&geometry, &Params::default(), None, &mut |_, _| {})
                .unwrap_or_else(|error| panic!("{name} tets at default settings: {error}"));
            let middle = Instant::now();
            let mixed = layered_mesh(
                &geometry,
                &Params::default(),
                None,
                thickness,
                &mut |_, _| {},
            )
            .unwrap_or_else(|error| panic!("{name} at default settings: {error}"));
            mesh_time = mesh_time.min((middle - start).as_secs_f64());
            layered_time = layered_time.min(middle.elapsed().as_secs_f64());
            total += start.elapsed().as_secs_f64();
            runs += 1;
            if runs >= 3 && total >= 2.0 {
                break mixed;
            }
        };
        let ratio = layered_time / mesh_time;
        let (reference, sampling_error) = reference_wall_volume(&geometry, thickness);
        let error = 100.0 * (mixed.wall_volume - reference).abs() / reference;
        assert!(!mixed.tets.is_empty());
        assert_eq!(mixed.faces.len(), mixed.face_ids.len());
        eprintln!(
            "| {name} | {mesh_time:.3} | {layered_time:.3} | {ratio:.3} | {:.3} | {reference:.3} | {error:.3} | {:.3} | {} | {} |",
            mixed.wall_volume,
            100.0 * sampling_error,
            mixed.prisms.len(),
            mixed.pyramids.len()
        );
        assert!(ratio <= 2.0, "{name}: layered / mesh time ratio {ratio}");
        assert!(error <= 5.0, "{name}: wall volume error {error} %");
    }
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn teardrop_keeps_its_wall_at_default_size() {
    let (geometry, mixed) = run_asset(
        "teardrop",
        include_bytes!("../../../assets/teardrop.stl"),
        1.2,
    );
    let (reference, _) = reference_wall_volume(&geometry, 1.2);
    assert!(!mixed.prisms.is_empty());
    assert!((mixed.wall_volume - reference).abs() <= 0.05 * reference);
}

#[test]
fn cube_wall_volume_and_interfaces() {
    let (_, mixed) = run_asset("cube", include_bytes!("data/cube_ascii.stl"), 0.2);
    let exact = 8.0 - 1.6_f64.powi(3);
    eprintln!("cube wall: {}, exact {exact}", mixed.wall_volume);
    assert!((mixed.wall_volume - exact).abs() <= 0.05 * exact);
    assert!((mixed.core_volume - 1.6_f64.powi(3)).abs() <= 0.05 * 1.6_f64.powi(3));
    assert!(mixed.pyramids.is_empty());
}

#[test]
fn cylinder_wall_volume_and_interfaces() {
    let (_, mixed) = run_asset("cylinder", include_bytes!("data/cylinder.stl"), 0.1);
    let exact = std::f64::consts::PI * (1.0 - 0.9_f64.powi(2) * 0.8);
    eprintln!("cylinder wall: {}, exact {exact}", mixed.wall_volume);
    assert!((mixed.wall_volume - exact).abs() <= 0.05 * exact);
    let mut side_prisms = 0;
    for prism in &mixed.prisms {
        if !prism[..6].iter().all(|&node| {
            let z = mixed.nodes[node as usize][2];
            z > 0.01 && z < 0.99
        }) {
            continue;
        }
        for i in 0..3 {
            let outer = mixed.nodes[prism[i] as usize];
            let inner = mixed.nodes[prism[i + 3] as usize];
            let radial = (0..2)
                .map(|axis| (outer[axis] - inner[axis]).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!(
                (radial - 0.1).abs() < 0.05 * 0.1,
                "radial wall height {radial}"
            );
            side_prisms += 1;
        }
    }
    assert!(side_prisms > 0);
}

#[test]
fn bracket_layer_is_conforming() {
    run_asset(
        "bracket",
        include_bytes!("../../../assets/bracket.stl"),
        0.2,
    );
}

#[test]
fn thin_plate_layer_is_conforming() {
    run_asset(
        "thin_plate",
        include_bytes!("../../../assets/thin_plate.stl"),
        0.1,
    );
}

#[test]
fn narrow_slot_has_no_inner_triangle_intersections() {
    let xs = [0.0, 1.0, 1.3, 2.3];
    let ys = [0.0, 0.4, 2.0];
    let zs = [0.0, 2.0];
    let node = |x, y, z| (x + 4 * (y + 3 * z)) as u32;
    let mut vertices = Vec::new();
    for &z in &zs {
        for &y in &ys {
            for &x in &xs {
                vertices.push([x, y, z]);
            }
        }
    }
    let hex_tets = [
        [0, 1, 3, 7],
        [0, 3, 2, 7],
        [0, 2, 6, 7],
        [0, 6, 4, 7],
        [0, 4, 5, 7],
        [0, 5, 1, 7],
    ];
    let mut tets = Vec::new();
    for y in 0..2 {
        for x in 0..3 {
            if y == 1 && x == 1 {
                continue;
            }
            let hex = [
                node(x, y, 0),
                node(x + 1, y, 0),
                node(x, y + 1, 0),
                node(x + 1, y + 1, 0),
                node(x, y, 1),
                node(x + 1, y, 1),
                node(x, y + 1, 1),
                node(x + 1, y + 1, 1),
            ];
            tets.extend(hex_tets.iter().map(|tet| tet.map(|local| hex[local])));
        }
    }
    let triangles = feather_core::mesh::boundary_triangles(&tets);
    let linear = TetMesh {
        nodes: vertices.clone(),
        locks: vec![Lock::Free; vertices.len()],
        tets,
        boundary_face_ids: vec![0; triangles.len()],
        warnings: Vec::new(),
        passes: 1,
        conflict_counts: Default::default(),
    };
    let geometry = Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    });
    let mixed = layered_mesh(&geometry, &Params::default(), None, 0.4, &mut |_, _| {})
        .expect("narrow slot wall");
    check_mesh("narrow slot", &geometry, &linear, &mixed);
    let inner = Mesh {
        vertices: mixed.nodes.clone(),
        triangles: mixed
            .prisms
            .iter()
            .map(|prism| [prism[3], prism[4], prism[5]])
            .collect(),
    };
    let bvh = Bvh::new(&inner);
    for (index, triangle) in inner.triangles.iter().enumerate() {
        for i in 0..3 {
            for (_, other) in bvh.segment_hits(
                &inner,
                inner.vertices[triangle[i] as usize],
                inner.vertices[triangle[(i + 1) % 3] as usize],
            ) {
                let other = inner.triangles[other as usize];
                assert!(
                    other.iter().any(|node| triangle.contains(node)),
                    "inner triangles {index} and {other:?} intersect"
                );
            }
        }
    }
}

#[test]
fn thin_rib_is_fully_raw() {
    let nodes = [
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 4.0, 0.0],
        [0.0, 4.0, 0.0],
        [0.0, 0.0, 0.6],
        [4.0, 0.0, 0.6],
        [4.0, 4.0, 0.6],
        [0.0, 4.0, 0.6],
    ];
    let triangles = vec![
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    let geometry = Geometry::from_mesh(Mesh {
        vertices: nodes.into(),
        triangles,
    });
    let start = Instant::now();
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let mixed = layered_mesh(&geometry, &Params::default(), None, 0.4, &mut |_, _| {})
        .expect("thin rib layer");
    eprintln!(
        "thin rib: {} raw tets, {} prisms, {:?}",
        mixed.raw_tets.iter().filter(|&&raw| raw).count(),
        mixed.prisms.len(),
        start.elapsed()
    );
    check_mesh("thin rib", &geometry, &linear, &mixed);
    assert!(mixed.raw_tets.iter().all(|&raw| raw));
    assert!(mixed.core_volume <= 1e-10 * mixed.wall_volume);
}

/// Counts the outer surface triangles and open feature edges that join features without a common face.
fn surface_conflicts(geometry: &Geometry, mixed: &LayerMesh) -> usize {
    let mut surface = Refined {
        nodes: mixed.nodes.clone(),
        locks: mixed.locks.clone(),
        tets: Vec::new(),
        boundary: mixed
            .faces
            .iter()
            .map(|face| [face[0], face[1], face[2]])
            .collect(),
        face_ids: mixed.face_ids.clone(),
        warnings: Vec::new(),
        interior_inserted: 0,
        surface_inserted: 0,
    };
    let report = separate_features(&mut surface, geometry, 0);
    report.invalid_boundary_triangles + report.missing_open_edges
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn layered_outer_surface_separates_features() {
    let failed: Vec<_> = [
        (
            "teardrop",
            include_bytes!("../../../assets/teardrop.stl") as &[u8],
        ),
        ("bracket", include_bytes!("../../../assets/bracket.stl")),
        ("cube", include_bytes!("../../../assets/cube_ascii.stl")),
        ("cylinder", include_bytes!("../../../assets/cylinder.stl")),
        (
            "thin_plate",
            include_bytes!("../../../assets/thin_plate.stl"),
        ),
        ("wedge", include_bytes!("../../../assets/wedge.stl")),
    ]
    .into_iter()
    .filter_map(|(name, bytes)| {
        let geometry = Geometry::from_mesh(parse(bytes).unwrap());
        let mixed = layered_mesh(&geometry, &Params::default(), None, 1.2, &mut |_, _| {})
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let conflicts = surface_conflicts(&geometry, &mixed);
        (conflicts > 0).then_some((name, conflicts))
    })
    .collect();
    assert!(failed.is_empty(), "outer surface conflicts: {failed:?}");
}
