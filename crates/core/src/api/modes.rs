use wasm_bindgen::prelude::*;

use super::{Part, SolveProgress};
use crate::fem::Faces;

const MAX_MODES: u32 = 10;

#[wasm_bindgen]
pub struct ModalResult {
    frequencies: Vec<f64>,
    modes: Vec<f32>,
}

#[wasm_bindgen]
impl ModalResult {
    #[wasm_bindgen(getter)]
    pub fn frequencies(&self) -> Vec<f64> {
        self.frequencies.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn modes(&self) -> Vec<f32> {
        self.modes.clone()
    }
}

#[wasm_bindgen]
pub struct BucklingResult {
    factors: Vec<f64>,
    modes: Vec<f32>,
}

#[wasm_bindgen]
impl BucklingResult {
    #[wasm_bindgen(getter)]
    pub fn factors(&self) -> Vec<f64> {
        self.factors.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn modes(&self) -> Vec<f32> {
        self.modes.clone()
    }
}

#[wasm_bindgen]
impl Part {
    #[wasm_bindgen(js_name = checkBuckling)]
    pub fn check_buckling(
        &self,
        modes: u32,
        callback: Option<SolveProgress>,
    ) -> Result<BucklingResult, JsError> {
        if !(1..=MAX_MODES).contains(&modes) {
            return Err(JsError::new(
                "The number of buckling modes must be from 1 to 10.",
            ));
        }
        let fe = self
            .fe
            .as_ref()
            .ok_or_else(|| JsError::new("Solve before checking buckling."))?;
        let state = self
            .last_solve
            .as_ref()
            .ok_or_else(|| JsError::new("Solve before checking buckling."))?;
        if state.large_rotation {
            return Err(JsError::new(
                "The linear buckling check is not available for a large-rotation result.",
            ));
        }
        let nodes = fe
            .nodes
            .iter()
            .map(|position| position.map(|value| state.scale * value))
            .collect::<Vec<_>>();
        let mut progress = |stage: &str, iteration: usize, residual: f64, p: f64| {
            if let Some(callback) = &callback {
                callback.report(&JsValue::UNDEFINED, stage, iteration as u32, residual, p);
            }
        };
        let result = crate::fem::analysis::buckling::check(
            &nodes,
            &fe.tets,
            &fe.prisms,
            &fe.pyramids,
            &fe.raw_cells,
            state.infill,
            state.material,
            state.layered,
            &state.matrix,
            &state.displacement,
            &state.projectors,
            modes as usize,
            &mut progress,
        )
        .map_err(|error| JsError::new(&error))?;
        Ok(BucklingResult {
            factors: result.factors,
            modes: crate::fem::analysis::buckling::surface_modes(
                &result.modes,
                &state.surface_nodes,
            ),
        })
    }

    /// The natural frequencies of the last solved mesh and supports. Loads have no effect.
    #[wasm_bindgen(js_name = checkModal)]
    pub fn check_modal(
        &self,
        modes: u32,
        callback: Option<SolveProgress>,
    ) -> Result<ModalResult, JsError> {
        if !(1..=MAX_MODES).contains(&modes) {
            return Err(JsError::new(
                "The number of vibration modes must be from 1 to 10.",
            ));
        }
        let (Some(fe), Some(state)) = (self.fe.as_ref(), self.last_solve.as_ref()) else {
            return Err(JsError::new("Solve before checking vibration."));
        };
        let nodes = fe
            .nodes
            .iter()
            .map(|position| position.map(|value| state.scale * value))
            .collect::<Vec<_>>();
        let scaled_geometry = self.scaled_geometry(state.scale);
        let mut progress = |stage: &str, iteration: usize, residual: f64, p: f64| {
            if let Some(callback) = &callback {
                callback.report(&JsValue::UNDEFINED, stage, iteration as u32, residual, p);
            }
        };
        let result = crate::fem::analysis::modal::check(
            &nodes,
            &fe.tets,
            &fe.prisms,
            &fe.pyramids,
            &fe.raw_cells,
            Faces::new(&fe.faces, &fe.quads),
            &fe.face_ids,
            &fe.locks,
            Some(scaled_geometry.as_ref().unwrap_or(&self.geometry)),
            &state.supports,
            state.infill,
            state.material,
            state.layered,
            modes as usize,
            &mut progress,
        )
        .map_err(|error| JsError::new(&error))?;
        Ok(ModalResult {
            frequencies: result.frequencies,
            modes: crate::fem::analysis::buckling::surface_modes(
                &result.modes,
                &state.surface_nodes,
            ),
        })
    }
}
