use super::*;
use crate::fem::assembly::cell_energies;
use crate::fem::elastic::{core_modulus, part_d};
use crate::fem::is_raw;
use crate::geometry::edge_triangles;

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

/// `fᵀu` of the last solve.
fn compliance(part: &Part) -> f64 {
    let (fe, state) = (part.fe.as_ref().unwrap(), part.last_solve.as_ref().unwrap());
    let nodes: Vec<mesh::Point> = fe
        .nodes
        .iter()
        .map(|p| p.map(|value| state.scale * value))
        .collect();
    let d = part_d(state.material[0], state.material[1], state.layered);
    let core = core_modulus(1.0, state.infill, state.material[3]);
    cell_energies(
        &nodes,
        &fe.tets,
        &fe.prisms,
        &fe.pyramids,
        &d,
        &state.displacement,
    )
    .iter()
    .enumerate()
    .map(|(cell, energy)| {
        2.0 * energy
            * if is_raw(&fe.raw_cells, cell) {
                1.0
            } else {
                core
            }
    })
    .sum()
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

#[test]
fn a_cantilever_at_half_mass_is_stiffer_than_a_uniform_density_change() {
    let mut part = block([40.0, 10.0, 10.0]);
    part.mesh_size = 2.0;
    let (fixed, loaded) = (face(&part, [-1.0, 0.0, 0.0]), face(&part, [1.0, 0.0, 0.0]));
    let areas = [fixed, loaded].map(|id| area(&part.geometry, id));
    part.mesh(None, None, None, None, None, None, None).unwrap();
    solve(&mut part, vec![fixed], loaded, [0.0, 0.0, -10.0], 1.0);
    let (full_mass, full) = (mass(&part, 1.0), compliance(&part));
    let fraction = part
        .optimize_start_with(0.5, 0.0, None, &mut |_, _, _| false)
        .unwrap();
    assert!(
        (fraction - 0.5).abs() < 0.02,
        "band mass fraction {fraction}"
    );
    for (id, original) in [fixed, loaded].into_iter().zip(areas) {
        assert!((area(&part.geometry, id) - original).abs() < 1e-9 * original);
    }
    assert!(
        edge_triangles(&part.geometry.mesh.triangles)
            .values()
            .all(|t| t.len() == 2)
    );
    assert_eq!(mesh_error(&mut part, 0.8, 0.2, 0.4), None);
    assert_eq!(mesh_error(&mut part, 0.0, 0.2, 0.4), None);
    part.mesh(None, None, None, None, None, None, None).unwrap();
    solve(&mut part, vec![fixed], loaded, [0.0, 0.0, -10.0], 1.0);
    let kept = mass(&part, 1.0) / full_mass;
    let optimized = compliance(&part);
    eprintln!("mesh mass {kept:.3}, compliance {full:.4e} -> {optimized:.4e}");
    assert!((kept - 0.5).abs() < 0.02, "mesh mass fraction {kept}");
    assert!(optimized < full / kept, "{optimized} >= {}", full / kept);
}

#[test]
fn a_block_in_bending_with_walls_and_infill_gets_a_hole() {
    let mut part = block([40.0, 5.0, 14.0]);
    part.mesh_size = 2.5;
    let ends = vec![face(&part, [-1.0, 0.0, 0.0]), face(&part, [1.0, 0.0, 0.0])];
    let top = face(&part, [0.0, 0.0, 1.0]);
    part.mesh(Some(1.0), Some(0.2), None, None, None, None, Some(0.5))
        .unwrap();
    solve(&mut part, ends, top, [0.0, 0.0, -10.0], 0.2);
    let fraction = part
        .optimize_start_with(0.7, 1.0, Some(0.5), &mut |_, _, _| false)
        .unwrap();
    let (shells, genus) = topology(&part.geometry);
    eprintln!("mass {fraction:.3}, shells {shells}, genus {genus}");
    assert!(shells > 1 || genus > 0);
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
    let clock = crate::par::now();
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
        crate::par::now() - clock,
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

/// Phase 1 at `mass` of the mesh of `study`, three fitted steps and the last mesh. Writes the
/// STL of the last geometry to `out`.
fn run_study(mut part: Part, study: Study, mass_fraction: f64, out: &str) {
    let total = crate::par::now();
    part.mesh_size = study.size;
    let clock = crate::par::now();
    mesh_and_solve(&mut part, &study).unwrap();
    let (full_mass, start) = (mass(&part, study.infill), compliance(&part));
    eprintln!(
        "start: {} nodes, compliance {start:.4e}, {:?}",
        part.fe.as_ref().unwrap().nodes.len(),
        crate::par::now() - clock
    );
    // The reference: the original part with less infill, at the target mass. The solve takes an
    // infill fraction from 0.05. With no walls, all cells are raw and take the infill fraction.
    let fe = part.fe.as_ref().unwrap();
    let (infill, reference_mass) = if study.wall > 0.0 {
        let infill = ((mass_fraction * full_mass - fe.wall_volume) / fe.core_volume).max(0.05);
        (infill, mass(&part, infill) / full_mass)
    } else {
        (mass_fraction, mass_fraction)
    };
    solve_study(
        &mut part,
        &Study {
            infill,
            ..study.clone()
        },
    )
    .unwrap();
    let reference = compliance(&part);
    solve_study(&mut part, &study).unwrap();
    eprintln!(
        "reference: infill {infill:.3}, mass {reference_mass:.3}, compliance {reference:.4e}"
    );
    let clock = crate::par::now();
    let mut iterations = 0;
    let fraction = part
        .optimize_start_with(
            mass_fraction,
            study.wall,
            Some(study.line),
            &mut |k, _, _| {
                iterations = k;
                false
            },
        )
        .unwrap();
    eprintln!(
        "phase 1: {iterations} iterations, band mass {fraction:.3}, compliance {:.4e}, components {:?}, {:?}",
        part.optimize.as_ref().unwrap().compliance.last().unwrap(),
        topology(&part.geometry),
        crate::par::now() - clock
    );
    for step in 1..=4 {
        let clock = crate::par::now();
        let failed = mesh_and_solve(&mut part, &study).err();
        if let Some(error) = &failed {
            eprintln!("step {step}: {error}");
            if !part.optimize_revert() {
                eprintln!("no meshed geometry of the optimization: the app restores the original");
                return;
            }
            mesh_and_solve(&mut part, &study).unwrap();
        }
        let (kept, now) = (mass(&part, study.infill) / full_mass, compliance(&part));
        let solved = crate::par::now() - clock;
        let band = part.optimize.as_ref().unwrap().band_compliance().unwrap();
        let fe = part.fe.as_ref().unwrap();
        eprintln!(
            "step {step}: {} nodes, mass {kept:.3}, band compliance {band:.4e}, fitted compliance {now:.4e}, band wall {:.4e}, mesh wall {:.4e}, topology {:?}",
            fe.nodes.len(),
            part.optimize.as_ref().unwrap().band_volumes()[0],
            fe.wall_volume,
            topology(&part.geometry),
        );
        if step == 4 || failed.is_some() {
            eprintln!(
                "last mesh: mass {kept:.3}, compliance {start:.4e} -> {now:.4e} (reference {reference:.4e}), {solved:?}"
            );
            break;
        }
        let clock = crate::par::now();
        let fitted = part.optimize_step_with().unwrap();
        eprintln!(
            "step {step}: mesh and solve {solved:?}, mesh mass {kept:.3} ({fitted:.3} of the start), compliance {now:.4e}, update {:?}, components {:?}",
            crate::par::now() - clock,
            topology(&part.geometry)
        );
    }
    eprintln!("total {:?}", crate::par::now() - total);
    std::fs::write(out, part.stl()).unwrap();
}

fn simple_bracket() -> (Part, Study) {
    let part = load_stl(include_bytes!("../tests/data/simple_bracket.stl")).unwrap();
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
    let part = load_stl(include_bytes!("../../../assets/bracket.stl")).unwrap();
    let study = Study {
        material: vec![2900.0, 0.36, 1240e-12, 45.0, 20.0, 1.89, 1.37],
        fixed: face_towards(&part.geometry, [-1.0, 0.0, 0.0]),
        loaded: face_towards(&part.geometry, [0.0, 1.0, 0.0]),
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
        "/tmp/claude-1000/fem/o1b-simple-bracket.stl",
    );
}

#[test]
#[ignore = "an end-to-end run of some minutes"]
fn the_bracket_runs_to_the_end() {
    let (part, study) = bracket();
    run_study(part, study, 0.7, "/tmp/claude-1000/fem/o1b-bracket.stl");
}

#[test]
#[ignore = "an end-to-end run of about a minute"]
fn the_solid_simple_bracket_runs_to_the_end() {
    let (part, study) = simple_bracket();
    run_study(
        part,
        solid(study),
        0.7,
        "/tmp/claude-1000/fem/o1b-simple-bracket-solid.stl",
    );
}

#[test]
#[ignore = "an end-to-end run of some minutes"]
fn the_solid_bracket_runs_to_the_end() {
    let (part, study) = bracket();
    run_study(
        part,
        solid(study),
        0.7,
        "/tmp/claude-1000/fem/o1b-bracket-solid.stl",
    );
}
