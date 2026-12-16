# Prism columns in thin areas

Status: In progress

In a thin area of a part (a plate or a shell), the tetrahedra must be small because the size is at most 2 times the local thickness. This plan puts columns of prisms through the thickness of thin areas. Then the size along the surface follows `h`, and the rule "at least 2 elements through the thickness" controls only the number of prism layers.

## 1. Rules

| Item            | Rule                                                                                                                                                                                                                                                                                                                                          |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Thin pair       | Two geometry faces A and B. The inward ray from each triangle center of A hits B, and the inward ray from each triangle center of B hits A. At each hit, the normals are opposite (dot product less than -0.95). The largest ray length `c` is less than `h / 2`. The source is the face with the larger area (on equal areas, the lower id). |
| Size            | On the triangles of a thin pair, the local thickness does not limit the size. The size near the other faces (for example, the rim) keeps the limit, and the gradation joins the two.                                                                                                                                                          |
| Matched surface | The mesh of the target face B is the projection of the mesh of the source face A along the inward normal, with the opposite orientation. The feature nodes on the boundary of B are the projections of the feature nodes on the boundary of A. The other faces have their usual mesh.                                                         |
| Layers          | Each column has at least 2 layers through the thickness. With walls: wall `t`, infill, wall `t` (3 layers). Without walls (`t = 0`): 2 infill layers. Without infill (all wall): 2 half walls.                                                                                                                                                |
| Walls           | The wall layer does not change. In a thin pair, the inner faces of the two walls are matched, and the clearance check between them does not apply. Repairs of the outer surface do not change the triangles of a thin pair.                                                                                                                   |
| Core            | Between two matched inner wall triangles, the core is one prism (infill). The rest of the core stays a Delaunay core, with a pyramid on each side quad of a column.                                                                                                                                                                           |
| Regions         | Core prisms are infill. Prisms and pyramids get a region flag, as the tets have now.                                                                                                                                                                                                                                                          |

## 2. Steps

Each step must keep all the mesh tests green. The tests `thin_plate_regions`, `thin_cylindrical_shell_regions` and `thin_spherical_shell_regions` in `crates/core/tests/shell_mesh.rs` report the element counts and the region volumes after each step.

| Step | Change                                                                                                             | Check                                                                                           |
| ---- | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
| 1    | Find the thin pairs.                                                                                               | Plate, cylinder and sphere shells give one pair. A cube and the assets give the expected pairs. |
| 2    | Size rule of the thin pairs.                                                                                       | Larger surface elements on the shells. All mesh tests pass.                                     |
| 3    | Matched surface of the thin pairs.                                                                                 | Each target node is on the projection line of its source node.                                  |
| 4    | Wall layer on matched pairs: no clearance check between the matched inner faces, no repair on pair triangles.      | The shells with walls 0.4 and 0.6 keep their prisms.                                            |
| 5    | Core prism columns, pyramids at their sides, region flag of prisms and pyramids in the solvers and the slice view. | Infill prisms in the shells. Region volumes in the limits.                                      |
| 6    | Columns without walls (`t = 0`) and without infill (all wall).                                                     | 2 layers in each column.                                                                        |
| 7    | All mesh tests, then the `assets/` files, then the other STL test files.                                           | Same or fewer elements, time not more than before.                                              |

## 3. Limits

- Only whole faces can make a thin pair. A face that is thin only on a part of its area (for example, a base plate under a boss) keeps the current mesh. An upgrade is to split such a face along the edge of its thin area.
- Near the rim of a thin area, the core keeps tetrahedra, because the side wall and the columns meet there.
