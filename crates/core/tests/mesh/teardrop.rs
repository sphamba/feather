use std::collections::{BTreeMap, BTreeSet};

use feather_core::fem::analysis::elastic::isotropic_d;
use feather_core::fem::assembly::BsrMatrix;
use feather_core::fem::model::loads::{Load, load_vector};
use feather_core::fem::model::supports::{Supports, projectors};
use feather_core::fem::{Faces, solve_linear};
use feather_core::geometry::bvh::Bvh;
use feather_core::geometry::simplify::simplify;
use feather_core::geometry::{FACE_ANGLE_DEG, Geometry};
use feather_core::io::stl::parse;
use feather_core::mesh::quality::report;
use feather_core::mesh::size::SizeField;
use feather_core::mesh::tet10::{Tet10Mesh, tet10};
use feather_core::mesh::{Lock, Params, Point, TetMesh, boundary_triangles, mesh};

/// The import gives 2 planes their own faces. Joined again to their tangent curved faces, the
/// faces touch themselves at a sharp edge.
fn geometry() -> Geometry {
    let split =
        Geometry::from_mesh(parse(include_bytes!("../../../../assets/teardrop.stl")).unwrap());
    let mut face = split.triangle_face.clone();
    let unit = |t: u32| {
        let n =
            point_normal(split.mesh.triangles[t as usize].map(|v| split.mesh.vertices[v as usize]));
        n.map(|c| c / n.iter().map(|c| c * c).sum::<f64>().sqrt())
    };
    for triangles in stl_edges(&split).values() {
        let &[a, b] = &triangles[..] else { continue };
        let (fa, fb) = (face[a as usize], face[b as usize]);
        if fa != fb
            && (0..3).map(|i| unit(a)[i] * unit(b)[i]).sum::<f64>()
                >= FACE_ANGLE_DEG.to_radians().cos()
        {
            face.iter_mut()
                .filter(|f| **f == fa.max(fb))
                .for_each(|f| *f = fa.min(fb));
        }
    }
    Geometry::from_faces(split.mesh, face)
}

fn point_normal(points: [Point; 3]) -> Point {
    let u = [0, 1, 2].map(|i| points[1][i] - points[0][i]);
    let v = [0, 1, 2].map(|i| points[2][i] - points[0][i]);
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

fn stl_edges(geometry: &Geometry) -> BTreeMap<(u32, u32), Vec<u32>> {
    let mut edges: BTreeMap<_, Vec<u32>> = BTreeMap::new();
    for (id, triangle) in geometry.mesh.triangles.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (triangle[i], triangle[(i + 1) % 3]);
            edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push(id as u32);
        }
    }
    edges
}

fn polyline_length(geometry: &Geometry, edge: usize) -> f64 {
    geometry.edges[edge]
        .points
        .windows(2)
        .map(|w| {
            let a = geometry.mesh.vertices[w[0] as usize];
            let b = geometry.mesh.vertices[w[1] as usize];
            (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
        })
        .sum()
}

#[test]
fn geometry_contains_sharp_edges_inside_faces() {
    let split =
        Geometry::from_mesh(parse(include_bytes!("../../../../assets/teardrop.stl")).unwrap());
    assert_eq!(
        (split.faces.len(), split.edges.len(), split.vertices.len()),
        (5, 8, 5)
    );
    let geometry = geometry();
    assert_eq!(geometry.mesh.triangles.len(), 174);
    assert_eq!(
        (
            geometry.faces.len(),
            geometry.edges.len(),
            geometry.vertices.len()
        ),
        (3, 4, 3)
    );
    feather_core::mesh::surface::features::check(&geometry).unwrap();

    let mut sharp_inside = 0;
    for (edge, triangles) in stl_edges(&geometry) {
        let &[a, b] = &triangles[..] else { continue };
        if geometry.triangle_face[a as usize] != geometry.triangle_face[b as usize] {
            continue;
        }
        let normals = [a, b].map(|triangle| {
            point_normal(
                geometry.mesh.triangles[triangle as usize]
                    .map(|node| geometry.mesh.vertices[node as usize]),
            )
        });
        let cosine = (0..3).map(|i| normals[0][i] * normals[1][i]).sum::<f64>()
            / normals
                .map(|n| n.iter().map(|x| x * x).sum::<f64>().sqrt())
                .into_iter()
                .product::<f64>();
        if cosine < FACE_ANGLE_DEG.to_radians().cos() {
            sharp_inside += 1;
            assert!(geometry.edges.iter().any(|feature| {
                feature
                    .points
                    .windows(2)
                    .any(|w| (w[0].min(w[1]), w[0].max(w[1])) == edge)
            }));
        }
    }
    assert_eq!(sharp_inside, 2);
    assert_eq!(
        geometry
            .edges
            .iter()
            .filter(|edge| edge.faces[0] == edge.faces[1])
            .count(),
        2
    );

    let bracket =
        Geometry::from_mesh(parse(include_bytes!("../../../../assets/bracket.stl")).unwrap());
    assert_eq!(
        (
            bracket.faces.len(),
            bracket.edges.len(),
            bracket.vertices.len()
        ),
        (19, 41, 20)
    );
}

fn diagonal(geometry: &Geometry) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in &geometry.mesh.vertices {
        for i in 0..3 {
            lo[i] = lo[i].min(point[i]);
            hi[i] = hi[i].max(point[i]);
        }
    }
    (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f64>().sqrt()
}

fn stl_volume(geometry: &Geometry) -> f64 {
    geometry
        .mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|node| geometry.mesh.vertices[node as usize]);
            (0..3)
                .map(|i| a[i] * (b[(i + 1) % 3] * c[(i + 2) % 3] - b[(i + 2) % 3] * c[(i + 1) % 3]))
                .sum::<f64>()
                / 6.0
        })
        .sum()
}

fn tetrahedron_mesh(geometry: &Geometry) -> TetMesh {
    let params = Params {
        h_global: diagonal(geometry) / 16.0,
        ..Params::default()
    };
    mesh(geometry, &params, None, &mut |_, _| {}).unwrap()
}

fn quadratic_mesh(geometry: &Geometry) -> (TetMesh, Tet10Mesh) {
    let linear = tetrahedron_mesh(geometry);
    let quadratic = tet10(&linear, geometry, &Bvh::new(&geometry.mesh));
    (linear, quadratic)
}

fn arc_position(geometry: &Geometry, edge: usize, point: Point) -> f64 {
    let polyline: Vec<Point> = geometry.edges[edge]
        .points
        .iter()
        .map(|&node| geometry.mesh.vertices[node as usize])
        .collect();
    let mut best = (f64::INFINITY, 0.0);
    let mut base = 0.0;
    for w in polyline.windows(2) {
        let d = [0, 1, 2].map(|i| w[1][i] - w[0][i]);
        let length = d.iter().map(|x| x * x).sum::<f64>().sqrt();
        if length > 0.0 {
            let t = ((0..3).map(|i| (point[i] - w[0][i]) * d[i]).sum::<f64>() / (length * length))
                .clamp(0.0, 1.0);
            let q = [0, 1, 2].map(|i| w[0][i] + t * d[i]);
            let distance = (0..3).map(|i| (point[i] - q[i]).powi(2)).sum::<f64>();
            if distance < best.0 {
                best = (distance, base + t * length);
            }
            base += length;
        }
    }
    best.1
}

fn check_feature_chains(geometry: &Geometry, mesh: &TetMesh) {
    let edges: BTreeSet<_> = mesh
        .tets
        .iter()
        .flat_map(|tet| {
            [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
                .map(|(i, j)| (tet[i].min(tet[j]), tet[i].max(tet[j])))
        })
        .collect();
    for (id, edge) in geometry.edges.iter().enumerate() {
        let corner = |node: u32| match mesh.locks[node as usize] {
            Lock::Corner(corner) => Some(geometry.vertices[corner as usize].point),
            _ => None,
        };
        let mut chain: Vec<_> = (0..mesh.nodes.len() as u32)
            .filter(|&node| {
                mesh.locks[node as usize] == Lock::Edge(id as u32)
                    || corner(node).is_some_and(|point| {
                        point == edge.points[0] || point == *edge.points.last().unwrap()
                    })
            })
            .map(|node| (arc_position(geometry, id, mesh.nodes[node as usize]), node))
            .collect();
        chain.sort_by(|a, b| a.0.total_cmp(&b.0));
        if edge.points[0] == *edge.points.last().unwrap() {
            chain.push(chain[0]);
        }
        assert!(chain.len() >= 3, "feature edge {id} has too few nodes");
        for w in chain.windows(2) {
            assert!(
                edges.contains(&(w[0].1.min(w[1].1), w[0].1.max(w[1].1))),
                "broken feature edge {id}"
            );
        }
    }
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn release_mesh_is_closed_manifold_and_accurate() {
    let geometry = geometry();
    let mesh = tetrahedron_mesh(&geometry);
    let params = Params::default();
    let quality = report(&mesh.nodes, &mesh.tets);
    assert!(
        quality.min_dihedral > params.theta_reject,
        "minimum dihedral {}",
        quality.min_dihedral
    );
    let stl_volume = stl_volume(&geometry);
    assert!(
        (quality.volume - stl_volume).abs() / stl_volume.abs() < 0.01,
        "mesh volume {}, STL volume {}, warnings {:?}",
        quality.volume,
        stl_volume,
        mesh.warnings
    );

    let mut face_counts: BTreeMap<[u32; 3], usize> = BTreeMap::new();
    for tet in &mesh.tets {
        for face in [
            [tet[0], tet[1], tet[2]],
            [tet[0], tet[1], tet[3]],
            [tet[0], tet[2], tet[3]],
            [tet[1], tet[2], tet[3]],
        ] {
            let mut key = face;
            key.sort_unstable();
            *face_counts.entry(key).or_default() += 1;
        }
    }
    assert!(face_counts.values().all(|&count| count == 1 || count == 2));
    let boundary = boundary_triangles(&mesh.tets);
    assert_eq!(
        boundary.len(),
        face_counts.values().filter(|&&count| count == 1).count()
    );
    let mut surface_edges: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for triangle in boundary {
        for i in 0..3 {
            let (a, b) = (triangle[i], triangle[(i + 1) % 3]);
            *surface_edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    assert!(surface_edges.values().all(|&count| count == 2));
    check_feature_chains(&geometry, &mesh);
    eprintln!(
        "teardrop: {} nodes, {} tets, minimum dihedral {} degrees, volume error {}",
        mesh.nodes.len(),
        mesh.tets.len(),
        quality.min_dihedral,
        (quality.volume - stl_volume).abs() / stl_volume.abs()
    );
}

fn size_field(geometry: &Geometry) -> SizeField {
    SizeField::new(
        geometry,
        &Bvh::new(&geometry.mesh),
        diagonal(geometry) / 4.0,
        0.5,
        true,
        0.0,
        1.5,
        None,
    )
}

#[test]
fn free_tip_size_is_a_fraction_of_the_sharp_edge_length() {
    let geometry = geometry();
    let tip = geometry.vertices[1].point;
    let position = geometry.mesh.vertices[tip as usize];
    let edge = geometry
        .edges
        .iter()
        .position(|edge| edge.points.first() == Some(&tip) || edge.points.last() == Some(&tip))
        .unwrap();
    let expected = polyline_length(&geometry, edge) / 18.0;
    let size = size_field(&geometry);
    assert!((size.at(position) - expected).abs() < 1e-9);
    let junction = geometry.mesh.vertices[geometry.vertices[0].point as usize];
    assert!(size.at(junction) > 4.0 * expected);
}

/// The shape of `assets/teardrop.stl` with `segments` STL segments on the arc: a cylinder of
/// radius 25 and height 10 with two side planes to a tip at y = 40, and a cone to an apex at
/// z = 25. The two top planes meet at a sharp edge from the tip to the apex, which is a free end.
fn generated_teardrop(segments: usize) -> Geometry {
    let start = 0.625_f64.asin();
    let mut ring: Vec<[f64; 2]> = (0..=segments)
        .map(|i| {
            let angle = start - i as f64 * (std::f64::consts::PI + 2.0 * start) / segments as f64;
            [25.0 * angle.cos(), 25.0 * angle.sin()]
        })
        .collect();
    ring.push([0.0, 40.0]);
    let n = ring.len() as u32;
    let mut vertices: Vec<Point> = ring.iter().map(|&[x, y]| [x, y, 0.0]).collect();
    vertices.extend(ring.iter().map(|&[x, y]| [x, y, 10.0]));
    vertices.push([0.0, 0.0, 25.0]);
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        if i + 2 < n {
            triangles.push([n - 1, i, j]);
        }
        triangles.push([i, n + j, j]);
        triangles.push([i, n + i, n + j]);
        triangles.push([2 * n, n + j, n + i]);
    }
    Geometry::from_mesh(feather_core::io::stl::Mesh {
        vertices,
        triangles,
    })
}

#[test]
fn free_tip_size_does_not_depend_on_the_stl_resolution() {
    let (coarse, fine) = (generated_teardrop(12), generated_teardrop(96));
    assert!(stl_volume(&coarse) > 0.0 && stl_volume(&fine) > 0.0);
    let expected = (40.0_f64.powi(2) + 15.0_f64.powi(2)).sqrt() / 18.0;
    for geometry in [&coarse, &fine] {
        assert!((size_field(geometry).at([0.0, 0.0, 25.0]) - expected).abs() < 1e-9);
    }
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn release_free_tip_mesh_does_not_depend_on_the_stl_resolution() {
    let counts = [12, 24].map(|segments| {
        let geometry = generated_teardrop(segments);
        assert_eq!((geometry.faces.len(), geometry.edges.len()), (3, 4));
        let params = Params::default();
        let linear = mesh(&geometry, &params, None, &mut |_, _| {}).unwrap();
        let quality = report(&linear.nodes, &linear.tets);
        assert!(quality.min_dihedral > params.theta_reject);
        assert!(linear.warnings.is_empty(), "{:?}", linear.warnings);
        linear
            .tets
            .iter()
            .filter(|tet| {
                tet.iter().any(|&node| {
                    let p = linear.nodes[node as usize];
                    p[0].powi(2) + p[1].powi(2) + (p[2] - 25.0).powi(2) < 5.0_f64.powi(2)
                })
            })
            .count()
    });
    eprintln!("tets near the free tip: {counts:?}");
    assert!(counts[0].abs_diff(counts[1]) * 5 <= counts[0].max(counts[1]));
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn release_default_mesh_is_accurate_with_and_without_simplification() {
    let original = geometry();
    let exact = stl_volume(&original).abs();
    let mut reference = None;
    for size in [0.01, 0.1] {
        let simplified = simplify(&original, size).unwrap();
        for (kind, geometry) in [("original", &original), ("simplified", &simplified)] {
            let params = Params::default();
            let linear = mesh(geometry, &params, None, &mut |_, _| {})
                .unwrap_or_else(|error| panic!("{kind} {size}: {error}"));
            let quality = report(&linear.nodes, &linear.tets);
            let error = (quality.volume - exact).abs() / exact;
            assert!(error < 0.01, "{kind} {size}: volume error {error}");
            assert!(quality.min_dihedral > params.theta_reject);
            assert!(quality.max_dihedral < 180.0 - params.theta_reject);
            assert!(linear.warnings.is_empty(), "{:?}", linear.warnings);
            check_feature_chains(geometry, &linear);
            let signature = (
                linear.nodes,
                linear.tets,
                linear.locks,
                linear.boundary_face_ids,
            );
            if let Some(expected) = &reference {
                assert_eq!(&signature, expected);
            } else {
                reference = Some(signature);
            }
        }
    }
}

fn extreme_faces(geometry: &Geometry) -> (u32, u32, usize) {
    let centers: Vec<Point> = geometry
        .faces
        .iter()
        .map(|face| {
            let points: Vec<Point> = face
                .triangles
                .iter()
                .flat_map(|&triangle| {
                    geometry.mesh.triangles[triangle as usize]
                        .map(|node| geometry.mesh.vertices[node as usize])
                })
                .collect();
            [0, 1, 2]
                .map(|i| points.iter().map(|point| point[i]).sum::<f64>() / points.len() as f64)
        })
        .collect();
    let axis = (0..3)
        .max_by(|&a, &b| {
            let extent = |centers: &[Point], axis| {
                centers
                    .iter()
                    .map(|center| center[axis])
                    .fold(f64::NEG_INFINITY, f64::max)
                    - centers
                        .iter()
                        .map(|center| center[axis])
                        .fold(f64::INFINITY, f64::min)
            };
            extent(&centers, a).total_cmp(&extent(&centers, b))
        })
        .unwrap();
    let bottom = (0..centers.len())
        .min_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let top = (0..centers.len())
        .max_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    (bottom, top, axis)
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn release_fixed_bottom_and_force_on_top_balance_reactions() {
    let geometry = geometry();
    let (_, fe) = quadratic_mesh(&geometry);
    let (bottom, top, axis) = extreme_faces(&geometry);
    let mut force = [0.0; 3];
    force[axis] = 10.0;
    let material = [2000.0, 0.3, 0.0];
    let supports = Supports {
        fixed_faces: vec![bottom],
        ..Supports::default()
    };
    let loads = [Load::Force {
        faces: vec![top],
        f: force,
    }];
    let displacement = solve_linear(
        &fe.nodes,
        &fe.tets,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        material,
        [0.0; 3],
        &supports,
        &loads,
        &mut |_, _, _| {},
    )
    .unwrap();
    assert!(displacement.iter().all(|value| value.is_finite()));

    let fixed: BTreeSet<u32> = fe
        .faces
        .iter()
        .zip(&fe.face_ids)
        .filter(|(_, id)| **id == bottom)
        .flat_map(|(face, _)| face.iter().copied())
        .collect();
    let stiffness =
        BsrMatrix::assemble(&fe.nodes, &fe.tets, &isotropic_d(material[0], material[1]));
    let reaction = stiffness.mat_vec(&displacement);
    let external = load_vector(
        &fe.nodes,
        &fe.tets,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        1.0,
        material[2],
        [0.0; 3],
        &loads,
    );
    let reaction = fixed.iter().fold([0.0; 3], |mut sum, &node| {
        for (component, value) in sum.iter_mut().enumerate() {
            let index = 3 * node as usize + component;
            *value += reaction[index] - external[index];
        }
        sum
    });
    let error = (0..3)
        .map(|i| (reaction[i] + force[i]).powi(2))
        .sum::<f64>()
        .sqrt()
        / 10.0;
    assert!(
        error < 1e-3,
        "reaction {reaction:?}, relative error {error}"
    );
}

fn rank(mut matrix: [[f64; 3]; 3]) -> usize {
    let mut rank = 0;
    for column in 0..3 {
        let pivot = (rank..3)
            .max_by(|&a, &b| matrix[a][column].abs().total_cmp(&matrix[b][column].abs()))
            .unwrap();
        if matrix[pivot][column].abs() < 1e-8 {
            continue;
        }
        matrix.swap(rank, pivot);
        for row in rank + 1..3 {
            let factor = matrix[row][column] / matrix[rank][column];
            for k in column..3 {
                matrix[row][k] -= factor * matrix[rank][k];
            }
        }
        rank += 1;
    }
    rank
}

#[cfg_attr(debug_assertions, ignore = "run with --release")]
#[test]
fn release_resting_side_edge_keeps_one_direction() {
    let geometry = geometry();
    let side_edge = (0..geometry.edges.len())
        .filter(|&edge| geometry.edges[edge].faces[0] == geometry.edges[edge].faces[1])
        .max_by(|&a, &b| polyline_length(&geometry, a).total_cmp(&polyline_length(&geometry, b)))
        .unwrap();
    let side_face = geometry.edges[side_edge].faces[0];
    let (_, fe) = quadratic_mesh(&geometry);
    let supports = Supports {
        rests_on_faces: vec![side_face],
        ..Supports::default()
    };
    let projectors = projectors(
        &fe.nodes,
        Faces::new(&fe.faces, &fe.quads),
        &fe.face_ids,
        &fe.locks,
        Some(&geometry),
        &supports,
    );
    let node = (0..fe.nodes.len())
        .find(|&node| fe.locks[node] == Lock::Edge(side_edge as u32))
        .unwrap();
    assert_eq!(
        rank(projectors[node]),
        1,
        "projector {:?}",
        projectors[node]
    );
}
