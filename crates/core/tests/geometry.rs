use feather_core::geometry::Geometry;
use feather_core::stl::parse;

fn counts(bytes: &[u8]) -> (usize, usize, usize) {
    let g = Geometry::from_mesh(parse(bytes).unwrap());
    assert!(
        g.triangle_face
            .iter()
            .all(|&f| (f as usize) < g.faces.len())
    );
    (g.faces.len(), g.edges.len(), g.vertices.len())
}

#[test]
fn cube() {
    assert_eq!(
        counts(include_bytes!("../../../assets/cube_ascii.stl")),
        (6, 12, 8)
    );
}

#[test]
fn bracket() {
    assert_eq!(
        counts(include_bytes!("../../../assets/bracket.stl")),
        (19, 41, 20)
    );
}

#[test]
fn cylinder() {
    assert_eq!(
        counts(include_bytes!("../../../assets/cylinder.stl")),
        (3, 2, 0)
    );
}
