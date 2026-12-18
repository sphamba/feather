use std::collections::BTreeSet;

use feather_core::geometry::Geometry;
use feather_core::geometry::bvh::Bvh;
use feather_core::io::stl::{Mesh, parse};
use feather_core::mesh::delaunay::mesher;
use feather_core::mesh::surface::SurfaceMesh;
use feather_core::mesh::surface::features::FeatureError;
use feather_core::mesh::volume;
use feather_core::mesh::{Lock, Params, Point, boundary_triangles};

const CUBE: &[u8] = include_bytes!("../data/cube_ascii.stl");

fn point_key(point: Point) -> [u64; 3] {
    point.map(f64::to_bits)
}

fn triangle_keys(nodes: &[Point], triangles: &[[u32; 3]]) -> BTreeSet<[[u64; 3]; 3]> {
    triangles
        .iter()
        .map(|triangle| {
            let mut key = triangle.map(|node| point_key(nodes[node as usize]));
            key.sort_unstable();
            key
        })
        .collect()
}

fn node_keys(nodes: &[Point]) -> BTreeSet<[u64; 3]> {
    nodes.iter().copied().map(point_key).collect()
}

fn frozen_surface(geometry: &Geometry) -> SurfaceMesh {
    SurfaceMesh {
        nodes: geometry.mesh.vertices.clone(),
        locks: vec![Lock::Inner; geometry.mesh.vertices.len()],
        triangles: geometry.mesh.triangles.clone(),
        face_ids: geometry.triangle_face.clone(),
    }
}

fn octahedron() -> Geometry {
    Geometry::from_mesh(Mesh {
        vertices: vec![
            [1.02, 0.0, 0.0],
            [-0.97, 0.0, 0.0],
            [0.0, 1.01, 0.0],
            [0.0, -1.03, 0.0],
            [0.0, 0.0, 0.98],
            [0.0, 0.0, -1.02],
        ],
        triangles: vec![
            [4, 0, 2],
            [4, 2, 1],
            [4, 1, 3],
            [4, 3, 0],
            [5, 2, 0],
            [5, 1, 2],
            [5, 3, 1],
            [5, 0, 3],
        ],
    })
}

#[test]
fn frozen_boundary_survives_all_core_steps() {
    let geometry = octahedron();
    let bvh = Bvh::new(&geometry.mesh);
    let surface = frozen_surface(&geometry);
    let before_nodes = node_keys(&surface.nodes);
    let before_triangles = triangle_keys(&surface.nodes, &surface.triangles);

    let mesh =
        mesher::core(surface, &geometry, &bvh, |_| 0.2, &Params::default()).expect("frozen core");

    let inner: Vec<_> = mesh
        .nodes
        .iter()
        .zip(&mesh.locks)
        .filter(|(_, lock)| **lock == Lock::Inner)
        .map(|(&point, _)| point)
        .collect();
    assert_eq!(inner.len(), before_nodes.len());
    assert_eq!(node_keys(&inner), before_nodes);
    let boundary = boundary_triangles(&mesh.tets);
    assert_eq!(triangle_keys(&mesh.nodes, &boundary), before_triangles);
    assert_eq!(mesh.boundary_face_ids.len(), before_triangles.len());

    for (&point, &lock) in mesh.nodes.iter().zip(&mesh.locks) {
        if !before_nodes.contains(&point_key(point)) {
            assert_eq!(lock, Lock::Free);
            assert!(bvh.closest(&geometry.mesh, point).0 > 0.0);
        }
    }
    for tet in &mesh.tets {
        assert!(volume(tet.map(|node| mesh.nodes[node as usize])) > 0.0);
    }
}

#[test]
fn unrecoverable_frozen_boundary_is_an_error() {
    let geometry = Geometry::from_mesh(parse(CUBE).unwrap());
    let bvh = Bvh::new(&geometry.mesh);
    let mut surface = frozen_surface(&geometry);
    let triangle = surface.triangles[0].map(|node| surface.nodes[node as usize]);
    surface
        .nodes
        .push([0, 1, 2].map(|axis| triangle.iter().map(|point| point[axis]).sum::<f64>() / 3.0));
    surface.locks.push(Lock::Inner);

    let error = match mesher::core(surface, &geometry, &bvh, |_| 1.0, &Params::default()) {
        Err(error) => error,
        Ok(_) => panic!("an unsplit face with a coplanar input node was accepted"),
    };
    let FeatureError::UnrecoveredInner {
        missing_edges,
        missing_faces,
    } = error
    else {
        panic!("wrong error: {error}");
    };
    assert!(missing_edges + missing_faces > 0);
    assert!(error.to_string().contains("Frozen inner boundary recovery"));
}
