pub mod assembly;
pub mod buckling;
pub mod contact;
pub mod elastic;
pub mod element;
pub mod geometric;
pub mod loads;
pub mod material;
pub mod modal;
pub mod nonlinear;
pub mod optimize;
pub mod post;
pub mod prism;
pub mod pyramid;
pub mod quadrature;
pub mod refine;
pub mod shape;
pub mod supports;

use crate::geometry::Geometry;
use crate::mesh::{Lock, Point};
use assembly::{assemble, assemble_mixed};
use elastic::{Layered, part_d};
use loads::{Load, load_vector, mixed_load_vector};
use supports::Supports;

/// The boundary faces of a mesh: the TRI6 faces, then the QUAD8 faces (4 corners, then the
/// mid-edge nodes of the edges 01, 12, 23, 30). The face ids are in the same order.
#[derive(Clone, Copy, Default)]
pub struct Faces<'a> {
    pub tri6: &'a [[u32; 6]],
    pub quad8: &'a [[u32; 8]],
}

impl<'a> Faces<'a> {
    pub fn new(tri6: &'a [[u32; 6]], quad8: &'a [[u32; 8]]) -> Self {
        Self { tri6, quad8 }
    }

    pub fn tri6(tri6: &'a [[u32; 6]]) -> Self {
        Self { tri6, quad8: &[] }
    }

    pub fn len(&self) -> usize {
        self.tri6.len() + self.quad8.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The nodes of each face.
    pub fn iter(&self) -> impl Iterator<Item = &'a [u32]> + use<'a> {
        let quad8 = self.quad8.iter().map(|face| &face[..]);
        self.tri6.iter().map(|face| &face[..]).chain(quad8)
    }
}

impl std::ops::Index<usize> for Faces<'_> {
    type Output = [u32];

    fn index(&self, index: usize) -> &[u32] {
        match self.tri6.get(index) {
            Some(face) => face,
            None => &self.quad8[index - self.tri6.len()],
        }
    }
}

/// The corner nodes of a TRI6 or QUAD8 face.
pub fn corners(face: &[u32]) -> &[u32] {
    &face[..face.len() / 2]
}

/// The wall flag of the cell `index` in the order tetrahedra, prisms, pyramids. A missing flag is
/// wall.
pub fn is_raw(raw_cells: &[bool], index: usize) -> bool {
    raw_cells.get(index).copied().unwrap_or(true)
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear_contact(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    material: [f64; 3],
    layered: Option<Layered>,
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<contact::ContactSolution, String> {
    let matrix = assemble(nodes, tets, &part_d(material[0], material[1], layered));
    let f = load_vector(
        nodes,
        tets,
        faces,
        face_ids,
        locks,
        geometry,
        1.0,
        material[2],
        gravity,
        loads,
    );
    contact::solve(
        nodes, tets, faces, face_ids, locks, geometry, matrix, &f, supports, progress,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear_contact_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    raw_cells: &[bool],
    infill: f64,
    material: [f64; 4],
    layered: Option<Layered>,
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(&str, usize, f64, f64),
) -> Result<contact::ContactSolution, String> {
    crate::par::block_on(solve_linear_contact_mixed_async(
        nodes, tets, prisms, pyramids, faces, face_ids, locks, geometry, raw_cells, infill,
        material, layered, gravity, supports, loads, progress, false,
    ))
}

/// With `gpu`, the V-cycle runs on the GPU in f32.
#[allow(clippy::too_many_arguments)]
pub async fn solve_linear_contact_mixed_async(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    raw_cells: &[bool],
    infill: f64,
    material: [f64; 4],
    layered: Option<Layered>,
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(&str, usize, f64, f64),
    gpu: bool,
) -> Result<contact::ContactSolution, String> {
    let matrix = crate::par::phase("assembly", || {
        assemble_mixed(
            nodes, tets, prisms, pyramids, raw_cells, infill, material, layered,
        )
    });
    let f = mixed_load_vector(
        nodes,
        tets,
        prisms,
        pyramids,
        raw_cells,
        faces,
        face_ids,
        locks,
        geometry,
        1.0,
        material[2],
        infill,
        gravity,
        loads,
    );
    contact::solve_mixed(
        nodes, tets, prisms, pyramids, faces, face_ids, locks, geometry, matrix, &f, supports,
        progress, gpu, None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    raw_cells: &[bool],
    infill: f64,
    material: [f64; 4],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    solve_linear_contact_mixed(
        nodes,
        tets,
        prisms,
        pyramids,
        faces,
        face_ids,
        locks,
        geometry,
        raw_cells,
        infill,
        material,
        None,
        gravity,
        supports,
        loads,
        &mut |_, iteration, residual, p| progress(iteration, residual, p),
    )
    .map(|solution| solution.displacement)
}

#[allow(clippy::too_many_arguments)]
pub fn solve_linear(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: Faces<'_>,
    face_ids: &[u32],
    locks: &[Lock],
    geometry: Option<&Geometry>,
    material: [f64; 3],
    gravity: [f64; 3],
    supports: &Supports,
    loads: &[Load],
    progress: &mut dyn FnMut(usize, f64, f64),
) -> Result<Vec<f64>, String> {
    solve_linear_contact(
        nodes,
        tets,
        faces,
        face_ids,
        locks,
        geometry,
        material,
        None,
        gravity,
        supports,
        loads,
        &mut |_, iteration, residual, p| progress(iteration, residual, p),
    )
    .map(|solution| solution.displacement)
}
