use wasm_bindgen::prelude::*;

use super::solve::Solution;
use super::{Part, SolveProgress};

/// The part and the result of [`Part::solve_async`].
#[wasm_bindgen]
pub struct SolveOutput {
    part: Option<Part>,
    solution: Option<Result<Solution, JsError>>,
    report: String,
}

#[wasm_bindgen]
impl SolveOutput {
    #[wasm_bindgen(js_name = takePart)]
    pub fn take_part(&mut self) -> Option<Part> {
        self.part.take()
    }

    #[wasm_bindgen(js_name = takeSolution)]
    pub fn take_solution(&mut self) -> Result<Solution, JsError> {
        self.solution
            .take()
            .unwrap_or_else(|| Err(JsError::new("The solution was taken.")))
    }

    /// The variants that ran after the fallbacks, as JSON:
    /// `{"tangent": "...", "solver": "...", "fallback": null | "<reason>"}`.
    #[wasm_bindgen(js_name = gpuReport)]
    pub fn gpu_report(&self) -> String {
        self.report.clone()
    }
}

/// Opens the GPU for the calling thread, compiles all pipelines and returns the adapter name.
#[wasm_bindgen(js_name = initGpu)]
pub async fn init_gpu() -> Result<String, JsError> {
    crate::gpu::init()
        .await
        .map_err(|error| JsError::new(&error))
}

#[wasm_bindgen]
impl Part {
    /// `solve` with the element tangents of the nonlinear assembly on `tangent`: "cpu", "f32" or
    /// "mixed", and the linear solves on `solver`: "cpu", "mixed" (the f32 V-cycle on the GPU) or
    /// "f32" (the whole linear solve on the GPU, only with the "f32" tangent, else "mixed"). After a
    /// GPU failure the solve continues on the next variant. An async export cannot borrow the part,
    /// so the output gives the part back.
    #[allow(clippy::too_many_arguments)]
    #[wasm_bindgen(js_name = solveAsync)]
    pub async fn solve_async(
        mut self,
        material: Vec<f64>,
        gravity: Vec<f64>,
        scale: f64,
        fixed_faces: Vec<u32>,
        fixed_edges: Vec<u32>,
        fixed_vertices: Vec<u32>,
        rests_on_faces: Vec<u32>,
        lift_faces: Vec<u32>,
        load_ids: Vec<u32>,
        load_offsets: Vec<u32>,
        load_values: Vec<f64>,
        callback: Option<SolveProgress>,
        wall_thickness: Option<f64>,
        infill: Option<f64>,
        large_rotation: Option<bool>,
        large_strain: Option<bool>,
        plasticity: Option<bool>,
        fixed_points: Option<Vec<f64>>,
        fixed_radii: Option<Vec<f64>>,
        rest_points: Option<Vec<f64>>,
        lift_points: Option<Vec<f64>>,
        layered: Option<Vec<f64>>,
        contacts: Option<Vec<u32>>,
        displacements: Option<Vec<f64>>,
        arc_length: Option<bool>,
        unload: Option<bool>,
        support_items: Option<Vec<u32>>,
        tangent: String,
        solver: String,
    ) -> SolveOutput {
        let device = tangent
            .parse()
            .and_then(|device| crate::gpu::select(&solver).map(|()| device));
        let solution = match device {
            Ok(device) => {
                self.solve_with(
                    material,
                    gravity,
                    scale,
                    fixed_faces,
                    fixed_edges,
                    fixed_vertices,
                    rests_on_faces,
                    lift_faces,
                    load_ids,
                    load_offsets,
                    load_values,
                    callback,
                    wall_thickness,
                    infill,
                    large_rotation,
                    large_strain,
                    plasticity,
                    fixed_points,
                    fixed_radii,
                    rest_points,
                    lift_points,
                    layered,
                    contacts,
                    displacements,
                    arc_length,
                    unload,
                    support_items,
                    device,
                )
                .await
            }
            Err(error) => Err(JsError::new(&error)),
        };
        let _ = crate::gpu::select("cpu");
        SolveOutput {
            part: Some(self),
            solution: Some(solution),
            report: crate::gpu::report_json(),
        }
    }
}
