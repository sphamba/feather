use std::time::{Duration, Instant};

use crate::common;
use common::layered_mesh;
use feather_core::geometry::Geometry;
use feather_core::io::stl::{Mesh, parse};
use feather_core::mesh::Params;

fn cube() -> Geometry {
    Geometry::from_mesh(Mesh {
        vertices: [
            [0.0, 0.0, 0.0],
            [20.0, 0.0, 0.0],
            [0.0, 20.0, 0.0],
            [20.0, 20.0, 0.0],
            [0.0, 0.0, 20.0],
            [20.0, 0.0, 20.0],
            [0.0, 20.0, 20.0],
            [20.0, 20.0, 20.0],
        ]
        .to_vec(),
        triangles: vec![
            [0, 2, 1],
            [1, 2, 3],
            [4, 5, 6],
            [5, 7, 6],
            [0, 1, 4],
            [1, 5, 4],
            [2, 6, 3],
            [3, 6, 7],
            [0, 4, 2],
            [2, 4, 6],
            [1, 3, 5],
            [3, 7, 5],
        ],
    })
}

fn mesh_at_ui_defaults(geometry: &Geometry) -> feather_core::mesh::layer::LayerMesh {
    layered_mesh(geometry, &Params::default(), None, 1.2, &mut |_, _| {}).expect("UI default mesh")
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn bracket_at_ui_defaults_finishes() {
    let geometry = Geometry::from_mesh(
        parse(include_bytes!("../../../../assets/bracket.stl")).expect("valid bracket STL"),
    );
    let started = Instant::now();
    mesh_at_ui_defaults(&geometry);
    eprintln!("UI-default bracket meshing: {:?}", started.elapsed());
    assert!(started.elapsed() < Duration::from_secs(120));
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn cube_at_ui_defaults_has_no_feature_separation_warning() {
    let mesh = mesh_at_ui_defaults(&cube());
    assert!(
        mesh.warnings
            .iter()
            .all(|warning| !warning.starts_with("Feature separation stopped because")),
        "{:?}",
        mesh.warnings
    );
}
