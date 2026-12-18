use feather_core::geometry::Geometry;
use feather_core::io::stl::Mesh;
use feather_core::mesh::quality::report;
use feather_core::mesh::{Constraints, Lock, Params, Point, TetMesh, boundary_triangles, mesh};

const LENGTH: f64 = 20.0;

/// A plane, a round of radius 0.2 with 4 uneven facets that turns 35°, and a second plane, on a
/// prism of length 20 along z.
fn part() -> Geometry {
    let turn = 35_f64.to_radians();
    let mut profile = vec![[0.0, 0.0], [10.0, 0.0]];
    let mut angle = 0.0;
    for step in [0.15, 0.35, 0.2, 0.3] {
        angle += step * turn;
        profile.push([10.0 + 0.2 * angle.sin(), 0.2 * (1.0 - angle.cos())]);
    }
    let [x, y] = *profile.last().unwrap();
    let end = [x + 10.0 * turn.cos(), y + 10.0 * turn.sin()];
    profile.extend([end, [end[0], 8.0], [0.0, 8.0]]);
    let n = profile.len() as u32;
    let mut vertices: Vec<Point> = [0.0, LENGTH]
        .iter()
        .flat_map(|&z| profile.iter().map(move |p| [p[0], p[1], z]))
        .collect();
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        triangles.extend([[i, j, n + j], [i, n + j, n + i]]);
    }
    let centre = [0, 1].map(|k| profile.iter().map(|p| p[k]).sum::<f64>() / n as f64);
    for (z, top) in [(0.0, false), (LENGTH, true)] {
        let c = vertices.len() as u32;
        vertices.push([centre[0], centre[1], z]);
        let offset = if top { n } else { 0 };
        for i in 0..n {
            let (a, b) = (offset + i, offset + (i + 1) % n);
            triangles.push(if top { [c, a, b] } else { [c, b, a] });
        }
    }
    Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    })
}

fn round(geometry: &Geometry) -> u32 {
    (0..geometry.faces.len() as u32)
        .find(|&f| {
            let face = &geometry.faces[f as usize];
            face.triangles.len() == 8
        })
        .unwrap()
}

fn tangent(geometry: &Geometry) -> Vec<u32> {
    let tangent = geometry.tangent_edges();
    (0..geometry.edges.len() as u32)
        .filter(|&e| tangent[e as usize])
        .collect()
}

fn area(p: [Point; 3]) -> f64 {
    let (u, v) = (
        [0, 1, 2].map(|k| p[1][k] - p[0][k]),
        [0, 1, 2].map(|k| p[2][k] - p[0][k]),
    );
    let c = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() / 2.0
}

fn face_area(mesh: &TetMesh, face: u32) -> f64 {
    boundary_triangles(&mesh.tets)
        .iter()
        .zip(&mesh.boundary_face_ids)
        .filter(|&(_, &id)| id == face)
        .map(|(t, _)| area(t.map(|v| mesh.nodes[v as usize])))
        .sum()
}

fn mesh_with(geometry: &Geometry, edges: Vec<u32>) -> TetMesh {
    let params = Params {
        constraints: Constraints {
            edges,
            ..Constraints::default()
        },
        ..Params::default()
    };
    let mesh = mesh(geometry, &params, None, &mut |_, _| {}).unwrap();
    let dihedral = report(&mesh.nodes, &mesh.tets).min_dihedral;
    println!(
        "{} nodes, {} tetrahedra, minimum dihedral {dihedral:.2}°",
        mesh.nodes.len(),
        mesh.tets.len()
    );
    assert_eq!(
        mesh.boundary_face_ids.len(),
        boundary_triangles(&mesh.tets).len()
    );
    assert!(
        mesh.boundary_face_ids
            .iter()
            .all(|&f| (f as usize) < geometry.faces.len())
    );
    mesh
}

#[test]
fn narrow_tangent_round_meshes_across() {
    let geometry = part();
    assert_eq!(geometry.faces.len(), 8);
    assert_eq!(tangent(&geometry).len(), 2);
    let mesh = mesh_with(&geometry, Vec::new());
    assert!(mesh.warnings.is_empty(), "{:?}", mesh.warnings);
    assert!(report(&mesh.nodes, &mesh.tets).min_dihedral > 10.0);
    assert!(mesh.nodes.len() < 100, "{}", mesh.nodes.len());
}

#[test]
fn load_on_the_round_keeps_its_boundary() {
    let geometry = part();
    let round = round(&geometry);
    let stl: f64 = geometry.faces[round as usize]
        .triangles
        .iter()
        .map(|&t| {
            area(geometry.mesh.triangles[t as usize].map(|v| geometry.mesh.vertices[v as usize]))
        })
        .sum();
    let mesh = mesh_with(&geometry, tangent(&geometry));
    let meshed = face_area(&mesh, round);
    assert!((meshed - stl).abs() < 0.01 * stl, "{meshed} {stl}");
}

#[test]
fn support_on_a_tangent_edge_keeps_it() {
    let geometry = part();
    let edge = tangent(&geometry)[0];
    let mesh = mesh_with(&geometry, vec![edge]);
    let on_edge = |v: u32| match mesh.locks[v as usize] {
        Lock::Edge(e) => e == edge,
        Lock::Corner(c) => {
            let point = geometry.vertices[c as usize].point;
            let points = &geometry.edges[edge as usize].points;
            points.first() == Some(&point) || points.last() == Some(&point)
        }
        _ => false,
    };
    let mut segments: Vec<(u32, u32)> = boundary_triangles(&mesh.tets)
        .iter()
        .flat_map(|t| [0, 1, 2].map(|k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]))))
        .filter(|&(a, b)| on_edge(a) && on_edge(b))
        .collect();
    segments.sort_unstable();
    segments.dedup();
    let length: f64 = segments
        .iter()
        .map(|&(a, b)| {
            let d = [0, 1, 2].map(|k| mesh.nodes[a as usize][k] - mesh.nodes[b as usize][k]);
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        })
        .sum();
    assert!((length - LENGTH).abs() < 1e-6, "{length}");
}
