# Geometry

The geometry stage turns the STL bytes into a `Part` with faces, edges and vertices. The supports, the loads and the mesher use these ids. The entry point is `load_stl` in `crates/core/src/api.rs`.

## Import

`crates/core/src/stl.rs` reads binary and ASCII STL. It closes small gaps (`fuse_gaps`) and orients the triangles (`orient`). The core keeps the coordinates in the units of the file. The app divides each length that the user gives in mm by `UNITS[unit]` before it sends it to the core or the viewer. Reason: the ids and the mesh do not change when the user changes the units. Refer to [0026](../design/0026-part-units.md).

## Faces, edges and vertices

`crates/core/src/geometry.rs` groups the triangles into faces. Two triangles are in the same group when their normal angle is below `FACE_ANGLE_DEG`. A group then splits into planes and curved faces (`FLAT_ANGLE_DEG`, `PLANE_WIDTH_RATIO`). Feature edges use `EDGE_ANGLE_DEG`.

A curved face can touch itself at a sharp edge (a seam), and a sharp edge can stop inside a face. The face split keeps the two sides of such an edge as feature edges, so that the mesher and the pick dialog see them. Refer to [0006](../design/0006-seams.md).

## Simplify

`crates/core/src/geometry/simplify.rs` removes the features smaller than a size: short edges, thin faces, small chamfers, fillets and holes. Reason: small features make the mesher put many small elements near them. The size is a fraction of the bounding box diagonal. The Part step sets it. The supports, the loads and the mesh then use the simplified geometry. The `.fea` file keeps the processed part in `part.vtp`, so an open does not run the face detection or the simplification again. Refer to [0005](../design/0005-simplify.md).

## Limits

- The face angles are fixed constants. A part with smooth blends below the angle can give one large face.
- Simplify can fail on a part. The app then keeps the geometry as it is and shows the error.
