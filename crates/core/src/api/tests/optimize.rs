use std::collections::BTreeMap;

use crate::api::mesh::infill_solid;
use crate::api::part::load_stl;
use crate::api::*;
use crate::geometry::edge_triangles;
use crate::io::stl::Mesh;
use crate::mesh;
use crate::mesh::layer::layered_mesh;

/// A box with 12 outward triangles.
fn block(size: [f64; 3]) -> Part {
    let vertices = (0..8)
        .map(|k| std::array::from_fn(|axis| if k >> axis & 1 == 1 { size[axis] } else { 0.0 }))
        .collect();
    let triangles = vec![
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
    ];
    Part::from_geometry(Geometry::from_mesh(Mesh {
        vertices,
        triangles,
    }))
}

/// The face with the outward normal `normal`.
fn face(part: &Part, normal: [f64; 3]) -> u32 {
    let mesh = &part.geometry.mesh;
    let t = (0..mesh.triangles.len())
        .find(|&t| {
            let [a, b, c] = mesh.triangles[t].map(|v| mesh.vertices[v as usize]);
            let n = crate::geometry::unit(crate::geometry::cross(
                crate::geometry::sub(b, a),
                crate::geometry::sub(c, a),
            ));
            crate::geometry::dot(n, normal) > 0.99
        })
        .expect("the block has a face with this normal");
    part.geometry.triangle_face[t]
}

fn area(geometry: &Geometry, id: u32) -> f64 {
    let mesh = &geometry.mesh;
    geometry.faces[id as usize]
        .triangles
        .iter()
        .map(|&t| {
            let [a, b, c] = mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize]);
            let n = crate::geometry::cross(crate::geometry::sub(b, a), crate::geometry::sub(c, a));
            0.5 * crate::geometry::dot(n, n).sqrt()
        })
        .sum()
}

/// Solves with `fixed` faces and a force on `loaded`, with the mesh made before.
fn solve(part: &mut Part, fixed: Vec<u32>, loaded: u32, force: [f64; 3], infill: f64) {
    part.solve(
        vec![2000.0, 0.3, 0.0],
        vec![0.0; 3],
        1.0,
        fixed,
        vec![],
        vec![],
        vec![],
        vec![],
        vec![loaded],
        vec![0],
        vec![1.0, force[0], force[1], force[2]],
        None,
        None,
        Some(infill),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .expect("the solve converges");
}

/// The error of the mesher for the current geometry, with walls of `wall` and `infill`.
fn mesh_error(part: &mut Part, wall: f64, infill: f64, line: f64) -> Option<String> {
    let params = mesh::Params {
        h_global: part.mesh_size,
        coarse_faces: part.coarse_faces.clone(),
        ..mesh::Params::default()
    };
    let solid = match infill_solid(&mut part.infill, &part.geometry, wall, infill, Some(line)) {
        Ok(solid) => solid,
        Err(error) => return Some(error),
    };
    let result = match solid {
        Some(solid) => {
            layered_mesh(&part.geometry, solid, &params, None, wall, &mut |_, _| {}).map(|_| ())
        }
        None => mesh::mesh(&part.geometry, &params, None, &mut |_, _| {}).map(|_| ()),
    };
    result.err().map(|error| error.to_string())
}

/// `fᵀu = uᵀKu` of the last solve.
fn compliance(part: &Part) -> f64 {
    let (fe, state) = (part.fe.as_ref().unwrap(), part.last_solve.as_ref().unwrap());
    let nodes: Vec<mesh::Point> = fe
        .nodes
        .iter()
        .map(|p| p.map(|value| state.scale * value))
        .collect();
    let matrix = crate::fem::assembly::assemble_mixed(
        &nodes,
        &fe.tets,
        &fe.prisms,
        &fe.pyramids,
        &fe.raw_cells,
        state.infill,
        state.material,
        state.layered,
    );
    let u = &state.displacement;
    matrix.mat_vec(u).iter().zip(u).map(|(a, b)| a * b).sum()
}

fn mass(part: &Part, infill: f64) -> f64 {
    let fe = part.fe.as_ref().unwrap();
    fe.wall_volume + infill * fe.core_volume
}

/// The shell count and the genus sum of the closed surface of `geometry`.
fn topology(geometry: &Geometry) -> (usize, i64) {
    let mesh = &geometry.mesh;
    let shells = crate::geometry::bodies(&mesh.vertices, &mesh.triangles)
        .iter()
        .max()
        .map_or(0, |&b| b as usize + 1);
    let mut parent: Vec<u32> = (0..mesh.vertices.len() as u32).collect();
    for t in &mesh.triangles {
        for &v in &t[1..] {
            crate::geometry::simplify::merge(&mut parent, t[0], v);
        }
    }
    let components = (0..mesh.vertices.len() as u32)
        .filter(|&v| crate::geometry::simplify::root(&mut parent, v) == v)
        .count() as i64;
    let euler = mesh.vertices.len() as i64 - edge_triangles(&mesh.triangles).len() as i64
        + mesh.triangles.len() as i64;
    (shells, components - euler / 2)
}

/// The mean and the 90th percentile of the angle in degrees between adjacent triangles of the
/// last face of `geometry`, the new surface of an optimization.
fn roughness(geometry: &Geometry) -> [f64; 2] {
    let mesh = &geometry.mesh;
    let new = geometry.faces.len() as u32 - 1;
    let normal = |t: u32| {
        let [a, b, c] = mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize]);
        crate::geometry::unit(crate::geometry::cross(
            crate::geometry::sub(b, a),
            crate::geometry::sub(c, a),
        ))
    };
    let mut angles: Vec<f64> = edge_triangles(&mesh.triangles)
        .values()
        .filter_map(|t| match t[..] {
            [a, b]
                if geometry.triangle_face[a as usize] == new
                    && geometry.triangle_face[b as usize] == new =>
            {
                Some(
                    crate::geometry::dot(normal(a), normal(b))
                        .clamp(-1.0, 1.0)
                        .acos()
                        .to_degrees(),
                )
            }
            _ => None,
        })
        .collect();
    angles.sort_by(f64::total_cmp);
    if angles.is_empty() {
        return [0.0; 2];
    }
    [
        angles.iter().sum::<f64>() / angles.len() as f64,
        angles[angles.len() * 9 / 10],
    ]
}

/// Returns the volume fraction and the compliance of each iteration.
fn optimize(
    part: &mut Part,
    fraction: f64,
    frozen: [Vec<u32>; 3],
    plane: Option<&[f64]>,
) -> (f64, Vec<f64>) {
    let mut compliances = Vec::new();
    let fraction = part
        .optimize_start_with(
            fraction,
            0.0,
            None,
            frozen,
            mesh::Constraints::default(),
            plane,
            None,
            &mut |_, _, c| {
                compliances.push(c);
                false
            },
            None,
            true,
        )
        .unwrap();
    (fraction, compliances)
}

/// The largest distance from a vertex of the mirror image of `geometry` about `plane` (a point
/// and a unit normal) to `geometry`.
fn asymmetry(geometry: &Geometry, plane: [f64; 6]) -> f64 {
    let mesh = &geometry.mesh;
    let bvh = crate::geometry::bvh::Bvh::new(mesh);
    let (point, normal) = (
        [plane[0], plane[1], plane[2]],
        [plane[3], plane[4], plane[5]],
    );
    mesh.vertices
        .iter()
        .map(|&p| {
            let along = 2.0 * crate::geometry::dot(crate::geometry::sub(p, point), normal);
            bvh.closest(mesh, std::array::from_fn(|k| p[k] - along * normal[k]))
                .0
        })
        .fold(0.0, f64::max)
}

/// A cantilever of 40 × 10 × 10 with a mesh size of 2 and a force on its +x end. Returns the
/// part, the fixed face and the loaded face.
fn cantilever(force: [f64; 3]) -> (Part, u32, u32) {
    let mut part = block([40.0, 10.0, 10.0]);
    part.mesh_size = 2.0;
    let (fixed, loaded) = (face(&part, [-1.0, 0.0, 0.0]), face(&part, [1.0, 0.0, 0.0]));
    part.mesh(None, None, None, None, None, None, None).unwrap();
    solve(&mut part, vec![fixed], loaded, force, 1.0);
    (part, fixed, loaded)
}

#[test]
fn a_cantilever_at_half_volume_is_stiffer_than_a_uniform_density_change() {
    let (mut part, fixed, loaded) = cantilever([0.0, 0.0, -10.0]);
    let areas = [fixed, loaded].map(|id| area(&part.geometry, id));
    let (full_mass, full) = (mass(&part, 1.0), compliance(&part));
    let (fraction, _) = optimize(&mut part, 0.5, [vec![], vec![], vec![]], None);
    assert!((fraction - 0.5).abs() < 0.02, "volume fraction {fraction}");
    for (id, original) in [fixed, loaded].into_iter().zip(areas) {
        assert!((area(&part.geometry, id) - original).abs() < 1e-9 * original);
    }
    assert!(
        edge_triangles(&part.geometry.mesh.triangles)
            .values()
            .all(|t| t.len() == 2)
    );
    assert_eq!(mesh_error(&mut part, 0.8, 0.2, 0.4), None);
    part.mesh(None, None, None, None, None, None, None).unwrap();
    solve(&mut part, vec![fixed], loaded, [0.0, 0.0, -10.0], 1.0);
    let kept = mass(&part, 1.0) / full_mass;
    let optimized = compliance(&part);
    eprintln!("mesh volume {kept:.3}, compliance {full:.4e} -> {optimized:.4e}");
    assert!((kept - 0.5).abs() < 0.02, "mesh volume fraction {kept}");
    assert!(optimized < full / kept, "{optimized} >= {}", full / kept);
}

#[test]
fn a_preview_comes_at_each_iteration_as_a_closed_surface() {
    let (mut part, ..) = cantilever([0.0, 0.0, -10.0]);
    let (iteration, mut previews) = (std::cell::Cell::new(0), Vec::new());
    part.optimize_start_with(
        0.5,
        0.0,
        None,
        [vec![], vec![], vec![]],
        mesh::Constraints::default(),
        None,
        None,
        &mut |k, _, _| {
            iteration.set(k);
            false
        },
        Some(&mut |positions| previews.push((iteration.get() + 1, positions))),
        true,
    )
    .unwrap();
    let iteration = iteration.get();
    assert_eq!(previews.len(), iteration);
    let (first, positions) = &previews[0];
    assert_eq!(*first, 1);
    assert!(!positions.is_empty() && positions.len() % 9 == 0);
    let mut edges: BTreeMap<[[u32; 3]; 2], usize> = BTreeMap::new();
    for triangle in positions.as_chunks::<9>().0 {
        let corners: Vec<[u32; 3]> = triangle
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| p.map(f32::to_bits))
            .collect();
        for k in 0..3 {
            let (a, b) = (corners[k], corners[(k + 1) % 3]);
            *edges.entry([a.min(b), a.max(b)]).or_default() += 1;
        }
    }
    assert!(edges.values().all(|&count| count % 2 == 0));
}

#[test]
fn a_smaller_detail_size_gives_more_detail_and_reaches_the_target() {
    let [coarse, fine] = [4.0, 2.0].map(|size| {
        let (mut part, ..) = cantilever([0.0, 0.0, -10.0]);
        let fraction = part
            .optimize_start_with(
                0.5,
                0.0,
                None,
                [vec![], vec![], vec![]],
                mesh::Constraints::default(),
                None,
                Some(size),
                &mut |_, _, _| false,
                None,
                true,
            )
            .unwrap();
        assert!((fraction - 0.5).abs() < 0.02, "volume fraction {fraction}");
        part.geometry.mesh.triangles.len()
    });
    eprintln!("surface triangles: detail size 4: {coarse}, detail size 2: {fine}");
    assert!(fine > coarse);
    let (mut part, ..) = cantilever([0.0, 0.0, -10.0]);
    let none = [vec![], vec![], vec![]];
    let zero = part.optimize_start_with(
        0.5,
        0.0,
        None,
        none,
        mesh::Constraints::default(),
        None,
        Some(0.0),
        &mut |_, _, _| false,
        None,
        true,
    );
    assert_eq!(zero.unwrap_err(), "The detail size must be more than 0.");
}

#[test]
fn a_lost_load_path_stops_at_the_iteration_before() {
    let force = [0.0, 8.0, -10.0];
    let (mut part, fixed, loaded) = cantilever(force);
    let (fraction, compliances) = optimize(&mut part, 0.1, [vec![], vec![], vec![]], None);
    let [.., before, jump] = compliances[..] else {
        panic!("{compliances:?}")
    };
    eprintln!("volume {fraction:.3}, compliance {before:.4e} then {jump:.4e}");
    assert!(fraction > 0.15 && jump > 3.0 * before);
    assert_eq!(topology(&part.geometry).0, 1);
    part.mesh(None, None, None, None, None, None, None).unwrap();
    solve(&mut part, vec![fixed], loaded, force, 1.0);
    assert!(compliance(&part) < 3.0 * before);
}

#[test]
fn a_deep_cantilever_gets_a_hole_and_keeps_a_frozen_face() {
    let mut part = block([40.0, 5.0, 20.0]);
    part.mesh_size = 2.5;
    let (fixed, loaded) = (face(&part, [-1.0, 0.0, 0.0]), face(&part, [1.0, 0.0, 0.0]));
    part.mesh(None, None, None, None, None, None, None).unwrap();
    solve(&mut part, vec![fixed], loaded, [0.0, 0.0, -10.0], 1.0);
    let top = face(&part, [0.0, 0.0, 1.0]);
    let full = area(&part.geometry, top);
    let (fraction, _) = optimize(&mut part, 0.5, [vec![top], vec![], vec![]], None);
    let (shells, genus) = topology(&part.geometry);
    eprintln!("volume {fraction:.3}, shells {shells}, genus {genus}");
    assert!(shells > 1 || genus > 0);
    assert!((area(&part.geometry, top) - full).abs() < 1e-9 * full);
}

#[test]
fn a_symmetry_plane_gives_a_symmetric_shape() {
    let plane = [0.0, 5.0, 0.0, 0.0, 1.0, 0.0];
    let force = [0.0, 6.0, -10.0];
    let mut asymmetries = Vec::new();
    for with_plane in [false, true] {
        let (mut part, _, _) = cantilever(force);
        let none = [vec![], vec![], vec![]];
        if with_plane {
            let zero = [0.0, 5.0, 0.0, 0.0, 0.0, 0.0];
            let error = part.optimize_start_with(
                0.7,
                0.0,
                None,
                none.clone(),
                mesh::Constraints::default(),
                Some(&zero),
                None,
                &mut |_, _, _| false,
                None,
                true,
            );
            assert!(error.is_err());
        }
        optimize(&mut part, 0.8, none, with_plane.then_some(&plane[..]));
        asymmetries.push(asymmetry(&part.geometry, plane) / part.mesh_size);
    }
    eprintln!(
        "asymmetry / mesh size: without plane {:.2}, with plane {:.2}",
        asymmetries[0], asymmetries[1]
    );
    assert!(asymmetries[1] < 1.5 && asymmetries[0] > 1.5 * asymmetries[1].max(0.5));
}

#[test]
fn a_part_with_walls_and_the_default_mesh_size_reaches_its_target() {
    let mut part = block([40.0, 10.0, 10.0]);
    let study = Study {
        material: vec![2000.0, 0.3, 1000e-12, 30.0, 50.0, 1.89, 1.37],
        fixed: face(&part, [-1.0, 0.0, 0.0]),
        loaded: face(&part, [0.0, 0.0, 1.0]),
        pressure: -0.1,
        wall: 0.8,
        line: 0.4,
        infill: 0.2,
        size: 0.0,
    };
    mesh_and_solve(&mut part, &study).unwrap();
    let fraction = part
        .optimize_start_with(
            0.7,
            study.wall,
            Some(study.line),
            [vec![], vec![], vec![]],
            mesh::Constraints::default(),
            None,
            None,
            &mut |_, _, _| false,
            None,
            true,
        )
        .unwrap();
    assert!((fraction - 0.7).abs() < 0.01, "volume fraction {fraction}");
}

/// The supports and the load of a test on an edge, a vertex or a point. `zones` and `points` as in
/// `Part::mesh`, `load` as in `Part::solve` (kind first).
struct FeatureCase {
    points: Vec<f64>,
    zones: Vec<f64>,
    fixed_points: Vec<f64>,
    fixed_radii: Vec<f64>,
    load_ids: Vec<u32>,
    load: Vec<f64>,
    edges: Vec<u32>,
    vertices: Vec<u32>,
}

fn mesh_and_solve_case(part: &mut Part, fixed: u32, case: &FeatureCase) {
    // An error of `mesh` panics outside wasm, so the message comes from the mesher.
    let meshed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        part.mesh(
            None,
            None,
            None,
            Some(case.points.clone()),
            Some(case.zones.clone()),
            None,
            None,
        )
        .is_ok()
    }));
    if !meshed.unwrap_or(false) {
        let params = part
            .mesh_params(Some(case.points.clone()), Some(case.zones.clone()))
            .unwrap();
        let error = mesh::mesh(&part.geometry, &params, None, &mut |_, _| {}).err();
        panic!("the mesher rejects the geometry: {error:?}");
    }
    part.solve(
        vec![2000.0, 0.3, 0.0],
        vec![0.0; 3],
        1.0,
        vec![fixed],
        vec![],
        vec![],
        vec![],
        vec![],
        case.load_ids.clone(),
        vec![0],
        case.load.clone(),
        None,
        None,
        None,
        None,
        None,
        None,
        Some(case.fixed_points.clone()),
        Some(case.fixed_radii.clone()),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .expect("the solve converges");
}

/// The edges and the vertices of `case` have the same ids, faces and positions in `new` as in `old`.
fn assert_same_features(old: &Geometry, new: &Geometry, case: &FeatureCase) {
    let at = |geometry: &Geometry, point: u32| geometry.mesh.vertices[point as usize];
    let near = |a: mesh::Point, b: mesh::Point| {
        crate::geometry::dot(crate::geometry::sub(a, b), crate::geometry::sub(a, b)) < 1e-18
    };
    for &id in &case.edges {
        let [a, b] = [old, new].map(|geometry| {
            let edge = &geometry.edges[id as usize];
            (
                edge.faces.clone(),
                [edge.points[0], edge.points[edge.points.len() - 1]].map(|p| at(geometry, p)),
            )
        });
        assert_eq!(a.0, b.0, "faces of edge {id}");
        assert!(
            (near(a.1[0], b.1[0]) && near(a.1[1], b.1[1]))
                || (near(a.1[0], b.1[1]) && near(a.1[1], b.1[0])),
            "ends of edge {id}: {:?} -> {:?}",
            a.1,
            b.1
        );
    }
    for &id in &case.vertices {
        let [a, b] = [old, new].map(|geometry| at(geometry, geometry.vertices[id as usize].point));
        assert!(near(a, b), "vertex {id}: {a:?} -> {b:?}");
    }
    let bvh = crate::geometry::bvh::Bvh::new(&new.mesh);
    for point in case.fixed_points.chunks(3) {
        let gap = bvh.closest(&new.mesh, [point[0], point[1], point[2]]).0;
        assert!(gap < 1e-9, "point {point:?} at {gap} from the surface");
    }
}

/// The cantilever with the support and the load of `case`, optimized three times at 0.7 on a solid
/// design mesh with the zones, then restored. The third run has `regrow`. After each run, the result meshes and solves with the same supports and loads, and the
/// features of `case` keep the ids and the positions of the original part.
fn keeps_the_features(case: FeatureCase) {
    let mut part = block([40.0, 10.0, 10.0]);
    part.mesh_size = 2.0;
    let fixed = face(&part, [-1.0, 0.0, 0.0]);
    mesh_and_solve_case(&mut part, fixed, &case);
    let start = compliance(&part);
    let original = part.geometry.clone();
    for run in 1..=3 {
        let constraints = part
            .mesh_params(Some(case.points.clone()), Some(case.zones.clone()))
            .unwrap()
            .constraints;
        let clock = crate::util::par::now();
        let fraction = part
            .optimize_start_with(
                0.7,
                0.0,
                None,
                [vec![], vec![], vec![]],
                constraints,
                None,
                Some(2.0),
                &mut |_, _, _| false,
                None,
                run == 3,
            )
            .unwrap();
        let time = crate::util::par::now() - clock;
        assert_same_features(&original, &part.geometry, &case);
        mesh_and_solve_case(&mut part, fixed, &case);
        let optimized = compliance(&part);
        eprintln!(
            "run {run}: volume {fraction:.3}, compliance {start:.4e} -> {optimized:.4e}, {} nodes, {} edges, {} vertices, {time:?}",
            part.fe.as_ref().unwrap().nodes.len(),
            part.geometry.edges.len(),
            part.geometry.vertices.len()
        );
        assert!(
            optimized.is_finite() && optimized <= 3.0 * start,
            "{start} -> {optimized}"
        );
    }
    part.restore_original();
    assert_eq!(part.geometry.edges.len(), original.edges.len());
    assert_eq!(part.geometry.vertices.len(), original.vertices.len());
    assert_same_features(&original, &part.geometry, &case);
}

/// The id of the vertex of `part` at `point`.
fn vertex_at(part: &Part, point: mesh::Point) -> u32 {
    let geometry = &part.geometry;
    geometry
        .vertices
        .iter()
        .position(|vertex| geometry.mesh.vertices[vertex.point as usize] == point)
        .unwrap() as u32
}

#[test]
fn a_load_on_an_edge_keeps_its_edge() {
    let part = block([40.0, 10.0, 10.0]);
    let mut faces = [face(&part, [1.0, 0.0, 0.0]), face(&part, [0.0, 0.0, 1.0])];
    faces.sort_unstable();
    let edge = part
        .geometry
        .edges
        .iter()
        .position(|edge| edge.faces == faces)
        .unwrap() as u32;
    keeps_the_features(FeatureCase {
        points: vec![],
        zones: vec![0.0, 0.0, 2.0, 1.0, edge as f64],
        fixed_points: vec![],
        fixed_radii: vec![],
        load_ids: vec![edge],
        load: vec![2.0, 0.0, 0.0, -10.0, 2.0],
        edges: vec![edge],
        vertices: vec![],
    });
}

#[test]
fn a_load_on_a_vertex_with_a_radius_keeps_its_vertex() {
    let vertex = vertex_at(&block([40.0, 10.0, 10.0]), [40.0, 10.0, 10.0]);
    keeps_the_features(FeatureCase {
        points: vec![],
        zones: vec![1.0, 0.0, 3.0, 1.0, vertex as f64],
        fixed_points: vec![],
        fixed_radii: vec![],
        load_ids: vec![vertex],
        load: vec![3.0, 0.0, 0.0, -10.0, 3.0],
        edges: vec![],
        vertices: vec![vertex],
    });
}

#[test]
fn a_support_at_a_picked_point_keeps_its_point() {
    let part = block([40.0, 10.0, 10.0]);
    let loaded = face(&part, [1.0, 0.0, 0.0]);
    keeps_the_features(FeatureCase {
        points: vec![],
        zones: vec![2.0, 0.0, 2.0, 3.0, 30.0, 5.0, 0.0],
        fixed_points: vec![30.0, 5.0, 0.0],
        fixed_radii: vec![2.0],
        load_ids: vec![loaded],
        load: vec![1.0, 0.0, 0.0, -10.0],
        edges: vec![],
        vertices: vec![],
    });
}

/// The face with the largest area of those whose mean outward normal is nearest to `normal`.
fn face_towards(geometry: &Geometry, normal: [f64; 3]) -> u32 {
    let mesh = &geometry.mesh;
    let facing = |id: usize| {
        let sum = geometry.faces[id]
            .triangles
            .iter()
            .fold([0.0; 3], |sum: [f64; 3], &t| {
                let [a, b, c] = mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize]);
                let n =
                    crate::geometry::cross(crate::geometry::sub(b, a), crate::geometry::sub(c, a));
                std::array::from_fn(|k| sum[k] + n[k])
            });
        crate::geometry::dot(crate::geometry::unit(sum), normal)
    };
    let best = (0..geometry.faces.len())
        .map(facing)
        .fold(f64::MIN, f64::max);
    (0..geometry.faces.len())
        .filter(|&id| facing(id) > best - 1e-3)
        .max_by(|&a, &b| area(geometry, a as u32).total_cmp(&area(geometry, b as u32)))
        .unwrap() as u32
}

#[derive(Clone)]
struct Study {
    material: Vec<f64>,
    fixed: u32,
    loaded: u32,
    pressure: f64,
    wall: f64,
    line: f64,
    infill: f64,
    size: f64,
}

fn mesh_and_solve(part: &mut Part, study: &Study) -> Result<(), String> {
    let wall = Some(study.wall);
    let clock = crate::util::par::now();
    // An error of `mesh` panics outside wasm, so the message comes from `mesh_error`.
    let meshed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        part.mesh(
            wall,
            Some(study.infill),
            None,
            None,
            None,
            None,
            Some(study.line),
        )
        .is_ok()
    }));
    eprintln!(
        "mesh {:?}, {} triangles, {} nodes",
        crate::util::par::now() - clock,
        part.geometry.mesh.triangles.len(),
        part.fe.as_ref().map_or(0, |fe| fe.nodes.len())
    );
    if !meshed.unwrap_or(false) {
        let error = mesh_error(part, study.wall, study.infill, study.line);
        return Err(format!("the mesher rejects the geometry: {error:?}"));
    }
    solve_study(part, study)
}

fn solve_study(part: &mut Part, study: &Study) -> Result<(), String> {
    part.solve(
        study.material.clone(),
        vec![0.0; 3],
        1.0,
        vec![study.fixed],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![study.loaded],
        vec![0],
        vec![0.0, study.pressure, 0.0, 0.0],
        None,
        Some(study.wall),
        Some(study.infill),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .map(|_| ())
    .map_err(|_| "the solve fails".to_string())
}

/// Optimizes the solid shape of the part of `study` at `fraction`, with the symmetry plane
/// `plane`, then meshes the result without walls and with the walls of `study` and solves both.
/// Writes the STL of the result to `out`.
fn run_study(
    mut part: Part,
    study: Study,
    fraction: f64,
    plane: Option<[f64; 6]>,
    detail: Option<f64>,
    out: Option<&str>,
) -> Result<(), String> {
    let total = crate::util::par::now();
    part.mesh_size = study.size;
    mesh_and_solve(&mut part, &study).unwrap();
    let fe = part.fe.as_ref().unwrap();
    let original = [fe.wall_volume, fe.core_volume];
    let original_nodes = fe.nodes.len();
    let (original_mass, start) = (mass(&part, study.infill), compliance(&part));
    let clock = crate::util::par::now();
    let (mut iterations, mut optimized) = (0, 0.0);
    let volume = part
        .optimize_start_with(
            fraction,
            study.wall,
            Some(study.line),
            [vec![], vec![], vec![]],
            mesh::Constraints::default(),
            plane.as_ref().map(|plane| &plane[..]),
            detail,
            &mut |k, _, compliance| {
                (iterations, optimized) = (k, compliance);
                false
            },
            None,
            true,
        )
        .unwrap();
    eprintln!(
        "optimization: {iterations} iterations, volume {volume:.3}, compliance {optimized:.4e}, topology {:?}, roughness {:.1?}, {:?}",
        topology(&part.geometry),
        roughness(&part.geometry),
        crate::util::par::now() - clock
    );
    if let Some(plane) = plane {
        eprintln!(
            "asymmetry / mesh size {:.2}",
            asymmetry(&part.geometry, plane) / study.size
        );
    }
    if let Some(out) = out {
        std::fs::write(out, part.stl()).unwrap();
    }
    let solid = solid(study.clone());
    let solid_volume = original[0] + original[1];
    match mesh_and_solve(&mut part, &solid) {
        Ok(()) => eprintln!(
            "solid mesh: volume {:.3}, compliance {:.4e}",
            mass(&part, 1.0) / solid_volume,
            compliance(&part)
        ),
        Err(error) => eprintln!("solid mesh: {error}"),
    }
    mesh_and_solve(&mut part, &study).inspect_err(|error| eprintln!("walls mesh: {error}"))?;
    let walls_mass = mass(&part, study.infill);
    let walls_nodes = part.fe.as_ref().unwrap().nodes.len();
    let walls = compliance(&part);
    let infill = (walls_mass - original[0]) / original[1];
    part.restore_original();
    mesh_and_solve(
        &mut part,
        &Study {
            infill: infill.max(0.05),
            ..study.clone()
        },
    )
    .unwrap();
    eprintln!(
        "| {fraction} | {:.3} | {start:.4e} | {walls:.4e} | {:.3} at {:.3} infill: {:.4e} | nodes {original_nodes} -> {walls_nodes} |",
        walls_mass / original_mass,
        mass(&part, infill.max(0.05)) / original_mass,
        infill,
        compliance(&part),
    );
    eprintln!("total {:?}", crate::util::par::now() - total);
    Ok(())
}

fn simple_bracket() -> (Part, Study) {
    let part = load_stl(include_bytes!("../../../tests/data/simple_bracket.stl")).unwrap();
    let study = Study {
        material: vec![1900.0, 0.35, 1040e-12, 29.0, 50.0, 1.89, 1.37],
        fixed: 6,
        loaded: 7,
        pressure: -0.5,
        wall: 6.0 * 0.4,
        line: 0.4,
        infill: 0.3,
        size: 8.0,
    };
    (part, study)
}

fn bracket() -> (Part, Study) {
    let part = load_stl(include_bytes!("../../../../../assets/bracket.stl")).unwrap();
    let study = Study {
        material: vec![2900.0, 0.36, 1240e-12, 45.0, 20.0, 1.89, 1.37],
        fixed: face_towards(&part.geometry, [-1.0, 0.0, 0.0]),
        loaded: face_towards(&part.geometry, [0.0, 0.0, 1.0]),
        pressure: -0.1,
        wall: 3.0 * 0.4,
        line: 0.4,
        infill: 0.2,
        size: 6.0,
    };
    (part, study)
}

/// No walls and 100 % infill.
fn solid(study: Study) -> Study {
    Study {
        wall: 0.0,
        infill: 1.0,
        ..study
    }
}

#[test]
#[ignore = "an end-to-end run of about a minute"]
fn the_simple_bracket_study_runs_to_the_end() {
    let (part, study) = simple_bracket();
    run_study(
        part,
        study,
        0.7,
        None,
        None,
        Some("/tmp/claude-1000/fem/o4-simple-bracket-0.7-2.4-8.stl"),
    )
    .unwrap();
}

#[test]
#[ignore = "end-to-end runs of some minutes"]
fn the_simple_bracket_runs_with_a_detail_size() {
    for detail in [4.0, 8.0] {
        eprintln!("detail size {detail}");
        let (part, study) = simple_bracket();
        run_study(part, study, 0.7, None, Some(detail), None).unwrap();
    }
}

#[test]
#[ignore = "an end-to-end run of some minutes"]
fn the_bracket_runs_to_the_end() {
    let (part, study) = bracket();
    run_study(
        part,
        study,
        0.7,
        None,
        None,
        Some("/tmp/claude-1000/fem/o4-bracket-0.7-1.2-6.stl"),
    )
    .unwrap();
}

#[test]
#[ignore = "end-to-end runs of some minutes"]
fn the_optimized_parts_mesh_with_walls() {
    let mut failed = Vec::new();
    // Name, volume fraction, wall thickness, mesh size (0: the default size).
    for (name, fraction, wall, size) in [
        ("simple-bracket", 0.5, None, None),
        ("simple-bracket", 0.85, None, None),
        ("simple-bracket", 0.7, None, Some(0.0)),
        ("bracket", 0.5, None, None),
        ("bracket", 0.85, None, None),
        ("bracket", 0.7, Some(0.8), None),
        ("bracket", 0.7, None, Some(0.0)),
    ] {
        eprintln!("{name} at {fraction}, walls {wall:?}, mesh size {size:?}");
        let (part, mut study) = if name == "bracket" {
            bracket()
        } else {
            simple_bracket()
        };
        study.wall = wall.unwrap_or(study.wall);
        study.size = size.unwrap_or(study.size);
        let out = format!(
            "/tmp/claude-1000/fem/o4-{name}-{fraction}-{:.1}-{}.stl",
            study.wall, study.size
        );
        if let Err(error) = run_study(part, study, fraction, None, None, Some(&out)) {
            failed.push((name, fraction, error));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
#[ignore = "end-to-end runs of some minutes"]
fn the_brackets_are_symmetric_with_a_plane() {
    for (part, study) in [simple_bracket(), bracket()] {
        let mesh = &part.geometry.mesh;
        let [low, high] = [f64::min, f64::max].map(|pick| {
            std::array::from_fn::<f64, 3, _>(|k| {
                mesh.vertices
                    .iter()
                    .map(|p| p[k])
                    .fold(mesh.vertices[0][k], pick)
            })
        });
        let axis = (0..3)
            .min_by(|&a, &b| (high[a] - low[a]).total_cmp(&(high[b] - low[b])))
            .unwrap();
        let mut plane = [0.0; 6];
        for k in 0..3 {
            plane[k] = 0.5 * (low[k] + high[k]);
        }
        plane[3 + axis] = 1.0;
        run_study(part, study, 0.7, Some(plane), None, None).unwrap();
    }
}

/// The mean outward unit normal of the face `id`.
fn normal(geometry: &Geometry, id: u32) -> [f64; 3] {
    let mesh = &geometry.mesh;
    crate::geometry::unit(
        geometry.faces[id as usize]
            .triangles
            .iter()
            .fold([0.0; 3], |sum, &t| {
                let [a, b, c] = mesh.triangles[t as usize].map(|v| mesh.vertices[v as usize]);
                let n =
                    crate::geometry::cross(crate::geometry::sub(b, a), crate::geometry::sub(c, a));
                std::array::from_fn(|k| sum[k] + n[k])
            }),
    )
}

/// A solid block with the bounding box of the simple bracket and its supports and loads. The fixed
/// face and the loaded face of the simple bracket cover the full -x and +z sides of the box.
#[test]
#[ignore = "end-to-end runs of some minutes"]
fn a_block_with_the_loads_of_the_simple_bracket_gets_a_shape() {
    let (mut bracket, study) = simple_bracket();
    let solid_study = solid(study.clone());
    let mesh = &bracket.geometry.mesh;
    let size: [f64; 3] = std::array::from_fn(|k| {
        let values = mesh.vertices.iter().map(|p| p[k]);
        values.clone().fold(f64::MIN, f64::max) - values.fold(f64::MAX, f64::min)
    });
    let ids = [study.fixed, study.loaded];
    eprintln!(
        "bracket size {size:?}, normals {:?}, areas {:?}",
        ids.map(|id| normal(&bracket.geometry, id)),
        ids.map(|id| area(&bracket.geometry, id))
    );
    bracket.mesh_size = study.size;
    mesh_and_solve(&mut bracket, &solid_study).unwrap();
    let (bracket_volume, bracket_compliance) = (mass(&bracket, 1.0), compliance(&bracket));
    let normals = ids.map(|id| normal(&bracket.geometry, id));
    let mut block_volume = 0.0;
    for fraction in [0.5, 0.3, 0.0] {
        let mut part = block(size);
        let block_study = Study {
            fixed: face(&part, normals[0]),
            loaded: face(&part, normals[1]),
            ..solid_study.clone()
        };
        part.mesh_size = study.size;
        mesh_and_solve(&mut part, &block_study).unwrap();
        let start = compliance(&part);
        block_volume = mass(&part, 1.0);
        let fraction = if fraction > 0.0 {
            fraction
        } else {
            bracket_volume / block_volume
        };
        let clock = crate::util::par::now();
        let (mut iterations, mut last) = (0, 0.0);
        let reached = part
            .optimize_start_with(
                fraction,
                study.wall,
                Some(study.line),
                [vec![], vec![], vec![]],
                mesh::Constraints::default(),
                None,
                None,
                &mut |k, _, c| {
                    (iterations, last) = (k, c);
                    false
                },
                None,
                true,
            )
            .unwrap();
        let time = crate::util::par::now() - clock;
        let topology = topology(&part.geometry);
        std::fs::write(
            format!("/tmp/claude-1000/fem/o1d-block-{fraction:.2}.stl"),
            part.stl(),
        )
        .unwrap();
        mesh_and_solve(&mut part, &block_study).unwrap();
        eprintln!(
            "| {fraction:.3} | {iterations}, {time:?} | {reached:.3} | {:.3} | {start:.4e} -> {last:.4e}, solid mesh {:.4e} | {topology:?} |",
            mass(&part, 1.0) / block_volume,
            compliance(&part)
        );
    }
    eprintln!(
        "simple bracket: volume {:.3} of the block, compliance {bracket_compliance:.4e}",
        bracket_volume / block_volume
    );
}

/// The volume of the solve mesh of `part` outside `shape`, from the tet centres.
fn volume_outside(part: &Part, shape: &Geometry) -> f64 {
    let fe = part.fe.as_ref().unwrap();
    let bvh = Bvh::new(&shape.mesh);
    fe.tets
        .iter()
        .map(|tet| {
            let corners: [mesh::Point; 4] = std::array::from_fn(|k| fe.nodes[tet[k] as usize]);
            let centre =
                std::array::from_fn(|axis| corners.iter().map(|p| p[axis]).sum::<f64>() / 4.0);
            if bvh.winding_number(&shape.mesh, centre) < 0.5 {
                mesh::volume(corners).abs() / 6.0
            } else {
                0.0
            }
        })
        .sum()
}

#[test]
fn a_second_run_puts_material_back_inside_the_original_part() {
    let (mut part, fixed, loaded) = cantilever([0.0, 0.0, -10.0]);
    let original = part.geometry.clone();
    optimize(&mut part, 0.5, [vec![], vec![], vec![]], None);
    let first = part.geometry.clone();
    let areas = |geometry: &Geometry| {
        (0..original.faces.len() as u32)
            .map(|id| area(geometry, id))
            .collect::<Vec<_>>()
    };
    eprintln!(
        "face areas: original {:?}, first {:?}",
        areas(&original),
        areas(&first)
    );
    let force = [0.0, 10.0, 0.0];
    let mut results = Vec::new();
    for regrow in [false, true] {
        part.replace_geometry(first.clone());
        part.coarse_faces = vec![first.faces.len() as u32 - 1];
        part.mesh(None, None, None, None, None, None, None).unwrap();
        solve(&mut part, vec![fixed], loaded, force, 1.0);
        let (solved, before) = (mass(&part, 1.0), compliance(&part));
        let clock = crate::util::par::now();
        let mut iterations = 0;
        let fraction = part
            .optimize_start_with(
                0.9,
                0.0,
                None,
                [vec![], vec![], vec![]],
                mesh::Constraints::default(),
                None,
                None,
                &mut |k, _, _| {
                    iterations = k;
                    false
                },
                None,
                regrow,
            )
            .unwrap();
        let time = crate::util::par::now() - clock;
        part.mesh(None, None, None, None, None, None, None).unwrap();
        solve(&mut part, vec![fixed], loaded, force, 1.0);
        let (kept, outside) = (
            mass(&part, 1.0) / solved,
            volume_outside(&part, &first) / solved,
        );
        let after = compliance(&part);
        eprintln!(
            "regrow {regrow}: {iterations} iterations, {time:?}, {} design faces, volume {fraction:.3}, mesh volume {kept:.3}, outside the first shape {outside:.4}, compliance {before:.4e} -> {after:.4e}, {} nodes, face areas {:?}",
            part.geometry.faces.len(),
            part.fe.as_ref().unwrap().nodes.len(),
            areas(&part.geometry)
        );
        assert!((fraction - 0.9).abs() < 0.02, "volume fraction {fraction}");
        assert!((kept - 0.9).abs() < 0.02, "mesh volume fraction {kept}");
        results.push((outside, after));
    }
    let [(outside_off, off), (outside_on, on)] = results[..] else {
        unreachable!()
    };
    assert!(outside_off < 0.01, "{outside_off}");
    assert!(outside_on > 0.1, "{outside_on}");
    assert!(on < off, "{on} >= {off}");
    part.restore_original();
    assert_eq!(part.geometry.mesh.vertices, original.mesh.vertices);
    assert_eq!(part.geometry.mesh.triangles, original.mesh.triangles);
}

/// A bar in tension thins until it breaks. The run stops before it solves the broken design.
#[test]
fn a_bar_in_tension_stops_before_it_breaks() {
    let force = [10.0, 0.0, 0.0];
    let (mut part, fixed, loaded) = cantilever(force);
    crate::util::par::take_counts();
    let clock = crate::util::par::now();
    let (mut compliances, mut most) = (Vec::new(), 0);
    let fraction = part
        .optimize_start_with(
            0.3,
            2.0,
            None,
            [vec![], vec![], vec![]],
            mesh::Constraints::default(),
            None,
            None,
            &mut |_, _, c| {
                let pcg = crate::util::par::take_counts()
                    .into_iter()
                    .find(|(name, _)| *name == "pcg iterations")
                    .map_or(0, |(_, n)| n);
                (most, _) = (most.max(pcg), compliances.push(c));
                false
            },
            None,
            true,
        )
        .unwrap();
    let time = crate::util::par::now() - clock;
    let [.., before, last] = compliances[..] else {
        panic!("{compliances:?}")
    };
    eprintln!(
        "{} iterations, {time:?}, at most {most} pcg iterations, volume {fraction:.3}, compliance {before:.4e} then {last:.4e}",
        compliances.len()
    );
    assert!(most < 200, "{most} pcg iterations");
    assert!(fraction > 0.35 && last < 3.0 * before);
    assert_eq!(topology(&part.geometry).0, 1);
    part.mesh(None, None, None, None, None, None, None).unwrap();
    solve(&mut part, vec![fixed], loaded, force, 1.0);
    let result = compliance(&part);
    eprintln!("compliance of the result {result:.4e}");
    assert!(result.is_finite() && result < 3.0 * last);
}
