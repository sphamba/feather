//! Benchmark cases of the acceleration study. The native runner and the browser runner use the
//! same cases. Refer to `docs/development/benchmarks.md`.

use wasm_bindgen::prelude::*;

use crate::api::load_stl;
use crate::fem::nonlinear::TangentDevice;
use crate::par::{now, take_counts, take_phases, threads};

/// Name, large rotation and strain, plasticity, contact.
pub const CASES: [(&str, bool, bool, bool); 5] = [
    ("E", false, false, false),
    ("EL", true, false, false),
    ("P", false, true, false),
    ("PL", true, true, false),
    ("PLC", true, true, true),
];

/// Name and global element size in mm. Another size name must be a number, the element size.
pub const SIZES: [(&str, f64); 6] = [
    ("3.5k", 7.5),
    ("5k", 3.6),
    ("20k", 1.8),
    ("50k", 1.2),
    ("100k", 0.9),
    ("200k", 0.68),
];

const WALL: f64 = 1.2;
const INFILL: f64 = 0.2;
/// E, ν, density, yield stress, hardening.
const MATERIAL: [f64; 5] = [3500.0, 0.36, 1.24e-9, 50.0, 100.0];
/// Force on face 1 in the z direction, in N.
const FORCE: f64 = -6000.0;
/// The side face of the cylinder.
const CONTACT_FACE: u32 = 2;

fn number(value: f64) -> String {
    if value.is_finite() {
        value.to_string()
    } else {
        "null".into()
    }
}

fn seconds(time: std::time::Duration) -> String {
    format!("{:.6}", time.as_secs_f64())
}

fn object(entries: impl IntoIterator<Item = (String, String)>) -> String {
    let entries = entries
        .into_iter()
        .map(|(key, value)| format!("\"{key}\":{value}"))
        .collect::<Vec<_>>();
    format!("{{{}}}", entries.join(","))
}

/// Meshes the part and solves one case at one size. The case `M` makes only the mesh. Returns
/// one JSON record. The runner adds the variant, the commit and the platform.
#[wasm_bindgen(js_name = benchRun)]
pub fn run(stl: &[u8], case: &str, size: &str) -> Result<String, JsError> {
    crate::par::block_on(run_with(stl, case, size, TangentDevice::Cpu))
}

/// `run` with the element tangents on `tangent`: "cpu", "f32" or "mixed", and the V-cycle of the
/// linear solve on `solver`: "cpu", "mixed" or "f32" (the whole linear solve in f32 on the GPU,
/// with the f32 tangent). The GPU variants need `initGpu` in the same thread
/// first.
#[cfg(feature = "gpu")]
#[wasm_bindgen(js_name = benchRunAsync)]
pub async fn run_async(
    stl: Vec<u8>,
    case: String,
    size: String,
    tangent: String,
    solver: String,
) -> Result<String, JsError> {
    let tangent = tangent
        .parse()
        .map_err(|error: String| JsError::new(&error))?;
    let (gpu, f32_solver) = match solver.as_str() {
        "cpu" => (false, false),
        "mixed" => (true, false),
        "f32" => (true, true),
        _ => return Err(JsError::new("Unknown solver.")),
    };
    crate::gpu::set_solver(gpu);
    crate::gpu::set_f32_solver(f32_solver);
    let record = run_with(&stl, &case, &size, tangent).await;
    crate::gpu::set_solver(false);
    crate::gpu::set_f32_solver(false);
    record
}

async fn run_with(
    stl: &[u8],
    case: &str,
    size: &str,
    tangent: TangentDevice,
) -> Result<String, JsError> {
    let physics = CASES.iter().find(|(name, ..)| *name == case);
    if physics.is_none() && case != "M" {
        return Err(JsError::new("Unknown case."));
    }
    let mesh_size = match SIZES.iter().find(|(name, _)| *name == size) {
        Some(&(_, h)) => h,
        None => size.parse().map_err(|_| JsError::new("Unknown size."))?,
    };
    take_phases();
    take_counts();
    #[cfg(not(target_arch = "wasm32"))]
    crate::solver::pcg::reset_kernel_timing();
    let started = now();
    let mut part = load_stl(stl)?;
    part.set_mesh_size(mesh_size)?;
    let mesh = part.mesh(Some(WALL), Some(INFILL), None, None, None, None)?;
    let meshed = now();
    let solution = match physics {
        Some(&(_, large, plastic, contact)) => Some(
            part.solve_with(
                MATERIAL.to_vec(),
                vec![0.0; 3],
                1.0,
                vec![0],
                vec![],
                vec![],
                vec![],
                if contact { vec![CONTACT_FACE] } else { vec![] },
                vec![1],
                vec![0],
                vec![1.0, 0.0, 0.0, FORCE],
                None,
                Some(WALL),
                Some(INFILL),
                Some(large),
                Some(large),
                Some(plastic),
                None,
                None,
                None,
                None,
                None,
                None,
                tangent,
            )
            .await?,
        ),
        None => None,
    };
    let finished = now();
    let phases = take_phases();
    let counts = take_counts();
    let count = |name| {
        counts
            .iter()
            .find(|(key, _)| *key == name)
            .map_or(0, |c| c.1)
    };
    let mut fields = vec![
        ("case".into(), format!("\"{case}\"")),
        ("size".into(), format!("\"{size}\"")),
        ("mesh_size".into(), number(mesh_size)),
        ("threads".into(), threads().to_string()),
        ("dof".into(), (3 * mesh.node_count()).to_string()),
        ("nodes".into(), mesh.node_count().to_string()),
        ("tets".into(), mesh.tet_count().to_string()),
        ("prisms".into(), mesh.prism_count().to_string()),
        ("pyramids".into(), mesh.pyramid_count().to_string()),
        (
            "phases".into(),
            object(
                phases
                    .iter()
                    .map(|(name, time)| (name.to_string(), seconds(*time))),
            ),
        ),
        (
            "counts".into(),
            object(
                counts
                    .iter()
                    .map(|(name, n)| (name.to_string(), n.to_string())),
            ),
        ),
        ("mesh".into(), seconds(meshed.saturating_sub(started))),
        ("solve".into(), seconds(finished.saturating_sub(meshed))),
        ("total".into(), seconds(finished.saturating_sub(started))),
        ("newton".into(), count("pcg").to_string()),
        ("pcg".into(), count("pcg iterations").to_string()),
    ];
    #[cfg(not(target_arch = "wasm32"))]
    {
        let kernels = crate::solver::pcg::kernel_timing();
        fields.push((
            "kernels".into(),
            object([
                ("pcg mat-vec".into(), seconds(kernels.outer_pcg_mat_vec)),
                ("chebyshev".into(), seconds(kernels.chebyshev)),
                ("vector ops".into(), seconds(kernels.vector_ops)),
            ]),
        ));
    }
    if let Some(solution) = solution {
        let open_faces = solution.open_faces();
        fields.extend([
            ("load_fraction".into(), number(solution.load_fraction())),
            (
                "max_displacement".into(),
                number(solution.max_deformation()),
            ),
            ("max_von_mises".into(), number(solution.max_von_mises())),
            (
                "max_plastic_strain".into(),
                number(solution.max_plastic_strain()),
            ),
            (
                "open_faces".into(),
                format!(
                    "[{}]",
                    open_faces
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            ),
        ]);
    }
    Ok(object(fields))
}
