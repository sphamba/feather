pub mod api;
pub mod geometry;
pub mod stl;

use wasm_bindgen::prelude::*;

/// Returns `[triangle count, size x, size y, size z]`.
#[wasm_bindgen]
pub fn stl_info(bytes: &[u8]) -> Result<Vec<f64>, JsError> {
    let mesh = stl::parse(bytes).map_err(|e| JsError::new(&e.to_string()))?;
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in &mesh.vertices {
        for i in 0..3 {
            lo[i] = lo[i].min(v[i]);
            hi[i] = hi[i].max(v[i]);
        }
    }
    Ok(vec![
        mesh.triangles.len() as f64,
        hi[0] - lo[0],
        hi[1] - lo[1],
        hi[2] - lo[2],
    ])
}

#[cfg(test)]
mod tests {
    #[test]
    fn stl_info() {
        let info = super::stl_info(include_bytes!("../../../assets/cube_ascii.stl")).unwrap();
        assert_eq!(info, vec![12.0, 2.0, 2.0, 2.0]);
    }
}
