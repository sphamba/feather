# Prism columns in thin areas

Status: In progress

In a thin area of a part (a plate or a shell), the tetrahedra must be small because the size is at most 2 times the local thickness. This plan puts columns of prisms through the thickness of thin areas. Then the size along the surface follows `h`, and the rule "at least 2 elements through the thickness" controls only the number of prism layers.

## 1. Rules

| Item       | Rule                                                                                                                                                                                                                                                                                                                                                                                                         |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Thin pair  | Two geometry faces A and B. The inward ray from each triangle center of A hits B, and the inward ray from each triangle center of B hits A. At each hit, the normals are opposite (dot product less than -0.95). The largest ray length `c` is less than `h / 2` and less than a quarter of the square root of each face area. The source A is the face with the larger area (on equal areas, the lower id). |
| Swept part | A part with one thin pair (A, B) where each other face is a side face: it touches A and B, and only A, B and other side faces. The plate, the cylinder shell and the sphere shell are swept parts.                                                                                                                                                                                                           |
| Size       | A gets the usual size, but the local thickness does not limit it on A and B. The side faces keep the limit, and the gradation joins the two.                                                                                                                                                                                                                                                                 |
| Surface    | The surface mesher makes the mesh of A. B is the projection of A along the inward normal of the closest facet of A, with the opposite orientation. Each side face is one row of triangles between the boundary nodes of A and their projections.                                                                                                                                                             |
| Columns    | Each node of A has a column of nodes to its projection on B, at the levels of the layers. Each triangle of A gives a column of cells.                                                                                                                                                                                                                                                                        |
| Layers     | At least 2 layers through the thickness. With walls and infill: wall `t`, infill, wall `t`. Without walls (`t = 0`): 2 infill layers. Without infill (all wall, or 100 % infill): 2 wall layers.                                                                                                                                                                                                             |
| Side walls | With walls and infill, the side faces also get a wall `t`: prisms from the side triangles to the inner nodes. At a boundary node of A, the inner nodes are at distance `t` from A (or B) and from the side face. The inner nodes go to the infill surface.                                                                                                                                                   |
| Rim ring   | A column cell with a node on the boundary of A cannot keep all its quad sides. Such a prism becomes 3 tets, or 1 pyramid and 1 tet when one quad side touches an inner column. The diagonals of the split quads go through the boundary node, and on a side face they follow the side triangles.                                                                                                             |
| Curving    | The mid-edge nodes on A, B and the side faces go to the part surface. Each mid-edge node inside a column moves with the A and B mid-edge nodes of the same column edge, linearly through the thickness, so the thin layers next to A and B stay valid.                                                                                                                                                       |
| Regions    | The wall prisms and the infill prisms, pyramids and tets get a region flag. The solvers, the slice view, the saved studies and the VTU export use the flag of each element.                                                                                                                                                                                                                                  |

## 2. Steps

Each step must keep all the mesh tests green. The tests `thin_plate_regions`, `thin_cylindrical_shell_regions` and `thin_spherical_shell_regions` in `crates/core/tests/shell_mesh.rs` report the element counts and the region volumes after each step.

| Step | Status | Change                                                                                 | Check                                                                                                   |
| ---- | ------ | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| 1    | Done   | Find the thin pairs.                                                                   | Plate, cylinder and sphere shells give one pair. A cube gives none.                                     |
| 2    | Done   | Find the swept parts and make their surface (size rule, A, projected B, side rows).    | Closed surface. The nodes are on the part surface. Each B node is on the projection line of its A node. |
| 3    | Done   | Column volume mesh of a swept part, with the layers, side walls, rim ring and regions. | Positive `det J`. Conforming cells. Region volumes in the limits.                                       |
| 4    | Done   | Region flag of prisms and pyramids in the solvers and the app.                         | Solver tests with infill prisms.                                                                        |
| 5    | Done   | The mesh entry uses the column mesh for swept parts, in all wall and infill cases.     | The thin shell tests show prisms in all cases.                                                          |
| 6    | Done   | All mesh tests, then the `assets/` files, then the other STL test files.               | Same or fewer elements, time not more than before.                                                      |
| 7    | Open   | Thin pairs on a part of a face, and joints to thick areas.                             | Brackets and ribs.                                                                                      |

## 3. Limits

- Only whole parts made of one thin pair and its side faces get columns until step 7.
- Parts with mesh constraints (load points and zones) and result-driven refinement use the tet routes.
- The rim columns become pyramids and tets, because the boundary faces are 6-node triangles. On a coarse mesh of A, most columns touch the rim. Support for 8-node quad boundary faces would keep them as prisms.
- With walls, a convex side round with a radius less than the wall thickness folds the inner offset of the rim. Such parts use the layered mesh. A column that is all wall at such a rim would keep them swept.
- The side faces must be at about 90 degrees to A and B, so that the projections of the boundary nodes of A are on the boundary of B.
