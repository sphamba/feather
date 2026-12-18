use wasm_bindgen::prelude::*;

use super::mesh::quadratic_mesh;
use super::{OptimizePreview, OptimizeProgress, Part};
use crate::fem::Faces;
use crate::fem::analysis::optimize::{CellMesh, Design, Plane, Settings};
use crate::fem::model::loads::Load;
use crate::geometry::bvh::Bvh;
use crate::io::stl::Mesh;
use crate::mesh;

impl Part {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn optimize_start_with(
        &mut self,
        volume_fraction: f64,
        wall_thickness: f64,
        line_width: Option<f64>,
        frozen: [Vec<u32>; 3],
        constraints: mesh::Constraints,
        plane: Option<&[f64]>,
        detail_size: Option<f64>,
        progress: &mut dyn FnMut(usize, f64, f64) -> bool,
        preview: Option<&mut dyn FnMut(Vec<f32>)>,
        regrow: bool,
    ) -> Result<f64, String> {
        if !(volume_fraction > 0.0 && volume_fraction < 1.0) {
            return Err("The volume to keep must be more than 0 and less than 1.".into());
        }
        let arguments = (line_width, frozen.clone(), constraints.clone(), plane);
        let line_width = line_width.unwrap_or(wall_thickness);
        if !(wall_thickness.is_finite() && wall_thickness >= 0.0 && line_width.is_finite()) {
            return Err("The wall thickness must not be negative.".into());
        }
        if detail_size.is_some_and(|size| !(size > 0.0 && size.is_finite())) {
            return Err("The detail size must be more than 0.".into());
        }
        let plane = match plane {
            None => None,
            Some(&[x, y, z, nx, ny, nz]) => {
                let length = (nx * nx + ny * ny + nz * nz).sqrt();
                if !(length > 0.0 && length.is_finite() && [x, y, z].iter().all(|v| v.is_finite()))
                {
                    return Err("The normal of the symmetry plane must not be zero.".into());
                }
                Some(Plane {
                    point: [x, y, z],
                    normal: [nx, ny, nz].map(|value| value / length),
                })
            }
            Some(_) => {
                return Err("The symmetry plane must have 6 values: a point and a normal.".into());
            }
        };
        let (Some(fe), Some(state)) = (self.fe.as_ref(), self.last_solve.as_ref()) else {
            return Err("Solve before optimizing the shape.".into());
        };
        let solved_volume = fe.wall_volume + fe.core_volume;
        let original = &self.original;
        // The design domain is the original part, so that the run can put material back where an
        // earlier run removed it. The study keeps its ids: an optimized part keeps the ids of the
        // original faces, edges and vertices.
        let regrow = regrow
            && (self.geometry.mesh.vertices != original.mesh.vertices
                || self.geometry.mesh.triangles != original.mesh.triangles);
        let base = if regrow { original } else { &self.geometry };
        let size = if self.mesh_size > 0.0 {
            self.mesh_size
        } else {
            mesh::default_size(&self.geometry.mesh.vertices)
        };
        let min_radius = 2.0 * wall_thickness + line_width;
        // The cells of the wall layers are thin and make the solves slow, thus the design mesh is
        // a solid mesh. A set detail size always gives a solid mesh of that size, and the original
        // part as the design domain always gives a solid mesh.
        let solid;
        let solid_solve = fe.prisms.is_empty() && fe.pyramids.is_empty();
        let fe = if !regrow && detail_size.is_none() && solid_solve {
            fe
        } else {
            // The default design mesh resolves members of about the smallest size that the walls
            // permit, with at most about 1000 cubes of its size in the part volume, so that a
            // large part stays fast to solve. With no walls, it has the size of the solve mesh.
            let coarsest = solved_volume.cbrt() / 10.0;
            let default = if solid_solve {
                size
            } else {
                size.min((2.0 * min_radius).max(coarsest))
            };
            let params = mesh::Params {
                constraints: constraints.clone(),
                h_global: detail_size.unwrap_or(default),
                coarse_faces: self.coarse_faces.clone(),
                ..mesh::Params::default()
            };
            let linear = mesh::mesh(base, &params, None, &mut |_, _| {})
                .map_err(|error| error.to_string())?;
            solid = quadratic_mesh(&linear, base, &Bvh::new(&base.mesh), 1.0);
            &solid
        };
        let scale = state.scale;
        let supports = &state.supports;
        let mut kept_edges: Vec<u32> = supports
            .fixed_edges
            .iter()
            .chain(supports.contacts.iter().flat_map(|contact| &contact.edges))
            .chain(supports.displacements.iter().flat_map(|item| &item.edges))
            .chain(&frozen[1])
            .copied()
            .collect();
        let mut kept_vertices: Vec<u32> = supports
            .fixed_vertices
            .iter()
            .chain(
                supports
                    .contacts
                    .iter()
                    .flat_map(|contact| &contact.vertices),
            )
            .chain(
                supports
                    .displacements
                    .iter()
                    .flat_map(|item| &item.vertices),
            )
            .chain(&frozen[2])
            .copied()
            .collect();
        let mut kept_points: Vec<mesh::Point> = supports
            .fixed_points
            .iter()
            .chain(
                supports
                    .rest_points
                    .iter()
                    .chain(&supports.lift_points)
                    .map(|point| &point.point),
            )
            .chain(supports.displacements.iter().flat_map(|item| &item.points))
            .copied()
            .collect();
        for load in &state.loads {
            match load {
                Load::EdgeForce { edges, .. } => kept_edges.extend(edges),
                Load::VertexForce { vertices, .. } => kept_vertices.extend(vertices),
                Load::PointForce { point, .. } => kept_points.push(*point),
                _ => {}
            }
        }
        if regrow {
            let mut faces = supports
                .fixed_faces
                .iter()
                .chain(&supports.rests_on_faces)
                .chain(&supports.lift_faces)
                .chain(
                    supports
                        .contacts
                        .iter()
                        .flat_map(|contact| contact.faces.iter().chain(&contact.b_faces)),
                )
                .chain(supports.displacements.iter().flat_map(|item| &item.faces))
                .chain(state.loads.iter().flat_map(|load| match load {
                    Load::Pressure { faces, .. }
                    | Load::Force { faces, .. }
                    | Load::Moment { faces, .. } => &faces[..],
                    _ => &[],
                }))
                .chain(&frozen[0]);
            if faces.any(|&id| id as usize >= original.faces.len())
                || kept_edges
                    .iter()
                    .any(|&id| id as usize >= original.edges.len())
                || kept_vertices
                    .iter()
                    .any(|&id| id as usize >= original.vertices.len())
            {
                return Err("A support, a load or a frozen feature is on a surface that an earlier optimization made. Optimize only inside the current part, or move it to a surface of the original part.".into());
            }
        }
        let mut geometry = base.clone();
        for position in &mut geometry.mesh.vertices {
            *position = position.map(|value| scale * value);
        }
        let nodes: Vec<mesh::Point> = fe
            .nodes
            .iter()
            .map(|position| position.map(|value| scale * value))
            .collect();
        let load = crate::fem::model::loads::mixed_load_vector(
            &nodes,
            &fe.tets,
            &fe.prisms,
            &fe.pyramids,
            &fe.raw_cells,
            Faces::new(&fe.faces, &fe.quads),
            &fe.face_ids,
            &fe.locks,
            Some(&geometry),
            1.0,
            state.material[2],
            state.infill,
            state.gravity,
            &state.loads,
        );
        let zones = constraints.zones.clone();
        let mut design = Design::new(
            CellMesh {
                nodes: fe.nodes.clone(),
                locks: fe.locks.clone(),
                tets: fe.tets.clone(),
                faces: fe.faces.clone(),
                face_ids: fe.face_ids.clone(),
            },
            scale,
            geometry,
            state.supports.clone(),
            &state.loads,
            load,
            crate::fem::analysis::elastic::part_d(
                state.material[0],
                state.material[1],
                state.layered,
            ),
            Settings {
                volume_fraction,
                min_radius,
                wall: wall_thickness,
                frozen,
                plane,
                constraints,
            },
            base.faces.len(),
        );
        if regrow {
            // The distance to the new surfaces of the current part: its other surfaces are on the
            // boundary of the design mesh.
            let current = &self.geometry.mesh;
            let new = Mesh {
                vertices: current.vertices.clone(),
                triangles: (current.triangles.iter())
                    .zip(&self.geometry.triangle_face)
                    .filter(|&(_, &face)| face as usize >= original.faces.len())
                    .map(|(triangle, _)| *triangle)
                    .collect(),
            };
            let (bvh, new_bvh) = (Bvh::new(current), Bvh::new(&new));
            let tolerance = 1e-6 * crate::geometry::simplify::diagonal(current);
            design.start(
                |p| {
                    let distance = new_bvh.closest(&new, p).0;
                    if bvh.closest(current, p).0 < tolerance || bvh.winding_number(current, p) > 0.5
                    {
                        distance
                    } else {
                        -distance
                    }
                },
                solved_volume,
            );
            // A member of the current part thinner than the smallest member of the design mesh
            // goes away in the start shape. Then a body has no load path, thus the run is on the
            // current part.
            let shells = |mesh: &Mesh| {
                crate::geometry::bodies(&mesh.vertices, &mesh.triangles)
                    .into_iter()
                    .max()
                    .map_or(0, |body| body + 1)
            };
            if shells(&design.geometry(original.faces.len() as u32)?.mesh) > shells(current) {
                let (line_width, frozen, constraints, plane) = arguments;
                return self.optimize_start_with(
                    volume_fraction,
                    wall_thickness,
                    line_width,
                    frozen,
                    constraints,
                    plane,
                    detail_size,
                    progress,
                    preview,
                    false,
                );
            }
        }
        let fraction = design.run(progress, preview)?;
        let mut geometry = crate::fem::analysis::optimize::keep_ids(
            base,
            design.geometry(
                self.coarse_faces
                    .first()
                    .copied()
                    .unwrap_or(base.faces.len() as u32),
            )?,
            [&kept_edges, &kept_vertices],
        )?;
        crate::fem::analysis::optimize::snap_to_zones(&mut geometry, &zones);
        // The points come from the solve, in the solve units.
        let (old_bvh, new_bvh) = (Bvh::new(&base.mesh), Bvh::new(&geometry.mesh));
        let tolerance = 1e-6 * crate::geometry::simplify::diagonal(&base.mesh);
        for point in kept_points {
            let point = point.map(|value| value / scale);
            if new_bvh.closest(&geometry.mesh, point).0
                > old_bvh.closest(&base.mesh, point).0 + tolerance
            {
                let [x, y, z] = point;
                return Err(format!(
                    "The optimized shape does not keep the point ({x:.3}, {y:.3}, {z:.3}) of a support or a load."
                ));
            }
        }
        self.replace_geometry(geometry);
        self.coarse_faces = vec![self.geometry.faces.len() as u32 - 1];
        Ok(fraction)
    }
}

#[wasm_bindgen]
impl Part {
    /// Optimizes the shape of the part as a solid on the mesh of the last solve and replaces the
    /// geometry. The wall thickness and the line width (default: the wall thickness) are in part
    /// units and set the smallest member. The material near the faces `frozenFaces`, the edges
    /// `frozenEdges` and the vertices `frozenVertices` stays, and near the supports, the loads and
    /// the contacts too. `plane`: `[x, y, z, nx, ny, nz]`, a point and a normal of a symmetry
    /// plane in part units. `callback(iteration, volumeFraction, compliance)` returns true to
    /// stop. `detailSize`: the element size of the solid design mesh in part units, which sets the
    /// level of detail; absent gives the default size. `preview(positions)` gets the raw surface of
    /// the design at each iteration, 9 coordinates in part units per triangle. `points` and
    /// `zones`: those of the mesh of the last solve, as in `mesh`. `regrow` (default true): if the
    /// geometry is not the original part (an optimized part), the design domain is the original
    /// part and the run starts from the current shape, so that material can come back. The edges
    /// and the vertices keep their ids. Returns the volume fraction.
    #[wasm_bindgen(js_name = optimizeStart)]
    #[allow(clippy::too_many_arguments)]
    pub fn optimize_start(
        &mut self,
        volume_fraction: f64,
        wall_thickness: f64,
        line_width: Option<f64>,
        frozen_faces: Vec<u32>,
        frozen_edges: Vec<u32>,
        frozen_vertices: Vec<u32>,
        plane: Option<Vec<f64>>,
        callback: Option<OptimizeProgress>,
        detail_size: Option<f64>,
        preview: Option<OptimizePreview>,
        points: Option<Vec<f64>>,
        zones: Option<Vec<f64>>,
        regrow: Option<bool>,
    ) -> Result<f64, JsError> {
        let constraints = self.mesh_params(points, zones)?.constraints;
        let mut progress = |iteration: usize, fraction: f64, compliance: f64| {
            callback.as_ref().is_some_and(|callback| {
                callback
                    .report(&JsValue::UNDEFINED, iteration as u32, fraction, compliance)
                    .is_truthy()
            })
        };
        let mut show = |positions| {
            if let Some(preview) = &preview {
                preview.show(&JsValue::UNDEFINED, positions);
            }
        };
        self.optimize_start_with(
            volume_fraction,
            wall_thickness,
            line_width,
            [frozen_faces, frozen_edges, frozen_vertices],
            constraints,
            plane.as_deref(),
            detail_size,
            &mut progress,
            preview
                .is_some()
                .then_some(&mut show as &mut dyn FnMut(Vec<f32>)),
            regrow.unwrap_or(true),
        )
        .map_err(|error| JsError::new(&error))
    }
}
