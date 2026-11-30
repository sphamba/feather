use std::collections::BTreeMap;
use std::time::Instant;

use feather_core::fem::element::{det3, tet10_det_j};
use feather_core::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS, TRI6_POINTS};
use feather_core::fem::shape::tet10_derivatives;
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::layer::{LayerMesh, layer};
use feather_core::mesh::tet10::tet10;
use feather_core::mesh::{Params, Point, TetMesh, boundary_triangles, mesh};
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

fn prism_derivatives([xi, eta, z]: [f64; 3]) -> [[f64; 3]; 15] {
    let c = [1.0 - xi - eta, xi, eta];
    let dc = [[-1.0, 1.0, 0.0], [-1.0, 0.0, 1.0]];
    let h = [(1.0 - z) / 2.0, (1.0 + z) / 2.0];
    let dh = [-0.5, 0.5];
    let v = 1.0 - z * z;
    let mut d = [[0.0; 3]; 15];
    for side in 0..2 {
        for i in 0..3 {
            let a = c[i] * (2.0 * c[i] - 1.0);
            for q in 0..2 {
                d[3 * side + i][q] = dc[q][i] * ((4.0 * c[i] - 1.0) * h[side] - v / 2.0);
            }
            d[3 * side + i][2] = a * dh[side] + c[i] * z;
        }
        let middle = [4.0 * c[0] * c[1], 4.0 * c[1] * c[2], 4.0 * c[2] * c[0]];
        let dm = [
            [4.0 * (c[0] - c[1]), -4.0 * c[1]],
            [4.0 * c[2], 4.0 * c[1]],
            [-4.0 * c[2], 4.0 * (c[0] - c[2])],
        ];
        for i in 0..3 {
            for q in 0..2 {
                d[6 + 3 * side + i][q] = dm[i][q] * h[side];
            }
            d[6 + 3 * side + i][2] = middle[i] * dh[side];
        }
    }
    for i in 0..3 {
        for q in 0..2 {
            d[12 + i][q] = dc[q][i] * v;
        }
        d[12 + i][2] = -2.0 * c[i] * z;
    }
    d
}

fn prism_det_j(points: &[Point; 15], natural: [f64; 3]) -> f64 {
    let mut j = [[0.0; 3]; 3];
    for (point, derivative) in points.iter().zip(prism_derivatives(natural)) {
        for physical in 0..3 {
            for coordinate in 0..3 {
                j[physical][coordinate] += point[physical] * derivative[coordinate];
            }
        }
    }
    -det3(j)
}

fn check_mesh(name: &str, geometry: &Geometry, linear: &TetMesh, mixed: &LayerMesh) {
    let unlayered = tet10(linear, geometry, &Bvh::new(&geometry.mesh));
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
        (total - part_volume).abs() < 1e-6 * part_volume,
        "{name}: {total} + 0 != {part_volume}"
    );
    assert!(mixed.core_volume >= 0.0 && mixed.wall_volume >= 0.0);
    assert!(mixed.prisms.len() <= linear.boundary_face_ids.len());
    assert_eq!(mixed.faces.len(), linear.boundary_face_ids.len());
    assert_eq!(mixed.face_ids, linear.boundary_face_ids);
    assert_eq!(mixed.raw_tets.len(), mixed.tets.len());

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
    let quadrature: Vec<_> = [-0.7745966692414834, 0.0, 0.7745966692414834]
        .into_iter()
        .flat_map(|z| TRI6_POINTS.map(|p| [p[0], p[1], z]))
        .collect();
    for (cell, prism) in mixed.prisms.iter().enumerate() {
        let points = prism.map(|node| mixed.nodes[node as usize]);
        for natural in PRISM_NATURAL_NODES
            .into_iter()
            .chain(quadrature.iter().copied())
        {
            assert!(
                prism_det_j(&points, natural) > 0.0,
                "{name}: prism {cell} has nonpositive det J at {natural:?}"
            );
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
    let bvh = Bvh::new(&geometry.mesh);
    let start = Instant::now();
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let meshing = start.elapsed();
    let start = Instant::now();
    let mixed = layer(&linear, &geometry, &bvh, thickness)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    eprintln!(
        "{name}: {} tets, {} prisms, layering {:?}, total {:?}",
        mixed.tets.len(),
        mixed.prisms.len(),
        start.elapsed(),
        meshing + start.elapsed()
    );
    check_mesh(name, &geometry, &linear, &mixed);
    (geometry, mixed)
}

#[test]
fn cube_wall_volume_and_interfaces() {
    let (_, mixed) = run_asset(
        "cube",
        include_bytes!("../../../assets/cube_ascii.stl"),
        0.2,
    );
    let exact = 8.0 - 1.6_f64.powi(3);
    eprintln!("cube wall: {}, exact {exact}", mixed.wall_volume);
    assert!((mixed.wall_volume - exact).abs() <= 0.05 * exact);
}

#[test]
fn cylinder_wall_volume_and_interfaces() {
    let (_, mixed) = run_asset(
        "cylinder",
        include_bytes!("../../../assets/cylinder.stl"),
        0.1,
    );
    let exact = std::f64::consts::PI * (1.0 - 0.9_f64.powi(2) * 0.8);
    eprintln!("cylinder wall: {}, exact {exact}", mixed.wall_volume);
    assert!((mixed.wall_volume - exact).abs() <= 0.05 * exact);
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
fn thin_component_uses_tets_and_other_component_keeps_prisms() {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for (x, width, thickness) in [(0.0, 0.5, 0.02), (4.0, 2.0, 2.0)] {
        let first = vertices.len() as u32;
        vertices.extend([
            [x, 0.0, 0.0],
            [x + width, 0.0, 0.0],
            [x + width, width, 0.0],
            [x, width, 0.0],
            [x, 0.0, thickness],
            [x + width, 0.0, thickness],
            [x + width, width, thickness],
            [x, width, thickness],
        ]);
        triangles.extend(
            [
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
            ]
            .map(|face| face.map(|node| first + node)),
        );
    }
    let geometry = Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    });
    let bvh = Bvh::new(&geometry.mesh);
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let mixed = layer(&linear, &geometry, &bvh, 0.4).expect("tet layer fallback");
    check_mesh("thin component", &geometry, &linear, &mixed);
    let thick_prisms = boundary_triangles(&linear.tets)
        .iter()
        .filter(|face| {
            face.iter()
                .map(|&node| linear.nodes[node as usize][0])
                .sum::<f64>()
                > 9.0
        })
        .count();
    assert_eq!(mixed.prisms.len(), thick_prisms);
    assert!(thick_prisms > 0);
    assert_eq!(
        mixed
            .warnings
            .iter()
            .filter(|warning| warning.contains("tet layer fallback"))
            .count(),
        1
    );
    assert!(mixed.warnings.iter().any(|warning| {
        warning.contains("Surface component") && warning.contains("tet layer fallback")
    }));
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
    let bvh = Bvh::new(&geometry.mesh);
    let start = Instant::now();
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let mixed = layer(&linear, &geometry, &bvh, 0.4).expect("thin rib layer");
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
