use std::time::{Duration, Instant};

use feather_core::mesh::{Point, delaunay::Delaunay, stuff::volume};
use robust::{Coord3D, insphere};

struct Lcg(u64);

impl Lcg {
    fn next_unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }
}

fn random_points(count: usize) -> Vec<Point> {
    let mut generator = Lcg(0x5eed);
    (0..count)
        .map(|_| std::array::from_fn(|_| generator.next_unit()))
        .collect()
}

fn coordinate(point: Point) -> Coord3D<f64> {
    Coord3D {
        x: point[0],
        y: point[1],
        z: point[2],
    }
}

fn check_delaunay(mesh: &Delaunay) {
    for (id, tet) in mesh.live_tets() {
        let points = tet.nodes.map(|node| mesh.nodes[node as usize]);
        assert!(
            volume(points) > 0.0,
            "live tetrahedron {id} has nonpositive orientation"
        );
        for neighbor in tet.neighbors.into_iter().flatten() {
            let other = mesh
                .tets
                .get(neighbor as usize)
                .unwrap_or_else(|| panic!("tetrahedron {id} has invalid neighbor {neighbor}"));
            assert!(
                !other.removed,
                "tetrahedron {id} has removed neighbor {neighbor}"
            );
            assert!(
                other.neighbors.contains(&Some(id)),
                "neighbor relation between {id} and {neighbor} is not symmetric"
            );
        }
    }

    for (id, tet) in mesh.live_tets().filter(|(_, tet)| {
        !tet.nodes
            .iter()
            .any(|&node| Delaunay::is_enclosing_node(node))
    }) {
        let mut vertices = tet.nodes.map(|node| coordinate(mesh.nodes[node as usize]));
        vertices.swap(0, 1);
        for (node, &point) in mesh.nodes.iter().enumerate().skip(4) {
            if tet.nodes.contains(&(node as u32)) {
                continue;
            }
            let result = insphere(
                vertices[0],
                vertices[1],
                vertices[2],
                vertices[3],
                coordinate(point),
            );
            assert!(
                result <= 0.0,
                "tetrahedron {id} has input node {node} inside its circumsphere: {result}"
            );
        }
    }
}

fn output_volume(mesh: &Delaunay) -> f64 {
    mesh.output_tets()
        .map(|tet| volume(tet.nodes.map(|node| mesh.nodes[node as usize])) / 6.0)
        .sum()
}

#[test]
fn random_points_form_a_valid_delaunay_tetrahedralization() {
    let points = random_points(80);
    let mut mesh = Delaunay::new([0.0; 3], [1.0; 3]);
    let ids = mesh.insert_all(&points);
    for (&id, &point) in ids.iter().zip(&points) {
        assert_eq!(mesh.nodes[id as usize], point);
    }
    assert_eq!(mesh.insert(points[0]), ids[0]);
    check_delaunay(&mesh);
}

#[test]
fn grid_points_form_a_valid_delaunay_tetrahedralization() {
    let points: Vec<_> = (0..3)
        .flat_map(|i| {
            (0..3).flat_map(move |j| {
                (0..3).map(move |k| [i as f64 / 2.0, j as f64 / 2.0, k as f64 / 2.0])
            })
        })
        .collect();
    let mut mesh = Delaunay::new([0.0; 3], [1.0; 3]);
    mesh.insert_all(&points);
    check_delaunay(&mesh);
    let total = output_volume(&mesh);
    assert!(
        (total - 1.0).abs() <= 1.0e-12,
        "grid output volume is {total}, expected 1"
    );
}

#[test]
fn cube_corners_form_a_valid_delaunay_tetrahedralization() {
    let points: Vec<_> = (0..8)
        .map(|i| std::array::from_fn(|k| if i & (1 << k) == 0 { 0.0 } else { 1.0 }))
        .collect();
    let mut mesh = Delaunay::new([0.0; 3], [1.0; 3]);
    mesh.insert_all(&points);
    check_delaunay(&mesh);
    let total = output_volume(&mesh);
    assert!(
        (total - 1.0).abs() <= 1.0e-12,
        "cube output volume is {total}, expected 1"
    );
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn large_random_insertion_takes_less_than_one_second() {
    const POINT_COUNT: usize = 100_000;
    let points = random_points(POINT_COUNT);
    let start = Instant::now();
    let mut mesh = Delaunay::new([0.0; 3], [1.0; 3]);
    mesh.insert_all(&points);
    let elapsed = start.elapsed();
    println!("Delaunay::new and insert_all for {POINT_COUNT} points took {elapsed:?}");
    assert!(
        elapsed < Duration::from_secs(1),
        "Delaunay insertion took {elapsed:?}, expected less than one second"
    );
}
