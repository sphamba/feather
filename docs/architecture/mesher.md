# Mesher

The mesher makes the volume mesh for the solve. The entry point is `Part::mesh` in `crates/core/src/api.rs`. The code is in `crates/core/src/mesh/`.

## Pipeline

The mesher works bottom-up: it divides the feature edges (1D), remeshes the faces (2D), then fills the volume with a Delaunay tetrahedralization (3D). The stages are the progress stages of `MESH_STAGES` in `src/stores/use-mesh.ts`.

| Stage              | Code                                              | Reason                                                                                                                 |
| ------------------ | ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Size field         | `size.rs`                                         | The element size follows the curvature (`SAG_VOLUME`) and the thin parts.                                              |
| Feature nodes      | `features.rs`, `imprint.rs`                       | The support and load targets and the zone boundaries become mesh edges and nodes.                                      |
| Surface remeshing  | `surface.rs`                                      | The volume mesh starts from a surface with good triangles.                                                             |
| Delaunay, recovery | `delaunay.rs`, `delaunay_mesher.rs`, `recover.rs` | The boundary triangles must be in the tetrahedralization.                                                              |
| Refinement         | `refine.rs`                                       | Bad tetrahedra get new points, but no point crosses a recovered surface triangle.                                      |
| Quality            | `quality.rs`                                      | Removes slivers.                                                                                                       |
| Feature separation | `refine.rs` (`separate_features`)                 | A tetrahedron must not touch two features that do not share a face.                                                    |
| Tags and checks    | `mod.rs`, `tet10.rs`                              | Node tags give the face, edge or vertex of each surface node. `tet10.rs` adds the mid-edge nodes on the true geometry. |

All orientation and sphere tests use the `robust` predicates. Thus the result does not depend on round-off. Refer to [0002](../design/0002-mesh-delaunay.md) and [0030](../design/0030-mesher-robustness.md).

## Walls

When the wall thickness is more than 0 and the infill is less than 100 %, `layered_mesh` (`layer.rs`) builds one layer of PENTA15 prisms with the wall thickness under the outer surface. Where the part is thin, or where a full prism is not valid, a layer vertex collapses: a prism with one collapsed vertex becomes a PYRA13, with two a TET10, and with three no cell. The core mesh then fills the remaining boundary and does not change it. Reason: the walls and the infill have different material values, and a thin wall needs an element that is thin in one direction only. Before the layer, the mesher separates the features of the outer surface with the same rules as the tet-only mesh. Refer to [0024](../design/0024-wall-prisms.md), [0025](../design/0025-wall-pyramids.md) and [0030](../design/0030-mesher-robustness.md) section 7.

## Refine simulation

`crates/core/src/fem/refine.rs` gives a Zienkiewicz-Zhu error estimate for each element of a result, then meshes again with a smaller size where the error is large. It makes at most one node-count correction. Refer to [0007](../design/0007-refine.md).

## Parallel mesh

With the `threads` feature, the refinement plans its points in parallel and inserts them in queue order. A point waits for the next round when its cavity changed. Thus the mesh does not depend on the thread count. The shared helpers are in `crates/core/src/par.rs`. Refer to [0015](../design/0015-parallel.md).

## Limits

- The STL must be a closed surface. The mesher returns an error for an open or self-intersecting part.
- `Part::mesh` accepts an infill fraction from 0.05 to 1.
