use std::collections::BTreeSet;

use wasm_bindgen::prelude::*;

use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, RenderMesh, render_surface};
use crate::mesh::tet10::{Tet10Mesh, tet10};
use crate::mesh::{self, Lock};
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
    bvh: Option<Bvh>,
    fe: Option<Tet10Mesh>,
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
    fn from_tet10(mesh: &Tet10Mesh, passes: u32) -> Self {
        let mut surface_triangles = Vec::with_capacity(4 * mesh.faces.len());
        let mut surface_face_ids = Vec::with_capacity(4 * mesh.faces.len());
        for (&[a, b, c, ab, bc, ca], &id) in mesh.faces.iter().zip(&mesh.face_ids) {
            surface_triangles.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            surface_face_ids.extend([id; 4]);
        }
        let surface = render_surface(&mesh.nodes, &surface_triangles, &surface_face_ids);
        let mut edges = BTreeSet::new();
        for &[a, b, c, ab, bc, ca] in &mesh.faces {
            for (u, v) in [(a, ab), (ab, b), (b, bc), (bc, c), (c, ca), (ca, a)] {
                edges.insert([u.min(v), u.max(v)]);
            }
        }
        Self {
            positions: mesh.nodes.iter().flatten().map(|&x| x as f32).collect(),
            surface_positions: surface.positions,
            surface_normals: surface.normals,
            surface_indices: surface.indices,
            tets: mesh.tets.iter().flatten().copied().collect(),
            boundary_triangles: mesh.faces.iter().flatten().copied().collect(),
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
            boundary_face_ids: surface_face_ids,
            warnings: mesh.warnings.clone(),
            passes,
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
        (self.tets.len() / 10) as u32
    }
}

#[wasm_bindgen]
pub fn load_stl(bytes: &[u8]) -> Result<Part, JsError> {
    let geometry = Geometry::from_mesh(parse(bytes)?);
    let render = geometry.render();
    Ok(Part {
        geometry,
        render,
        bvh: None,
        fe: None,
    })
}

// Ceiling: each getter copies the array into JS. Upgrade: a zero-copy view or a transfer from the Web Worker.
#[wasm_bindgen]
impl Part {
    pub fn mesh(&mut self, callback: Option<MeshProgress>) -> Result<VolumeMesh, JsError> {
        // Cancellation is not available yet; upgrade the progress callback to return a stop flag.
        let mut progress = |stage: &str, pass: u32| {
            if let Some(callback) = &callback {
                callback.call(&JsValue::UNDEFINED, stage, pass);
            }
        };
        let linear = mesh::mesh(
            &self.geometry,
            &mesh::Params::default(),
            None,
            &mut progress,
        )
        .map_err(|error| JsError::new(&error.to_string()))?;
        let bvh = self
            .bvh
            .get_or_insert_with(|| Bvh::new(&self.geometry.mesh));
        let fe = tet10(&linear, &self.geometry, bvh);
        let result = VolumeMesh::from_tet10(&fe, linear.passes);
        self.fe = Some(fe);
        Ok(result)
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
    use crate::mesh::TetMesh;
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

    fn convert(source: &TetMesh) -> VolumeMesh {
        let geometry = Geometry {
            mesh: Mesh {
                vertices: vec![],
                triangles: vec![],
            },
            triangle_face: vec![],
            faces: vec![],
            edges: vec![],
            vertices: vec![],
        };
        let converted = tet10(source, &geometry, &Bvh::new(&geometry.mesh));
        VolumeMesh::from_tet10(&converted, source.passes)
    }

    fn assert_outward(source: &TetMesh, converted: &VolumeMesh) {
        for face in converted.boundary_triangles.as_chunks::<6>().0 {
            let ids: [u32; 3] = face[..3].try_into().unwrap();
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
            bvh: None,
            fe: None,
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
        let mesh = convert(&source);

        assert_eq!(
            mesh.positions,
            vec![
                0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.0, 0.0, 0.5,
                0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.5, 0.0, 0.5, 0.5,
            ]
        );
        assert_eq!(mesh.tets, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(
            mesh.boundary_triangles,
            vec![
                0, 2, 1, 6, 5, 4, 0, 1, 3, 4, 8, 7, 0, 3, 2, 7, 9, 6, 1, 2, 3, 5, 9, 8,
            ]
        );
        assert_eq!(
            mesh.boundary_edges,
            vec![
                0, 4, 0, 6, 0, 7, 1, 4, 1, 5, 1, 8, 2, 5, 2, 6, 2, 9, 3, 7, 3, 8, 3, 9,
            ]
        );
        assert!(
            mesh.node_tags[..8]
                .as_chunks::<2>()
                .0
                .iter()
                .all(|tag| tag == &[0, u32::MAX])
        );
        assert!(
            mesh.node_tags[8..]
                .as_chunks::<2>()
                .0
                .iter()
                .all(|tag| tag == &[3, 0])
        );
        assert_eq!(mesh.node_tags.len(), 2 * mesh.node_count() as usize);
        assert_eq!(mesh.boundary_face_ids, vec![0; 16]);
        assert_eq!(mesh.surface_indices.len(), 4 * 3 * 4);
        assert_eq!(mesh.warnings[0], "test warning");
        assert_eq!(mesh.warnings.len(), 2);
        assert_eq!(mesh.passes, 3);
        assert_eq!(mesh.node_count(), 10);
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
        let mesh = convert(&source);

        assert_eq!(
            mesh.tets,
            vec![
                0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 0, 2, 1, 4, 7, 6, 5, 11, 12, 13
            ]
        );
        assert_eq!(
            mesh.boundary_triangles,
            vec![
                0, 1, 3, 5, 9, 8, 0, 4, 1, 11, 13, 5, 0, 3, 2, 8, 10, 7, 0, 2, 4, 7, 12, 11, 1, 2,
                3, 6, 10, 9, 2, 1, 4, 6, 13, 12,
            ]
        );
        assert_eq!(
            mesh.boundary_edges,
            vec![
                0, 5, 0, 7, 0, 8, 0, 11, 1, 5, 1, 6, 1, 9, 1, 13, 2, 6, 2, 7, 2, 10, 2, 12, 3, 8,
                3, 9, 3, 10, 4, 11, 4, 12, 4, 13,
            ]
        );
        assert!(mesh.boundary_edges.as_chunks::<2>().0.iter().all(|edge| {
            let [a, b] = *edge;
            (a < 5) != (b < 5)
        }));
        assert_eq!(mesh.boundary_face_ids, vec![0; 24]);
        assert_eq!(mesh.surface_indices.len(), 6 * 4 * 3);
        assert_eq!(mesh.node_count(), 14);
        assert_eq!(mesh.tet_count(), 2);
        assert_outward(&source, &mesh);
    }
}
