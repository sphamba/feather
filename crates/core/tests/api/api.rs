use std::time::Instant;

use feather_core::api::Part;
use feather_core::api::part::load_stl;
use feather_core::api::solve::Solution;
use feather_core::geometry::Geometry;
use feather_core::io::stl::parse;

fn solve_cube(
    part: &mut Part,
    material: [f64; 5],
    plasticity: bool,
    scale: f64,
    load_values: [f64; 4],
) -> Solution {
    part.solve(
        material.to_vec(),
        vec![0.0; 3],
        scale,
        vec![0],
        vec![],
        vec![],
        vec![],
        vec![],
        vec![1],
        vec![0],
        load_values.to_vec(),
        None,
        None,
        None,
        Some(false),
        Some(false),
        Some(plasticity),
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
}

#[test]
fn below_yield_plastic_pressure_matches_equivalent_force() {
    let mut part = load_stl(include_bytes!("../data/cube_ascii.stl")).unwrap();
    let material = [2900.0, 0.36, 0.0, 45.0, 20.0];
    let linear = solve_cube(&mut part, material, false, 10.0, [1.0, 0.0, 0.0, -1200.0]);
    let pressure = solve_cube(&mut part, material, true, 10.0, [0.0, -3.0, 0.0, 0.0]);
    let force = solve_cube(&mut part, material, true, 10.0, [1.0, 0.0, 0.0, -1200.0]);
    assert!(linear.max_von_mises() > 0.0);
    for solution in [&pressure, &force] {
        let difference = linear
            .stress()
            .iter()
            .zip(solution.stress())
            .map(|(linear, actual)| (linear - actual).abs())
            .fold(0.0_f32, f32::max);
        assert!(difference <= 0.01 * linear.max_von_mises() as f32);
        assert_eq!(solution.max_plastic_strain(), 0.0);
    }
}

#[test]
fn plastic_solve_returns_loaded_fields_and_only_permanent_displacement_unloads() {
    let mut part = load_stl(include_bytes!("../data/cube_ascii.stl")).unwrap();
    let solution = solve_cube(
        &mut part,
        [2000.0, 0.3, 0.0, 0.001, 100.0],
        true,
        1.0,
        [1.0, 0.0, 0.0, 1.0],
    );

    assert_eq!(solution.load_fraction(), 1.0);
    assert!(solution.max_deformation() > 0.0);
    assert!(solution.max_von_mises() > 0.0);
    assert!(solution.max_plastic_strain() > 0.0);
    assert!(solution.deformation().iter().any(|value| *value > 0.0));
    assert!(solution.stress().iter().any(|value| *value > 0.0));
    let permanent = solution.permanent_displacement().unwrap();
    assert_eq!(permanent.len(), solution.displacement().len());
    assert!(permanent.iter().any(|value| value.abs() > 0.0));
    assert_ne!(permanent, solution.displacement());
    assert!(
        solution
            .volume_displacement()
            .iter()
            .any(|value| *value != 0.0)
    );
    let volume_permanent = solution.volume_permanent_displacement().unwrap();
    assert_eq!(volume_permanent.len(), solution.volume_displacement().len());
    assert!(volume_permanent.iter().any(|value| value.abs() > 0.0));
    assert_ne!(volume_permanent, solution.volume_displacement());
}

#[test]
#[ignore = "release benchmark"]
fn bracket_plastic_api_wall_times() {
    let bytes = include_bytes!("../../../../assets/bracket.stl");
    let geometry = Geometry::from_mesh(parse(bytes).unwrap());
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for position in &geometry.mesh.vertices {
        for axis in 0..3 {
            low[axis] = low[axis].min(position[axis]);
            high[axis] = high[axis].max(position[axis]);
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| (high[a] - low[a]).total_cmp(&(high[b] - low[b])))
        .unwrap();
    let centers = geometry
        .faces
        .iter()
        .map(|face| {
            let mut center = [0.0; 3];
            let mut count = 0;
            for &triangle in &face.triangles {
                for node in geometry.mesh.triangles[triangle as usize] {
                    let position = geometry.mesh.vertices[node as usize];
                    for axis in 0..3 {
                        center[axis] += position[axis];
                    }
                    count += 1;
                }
            }
            center.map(|value| value / count as f64)
        })
        .collect::<Vec<_>>();
    let fixed = (0..centers.len())
        .min_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let loaded = (0..centers.len())
        .max_by(|&a, &b| centers[a][axis].total_cmp(&centers[b][axis]))
        .unwrap() as u32;
    let mut force = [0.0; 3];
    force[axis] = 10.0;

    for (name, large_rotation, large_strain) in [
        ("small strain", false, false),
        ("large rotation", true, false),
        ("large strain", true, true),
    ] {
        let mut part = load_stl(bytes).unwrap();
        eprintln!("bracket {name}: mesh started");
        part.mesh(None, None, None, None, None, None, None).unwrap();
        eprintln!("bracket {name}: solve started");
        let started = Instant::now();
        let solution = part
            .solve(
                vec![2000.0, 0.3, 0.0, 0.5, 100.0],
                vec![0.0; 3],
                1.0,
                vec![fixed],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![loaded],
                vec![0],
                vec![1.0, force[0], force[1], force[2]],
                None,
                None,
                None,
                Some(large_rotation),
                Some(large_strain),
                Some(true),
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
        let milliseconds = 1000.0 * started.elapsed().as_secs_f64();
        eprintln!(
            "bracket {name}: wall {milliseconds:.3} ms, max |u| {:.9} mm, max Mises {:.9} MPa, max plastic {:.9}, permanent {}, note {:?}",
            solution.max_deformation(),
            solution.max_von_mises(),
            solution.max_plastic_strain(),
            solution.permanent_displacement().is_some(),
            solution.note(),
        );
        assert_eq!(solution.load_fraction(), 1.0);
        assert!(solution.max_deformation() > 0.0);
        assert!(solution.max_von_mises() > 0.0);
        assert!(solution.max_plastic_strain() > 0.0);
        assert!(solution.permanent_displacement().is_some());
    }
}

#[test]
fn solve_tolerances_change_the_stop_criteria() {
    let material = [2000.0, 0.3, 0.0, 0.5, 100.0];
    let iterations = |large_rotation: bool, linear: f64, newton: f64| {
        let mut part = load_stl(include_bytes!("../data/cube_ascii.stl")).unwrap();
        part.set_solve_tolerances(linear, newton).unwrap();
        part.solve(
            material.to_vec(),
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
            Some(large_rotation),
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
        .iterations()
    };
    assert!(iterations(false, 1e-12, 0.0) > iterations(false, 0.0, 0.0));
    assert!(iterations(false, 1e-2, 0.0) < iterations(false, 0.0, 0.0));
    assert!(iterations(true, 0.0, 1e-9) > iterations(true, 0.0, 0.0));
}

#[test]
fn mesh_size_applies_to_the_mesh_and_the_refinement() {
    let tets = |size: f64| {
        let mut part = load_stl(include_bytes!("../data/cube_ascii.stl")).unwrap();
        part.set_mesh_size(size).unwrap();
        let first = part
            .mesh(None, None, None, None, None, None, None)
            .unwrap()
            .tets()
            .len();
        solve_cube(
            &mut part,
            [2000.0, 0.3, 0.0, 0.5, 100.0],
            false,
            1.0,
            [1.0, 0.0, 0.0, 1.0],
        );
        let refined = part
            .refine(None, None, None, None, None, None, None)
            .unwrap()
            .tets()
            .len();
        (first, refined)
    };
    let (default, default_refined) = tets(0.0);
    let (small, small_refined) = tets(0.3);
    assert!(small > default);
    assert!(small_refined > default_refined);
}

#[test]
fn thin_plate_mesh_has_columns_with_regions() {
    let mut part = load_stl(include_bytes!("../../../../assets/thin_plate.stl")).unwrap();
    for (wall, infill, regions) in [
        (None, Some(0.5), [true, false]),
        (None, Some(1.0), [false, true]),
        (Some(0.2), Some(0.5), [true, true]),
        (Some(0.2), Some(1.0), [false, true]),
    ] {
        let mesh = part
            .mesh(wall, infill, None, None, None, None, None)
            .unwrap();
        let cells = mesh.tet_count() + mesh.prism_count() + mesh.pyramid_count();
        let raw = mesh.raw_cells();
        println!(
            "wall {wall:?} infill {infill:?}: {} tets, {} prisms, {} pyramids",
            mesh.tet_count(),
            mesh.prism_count(),
            mesh.pyramid_count()
        );
        assert!(mesh.prism_count() > 0);
        assert_eq!(raw.len(), cells as usize);
        assert_eq!([raw.contains(&0), raw.contains(&1)], regions);
    }
}
