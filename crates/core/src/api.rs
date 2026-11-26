use std::collections::{BTreeMap, BTreeSet};

use wasm_bindgen::prelude::*;

use crate::geometry::{Geometry, RenderMesh};
use crate::mesh::{self, TetMesh};
use crate::stl::parse;

#[wasm_bindgen]
pub struct Part {
    geometry: Geometry,
    render: RenderMesh,
}

#[wasm_bindgen]
pub struct VolumeMesh {
    positions: Vec<f32>,
    tets: Vec<u32>,
    boundary_triangles: Vec<u32>,
    boundary_edges: Vec<u32>,
    warnings: Vec<String>,
    passes: u32,
}

impl VolumeMesh {
    fn from_tet_mesh(mesh: &TetMesh) -> Self {
        let mut faces: BTreeMap<[u32; 3], Vec<[u32; 3]>> = BTreeMap::new();
        for &[a, b, c, d] in &mesh.tets {
            for face in [[a, c, b], [a, b, d], [b, c, d], [a, d, c]] {
                let mut key = face;
                key.sort_unstable();
                faces.entry(key).or_default().push(face);
            }
        }
        let boundary_triangles: Vec<[u32; 3]> = faces
            .into_values()
            .filter_map(|oriented| (oriented.len() == 1).then_some(oriented[0]))
            .collect();
        let mut edges = BTreeSet::new();
        for triangle in &boundary_triangles {
            for mut edge in [
                [triangle[0], triangle[1]],
                [triangle[1], triangle[2]],
                [triangle[2], triangle[0]],
            ] {
                edge.sort_unstable();
                edges.insert(edge);
            }
        }
        Self {
            positions: mesh.nodes.iter().flatten().map(|&x| x as f32).collect(),
            tets: mesh.tets.iter().flatten().copied().collect(),
            boundary_triangles: boundary_triangles.iter().flatten().copied().collect(),
            boundary_edges: edges.into_iter().flatten().collect(),
            warnings: mesh.warnings.clone(),
            passes: mesh.passes,
        }
    }
}

#[wasm_bindgen]
impl VolumeMesh {
    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.positions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn tets(&self) -> Vec<u32> {
        self.tets.clone()
    }

    #[wasm_bindgen(getter, js_name = boundaryTriangles)]
    pub fn boundary_triangles(&self) -> Vec<u32> {
        self.boundary_triangles.clone()
    }

    #[wasm_bindgen(getter, js_name = boundaryEdges)]
    pub fn boundary_edges(&self) -> Vec<u32> {
        self.boundary_edges.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn passes(&self) -> u32 {
        self.passes
    }

    #[wasm_bindgen(getter, js_name = nodeCount)]
    pub fn node_count(&self) -> u32 {
        (self.positions.len() / 3) as u32
    }

    #[wasm_bindgen(getter, js_name = tetCount)]
    pub fn tet_count(&self) -> u32 {
        (self.tets.len() / 4) as u32
    }
}

#[wasm_bindgen]
pub fn load_stl(bytes: &[u8]) -> Result<Part, JsError> {
    let geometry = Geometry::from_mesh(parse(bytes)?);
    let render = geometry.render();
    Ok(Part { geometry, render })
}

// Ceiling: each getter copies the array into JS. Upgrade: a zero-copy view or a transfer from the Web Worker.
#[wasm_bindgen]
impl Part {
    pub fn mesh(&self) -> Result<VolumeMesh, JsError> {
        // Ignore progress in this shortcut; upgrade to a caller-provided callback for progress reporting.
        let mut progress = |_: &str, _: u32| {};
        let mesh = mesh::mesh(
            &self.geometry,
            &mesh::Params::default(),
            None,
            &mut progress,
        )
        .map_err(|error| JsError::new(&error.to_string()))?;
        Ok(VolumeMesh::from_tet_mesh(&mesh))
    }

    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.render.positions.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn normals(&self) -> Vec<f32> {
        self.render.normals.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn indices(&self) -> Vec<u32> {
        self.render.indices.clone()
    }

    #[wasm_bindgen(getter, js_name = faceIds)]
    pub fn face_ids(&self) -> Vec<u32> {
        self.render.face_ids.clone()
    }

    #[wasm_bindgen(getter, js_name = edgePositions)]
    pub fn edge_positions(&self) -> Vec<f32> {
        self.render.edge_positions.clone()
    }

    #[wasm_bindgen(getter, js_name = edgeIds)]
    pub fn edge_ids(&self) -> Vec<u32> {
        self.render.edge_ids.clone()
    }

    #[wasm_bindgen(getter, js_name = triangleFace)]
    pub fn triangle_face(&self) -> Vec<u32> {
        self.geometry.triangle_face.clone()
    }

    #[wasm_bindgen(getter, js_name = faceCount)]
    pub fn face_count(&self) -> u32 {
        self.geometry.faces.len() as u32
    }

    #[wasm_bindgen(getter, js_name = edgeCount)]
    pub fn edge_count(&self) -> u32 {
        self.geometry.edges.len() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{cross, dot, sub};

    fn fixture(nodes: Vec<[f64; 3]>, tets: Vec<[u32; 4]>) -> TetMesh {
        TetMesh {
            nodes,
            locks: vec![],
            tets,
            warnings: vec!["test warning".into()],
            passes: 3,
        }
    }

    fn assert_outward(source: &TetMesh, converted: &VolumeMesh) {
        for triangle in converted.boundary_triangles.as_chunks::<3>().0 {
            let ids = *triangle;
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
        let mesh = VolumeMesh::from_tet_mesh(&source);

        assert_eq!(
            mesh.positions,
            vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
        );
        assert_eq!(mesh.tets, vec![0, 1, 2, 3]);
        assert_eq!(
            mesh.boundary_triangles,
            vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3]
        );
        assert_eq!(
            mesh.boundary_edges,
            vec![0, 1, 0, 2, 0, 3, 1, 2, 1, 3, 2, 3]
        );
        assert_eq!(mesh.warnings, vec!["test warning"]);
        assert_eq!(mesh.passes, 3);
        assert_eq!(mesh.node_count(), 4);
        assert_eq!(mesh.tet_count(), 1);
        assert_outward(&source, &mesh);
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
        let mesh = VolumeMesh::from_tet_mesh(&source);

        assert_eq!(mesh.tets, vec![0, 1, 2, 3, 0, 2, 1, 4]);
        assert_eq!(
            mesh.boundary_triangles,
            vec![0, 1, 3, 0, 4, 1, 0, 3, 2, 0, 2, 4, 1, 2, 3, 2, 1, 4]
        );
        assert_eq!(
            mesh.boundary_edges,
            vec![0, 1, 0, 2, 0, 3, 0, 4, 1, 2, 1, 3, 1, 4, 2, 3, 2, 4]
        );
        assert_eq!(mesh.node_count(), 5);
        assert_eq!(mesh.tet_count(), 2);
        assert_outward(&source, &mesh);
    }
}
