use super::mesh::VolumeMesh;
use super::part::load_stl;
use super::solve::{Solution, solve_material};
use super::*;
use crate::fem::analysis::elastic::{INFILL_MODULUS_N, INFILL_STRENGTH_N};
use crate::geometry::{Vertex, cross, dot, sub};
use crate::io::stl::Mesh;
use crate::mesh::tet10::tet10;
use crate::mesh::{self, Lock, TetMesh};

fn fixture(nodes: Vec<[f64; 3]>, tets: Vec<[u32; 4]>) -> TetMesh {
    let node_count = nodes.len();
    TetMesh {
        nodes,
        locks: vec![Lock::Free; node_count],
        boundary_face_ids: vec![0; mesh::boundary_triangles(&tets).len()],
        tets,
        warnings: vec!["test warning".into()],
        passes: 3,
        conflict_counts: Default::default(),
    }
}

fn convert(source: &TetMesh) -> VolumeMesh {
    let geometry = Geometry {
        mesh: Mesh {
            vertices: vec![],
            triangles: vec![],
        },
        triangle_face: vec![],
        faces: vec![],
        edges: vec![],
        vertices: vec![],
        smoothed_edges: Default::default(),
    };
    let converted = tet10(source, &geometry, &Bvh::new(&geometry.mesh));
    VolumeMesh::from_tet10(&converted, source.passes)
}

fn assert_outward(source: &TetMesh, converted: &VolumeMesh) {
    for face in converted.boundary_triangles.as_chunks::<6>().0 {
        let ids: [u32; 3] = face[..3].try_into().unwrap();
        let opposite = source
            .tets
            .iter()
            .find_map(|tet| {
                if ids.iter().all(|id| tet.contains(id)) {
                    tet.iter().find(|id| !ids.contains(id)).copied()
                } else {
                    None
                }
            })
            .expect("boundary face belongs to a tet");
        let [a, b, c] = ids.map(|id| source.nodes[id as usize]);
        let opposite = source.nodes[opposite as usize];
        let normal = cross(sub(b, a), sub(c, a));
        assert!(dot(normal, sub(opposite, a)) < 0.0);
    }
}

#[test]
fn part_vertex_positions_follow_geometry_vertex_ids() {
    let geometry = Geometry {
        mesh: Mesh {
            vertices: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
            triangles: vec![],
        },
        triangle_face: vec![],
        faces: vec![],
        edges: vec![],
        vertices: vec![Vertex { point: 1 }, Vertex { point: 0 }],
        smoothed_edges: Default::default(),
    };
    let part = Part {
        original: geometry.clone(),
        render: geometry.render(),
        geometry,
        bvh: None,
        fe: None,
        h_e: None,
        epsilon_e: None,
        refine_backup: None,
        last_solve: None,
        warnings: Vec::new(),
        repairs: Vec::new(),
        mesh_size: 0.0,
        solve_tolerances: [None; 2],
        infill: None,
        coarse_faces: Vec::new(),
    };

    assert_eq!(part.vertex_positions(), vec![4.0, 5.0, 6.0, 1.0, 2.0, 3.0]);
}

#[test]
fn single_positive_tet_conversion() {
    let source = fixture(
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        vec![[0, 1, 2, 3]],
    );
    let mesh = convert(&source);

    assert_eq!(
        mesh.positions,
        vec![
            0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.0, 0.5, 0.5,
            0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.5, 0.0, 0.5, 0.5,
        ]
    );
    assert_eq!(mesh.tets, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(
        mesh.boundary_triangles,
        vec![
            0, 2, 1, 6, 5, 4, 0, 1, 3, 4, 8, 7, 0, 3, 2, 7, 9, 6, 1, 2, 3, 5, 9, 8,
        ]
    );
    assert_eq!(
        mesh.boundary_edges,
        vec![
            0, 4, 0, 6, 0, 7, 1, 4, 1, 5, 1, 8, 2, 5, 2, 6, 2, 9, 3, 7, 3, 8, 3, 9,
        ]
    );
    assert!(
        mesh.node_tags[..8]
            .as_chunks::<2>()
            .0
            .iter()
            .all(|tag| tag == &[0, u32::MAX])
    );
    assert!(
        mesh.node_tags[8..]
            .as_chunks::<2>()
            .0
            .iter()
            .all(|tag| tag == &[3, 0])
    );
    assert_eq!(mesh.node_tags.len(), 2 * mesh.node_count() as usize);
    assert_eq!(mesh.boundary_face_ids, vec![0; 16]);
    assert_eq!(mesh.surface_indices.len(), 4 * 3 * 4);
    let volume_positions = mesh.positions.as_chunks::<3>().0;
    for (&node, position) in mesh
        .surface_nodes
        .iter()
        .zip(mesh.surface_positions.as_chunks::<3>().0)
    {
        assert_eq!(position, &volume_positions[node as usize]);
    }
    assert_eq!(mesh.warnings, ["test warning"]);
    assert_eq!(mesh.passes, 3);
    assert_eq!(mesh.node_count(), 10);
    assert_eq!(mesh.tet_count(), 1);
    assert_outward(&source, &mesh);
}

#[test]
fn scaled_part_solve_returns_surface_fields() {
    let mut large_strain_alone = None;
    let mut large_strain_and_rotation = None;
    for (large_rotation, large_strain) in
        [(false, false), (true, false), (false, true), (true, true)]
    {
        let mut source = fixture(
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            vec![[0, 1, 2, 3]],
        );
        source.boundary_face_ids = vec![0, 1, 2, 3];
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![],
                triangles: vec![],
            },
            triangle_face: vec![],
            faces: vec![],
            edges: vec![],
            vertices: vec![],
            smoothed_edges: Default::default(),
        };
        let fe = tet10(&source, &geometry, &Bvh::new(&geometry.mesh));
        let tet_count = fe.tets.len();
        let surface_count = VolumeMesh::from_tet10(&fe, 0).surface_positions.len() / 3;
        let render = geometry.render();
        let mut part = Part {
            original: geometry.clone(),
            geometry,
            render,
            bvh: None,
            fe: Some(MixedMesh::from_solid(fe, false)),
            h_e: None,
            epsilon_e: None,
            refine_backup: None,
            last_solve: None,
            warnings: Vec::new(),
            repairs: Vec::new(),
            mesh_size: 0.0,
            solve_tolerances: [None; 2],
            infill: None,
            coarse_faces: Vec::new(),
        };
        let solution = part
            .solve(
                vec![2000.0, 0.3, 0.0],
                vec![0.0; 3],
                10.0,
                vec![0],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![3],
                vec![0],
                vec![1.0, 0.0, 0.0, 1.0],
                None,
                Some(0.2),
                Some(0.5),
                Some(large_rotation),
                Some(large_strain),
                Some(false),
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
            .unwrap();
        assert_eq!(solution.warnings, part.fe.as_ref().unwrap().warnings);
        assert_eq!(solution.warnings[0], "test warning");
        assert_eq!(solution.deformation().len(), surface_count);
        assert_eq!(solution.core_stress_components().len(), 60);
        assert_eq!(solution.stress().len(), surface_count);
        assert_eq!(solution.displacement().len(), 3 * surface_count);
        assert_eq!(solution.volume_displacement().len(), 3 * 10);
        assert_eq!(solution.plastic_strain().len(), surface_count);
        assert_eq!(solution.volume_plastic_strain().len(), 10);
        assert!(solution.plastic_strain().iter().all(|&value| value == 0.0));
        assert!(
            solution
                .volume_plastic_strain()
                .iter()
                .all(|&value| value == 0.0)
        );
        assert_eq!(solution.max_plastic_strain(), 0.0);
        assert!(solution.displacement().iter().all(|v| v.is_finite()));
        assert!(solution.stress().iter().all(|v| v.is_finite()));
        assert!(part.h_e.is_some() && part.epsilon_e.is_some());
        let h_e = part.h_e.as_ref().unwrap();
        let epsilon_e = part.epsilon_e.as_ref().unwrap();
        assert_eq!(h_e.len(), tet_count);
        assert_eq!(epsilon_e.len(), tet_count);
        assert!(h_e.iter().all(|value| value.is_finite()));
        assert!(epsilon_e.iter().all(|value| value.is_finite()));
        assert!(solution.max_deformation() > 0.0);
        assert!(
            solution
                .max_deformation_at()
                .iter()
                .all(|&value| { value.abs() < 1e-10 || (value.abs() - 10.0).abs() < 1e-10 })
        );
        assert_eq!(
            part.last_solve.as_ref().unwrap().large_rotation,
            large_rotation || large_strain
        );
        if large_strain && !large_rotation {
            large_strain_alone = Some(solution.volume_displacement());
        }
        if large_strain && large_rotation {
            large_strain_and_rotation = Some(solution.volume_displacement());
        }
    }
    let alone = large_strain_alone.unwrap();
    let combined = large_strain_and_rotation.unwrap();
    let difference = alone
        .iter()
        .zip(&combined)
        .fold(0.0_f32, |maximum, (a, b)| maximum.max((a - b).abs()));
    eprintln!("LS 5: largeStrain flag combination maximum difference {difference}");
    assert_eq!(alone, combined);
}

#[test]
fn implicit_mesh_solve_returns_mesh_warnings_and_none_for_a_flat_cube() {
    let mut part = load_stl(include_bytes!("../../../tests/data/cube_ascii.stl")).unwrap();
    assert!(part.fe.is_none());

    let solution = part
        .solve(
            vec![2000.0, 0.3, 0.0],
            vec![0.0; 3],
            1.0,
            vec![0],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![1],
            vec![0],
            vec![1.0, 0.0, 0.0, 1.0],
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
            None,
            None,
            None,
        )
        .unwrap();

    assert!(solution.warnings.is_empty(), "{:?}", solution.warnings);
    assert_eq!(solution.warnings, part.fe.as_ref().unwrap().warnings);
}

#[test]
fn stored_geometry_and_mesh_solve_like_the_original() {
    let cube = include_bytes!("../../../tests/data/cube_ascii.stl");
    let plate = include_bytes!("../../../../../assets/thin_plate.stl");
    for (stl, wall, infill) in [(&cube[..], Some(1.0), Some(0.2)), (&plate[..], None, None)] {
        stored_mesh_solves_like_the_original(stl, wall, infill);
    }
}

fn stored_mesh_solves_like_the_original(stl: &[u8], wall: Option<f64>, infill: Option<f64>) {
    let solve = |part: &mut Part| {
        part.solve(
            vec![2000.0, 0.3, 0.0],
            vec![0.0; 3],
            1.0,
            vec![0],
            vec![],
            vec![],
            vec![],
            vec![],
            vec![1],
            vec![0],
            vec![1.0, 0.0, 0.0, 1.0],
            None,
            Some(1.0),
            Some(0.2),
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
        .unwrap()
        .volume_displacement
    };
    let mut original = load_stl(stl).unwrap();
    let meshed = original
        .mesh(wall, infill, None, None, None, None, None)
        .unwrap();
    assert_eq!(meshed.boundary_quads.is_empty(), wall.is_some());
    let expected = solve(&mut original);

    let geometry = &original.geometry;
    let mut offsets = vec![];
    let mut points = vec![];
    for edge in &geometry.edges {
        offsets.push(points.len() as u32);
        points.extend(&edge.points);
    }
    let mut restored = load_stl(stl).unwrap();
    restored
        .set_geometry(
            geometry.mesh.vertices.iter().flatten().copied().collect(),
            geometry.mesh.triangles.iter().flatten().copied().collect(),
            geometry.triangle_face.clone(),
            points,
            offsets,
            geometry
                .vertices
                .iter()
                .map(|vertex| vertex.point)
                .collect(),
        )
        .unwrap();
    for (edge, stored) in geometry.edges.iter().zip(&restored.geometry.edges) {
        assert_eq!(edge.faces.first(), stored.faces.first());
        assert_eq!(edge.faces.last(), stored.faces.last());
    }
    let mesh = restored
        .set_mesh(
            original
                .fe
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .flatten()
                .copied()
                .collect(),
            meshed.tets(),
            meshed.prisms(),
            meshed.pyramids(),
            meshed.raw_cells(),
            meshed.node_tags(),
            meshed.boundary_triangles(),
            meshed.boundary_quads(),
            original.fe.as_ref().unwrap().face_ids.clone(),
            meshed.wall_volume(),
            meshed.core_volume(),
            meshed.warnings(),
            meshed.passes(),
        )
        .unwrap();
    assert_eq!(mesh.node_tags, meshed.node_tags);
    assert_eq!(mesh.surface_nodes, meshed.surface_nodes);
    assert_eq!(mesh.boundary_face_ids, meshed.boundary_face_ids);
    assert_eq!(solve(&mut restored), expected);
}

#[test]
fn study_geometry_refuses_faces_and_edges_that_do_not_match_the_mesh() {
    let stl = include_bytes!("../../../tests/data/cube_ascii.stl");
    let tetrahedron = |faces: [u32; 4], first: u32, edge: Vec<u32>| {
        let mut part = load_stl(stl).unwrap();
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            part.set_geometry(
                vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                vec![first, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
                faces.to_vec(),
                edge,
                vec![0],
                vec![0],
            )
            .is_ok()
        }))
        .map_err(|panic| *panic.downcast::<&str>().unwrap())
    };
    let refused = Err("cannot call wasm-bindgen imported functions on non-wasm targets");
    assert_eq!(tetrahedron([0, 1, 2, 3], 0, vec![0, 1]), Ok(true));
    // An empty face is valid: the shape optimization keeps the ids of the removed faces.
    assert_eq!(tetrahedron([0, 1, 2, 4], 0, vec![0, 1]), Ok(true));
    assert_eq!(tetrahedron([0, 1, 2, 3], 1, vec![0, 1]), refused);
    assert_eq!(tetrahedron([0, 1, 2, 3], 0, vec![0, 1, 1]), refused);
}

#[test]
fn load_history_keeps_each_step_with_its_forces_and_reactions() {
    let mut part = load_stl(include_bytes!("../../../tests/data/cube_ascii.stl")).unwrap();
    let geometry = &part.geometry;
    let top = geometry
        .mesh
        .triangles
        .iter()
        .zip(&geometry.triangle_face)
        .find(|(triangle, _)| {
            triangle
                .iter()
                .all(|&vertex| geometry.mesh.vertices[vertex as usize][2] > 0.5)
        })
        .map(|(_, &face)| face)
        .unwrap();
    let mut solve = |force: f64, large_rotation: bool, plasticity: bool, unload: bool| {
        part.solve(
            vec![2000.0, 0.3, 0.0, 30.0, 200.0],
            vec![0.0; 3],
            1.0,
            vec![0],
            vec![],
            vec![],
            vec![],
            vec![],
            if force > 0.0 { vec![top] } else { vec![] },
            if force > 0.0 { vec![0] } else { vec![] },
            if force > 0.0 {
                vec![1.0, 0.0, 0.0, force]
            } else {
                vec![]
            },
            None,
            None,
            None,
            Some(large_rotation),
            None,
            Some(plasticity),
            None,
            None,
            None,
            None,
            None,
            None,
            (force == 0.0).then(|| vec![1.0, top as f64, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.2, 0.0]),
            None,
            Some(unload),
            None,
        )
        .unwrap()
    };

    let at_surface = |solution: &Solution, values: &[f32]| -> Vec<f32> {
        solution
            .surface_nodes()
            .iter()
            .map(|&node| values[node as usize])
            .collect()
    };
    let linear = solve(40.0, false, false, true);
    let nodes = linear.node_regions().len();
    assert_eq!(linear.history_scalars()[0], 1.0);
    assert_eq!(linear.history_scalars()[1], linear.max_deformation());
    assert_eq!(linear.history_displacement(), linear.volume_displacement());
    assert_eq!(
        at_surface(&linear, &linear.history_stress()),
        linear.stress()
    );
    assert_eq!(
        linear.history_stress_components(),
        linear.stress_components()
    );
    let [mean, force] = [0, 3].map(|start| linear.history_loads()[start..start + 3].to_vec());
    assert!(mean[2] > 0.0, "{mean:?}");
    assert!(
        (force[2] - 40.0).abs() < 1e-9 && force[0].abs() < 1e-9,
        "{force:?}"
    );
    assert!(linear.history_reactions().is_empty());

    // The unload releases the displacement items, thus their reaction at zero load is zero.
    for (force, large_rotation) in [(0.0, false), (0.0, true), (200.0, true)] {
        let plastic = solve(force, large_rotation, true, true);
        let scalars = plastic.history_scalars();
        let fractions = scalars.iter().step_by(4).copied().collect::<Vec<_>>();
        let steps = fractions.len();
        let peak = fractions.iter().position(|&value| value == 1.0).unwrap();
        assert!(peak > 0 && steps > peak + 1, "{fractions:?}");
        assert!(fractions[..=peak].windows(2).all(|pair| pair[0] < pair[1]));
        assert!(fractions[peak..].windows(2).all(|pair| pair[0] > pair[1]));
        assert_eq!(fractions.last(), Some(&0.0));
        assert!(scalars[4 * peak + 3] > 0.0);
        let reactions = plastic.history_reactions();
        assert_eq!(reactions.len(), plastic.reactions().len() * steps);
        if force == 0.0 {
            assert_eq!(reactions[3 * peak..3 * peak + 3], plastic.reactions());
            assert!(reactions[2].abs() < reactions[3 * peak + 2].abs());
            assert_eq!(reactions[3 * (steps - 1)..], [0.0; 3]);
            let hardened = 30.0 + 200.0 * scalars[4 * (steps - 1) + 3];
            assert!(
                scalars[4 * (steps - 1) + 2] < 1.05 * hardened,
                "{scalars:?}"
            );
            let permanent = plastic.permanent_displacement().unwrap();
            let lift = permanent
                .iter()
                .skip(2)
                .step_by(3)
                .fold(0.0, |a: f32, &b| a.max(b));
            assert!(lift > 0.0 && lift < 0.2, "{lift}");
        } else {
            let loads = plastic.history_loads();
            assert_eq!(loads.len(), 6 * steps);
            assert!((loads[6 * peak + 5] - force).abs() < 0.05 * force);
            assert!(loads[6 * (steps - 1) + 5].abs() < 1e-9);
        }
        let displacement = plastic.history_displacement();
        assert_eq!(displacement.len(), 3 * nodes * steps);
        assert_eq!(
            displacement[3 * nodes * peak..][..3 * nodes],
            plastic.volume_displacement()
        );
        assert_eq!(
            plastic.history_stress_components()[6 * nodes * peak..][..6 * nodes],
            plastic.stress_components()
        );
        assert_eq!(
            at_surface(&plastic, &plastic.history_stress()[nodes * peak..]),
            plastic.stress()
        );
        assert_eq!(
            plastic.history_plastic_strain()[nodes * peak..][..nodes],
            plastic.volume_plastic_strain()
        );
        let permanent = plastic.volume_permanent_displacement().unwrap();
        let last = &displacement[displacement.len() - permanent.len()..];
        for (step, permanent) in last.iter().zip(&permanent) {
            assert!((step - permanent).abs() < 1e-6, "{step} {permanent}");
        }
    }

    for large_rotation in [false, true] {
        let loaded = solve(0.0, large_rotation, true, false);
        let fractions = loaded
            .history_scalars()
            .iter()
            .step_by(4)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(fractions.last(), Some(&1.0), "{fractions:?}");
        assert!(fractions.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(loaded.max_plastic_strain() > 0.0);
        assert!(loaded.permanent_displacement().is_none());
        assert!(loaded.volume_permanent_displacement().is_none());
        assert_eq!(loaded.note(), None);
    }
}

#[test]
fn support_reactions_balance_the_loads_and_split_the_shared_nodes() {
    let mut part = load_stl(include_bytes!("../../../tests/data/cube_ascii.stl")).unwrap();
    part.solve_tolerances = [Some(1e-10), Some(1e-10)];
    let geometry = &part.geometry;
    let face_at = |axis: usize, value: f64| {
        geometry
            .mesh
            .triangles
            .iter()
            .zip(&geometry.triangle_face)
            .find(|(triangle, _)| {
                triangle.iter().all(|&vertex| {
                    (geometry.mesh.vertices[vertex as usize][axis] - value).abs() < 1e-9
                })
            })
            .map(|(_, &face)| face)
            .unwrap()
    };
    let [bottom, side, top] =
        [(2, -1.0), (0, -1.0), (2, 1.0)].map(|(axis, value)| face_at(axis, value));
    let force = [5.0, 0.0, -10.0];
    let mut solve = |fixed: Vec<u32>,
                     rests: Vec<u32>,
                     lift: Vec<u32>,
                     items: Vec<u32>,
                     large_rotation: bool,
                     displacements: Option<Vec<f64>>| {
        part.solve(
            vec![2000.0, 0.3, 0.0],
            vec![0.0; 3],
            1.0,
            fixed,
            vec![],
            vec![],
            rests,
            lift,
            vec![top],
            vec![0],
            vec![1.0, force[0], force[1], force[2]],
            None,
            None,
            None,
            Some(large_rotation),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            displacements,
            None,
            None,
            (!items.is_empty()).then_some(items),
        )
        .unwrap()
    };
    let sum = |values: &[f64]| -> [f64; 3] {
        std::array::from_fn(|axis| values.iter().skip(axis).step_by(3).sum())
    };
    let size = |vector: [f64; 3]| vector.iter().map(|value| value * value).sum::<f64>().sqrt();

    for (fixed, lift, items, large_rotation) in [
        (vec![bottom], vec![], vec![0], false),
        (vec![bottom], vec![], vec![0], true),
        (vec![side], vec![bottom], vec![0, 1], false),
    ] {
        let solution = solve(fixed, vec![], lift, items, large_rotation, None);
        let reactions = solution.support_reactions();
        let total = sum(&reactions);
        let balance = std::array::from_fn(|axis| total[axis] + force[axis]);
        assert!(size(balance) < 1e-6 * size(force), "{reactions:?}");
        assert_eq!(
            solution.history_support_reactions().len(),
            reactions.len() * solution.history_scalars().len() / 4
        );
    }

    let split =
        solve(vec![bottom, side], vec![], vec![], vec![0, 1], false, None).support_reactions();
    let whole =
        solve(vec![bottom, side], vec![], vec![], vec![0, 0], false, None).support_reactions();
    assert_eq!(split.len(), 6);
    assert!(size(sum(&split[..3])) > 0.0 && size(sum(&split[3..])) > 0.0);
    let difference: [f64; 3] = std::array::from_fn(|axis| sum(&split)[axis] - whole[axis]);
    assert!(size(difference) < 1e-9 * size(force), "{split:?} {whole:?}");

    let rested = solve(vec![side], vec![bottom], vec![], vec![0, 1], false, None);
    let rested = rested.support_reactions();
    let total = sum(&rested);
    let balance: [f64; 3] = std::array::from_fn(|axis| total[axis] + force[axis]);
    assert!(size(balance) < 1e-6 * size(force), "{rested:?}");
    assert!(
        rested[3].abs() + rested[4].abs() < 1e-9 * size(force),
        "{rested:?}"
    );
    assert!(rested[5] > 0.0, "{rested:?}");

    let lifted = Some(vec![
        1.0, top as f64, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.0,
    ]);
    let alone = solve(vec![bottom], vec![], vec![], vec![], false, lifted.clone());
    let with_items = solve(vec![bottom], vec![], vec![], vec![0], false, lifted);
    assert_eq!(alone.reactions(), with_items.reactions());
    assert!(alone.support_reactions().is_empty());
    let total = sum(&with_items.support_reactions());
    let balance: [f64; 3] =
        std::array::from_fn(|axis| total[axis] + with_items.reactions()[axis] + force[axis]);
    assert!(size(balance) < 1e-6 * size(total), "{balance:?}");
}

#[test]
fn plasticity_requires_five_material_values() {
    let error = solve_material(&[2000.0, 0.3, 0.0], true).unwrap_err();
    let nonplastic = solve_material(&[2000.0, 0.3, 0.0], false).unwrap();
    assert_eq!(&nonplastic[..3], &[2000.0, 0.3, 0.0]);
    assert_eq!(nonplastic[5..], [INFILL_STRENGTH_N, INFILL_MODULUS_N]);
    assert!(solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 0.0], true).is_err());
    assert_eq!(
        solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 1.0], true).unwrap()[5],
        1.0
    );
    assert!(solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 1.0, 9.0], true).is_err());
    assert_eq!(
        solve_material(&[2000.0, 0.3, 0.0, 30.0, 0.0, 1.0, 2.0], true).unwrap()[5..],
        [1.0, 2.0]
    );
    assert!(error.contains("Plasticity requires 5 material values"));
}

#[test]
fn two_positive_tets_sharing_face_conversion() {
    let source = fixture(
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ],
        vec![[0, 1, 2, 3], [0, 2, 1, 4]],
    );
    let mesh = convert(&source);

    assert_eq!(
        mesh.tets,
        vec![
            0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 0, 2, 1, 4, 7, 6, 5, 11, 12, 13
        ]
    );
    assert_eq!(
        mesh.boundary_triangles,
        vec![
            0, 1, 3, 5, 9, 8, 0, 4, 1, 11, 13, 5, 0, 3, 2, 8, 10, 7, 0, 2, 4, 7, 12, 11, 1, 2, 3,
            6, 10, 9, 2, 1, 4, 6, 13, 12,
        ]
    );
    assert_eq!(
        mesh.boundary_edges,
        vec![
            0, 5, 0, 7, 0, 8, 0, 11, 1, 5, 1, 6, 1, 9, 1, 13, 2, 6, 2, 7, 2, 10, 2, 12, 3, 8, 3, 9,
            3, 10, 4, 11, 4, 12, 4, 13,
        ]
    );
    assert!(mesh.boundary_edges.as_chunks::<2>().0.iter().all(|edge| {
        let [a, b] = *edge;
        (a < 5) != (b < 5)
    }));
    assert_eq!(mesh.boundary_face_ids, vec![0; 24]);
    assert_eq!(mesh.surface_indices.len(), 6 * 4 * 3);
    assert_eq!(mesh.surface_nodes.len() * 3, mesh.surface_positions.len());
    assert_eq!(mesh.node_count(), 14);
    assert_eq!(mesh.tet_count(), 2);
    assert_outward(&source, &mesh);
}

mod optimize;
