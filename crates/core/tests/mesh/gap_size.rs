use crate::common;
use common::layered_mesh;
use feather_core::geometry::Geometry;
use feather_core::io::stl::Mesh;
use feather_core::mesh::layer::LayerMesh;
use feather_core::mesh::{Params, Point, boundary_triangles, mesh};

/// Box cells of the grid `xs` x `ys` x `zs` for which `solid` is true.
fn cells(
    xs: &[f64],
    ys: &[f64],
    zs: &[f64],
    solid: impl Fn(usize, usize, usize) -> bool,
) -> Geometry {
    let (nx, ny) = (xs.len(), ys.len());
    let node = |x: usize, y: usize, z: usize| (x + nx * (y + ny * z)) as u32;
    let vertices = zs
        .iter()
        .flat_map(|&z| {
            ys.iter()
                .flat_map(move |&y| xs.iter().map(move |&x| [x, y, z]))
        })
        .collect();
    let mut tets = Vec::new();
    for z in 0..zs.len() - 1 {
        for y in 0..ny - 1 {
            for x in (0..nx - 1).filter(|&x| solid(x, y, z)) {
                let hex =
                    [0, 1, 2, 3, 4, 5, 6, 7].map(|k| node(x + k % 2, y + k / 2 % 2, z + k / 4));
                for tet in [
                    [0, 1, 3, 7],
                    [0, 3, 2, 7],
                    [0, 2, 6, 7],
                    [0, 6, 4, 7],
                    [0, 4, 5, 7],
                    [0, 5, 1, 7],
                ] {
                    tets.push(tet.map(|local| hex[local]));
                }
            }
        }
    }
    let triangles = boundary_triangles(&tets);
    Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    })
}

fn layered_faces(mesh: &LayerMesh) -> Vec<[u32; 3]> {
    mesh.faces
        .iter()
        .map(|face| [face[0], face[1], face[2]])
        .collect()
}

/// Mean boundary edge length of the triangles whose center satisfies `on`.
fn mean_edge(nodes: &[Point], tets: &[[u32; 4]], on: impl Fn(Point) -> bool) -> f64 {
    mean_face_edge(nodes, &boundary_triangles(tets), on)
}

fn mean_face_edge(nodes: &[Point], faces: &[[u32; 3]], on: impl Fn(Point) -> bool) -> f64 {
    let (mut sum, mut count) = (0.0, 0);
    for &tri in faces {
        let p = tri.map(|v| nodes[v as usize]);
        if on([0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0)) {
            for i in 0..3 {
                let d = [0, 1, 2].map(|k| p[i][k] - p[(i + 1) % 3][k]);
                sum += (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                count += 1;
            }
        }
    }
    assert!(count > 0);
    sum / count as f64
}

fn assert_close(name: &str, a: f64, b: f64) {
    assert!(
        a.max(b) / a.min(b) <= 1.5,
        "{name}: mean edge lengths {a} and {b}"
    );
}

#[test]
fn slot_between_thick_branches_keeps_the_branch_size() {
    let geometry = cells(
        &[0.0, 10.0, 10.5, 20.5],
        &[0.0, 10.0],
        &[0.0, 10.0, 50.0],
        |x, _, z| z == 0 || x != 1,
    );
    let params = Params {
        h_global: 5.0,
        ..Params::default()
    };
    let tet = mesh(&geometry, &params, None, &mut |_, _| {}).expect("U mesh");
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let slot = mean_edge(&tet.nodes, &tet.tets, |c| {
        c[2] > 10.0 && (near(c[0], 10.0) || near(c[0], 10.5))
    });
    let outer = mean_edge(&tet.nodes, &tet.tets, |c| {
        c[2] > 10.0 && (near(c[0], 0.0) || near(c[0], 20.5))
    });
    assert_close("slot", slot, outer);
    let layered =
        layered_mesh(&geometry, &params, None, 1.2, &mut |_, _| {}).expect("U layered mesh");
    let faces = layered_faces(&layered);
    let slot = mean_face_edge(&layered.nodes, &faces, |c| {
        c[2] > 10.0 && (near(c[0], 10.0) || near(c[0], 10.5))
    });
    let outer = mean_face_edge(&layered.nodes, &faces, |c| {
        c[2] > 10.0 && (near(c[0], 0.0) || near(c[0], 20.5))
    });
    assert_close("layered slot", slot, outer);
}

#[test]
fn thin_fin_beside_a_thick_block_keeps_the_block_size() {
    let geometry = cells(
        &[0.0, 20.0, 20.5, 21.5],
        &[0.0, 20.0],
        &[0.0, 20.0],
        |x, _, _| x != 1,
    );
    let tet = mesh(&geometry, &Params::default(), None, &mut |_, _| {}).expect("fin mesh");
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let facing = mean_edge(&tet.nodes, &tet.tets, |c| near(c[0], 20.0));
    let far = mean_edge(&tet.nodes, &tet.tets, |c| near(c[0], 0.0));
    assert_close("block", facing, far);
    let layered = layered_mesh(&geometry, &Params::default(), None, 1.2, &mut |_, _| {})
        .expect("fin layered mesh");
    let faces = layered_faces(&layered);
    let facing = mean_face_edge(&layered.nodes, &faces, |c| near(c[0], 20.0));
    let far = mean_face_edge(&layered.nodes, &faces, |c| near(c[0], 0.0));
    assert_close("layered block", facing, far);
}
