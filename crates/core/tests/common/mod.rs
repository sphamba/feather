use feather_core::geometry::Geometry;
use feather_core::geometry::infill::infill;
use feather_core::mesh::layer::LayerMesh;
use feather_core::mesh::surface::features::FeatureError;
use feather_core::mesh::{Params, Point};

/// The layered mesh of `geometry` with the infill of 3 walls in `thickness`.
pub fn layered_mesh(
    geometry: &Geometry,
    params: &Params,
    results: Option<&dyn Fn(Point) -> f64>,
    thickness: f64,
    progress: &mut dyn FnMut(&str, u32),
) -> Result<LayerMesh, FeatureError> {
    let solid = infill(geometry, thickness, thickness / 3.0)
        .expect("valid infill")
        .geometry
        .expect("the part has infill");
    feather_core::mesh::layer::layered_mesh(geometry, &solid, params, results, thickness, progress)
}
