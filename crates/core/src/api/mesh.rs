use std::collections::{BTreeMap, BTreeSet};

use wasm_bindgen::prelude::*;

use super::{MeshProgress, MixedMesh, Part};
use crate::fem::model::loads::{Target, target_polylines};
use crate::fem::refine::{refine_layer_mesh, refine_mesh};
use crate::geometry::bvh::Bvh;
use crate::geometry::{Geometry, render_surface};
use crate::mesh::layer::layered_mesh;
use crate::mesh::tet10::{Tet10Mesh, tet10};
use crate::mesh::{self, Lock};

/// The infill fraction of a mesh without an infill solid: walls without infill are solid.
pub fn solid_fraction(wall_thickness: f64, infill: f64) -> f64 {
    if wall_thickness > 0.0 { 1.0 } else { infill }
}

/// The column mesh of a swept thin part, or `None` for the other parts. Without an infill solid,
/// the cells are wall if `fraction` is 1. A part that the column mesh fails on uses the other
/// routes.
// Ceiling: parts with mesh constraints (load points, zones) use the other routes, and result-driven
// refinement remeshes with tets. Upgrade: imprint the constraints on the swept surface and give
// the swept size field the result sizes.
fn swept_mesh(
    geometry: &Geometry,
    solid: Option<&Geometry>,
    params: &mesh::Params,
    wall_thickness: f64,
    fraction: f64,
) -> Option<MixedMesh> {
    let constraints = &params.constraints;
    if !(constraints.points.is_empty()
        && constraints.zones.is_empty()
        && constraints.edges.is_empty())
    {
        return None;
    }
    let mut fe = MixedMesh::from_layer(
        mesh::layer::sweep::swept_mesh(
            geometry,
            solid,
            params,
            solid.map_or(0.0, |_| wall_thickness),
        )
        .ok()??,
    );
    if solid.is_none() {
        let raw = fraction >= 1.0;
        let volume = fe.wall_volume + fe.core_volume;
        fe.raw_cells.fill(raw);
        (fe.wall_volume, fe.core_volume) = if raw { (volume, 0.0) } else { (0.0, volume) };
    }
    Some(fe)
}

pub(super) fn quadratic_mesh(
    linear: &crate::mesh::TetMesh,
    geometry: &Geometry,
    bvh: &Bvh,
    infill: f64,
) -> MixedMesh {
    MixedMesh::from_solid(tet10(linear, geometry, bvh), infill >= 1.0)
}

/// The infill made in the Material step, keyed by the bits of the wall thickness and the line width.
pub type InfillCache = Option<([u64; 2], crate::geometry::infill::Infill)>;

/// The infill of `geometry` for `thickness` and `line_width`, made once per key.
pub(super) fn cached_infill<'a>(
    cache: &'a mut InfillCache,
    geometry: &Geometry,
    thickness: f64,
    line_width: f64,
) -> Result<&'a crate::geometry::infill::Infill, String> {
    let key = [thickness.to_bits(), line_width.to_bits()];
    if cache.as_ref().is_none_or(|(cached, _)| *cached != key) {
        let infill = crate::geometry::infill::infill(geometry, thickness, line_width)?;
        *cache = Some((key, infill));
    }
    Ok(&cache.as_ref().expect("the infill is cached").1)
}

/// The infill solid inside walls of `wall_thickness`, or `None` without walls, at 100 % infill
/// or if the part is too thin for infill. The line width defaults to the wall thickness.
pub fn infill_solid<'a>(
    cache: &'a mut InfillCache,
    geometry: &Geometry,
    wall_thickness: f64,
    infill: f64,
    line_width: Option<f64>,
) -> Result<Option<&'a Geometry>, String> {
    if wall_thickness == 0.0 || infill >= 1.0 {
        return Ok(None);
    }
    let line_width = line_width.unwrap_or(wall_thickness);
    if !(line_width > 0.0 && line_width.is_finite()) {
        return Err("The line width must be more than 0.".into());
    }
    Ok(cached_infill(cache, geometry, wall_thickness, line_width)?
        .geometry
        .as_ref())
}

#[wasm_bindgen]
pub struct VolumeMesh {
    pub(super) nodes: Vec<f64>,
    pub(super) positions: Vec<f32>,
    pub(super) surface_positions: Vec<f32>,
    pub(super) surface_normals: Vec<f32>,
    pub(super) surface_indices: Vec<u32>,
    /// Volume mesh node for each render surface vertex.
    pub(super) surface_nodes: Vec<u32>,
    pub(super) tets: Vec<u32>,
    pub(super) prisms: Vec<u32>,
    pub(super) pyramids: Vec<u32>,
    /// 1 for a wall cell, 0 for an infill cell: tetrahedra, then prisms, then pyramids.
    pub(super) raw_cells: Vec<u8>,
    pub(super) wall_volume: f64,
    pub(super) core_volume: f64,
    pub(super) boundary_triangles: Vec<u32>,
    /// The QUAD8 boundary faces, 8 nodes each. `boundary_face_ids` has 4 values for each
    /// boundary triangle, then 6 values for each QUAD8 face.
    pub(super) boundary_quads: Vec<u32>,
    pub(super) boundary_edges: Vec<u32>,
    /// Lock-kind and entity-id pairs, two values per node.
    pub(super) node_tags: Vec<u32>,
    pub(super) boundary_face_ids: Vec<u32>,
    pub(super) warnings: Vec<String>,
    pub(super) passes: u32,
}

impl VolumeMesh {
    #[cfg(test)]
    pub(super) fn from_tet10(mesh: &Tet10Mesh, passes: u32) -> Self {
        let volume = mesh
            .tets
            .iter()
            .map(|tet| {
                let positions = tet.map(|node| mesh.nodes[node as usize]);
                crate::fem::element::quadrature::TET10_POINTS
                    .iter()
                    .zip(crate::fem::element::quadrature::TET10_WEIGHTS)
                    .map(|(&natural, weight)| {
                        weight * crate::fem::element::tet10_det_j(&positions, natural)
                    })
                    .sum::<f64>()
            })
            .sum();
        Self::from_cells(mesh, &[], &[], &[], volume, 0.0, passes)
    }

    pub(super) fn from_mixed(mesh: &MixedMesh, passes: u32) -> Self {
        Self::from_cells(
            &mesh.solid,
            &mesh.prisms,
            &mesh.pyramids,
            &mesh.raw_cells,
            mesh.wall_volume,
            mesh.core_volume,
            passes,
        )
    }

    fn from_cells(
        mesh: &Tet10Mesh,
        prisms: &[[u32; 15]],
        pyramids: &[[u32; 13]],
        raw_cells: &[bool],
        wall_volume: f64,
        core_volume: f64,
        passes: u32,
    ) -> Self {
        let mut surface_triangles = Vec::with_capacity(4 * mesh.faces.len() + 6 * mesh.quads.len());
        let mut surface_face_ids = Vec::with_capacity(surface_triangles.capacity());
        for (&[a, b, c, ab, bc, ca], &id) in mesh.faces.iter().zip(&mesh.face_ids) {
            surface_triangles.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            surface_face_ids.extend([id; 4]);
        }
        let quad_ids = &mesh.face_ids[mesh.faces.len()..];
        for (&[a, b, c, d, ab, bc, cd, da], &id) in mesh.quads.iter().zip(quad_ids) {
            surface_triangles.extend([
                [a, ab, da],
                [ab, b, bc],
                [bc, c, cd],
                [cd, d, da],
                [ab, bc, cd],
                [ab, cd, da],
            ]);
            surface_face_ids.extend([id; 6]);
        }
        let surface = render_surface(&mesh.nodes, &surface_triangles, &surface_face_ids);
        let node_by_position: BTreeMap<_, _> = mesh
            .nodes
            .iter()
            .enumerate()
            .map(|(node, position)| {
                (
                    position.map(|value| value as f32).map(f32::to_bits),
                    node as u32,
                )
            })
            .collect();
        let surface_nodes = surface
            .positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|position| node_by_position[&position.map(f32::to_bits)])
            .collect();
        let mut edges = BTreeSet::new();
        let faces = (mesh.faces.iter().map(|face| &face[..]))
            .chain(mesh.quads.iter().map(|quad| &quad[..]));
        for face in faces {
            let corners = face.len() / 2;
            for k in 0..corners {
                let (u, m, v) = (face[k], face[corners + k], face[(k + 1) % corners]);
                edges.extend([[u.min(m), u.max(m)], [m.min(v), m.max(v)]]);
            }
        }
        Self {
            nodes: mesh.nodes.iter().flatten().copied().collect(),
            positions: mesh.nodes.iter().flatten().map(|&x| x as f32).collect(),
            surface_positions: surface.positions,
            surface_normals: surface.normals,
            surface_indices: surface.indices,
            surface_nodes,
            tets: mesh.tets.iter().flatten().copied().collect(),
            prisms: prisms.iter().flatten().copied().collect(),
            pyramids: pyramids.iter().flatten().copied().collect(),
            raw_cells: (0..mesh.tets.len() + prisms.len() + pyramids.len())
                .map(|cell| u8::from(crate::fem::is_raw(raw_cells, cell)))
                .collect(),
            wall_volume,
            core_volume,
            boundary_triangles: mesh.faces.iter().flatten().copied().collect(),
            boundary_quads: mesh.quads.iter().flatten().copied().collect(),
            boundary_edges: edges.into_iter().flatten().collect(),
            node_tags: mesh
                .locks
                .iter()
                .flat_map(|lock| match *lock {
                    Lock::Free => [0, u32::MAX],
                    Lock::Inner => [4, u32::MAX],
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
    pub fn nodes(&self) -> Vec<f64> {
        self.nodes.clone()
    }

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

    #[wasm_bindgen(getter, js_name = surfaceNodes)]
    pub fn surface_nodes(&self) -> Vec<u32> {
        self.surface_nodes.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn tets(&self) -> Vec<u32> {
        self.tets.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn prisms(&self) -> Vec<u32> {
        self.prisms.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn pyramids(&self) -> Vec<u32> {
        self.pyramids.clone()
    }

    #[wasm_bindgen(getter, js_name = rawCells)]
    pub fn raw_cells(&self) -> Vec<u8> {
        self.raw_cells.clone()
    }

    #[wasm_bindgen(getter, js_name = wallVolume)]
    pub fn wall_volume(&self) -> f64 {
        self.wall_volume
    }

    #[wasm_bindgen(getter, js_name = coreVolume)]
    pub fn core_volume(&self) -> f64 {
        self.core_volume
    }

    #[wasm_bindgen(getter, js_name = boundaryTriangles)]
    pub fn boundary_triangles(&self) -> Vec<u32> {
        self.boundary_triangles.clone()
    }

    #[wasm_bindgen(getter, js_name = boundaryQuads)]
    pub fn boundary_quads(&self) -> Vec<u32> {
        self.boundary_quads.clone()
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

    #[wasm_bindgen(getter, js_name = prismCount)]
    pub fn prism_count(&self) -> u32 {
        (self.prisms.len() / 15) as u32
    }

    #[wasm_bindgen(getter, js_name = pyramidCount)]
    pub fn pyramid_count(&self) -> u32 {
        (self.pyramids.len() / 13) as u32
    }
}

impl Part {
    /// `points`: x, y, z per point. `zones`: kind (0 edges, 1 vertex, 2 point, 3 tangent edges
    /// that stay mesh edges), clip (0 or 1), radius and count per zone, then `count` edge ids, one
    /// vertex id or x, y, z.
    pub(super) fn mesh_params(
        &self,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
    ) -> Result<mesh::Params, JsError> {
        let invalid = || JsError::new("The support and load zones for the mesh are not valid.");
        let points = points.unwrap_or_default();
        let zones = zones.unwrap_or_default();
        if !points.len().is_multiple_of(3)
            || !points.iter().chain(&zones).all(|value| value.is_finite())
        {
            return Err(invalid());
        }
        let mut constraints = mesh::Constraints {
            points: points.chunks(3).map(|p| [p[0], p[1], p[2]]).collect(),
            zones: Vec::new(),
            edges: Vec::new(),
        };
        let mut rest = &zones[..];
        while let [kind, clip, radius, count, tail @ ..] = rest {
            let count = *count as usize;
            if (*radius <= 0.0 && *kind != 3.0) || tail.len() < count {
                return Err(invalid());
            }
            let (values, next) = tail.split_at(count);
            let ids: Vec<u32> = values.iter().map(|&value| value as u32).collect();
            rest = next;
            if *kind == 3.0 {
                if !ids
                    .iter()
                    .all(|&id| (id as usize) < self.geometry.edges.len())
                {
                    return Err(invalid());
                }
                constraints.edges.extend(ids);
                continue;
            }
            let target = match (*kind as u32, values) {
                (0, _) => Target::Edges(&ids),
                (1, [_]) => Target::Vertex(ids[0]),
                (2, &[x, y, z]) => Target::Point([x, y, z]),
                _ => return Err(invalid()),
            };
            constraints.zones.push(mesh::Zone {
                polylines: target_polylines(Some(&self.geometry), 1.0, target),
                radius: *radius,
                clip: *clip != 0.0,
            });
        }
        if !rest.is_empty() {
            return Err(invalid());
        }
        Ok(mesh::Params {
            constraints,
            h_global: self.mesh_size,
            coarse_faces: self.coarse_faces.clone(),
            ..mesh::Params::default()
        })
    }
}

#[wasm_bindgen]
impl Part {
    /// Sets the global element size of the next meshes. 0 gives the default size.
    #[wasm_bindgen(js_name = setMeshSize)]
    pub fn set_mesh_size(&mut self, size: f64) -> Result<(), JsError> {
        if !size.is_finite() || size < 0.0 {
            return Err(JsError::new("The mesh size must not be negative."));
        }
        self.mesh_size = size;
        Ok(())
    }

    /// Restores the mesh of a study file. `node_tags` and `raw_cells` as in `VolumeMesh`.
    #[wasm_bindgen(js_name = setMesh)]
    #[allow(clippy::too_many_arguments)]
    pub fn set_mesh(
        &mut self,
        nodes: Vec<f64>,
        tets: Vec<u32>,
        prisms: Vec<u32>,
        pyramids: Vec<u32>,
        raw_cells: Vec<u8>,
        node_tags: Vec<u32>,
        faces: Vec<u32>,
        quads: Vec<u32>,
        face_ids: Vec<u32>,
        wall_volume: f64,
        core_volume: f64,
        warnings: Vec<String>,
        passes: u32,
    ) -> Result<VolumeMesh, JsError> {
        let invalid = || JsError::new("The mesh in the study file is not valid.");
        let count = nodes.len() / 3;
        let geometry = &self.geometry;
        if !nodes.len().is_multiple_of(3)
            || !nodes.iter().all(|value| value.is_finite())
            || !tets.len().is_multiple_of(10)
            || !prisms.len().is_multiple_of(15)
            || !pyramids.len().is_multiple_of(13)
            || ![
                tets.len() / 10,
                tets.len() / 10 + prisms.len() / 15 + pyramids.len() / 13,
            ]
            .contains(&raw_cells.len())
            || node_tags.len() != 2 * count
            || !faces.len().is_multiple_of(6)
            || !quads.len().is_multiple_of(8)
            || face_ids.len() != faces.len() / 6 + quads.len() / 8
            || face_ids
                .iter()
                .any(|&face| face as usize >= geometry.faces.len())
            || tets
                .iter()
                .chain(&prisms)
                .chain(&pyramids)
                .chain(&faces)
                .chain(&quads)
                .any(|&node| node as usize >= count)
        {
            return Err(invalid());
        }
        let locks = node_tags
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[kind, id]| match kind {
                0 => Ok(Lock::Free),
                1 if (id as usize) < geometry.vertices.len() => Ok(Lock::Corner(id)),
                2 if (id as usize) < geometry.edges.len() => Ok(Lock::Edge(id)),
                3 if (id as usize) < geometry.faces.len() => Ok(Lock::Face(id)),
                4 => Ok(Lock::Inner),
                _ => Err(invalid()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let fe = MixedMesh {
            solid: Tet10Mesh {
                nodes: nodes.as_chunks::<3>().0.to_vec(),
                locks,
                tets: tets.as_chunks::<10>().0.to_vec(),
                faces: faces.as_chunks::<6>().0.to_vec(),
                quads: quads.as_chunks::<8>().0.to_vec(),
                face_ids,
                warnings,
            },
            prisms: prisms.as_chunks::<15>().0.to_vec(),
            pyramids: pyramids.as_chunks::<13>().0.to_vec(),
            raw_cells: raw_cells.iter().map(|&raw| raw != 0).collect(),
            wall_volume,
            core_volume,
        };
        let result = VolumeMesh::from_mixed(&fe, passes);
        self.fe = Some(fe);
        self.h_e = None;
        self.epsilon_e = None;
        self.refine_backup = None;
        self.last_solve = None;
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mesh(
        &mut self,
        wall_thickness: Option<f64>,
        infill: Option<f64>,
        callback: Option<MeshProgress>,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
        follow_curvature: Option<bool>,
        line_width: Option<f64>,
    ) -> Result<VolumeMesh, JsError> {
        let params = mesh::Params {
            follow_curvature: follow_curvature.unwrap_or(false),
            ..self.mesh_params(points, zones)?
        };
        let wall_thickness = wall_thickness.unwrap_or(0.0);
        let infill = infill.unwrap_or(1.0);
        if !wall_thickness.is_finite() || wall_thickness < 0.0 {
            return Err(JsError::new("The wall thickness must not be negative."));
        }
        if !infill.is_finite() || !(0.05..=1.0).contains(&infill) {
            return Err(JsError::new("The infill fraction must be from 0.05 to 1."));
        }
        // Cancellation is not available yet; upgrade the progress callback to return a stop flag.
        let mut progress = |stage: &str, pass: u32| {
            if let Some(callback) = &callback {
                callback.call(&JsValue::UNDEFINED, stage, pass);
            }
        };
        let solid = infill_solid(
            &mut self.infill,
            &self.geometry,
            wall_thickness,
            infill,
            line_width,
        )
        .map_err(|error| JsError::new(&error))?;
        let swept = swept_mesh(
            &self.geometry,
            solid,
            &params,
            wall_thickness,
            solid_fraction(wall_thickness, infill),
        );
        let (fe, passes) = if let Some(fe) = swept {
            (fe, 1)
        } else if let Some(solid) = solid {
            let mesh = layered_mesh(
                &self.geometry,
                solid,
                &params,
                None,
                wall_thickness,
                &mut progress,
            )
            .map_err(|error| JsError::new(&error.to_string()))?;
            (MixedMesh::from_layer(mesh), 1)
        } else {
            let linear = mesh::mesh(&self.geometry, &params, None, &mut progress)
                .map_err(|error| JsError::new(&error.to_string()))?;
            let bvh = self
                .bvh
                .get_or_insert_with(|| Bvh::new(&self.geometry.mesh));
            (
                quadratic_mesh(
                    &linear,
                    &self.geometry,
                    bvh,
                    solid_fraction(wall_thickness, infill),
                ),
                linear.passes,
            )
        };
        let mut fe = fe;
        fe.solid
            .warnings
            .splice(0..0, self.warnings.iter().cloned());
        let result = VolumeMesh::from_mixed(&fe, passes);
        self.fe = Some(fe);
        self.h_e = None;
        self.epsilon_e = None;
        self.refine_backup = None;
        self.last_solve = None;
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn refine(
        &mut self,
        wall_thickness: Option<f64>,
        infill: Option<f64>,
        callback: Option<MeshProgress>,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
        follow_curvature: Option<bool>,
        line_width: Option<f64>,
    ) -> Result<VolumeMesh, JsError> {
        let params = mesh::Params {
            follow_curvature: follow_curvature.unwrap_or(false),
            ..self.mesh_params(points, zones)?
        };
        let wall_thickness = wall_thickness.unwrap_or(0.0);
        let infill = infill.unwrap_or(1.0);
        if !wall_thickness.is_finite() || wall_thickness < 0.0 {
            return Err(JsError::new("The wall thickness must not be negative."));
        }
        if !infill.is_finite() || !(0.05..=1.0).contains(&infill) {
            return Err(JsError::new("The infill fraction must be from 0.05 to 1."));
        }
        if self.refine_backup.is_some() {
            return Err(JsError::new("Solve before refining again."));
        }
        let fe = self
            .fe
            .as_ref()
            .ok_or_else(|| JsError::new("Make a mesh and solve before refining."))?;
        let (Some(h_e), Some(epsilon_e)) = (self.h_e.as_ref(), self.epsilon_e.as_ref()) else {
            return Err(JsError::new("Solve before refining."));
        };
        let mut progress = |stage: &str, pass: u32| {
            if let Some(callback) = &callback {
                callback.call(&JsValue::UNDEFINED, stage, pass);
            }
        };
        let solid = infill_solid(
            &mut self.infill,
            &self.geometry,
            wall_thickness,
            infill,
            line_width,
        )
        .map_err(|error| JsError::new(&error))?;
        let (refined, limited, passes) = if let Some(solid) = solid {
            let (refined, limited) = refine_layer_mesh(
                &self.geometry,
                solid,
                fe,
                h_e,
                epsilon_e,
                wall_thickness,
                &params,
                &mut progress,
            )
            .map_err(|error| JsError::new(&error.to_string()))?;
            (MixedMesh::from_layer(refined), limited, 1)
        } else {
            let (linear, limited) =
                refine_mesh(&self.geometry, fe, h_e, epsilon_e, &params, &mut progress)
                    .map_err(|error| JsError::new(&error.to_string()))?;
            let bvh = self
                .bvh
                .get_or_insert_with(|| Bvh::new(&self.geometry.mesh));
            (
                quadratic_mesh(
                    &linear,
                    &self.geometry,
                    bvh,
                    solid_fraction(wall_thickness, infill),
                ),
                limited,
                linear.passes,
            )
        };
        let mut result = VolumeMesh::from_mixed(&refined, passes);
        if limited {
            result
                .warnings
                .push("The mesh is at the size limit.".into());
        }
        self.refine_backup = Some((
            self.fe.replace(refined).expect("refine checked the mesh"),
            self.h_e.take().expect("refine checked the element sizes"),
            self.epsilon_e
                .take()
                .expect("refine checked the element errors"),
            self.last_solve.take(),
        ));
        Ok(result)
    }
}
