use std::collections::BTreeSet;

use wasm_bindgen::prelude::*;

use super::Part;
use super::mesh::cached_infill;
use crate::geometry::{Edge, Face, Geometry, Vertex, edge_triangles};
use crate::io::stl::Mesh;
use crate::mesh;

impl Part {
    pub(super) fn replace_geometry(&mut self, geometry: Geometry) {
        self.render = geometry.render();
        self.geometry = geometry;
        self.bvh = None;
        self.fe = None;
        self.h_e = None;
        self.epsilon_e = None;
        self.refine_backup = None;
        self.last_solve = None;
        self.infill = None;
        self.coarse_faces.clear();
    }

    pub(super) fn from_geometry(original: Geometry) -> Self {
        let geometry = original.clone();
        let render = geometry.render();
        Self {
            original,
            geometry,
            render,
            bvh: None,
            fe: None,
            h_e: None,
            epsilon_e: None,
            refine_backup: None,
            last_solve: None,
            warnings: Vec::new(),
            repairs: Vec::new(),
            mesh_size: 0.0,
            solve_tolerances: [None; 2],
            infill: None,
            coarse_faces: Vec::new(),
        }
    }
}

#[wasm_bindgen]
pub fn load_stl(bytes: &[u8]) -> Result<Part, JsError> {
    let (mut mesh, repairs) = crate::io::stl::load(bytes)?;
    let fused = crate::io::stl::fuse_gaps(&mut mesh);
    let mut part = Part::from_geometry(Geometry::from_mesh(mesh));
    part.repairs = repairs;
    part.warnings.extend(fused.map(|(gap, [x, y, z])| {
        format!("The part had a gap of {gap:.4} near ({x:.3}, {y:.3}, {z:.3}). This gap is narrower than the smallest element size, so the mesh joins the two sides. Make the gap wider in the CAD model if the two sides must stay apart.")
    }));
    Ok(part)
}

// Ceiling: each getter copies the array into JS. Upgrade: a zero-copy view or a transfer from the Web Worker.
#[wasm_bindgen]
impl Part {
    #[wasm_bindgen(getter)]
    pub fn repairs(&self) -> Vec<String> {
        self.repairs.clone()
    }

    /// The size of each face, see `geometry::simplify::face_sizes`.
    #[wasm_bindgen(js_name = faceSizes)]
    pub fn face_sizes(&self) -> Vec<f64> {
        crate::geometry::simplify::face_sizes(&self.geometry)
    }

    /// The global element size of a mesh with no set size.
    #[wasm_bindgen(getter, js_name = defaultMeshSize)]
    pub fn default_mesh_size(&self) -> f64 {
        mesh::default_size(&self.geometry.mesh.vertices)
    }

    #[wasm_bindgen(js_name = deleteFaces)]
    pub fn delete_faces(&mut self, faces: Vec<u32>) -> Result<(), JsError> {
        let geometry = crate::geometry::simplify::delete_faces(&self.geometry, &faces)
            .map_err(|error| JsError::new(&error))?;
        self.replace_geometry(geometry);
        Ok(())
    }

    #[wasm_bindgen(js_name = restoreOriginal)]
    pub fn restore_original(&mut self) {
        self.replace_geometry(self.original.clone());
    }

    /// Restores the processed part of a study file. `edge_offsets`: start of each edge in `edge_points`.
    #[wasm_bindgen(js_name = setGeometry)]
    pub fn set_geometry(
        &mut self,
        vertices: Vec<f64>,
        triangles: Vec<u32>,
        triangle_face: Vec<u32>,
        edge_points: Vec<u32>,
        edge_offsets: Vec<u32>,
        corners: Vec<u32>,
    ) -> Result<(), JsError> {
        let invalid = || JsError::new("The part in the study file is not valid.");
        let count = vertices.len() / 3;
        if !vertices.len().is_multiple_of(3)
            || !vertices.iter().all(|value| value.is_finite())
            || triangle_face.len() * 3 != triangles.len()
            || triangles
                .iter()
                .chain(&edge_points)
                .chain(corners.iter().filter(|&&point| point != Vertex::REMOVED))
                .any(|&point| point as usize >= count)
            || edge_offsets.first().is_some_and(|&offset| offset != 0)
            || edge_offsets.windows(2).any(|pair| pair[0] > pair[1])
            || edge_offsets
                .last()
                .is_some_and(|&offset| offset as usize > edge_points.len())
            || triangles
                .as_chunks::<3>()
                .0
                .iter()
                .any(|&[a, b, c]| a == b || b == c || c == a)
        {
            return Err(invalid());
        }
        let mesh = Mesh {
            vertices: vertices.as_chunks::<3>().0.to_vec(),
            triangles: triangles.as_chunks::<3>().0.to_vec(),
        };
        let face_count = triangle_face
            .iter()
            .max()
            .map_or(0, |&face| face as usize + 1);
        let mut faces = vec![Face { triangles: vec![] }; face_count];
        for (triangle, &face) in triangle_face.iter().enumerate() {
            faces[face as usize].triangles.push(triangle as u32);
        }
        let adjacent = edge_triangles(&mesh.triangles);
        if adjacent.values().any(|t| t.len() != 2) {
            return Err(invalid());
        }
        let edges = edge_offsets
            .iter()
            .enumerate()
            .map(|(index, &start)| {
                let end = edge_offsets
                    .get(index + 1)
                    .map_or(edge_points.len(), |&end| end as usize);
                let points = edge_points[start as usize..end].to_vec();
                if points.is_empty() {
                    return Ok(Edge {
                        points,
                        faces: vec![],
                    });
                }
                let &[a, b, ..] = &points[..] else {
                    return Err(invalid());
                };
                if !points.windows(2).all(|pair| {
                    adjacent.contains_key(&(pair[0].min(pair[1]), pair[0].max(pair[1])))
                }) {
                    return Err(invalid());
                }
                let mut faces: Vec<u32> = adjacent
                    .get(&(a.min(b), a.max(b)))
                    .ok_or_else(invalid)?
                    .iter()
                    .map(|&triangle| triangle_face[triangle as usize])
                    .collect();
                faces.sort_unstable();
                Ok(Edge { points, faces })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.replace_geometry(Geometry {
            mesh,
            triangle_face,
            faces,
            edges,
            vertices: corners.into_iter().map(|point| Vertex { point }).collect(),
            smoothed_edges: BTreeSet::new(),
        });
        Ok(())
    }

    /// The binary STL file of the current geometry, in part units.
    pub fn stl(&self) -> Vec<u8> {
        crate::io::stl::binary(&self.geometry.mesh)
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

    /// Feature edges of the infill solid for the wall thickness and the line width, in part units:
    /// 6 values (2 end points) per segment. Empty if there is no infill.
    #[wasm_bindgen(js_name = infillEdges)]
    pub fn infill_edges(&mut self, thickness: f64, line_width: f64) -> Result<Vec<f32>, JsError> {
        if !(thickness > 0.0 && thickness.is_finite() && line_width > 0.0 && line_width.is_finite())
        {
            return Err(JsError::new(
                "The wall thickness and the line width must be more than 0.",
            ));
        }
        Ok(
            cached_infill(&mut self.infill, &self.geometry, thickness, line_width)
                .map_err(|error| JsError::new(&error))?
                .edge_positions(),
        )
    }

    #[wasm_bindgen(getter, js_name = edgeIds)]
    pub fn edge_ids(&self) -> Vec<u32> {
        self.render.edge_ids.clone()
    }

    #[wasm_bindgen(getter, js_name = triangleFace)]
    pub fn triangle_face(&self) -> Vec<u32> {
        self.geometry.triangle_face.clone()
    }

    /// 3 coordinates per vertex, NaN for a removed vertex.
    #[wasm_bindgen(getter, js_name = vertexPositions)]
    pub fn vertex_positions(&self) -> Vec<f32> {
        self.geometry
            .vertices
            .iter()
            .flat_map(|vertex| {
                self.geometry
                    .mesh
                    .vertices
                    .get(vertex.point as usize)
                    .map_or([f32::NAN; 3], |point| point.map(|x| x as f32))
            })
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

    /// Edge id, its two face ids and its two end vertex ids (`u32::MAX` if none) per tangent edge.
    #[wasm_bindgen(getter, js_name = tangentEdges)]
    pub fn tangent_edges(&self) -> Vec<u32> {
        let vertex = |point: &u32| {
            self.geometry
                .vertices
                .iter()
                .position(|vertex| vertex.point == *point)
                .map_or(u32::MAX, |id| id as u32)
        };
        let geometry = &self.geometry;
        geometry
            .edges
            .iter()
            .zip(geometry.tangent_edges())
            .enumerate()
            .filter(|(_, (_, tangent))| *tangent)
            .flat_map(|(id, (edge, _))| {
                let ends =
                    [edge.points.first(), edge.points.last()].map(|p| p.map_or(u32::MAX, vertex));
                [id as u32, edge.faces[0], edge.faces[1], ends[0], ends[1]]
            })
            .collect()
    }
}
