pub mod arc_length;
pub mod buckling;
pub mod contact;
pub mod displacement;
pub mod large_rotation;
pub mod large_strain;
pub mod linear;
pub mod modal;
pub mod plasticity;

use std::time::Instant;

use feather_core::fem::analysis::contact::ContactPair;
use feather_core::fem::analysis::elastic::{INFILL_MODULUS_N, Layered};
use feather_core::fem::analysis::nonlinear::solve_nonlinear_external;
use feather_core::fem::assembly::{BsrMatrix, assemble_mixed};
use feather_core::fem::model::loads::Load;
use feather_core::fem::model::supports::{Supports, SurfacePoint, projectors};
use feather_core::fem::{Faces, solve_linear_contact, solve_linear_contact_mixed};
use feather_core::mesh::Point;
use feather_core::solver::pcg::{Couplings, solve_from_with_tolerance};
use feather_core::solver::pmg::Multigrid;

use crate::meshes::{Family, Mesh, Sample, X0};

pub const YOUNG: f64 = 2000.0;
pub const POISSON: f64 = 0.3;
pub const YIELD: f64 = 40.0;
/// Relative residual of the PCG solve. It keeps the solver error below the discretization error
/// of the finest levels.
pub const TOLERANCE: f64 = 1e-10;

pub struct Quantity {
    pub name: &'static str,
    pub reference: f64,
    pub expected_rate: Option<f64>,
    /// The highest error of each family at the first level. A higher error fails the run.
    pub limit: f64,
}

pub struct Level {
    pub n: usize,
    pub h: f64,
    pub dofs: usize,
    pub cells: usize,
    pub seconds: f64,
    pub iterations: usize,
    pub newton: usize,
    pub steps: usize,
    pub values: Vec<f64>,
    /// Rows of the load-response curve, in the columns of `Case::curve`.
    pub curve: Vec<Vec<f64>>,
}

pub struct Case {
    pub id: &'static str,
    pub physics: &'static str,
    pub title: &'static str,
    pub parameters: Vec<(&'static str, f64)>,
    pub quantities: Vec<Quantity>,
    /// Divisions of the first level. The levels use `n`, `2n`, `4n`, `8n`.
    pub base: usize,
    /// Levels of each family, in the order of `Family::ALL`. A family with no level and no note
    /// is not in the results.
    pub levels: [usize; 5],
    /// The reason for the missing levels of each family. `None` is the time budget.
    pub notes: [Option<&'static str>; 5],
    /// Column names of the load-response curve: the load, then the measured values.
    pub curve: &'static [&'static str],
    pub reference_curve: Vec<Vec<f64>>,
    pub run: fn(Family, usize) -> Result<Level, String>,
}

#[derive(Default)]
pub struct Solution {
    pub displacement: Vec<f64>,
    pub iterations: usize,
    pub newton: usize,
    pub steps: usize,
    pub seconds: f64,
    pub curve: Vec<Vec<f64>>,
    pub matrix: Option<BsrMatrix>,
    pub projectors: Vec<[[f64; 3]; 3]>,
    pub pairs: Vec<ContactPair>,
    pub reactions: Vec<Point>,
}

/// Face ids of the root nodes that hold the rigid body modes of a beam with a sliding root.
const LATERAL: u32 = 100;
const VERTICAL: u32 = 101;

/// The root face `x = 0` of a bar with the square section `side` slides on its plane. The 2 root
/// nodes on `y = side/2`, at `z = 0` and `z = side`, have `u_y = 0` in pure bending. They also
/// hold `u_z` at `z = 0`.
pub fn sliding_root(mesh: &mut Mesh, side: f64) -> [(u32, Point); 3] {
    let root = |z: f64| {
        (0..mesh.nodes.len() as u32)
            .min_by(|&i, &j| {
                let distance = |node: u32| {
                    let [x, y, w] = mesh.nodes[node as usize];
                    x.abs() + (y - 0.5 * side).abs() + (w - z).abs()
                };
                distance(i).total_cmp(&distance(j))
            })
            .unwrap()
    };
    let (bottom, top) = (root(0.0), root(side));
    for (node, id) in [(bottom, LATERAL), (top, LATERAL), (bottom, VERTICAL)] {
        mesh.faces.push(vec![node; 6]);
        mesh.face_ids.push(id);
    }
    [
        (X0, [1.0, 0.0, 0.0]),
        (LATERAL, [0.0, 1.0, 0.0]),
        (VERTICAL, [0.0, 0.0, 1.0]),
    ]
}

/// Clamps and sliding faces. A sliding face holds each of its nodes on the plane normal with a
/// one-node face, as a resting point does.
fn constraints(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
) -> (Supports, Vec<[u32; 6]>, Vec<u32>) {
    let mut supports = Supports {
        fixed_nodes: fixed.iter().flat_map(|&id| mesh.nodes_on(id)).collect(),
        ..Supports::default()
    };
    let mut faces = Vec::new();
    let mut face_ids = Vec::new();
    for &(id, normal) in sliding {
        for node in mesh.nodes_on(id) {
            faces.push([node; 6]);
            face_ids.push(id);
        }
        supports.rests_on_faces.push(id);
        supports.point_normals.push((id, normal));
    }
    (supports, faces, face_ids)
}

/// The supports of the app on a Production mesh: the clamps and the sliding faces on the STL face
/// ids, and a resting point with radius 0 on each node of a sliding id with no STL face.
pub fn app_supports(mesh: &Mesh, fixed: &[u32], sliding: &[(u32, Point)]) -> Supports {
    let mut supports = Supports {
        fixed_faces: fixed.iter().flat_map(|&id| mesh.app_ids(id)).collect(),
        ..Supports::default()
    };
    for &(id, normal) in sliding {
        let faces = mesh.app_ids(id);
        if faces.is_empty() {
            let points = mesh.nodes_on(id).into_iter().map(|node| SurfacePoint {
                point: mesh.nodes[node as usize],
                normal,
                radius: 0.0,
            });
            supports.rest_points.extend(points);
        } else {
            supports.rests_on_faces.extend(faces);
        }
    }
    supports
}

/// Adds the TRI6 and QUAD8 faces of the mesh with an id in `loaded` and returns the QUAD8 faces.
/// The ids of the QUAD8 faces go after the ids of all TRI6 faces.
fn add_faces(
    mesh: &Mesh,
    loaded: &[u32],
    faces: &mut Vec<[u32; 6]>,
    face_ids: &mut Vec<u32>,
) -> Result<Vec<[u32; 8]>, String> {
    let (mut quads, mut quad_ids) = (Vec::new(), Vec::new());
    for (face, &id) in mesh.faces.iter().zip(&mesh.face_ids) {
        if !loaded.contains(&id) {
            continue;
        }
        if let Ok(face) = face.as_slice().try_into() {
            faces.push(face);
            face_ids.push(id);
        } else {
            quads.push(
                face.as_slice()
                    .try_into()
                    .map_err(|_| "A face is not TRI6 or QUAD8.")?,
            );
            quad_ids.push(id);
        }
    }
    face_ids.extend(quad_ids);
    Ok(quads)
}

/// The supports, the TRI6 faces, the QUAD8 faces and the face ids of the app solve.
pub type AppInput = (Supports, Vec<[u32; 6]>, Vec<[u32; 8]>, Vec<u32>);

/// The supports and the faces of the app solve. A Production mesh uses `app_supports` and the app
/// faces. A hand-built mesh uses `constraints`, a one-node face on each node of the ids in `held`,
/// and the faces of the ids in `loaded`.
pub fn app_input(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
    held: &[u32],
    loaded: &[u32],
) -> Result<AppInput, String> {
    if let Some(app) = &mesh.app {
        let supports = app_supports(mesh, fixed, sliding);
        return Ok((
            supports,
            app.faces.clone(),
            app.quads.clone(),
            app.face_ids.clone(),
        ));
    }
    let (supports, mut faces, mut face_ids) = constraints(mesh, fixed, sliding);
    for &id in held {
        for node in mesh.nodes_on(id) {
            faces.push([node; 6]);
            face_ids.push(id);
        }
    }
    let quads = add_faces(mesh, loaded, &mut faces, &mut face_ids)?;
    Ok((supports, faces, quads, face_ids))
}

/// The linear solve of `Part::solve` with the input of `app_input`. A Production mesh has the
/// walls and the infill of the mesh. A hand-built mesh has the filament material in all cells and
/// no geometry.
pub fn solve_app(
    mesh: &Mesh,
    (supports, faces, quads, face_ids): &AppInput,
    loads: &[Load],
    (young, poisson, layered): Material,
) -> Result<Solution, String> {
    let started = Instant::now();
    let all = vec![true; mesh.tets.len()];
    let (locks, geometry, raw_cells, infill) = match &mesh.app {
        Some(app) => (
            app.locks.as_slice(),
            Some(&app.geometry),
            app.raw_cells.as_slice(),
            app.infill,
        ),
        None => (&[][..], None, all.as_slice(), 1.0),
    };
    let mut iterations = 0;
    let mut progress = |_: &str, iteration, _, _| iterations = iterations.max(iteration);
    let solution = if mesh.prisms.is_empty() && mesh.pyramids.is_empty() && infill >= 1.0 {
        solve_linear_contact(
            &mesh.nodes,
            &mesh.tets,
            Faces::new(faces, quads),
            face_ids,
            locks,
            geometry,
            [young, poisson, 0.0],
            layered,
            [0.0; 3],
            supports,
            loads,
            &mut progress,
        )?
    } else {
        solve_linear_contact_mixed(
            &mesh.nodes,
            &mesh.tets,
            &mesh.prisms,
            &mesh.pyramids,
            Faces::new(faces, quads),
            face_ids,
            locks,
            geometry,
            raw_cells,
            infill,
            [young, poisson, 0.0, INFILL_MODULUS_N],
            layered,
            [0.0; 3],
            supports,
            loads,
            &mut progress,
        )?
    };
    Ok(Solution {
        displacement: solution.displacement,
        iterations,
        seconds: started.elapsed().as_secs_f64(),
        matrix: Some(solution.matrix),
        projectors: solution.projectors,
        pairs: solution.pairs,
        reactions: solution.reactions,
        ..Solution::default()
    })
}

/// Young's modulus, Poisson's ratio and the layered values of a linear elastic material.
pub type Material = (f64, f64, Option<Layered>);

pub fn solve(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
    f: &[f64],
    loads: &[Load],
) -> Result<Solution, String> {
    solve_material(mesh, fixed, sliding, f, loads, (YOUNG, POISSON, None))
}

/// The linear solve path of `feather_core::fem::solve_linear_mixed` with a load vector from
/// TRI6 and QUAD8 faces. A Production mesh uses the app solve with `loads` in place of `f`.
pub fn solve_material(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
    f: &[f64],
    loads: &[Load],
    material: Material,
) -> Result<Solution, String> {
    if mesh.app.is_some() {
        let input = app_input(mesh, fixed, sliding, &[], &[])?;
        return solve_app(mesh, &input, loads, material);
    }
    let started = Instant::now();
    let (supports, faces, face_ids) = constraints(mesh, fixed, sliding);
    let projectors = projectors(
        &mesh.nodes,
        Faces::tri6(&faces),
        &face_ids,
        &[],
        None,
        &supports,
    );
    let matrix = assemble_mixed(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &vec![true; mesh.tets.len()],
        1.0,
        [material.0, material.1, 0.0, 1.0],
        material.2,
    );
    let mut preconditioner = Multigrid::new_mixed(
        &matrix,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &projectors,
    )?;
    let mut iterations = 0;
    let displacement = solve_from_with_tolerance(
        &matrix,
        f,
        &projectors,
        &Couplings::default(),
        &[],
        TOLERANCE,
        &mut preconditioner,
        &mut |iteration, _, _| iterations = iteration,
    )?;
    Ok(Solution {
        displacement,
        iterations,
        seconds: started.elapsed().as_secs_f64(),
        matrix: Some(matrix),
        projectors,
        ..Solution::default()
    })
}

pub struct Nonlinear {
    pub large_rotation: bool,
    pub large_strain: bool,
    pub hardening: Option<f64>,
    /// Follow the load path through limit points. The curve has each converged step.
    pub arc_length: bool,
}

/// The nonlinear solve of `feather_core::fem::analysis::nonlinear` with the dead load vector `f` and the
/// follower loads on the TRI6 and QUAD8 faces of the mesh. A Production mesh uses the app faces, supports
/// and geometry, with no follower load. Each converged load step adds a curve row: the
/// load fraction times `load`, then the values of `measure`.
#[allow(clippy::too_many_arguments)]
pub fn solve_nonlinear(
    mesh: &Mesh,
    fixed: &[u32],
    sliding: &[(u32, Point)],
    f: &[f64],
    follower: &[Load],
    kind: &Nonlinear,
    load: f64,
    measure: &dyn Fn(&[f64]) -> Vec<f64>,
) -> Result<Solution, String> {
    let started = Instant::now();
    let (mut supports, mut faces, mut face_ids) = constraints(mesh, fixed, sliding);
    let loaded: Vec<u32> = follower
        .iter()
        .flat_map(|load| match load {
            Load::Pressure { faces, .. } | Load::Moment { faces, .. } => faces.clone(),
            _ => Vec::new(),
        })
        .collect();
    let mut quads = add_faces(mesh, &loaded, &mut faces, &mut face_ids)?;
    let (locks, geometry) = match &mesh.app {
        Some(app) => {
            supports = app_supports(mesh, fixed, sliding);
            (faces, quads, face_ids) = (app.faces.clone(), app.quads.clone(), app.face_ids.clone());
            (app.locks.as_slice(), Some(&app.geometry))
        }
        None => (&[][..], None),
    };
    let (mut stage, mut stage_iterations, mut pcg) = (String::new(), 0, 0);
    let (mut newton, mut steps, mut curve, mut peak) = (0, 0, Vec::new(), 0.0);
    let result = solve_nonlinear_external(
        &mesh.nodes,
        &mesh.tets,
        &mesh.prisms,
        &mesh.pyramids,
        &vec![true; mesh.tets.len()],
        Faces::new(&faces, &quads),
        &face_ids,
        locks,
        geometry,
        1.0,
        [
            YOUNG,
            POISSON,
            0.0,
            YIELD,
            kind.hardening.unwrap_or(0.0),
            1.0,
            1.0,
        ],
        None,
        [0.0; 3],
        &supports,
        follower,
        f,
        kind.large_rotation,
        kind.large_strain,
        kind.hardening.is_some(),
        kind.arc_length,
        &mut |name, iteration, _, _| {
            if name != stage {
                pcg += stage_iterations;
                (stage, stage_iterations) = (name.to_string(), 0);
            }
            stage_iterations = stage_iterations.max(iteration);
            false
        },
        &mut |fraction, solution, iterations| {
            if fraction <= peak && !kind.arc_length {
                return;
            }
            peak = fraction;
            newton += iterations;
            steps += 1;
            curve.push(
                [
                    vec![fraction * load],
                    measure(&solution.contact.displacement),
                ]
                .concat(),
            );
        },
    )?;
    Ok(Solution {
        displacement: result.contact.displacement,
        iterations: pcg + stage_iterations,
        newton,
        steps,
        seconds: started.elapsed().as_secs_f64(),
        curve,
        ..Solution::default()
    })
}

/// Column `column` of the curve at the load `load`, linear between the converged steps. NaN if no
/// 2 steps hold the load between them.
pub fn at_load(curve: &[Vec<f64>], load: f64, column: usize) -> f64 {
    curve
        .windows(2)
        .find(|pair| pair[0][0] <= load && load <= pair[1][0])
        .map_or(f64::NAN, |pair| {
            let t = (load - pair[0][0]) / (pair[1][0] - pair[0][0]);
            pair[0][column] + t * (pair[1][column] - pair[0][column])
        })
}

pub fn level(mesh: &Mesh, n: usize, solution: &Solution, values: Vec<f64>) -> Level {
    Level {
        n,
        h: (mesh.volume / mesh.cell_count() as f64).cbrt(),
        dofs: 3 * mesh.nodes.len(),
        cells: mesh.cell_count(),
        seconds: solution.seconds,
        iterations: solution.iterations,
        newton: solution.newton,
        steps: solution.steps,
        values,
        curve: solution.curve.clone(),
    }
}

/// Adds the consistent nodal forces of a traction on the faces with this id. The traction is a
/// function of the position and the outward normal.
pub fn add_traction(mesh: &Mesh, id: u32, f: &mut [f64], traction: impl Fn(Point, Point) -> Point) {
    for point in mesh.face_points(id) {
        let t = traction(point.point, point.normal);
        for (value, &node) in point.values.iter().zip(&point.nodes) {
            for i in 0..3 {
                f[3 * node as usize + i] += value * t[i] * point.area;
            }
        }
    }
}

/// The mean on the faces with this id of a function of the position, the outward normal and the
/// displacement.
pub fn surface_mean(
    mesh: &Mesh,
    id: u32,
    displacement: &[f64],
    value: impl Fn(Point, Point, Point) -> f64,
) -> f64 {
    let mut sum = 0.0;
    let mut area = 0.0;
    for point in mesh.face_points(id) {
        let mut u = [0.0; 3];
        for (shape, &node) in point.values.iter().zip(&point.nodes) {
            for (i, component) in u.iter_mut().enumerate() {
                *component += shape * displacement[3 * node as usize + i];
            }
        }
        sum += value(point.point, point.normal, u) * point.area;
        area += point.area;
    }
    sum / area
}

pub fn sample(mesh: &Mesh, displacement: &[f64], point: Point) -> Result<Sample, String> {
    mesh.sample(displacement, point)
        .ok_or_else(|| format!("No cell contains the point {point:?}."))
}

pub fn stress(sample: &Sample) -> [[f64; 3]; 3] {
    let lambda = YOUNG * POISSON / ((1.0 + POISSON) * (1.0 - 2.0 * POISSON));
    let mu = YOUNG / (2.0 * (1.0 + POISSON));
    let h = sample.gradient;
    let trace = h[0][0] + h[1][1] + h[2][2];
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            mu * (h[i][j] + h[j][i]) + if i == j { lambda * trace } else { 0.0 }
        })
    })
}
