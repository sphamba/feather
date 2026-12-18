#[cfg(feature = "gpu")]
pub mod gpu;
pub mod mesh;
pub mod modes;
mod optimize;
pub mod part;
pub mod solve;
#[cfg(test)]
mod tests;

use wasm_bindgen::prelude::*;

use crate::fem::analysis::elastic::Layered;
use crate::fem::assembly::BsrMatrix;
use crate::fem::model::loads::Load;
use crate::fem::model::supports::Supports;
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, RenderMesh};
use crate::mesh::layer::LayerMesh;
use crate::mesh::tet10::Tet10Mesh;
use mesh::InfillCache;

#[cfg(all(feature = "threads", target_arch = "wasm32"))]
pub use wasm_bindgen_rayon::init_thread_pool;

#[cfg(all(feature = "threads", target_arch = "wasm32"))]
static PANIC_CHANNEL: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[cfg(all(feature = "threads", target_arch = "wasm32"))]
#[wasm_bindgen]
extern "C" {
    type BroadcastChannel;

    #[wasm_bindgen(constructor)]
    fn new(name: &str) -> BroadcastChannel;

    #[wasm_bindgen(method, js_name = postMessage)]
    fn post_message(this: &BroadcastChannel, message: &str);

    #[wasm_bindgen(method)]
    fn close(this: &BroadcastChannel);
}

/// Sets the `BroadcastChannel` name that gets the panics of the pool threads. The caller of a
/// parallel operation waits for each pool thread, so a pool thread panic does not reach it.
#[cfg(all(feature = "threads", target_arch = "wasm32"))]
#[wasm_bindgen(js_name = setPanicChannel)]
pub fn set_panic_channel(name: String) {
    let _ = PANIC_CHANNEL.set(name);
}

/// Throws a panic as a JS string, so that the caller can show it and start a new core.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    std::panic::set_hook(Box::new(|info| {
        let message = format!(
            "The core stopped because of an internal error ({})",
            info.to_string().replace('\n', " ")
        );
        #[cfg(feature = "threads")]
        if rayon::current_thread_index().is_some()
            && let Some(name) = PANIC_CHANNEL.get()
        {
            let channel = BroadcastChannel::new(name);
            channel.post_message(&message);
            channel.close();
        }
        wasm_bindgen::throw_val(JsValue::from_str(&message))
    }));
}

#[wasm_bindgen]
extern "C" {
    pub type MeshProgress;

    #[wasm_bindgen(method, structural, js_name = call)]
    fn call(this: &MeshProgress, this_arg: &JsValue, stage: &str, pass: u32);

    pub type SolveProgress;

    pub type OptimizeProgress;

    pub type OptimizePreview;

    #[wasm_bindgen(method, structural, js_name = call)]
    fn show(this: &OptimizePreview, this_arg: &JsValue, positions: Vec<f32>);

    #[wasm_bindgen(method, structural, js_name = call)]
    fn report(
        this: &OptimizeProgress,
        this_arg: &JsValue,
        iteration: u32,
        mass_fraction: f64,
        compliance: f64,
    ) -> JsValue;

    #[wasm_bindgen(method, structural, js_name = call)]
    fn report(
        this: &SolveProgress,
        this_arg: &JsValue,
        stage: &str,
        iteration: u32,
        residual: f64,
        p: f64,
    ) -> JsValue;
}

type RefineBackup = (MixedMesh, Vec<f64>, Vec<f64>, Option<LastSolve>);

struct MixedMesh {
    solid: Tet10Mesh,
    prisms: Vec<[u32; 15]>,
    pyramids: Vec<[u32; 13]>,
    /// The wall flag of each cell: tetrahedra, then prisms, then pyramids.
    raw_cells: Vec<bool>,
    wall_volume: f64,
    core_volume: f64,
}

impl std::ops::Deref for MixedMesh {
    type Target = Tet10Mesh;

    fn deref(&self) -> &Self::Target {
        &self.solid
    }
}

impl MixedMesh {
    fn from_solid(solid: Tet10Mesh, raw: bool) -> Self {
        let volume = solid
            .tets
            .iter()
            .map(|tet| {
                let positions = tet.map(|node| solid.nodes[node as usize]);
                crate::fem::element::quadrature::TET10_POINTS
                    .iter()
                    .zip(crate::fem::element::quadrature::TET10_WEIGHTS)
                    .map(|(&natural, weight)| {
                        weight * crate::fem::element::tet10_det_j(&positions, natural)
                    })
                    .sum::<f64>()
            })
            .sum();
        Self {
            raw_cells: vec![raw; solid.tets.len()],
            prisms: vec![],
            pyramids: vec![],
            wall_volume: if raw { volume } else { 0.0 },
            core_volume: if raw { 0.0 } else { volume },
            solid,
        }
    }

    fn from_layer(mesh: LayerMesh) -> Self {
        Self {
            solid: Tet10Mesh {
                nodes: mesh.nodes,
                locks: mesh.locks,
                tets: mesh.tets,
                faces: mesh.faces,
                quads: mesh.quads,
                face_ids: mesh.face_ids,
                warnings: mesh.warnings,
            },
            prisms: mesh.prisms,
            pyramids: mesh.pyramids,
            raw_cells: mesh
                .raw_tets
                .into_iter()
                .chain(mesh.raw_prisms)
                .chain(mesh.raw_pyramids)
                .collect(),
            wall_volume: mesh.wall_volume,
            core_volume: mesh.core_volume,
        }
    }
}

struct LastSolve {
    matrix: BsrMatrix,
    displacement: Vec<f64>,
    projectors: Vec<[[f64; 3]; 3]>,
    infill: f64,
    material: [f64; 4],
    layered: Option<Layered>,
    scale: f64,
    surface_nodes: Vec<u32>,
    large_rotation: bool,
    supports: Supports,
    loads: Vec<Load>,
    gravity: [f64; 3],
}

#[wasm_bindgen]
pub struct Part {
    original: Geometry,
    geometry: Geometry,
    render: RenderMesh,
    bvh: Option<Bvh>,
    fe: Option<MixedMesh>,
    h_e: Option<Vec<f64>>,
    epsilon_e: Option<Vec<f64>>,
    refine_backup: Option<RefineBackup>,
    last_solve: Option<LastSolve>,
    /// Repairs made at load.
    warnings: Vec<String>,
    /// Notes about the STL repairs made at load, see `stl::load`.
    repairs: Vec<String>,
    /// `mesh::Params::h_global`.
    mesh_size: f64,
    /// `Supports::linear_tolerance` and `Supports::newton_tolerance` of the next solves.
    solve_tolerances: [Option<f64>; 2],
    infill: InfillCache,
    /// `mesh::Params::coarse_faces`: the new surface of the shape optimization, which has no
    /// curvature finer than the design mesh.
    coarse_faces: Vec<u32>,
}
