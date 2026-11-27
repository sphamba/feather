use feather_core::fem::element::tet10_det_j;
use feather_core::fem::quadrature::{TET10_POINTS, TET10_WEIGHTS};
use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::mesh::quality::report;
use feather_core::mesh::tet10::tet10;
use feather_core::mesh::{Lock, Params, mesh};
use feather_core::stl::parse;

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

#[test]
fn cylinder_curved_volume() {
    let geometry =
        Geometry::from_mesh(parse(include_bytes!("../../../assets/cylinder.stl")).unwrap());
    let linear = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).unwrap();
    let bvh = Bvh::new(&geometry.mesh);
    let quadratic = tet10(&linear, &geometry, &bvh);

    let tet4_volume = report(&linear.nodes, &linear.tets).volume;
    let mut tet10_volume = 0.0;
    for (index, tet) in quadratic.tets.iter().enumerate() {
        let points = tet.map(|node| quadratic.nodes[node as usize]);
        for (&natural, &weight) in TET10_POINTS.iter().zip(&TET10_WEIGHTS) {
            let det_j = tet10_det_j(&points, natural);
            assert!(det_j > 0.0, "tet {index} has detJ {det_j} at {natural:?}");
            tet10_volume += weight * det_j;
        }
    }

    let exact_volume: f64 = geometry
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|v| geometry.mesh.vertices[v as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum();
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for point in &geometry.mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(point[k]);
            hi[k] = hi[k].max(point[k]);
        }
    }
    let extents = [0, 1, 2].map(|k| hi[k] - lo[k]);
    let tet4_error = (tet4_volume - exact_volume).abs();
    let tet10_error = (tet10_volume - exact_volume).abs();
    eprintln!(
        "cylinder: TET4 {} nodes, {} tets, volume {tet4_volume}, error {tet4_error}; TET10 {} nodes, {} tets, volume {tet10_volume}, error {tet10_error}; exact {exact_volume}",
        linear.nodes.len(),
        linear.tets.len(),
        quadratic.nodes.len(),
        quadratic.tets.len()
    );
    assert!(
        tet10_error < 2e-3 * exact_volume && tet10_error < tet4_error,
        "TET10 error {tet10_error} is not less than TET4 error {tet4_error}"
    );

    let diagonal = extents.iter().map(|x| x * x).sum::<f64>().sqrt();
    for tet in &quadratic.tets {
        for (local, [a, b]) in EDGES.iter().enumerate() {
            let node = tet[local + 4];
            let point = quadratic.nodes[node as usize];
            let midpoint = [0, 1, 2].map(|k| {
                0.5 * (quadratic.nodes[tet[*a] as usize][k] + quadratic.nodes[tet[*b] as usize][k])
            });
            if matches!(quadratic.locks[node as usize], Lock::Face(_)) && point != midpoint {
                let distance = bvh.closest(&geometry.mesh, point).0;
                assert!(
                    distance < 1e-9 * diagonal,
                    "mid node {node} is {distance} from the STL surface"
                );
            }
        }
    }
}
