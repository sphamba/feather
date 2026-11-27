use std::collections::BTreeSet;

use wasm_bindgen::prelude::*;

use crate::geometry::{Geometry, RenderMesh, render_surface};
use crate::mesh::{self, Lock, TetMesh};
use crate::stl::parse;

#[wasm_bindgen]
extern "C" {
    pub type MeshProgress;

    #[wasm_bindgen(method, structural, js_name = call)]
    fn call(this: &MeshProgress, this_arg: &JsValue, stage: &str, pass: u32);
}

#[wasm_bindgen]
pub struct Part {
    geometry: Geometry,
    render: RenderMesh,
}

#[wasm_bindgen]
pub struct VolumeMesh {
    positions: Vec<f32>,
    surface_positions: Vec<f32>,
    surface_normals: Vec<f32>,
    surface_indices: Vec<u32>,
    tets: Vec<u32>,
    boundary_triangles: Vec<u32>,
    boundary_edges: Vec<u32>,
    /// Lock-kind and entity-id pairs, two values per node.
    node_tags: Vec<u32>,
    boundary_face_ids: Vec<u32>,
    warnings: Vec<String>,
    passes: u32,
}

impl VolumeMesh {
    fn from_tet_mesh(mesh: &TetMesh) -> Self {
        let boundary_triangles = mesh::boundary_triangles(&mesh.tets);
        let surface = render_surface(&mesh.nodes, &boundary_triangles, &mesh.boundary_face_ids);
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
            surface_positions: surface.positions,
            surface_normals: surface.normals,
            surface_indices: surface.indices,
            tets: mesh.tets.iter().flatten().copied().collect(),
            boundary_triangles: boundary_triangles.iter().flatten().copied().collect(),
            boundary_edges: edges.into_iter().flatten().collect(),
            node_tags: mesh
                .locks
                .iter()
                .flat_map(|lock| match *lock {
                    Lock::Free => [0, u32::MAX],
                    Lock::Corner(id) => [1, id],
                    Lock::Edge(id) => [2, id],
                    Lock::Face(id) => [3, id],
                })
                .collect(),
            boundary_face_ids: mesh.boundary_face_ids.clone(),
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

    #[wasm_bindgen(getter, js_name = surfacePositions)]
    pub fn surface_positions(&self) -> Vec<f32> {
        self.surface_positions.clone()
    }

    #[wasm_bindgen(getter, js_name = surfaceNormals)]
    pub fn surface_normals(&self) -> Vec<f32> {
        self.surface_normals.clone()
    }

    #[wasm_bindgen(getter, js_name = surfaceIndices)]
    pub fn surface_indices(&self) -> Vec<u32> {
        self.surface_indices.clone()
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

    #[wasm_bindgen(getter, js_name = nodeTags)]
    pub fn node_tags(&self) -> Vec<u32> {
        self.node_tags.clone()
    }

    #[wasm_bindgen(getter, js_name = boundaryFaceIds)]
    pub fn boundary_face_ids(&self) -> Vec<u32> {
        self.boundary_face_ids.clone()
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
    pub fn mesh(&self, callback: Option<MeshProgress>) -> Result<VolumeMesh, JsError> {
        // Cancellation is not available yet; upgrade the progress callback to return a stop flag.
        let mut progress = |stage: &str, pass: u32| {
            if let Some(callback) = &callback {
                callback.call(&JsValue::UNDEFINED, stage, pass);
            }
        };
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

    #[wasm_bindgen(getter, js_name = vertexPositions)]
    pub fn vertex_positions(&self) -> Vec<f32> {
        self.geometry
            .vertices
            .iter()
            .flat_map(|vertex| self.geometry.mesh.vertices[vertex.point as usize].map(|x| x as f32))
            .collect()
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
    use crate::geometry::{Vertex, cross, dot, sub};
    use crate::stl::Mesh;

    fn fixture(nodes: Vec<[f64; 3]>, tets: Vec<[u32; 4]>) -> TetMesh {
        let node_count = nodes.len();
        TetMesh {
            nodes,
            locks: vec![Lock::Free; node_count],
            boundary_face_ids: vec![0; mesh::boundary_triangles(&tets).len()],
            tets,
            warnings: vec!["test warning".into()],
            passes: 3,
            conflict_counts: Default::default(),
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
    fn part_vertex_positions_follow_geometry_vertex_ids() {
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
                triangles: vec![],
            },
            triangle_face: vec![],
            faces: vec![],
            edges: vec![],
            vertices: vec![Vertex { point: 1 }, Vertex { point: 0 }],
        };
        let part = Part {
            render: geometry.render(),
            geometry,
        };

        assert_eq!(part.vertex_positions(), vec![4.0, 5.0, 6.0, 1.0, 2.0, 3.0]);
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
        assert_eq!(
            mesh.node_tags,
            vec![0, u32::MAX, 0, u32::MAX, 0, u32::MAX, 0, u32::MAX]
        );
        assert_eq!(mesh.boundary_face_ids, vec![0; 4]);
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
