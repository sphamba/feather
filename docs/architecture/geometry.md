# Geometry

The geometry stage turns the STL bytes into a `Part` with faces, edges and vertices. The supports, the loads and the mesher use these ids. The entry point is `load_stl` in `crates/core/src/api.rs`.

## Import

`crates/core/src/stl.rs` reads binary and ASCII STL. It closes small gaps (`fuse_gaps`) and orients the triangles (`orient`). The core keeps the coordinates in the units of the file. The app divides each length that the user gives in mm by `UNITS[unit]` before it sends it to the core or the viewer. Reason: the ids and the mesh do not change when the user changes the units. Refer to [0026](../design/0026-part-units.md).

## Faces, edges and vertices

`crates/core/src/geometry.rs` groups the triangles into faces. Two triangles are in the same group when their normal angle is below `FACE_ANGLE_DEG`. A group then splits into planes and curved faces (`FLAT_ANGLE_DEG`, `PLANE_WIDTH_RATIO`). Feature edges use `EDGE_ANGLE_DEG`.

A curved face can touch itself at a sharp edge (a seam), and a sharp edge can stop inside a face. The face split keeps the two sides of such an edge as feature edges, so that the mesher and the pick dialog see them. Refer to [0006](../design/0006-seams.md).

## Simplify

`crates/core/src/geometry/simplify.rs` removes the features smaller than a size: short edges, thin faces, small chamfers and fillets. Reason: small features make the mesher put many small elements near them. Refer to [0005](../design/0005-simplify.md).

The Part step uses two functions of this file:

- `face_sizes` gives one size for each face. For a face with 2 or more neighbour faces, the size is the strip width. For other faces, the size is the bounding box diagonal. These are the measures that `simplify` compares with its size.
- `delete_faces` deletes a set of faces. A strip face collapses: its two sides join at a sharp edge. Each other face merges into a neighbour. There is no volume limit. If the result is not closed and manifold, the function returns an error and the part does not change.

Each deletion starts from the current geometry. `Part::restoreOriginal` goes back to the imported part. The `.fea` file keeps the processed part in `part.vtp`, so an open does not run the face detection or the deletions again. A new worker gets the deleted face sets again in the same order.

These rules make a larger size remove the same features as a smaller size, and possibly more:

- The new position of a strip vertex uses only the faces that are wider than the strip and near it. Thus the change of a strip does not depend on the size.
- The width of a face also uses the midpoints of its boundary segments. Thus a long face with few vertices (a shaped hole wall) is not thin when it is wide.
- A curved face and a tangent face next to it give one plane. Thus the fillet on a shaped hole becomes sharp, as the fillet on a round hole does.
- The thinnest strips are done first. A strip or a round that changes the volume by 1 % or more is not applied.
- A small face merges into its neighbour with the longest common edge, a large neighbour first.
- A merge keeps each sharp edge (`FACE_ANGLE_DEG` or more) as a feature edge. Thus a small hole keeps its edges, and only its face ids change.

The simplified geometry must mesh. A strip is not applied if, after the weld of equal positions, an edge near it does not have two triangles, or a triangle near it crosses another triangle. The tests simplify parts at different sizes and mesh each result with the default parameters.

## Limits

- The face angles are fixed constants. A part with smooth blends below the angle can give one large face.
- Simplify can fail on a part. The app then keeps the geometry as it is and shows the error.
- On some parts, a larger size can keep a fillet that a smaller size removes. Cause: a wider face becomes thin and joins a strip that fails. That strip can then stop a thinner strip near it.
