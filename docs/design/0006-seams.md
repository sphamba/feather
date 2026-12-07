# Sharp edges inside one face

Status: Done

A face is a set of STL triangles that touch with a normal angle below `FACE_ANGLE_DEG` (section 10.1 of `docs/design/0001-plan.md`), divided into planes and curved faces (see "Planes and curved faces"). A curved face can go around and touch itself at a sharp edge. A sharp edge can also stop inside a face at a free end. Both sides of these edges are on the same face. `Geometry::from_mesh` finds an edge only between two different faces, so it does not find them. The teardrop tests join the planes of `assets/teardrop.stl` to their curved faces, which gives the two edges of this type (the side edge and the top edge with its free end).

## Planes and curved faces

`Geometry::from_mesh` divides each group of triangles that touch with a normal angle below `FACE_ANGLE_DEG` into planes and curved faces:

1. A flat region grows over the STL edges of the group from a seed triangle. A triangle joins if its normal is within `FLAT_ANGLE_DEG` (1°) of the area-weighted mean normal of the region. Thus a slow turn on a large radius does not join a plane.
2. The width of a flat region is `2 A / L` (`A` = area, `L` = boundary length). It is the width of a long strip and half the side of a square. It does not change with the scale of the part.
3. A flat region is a plane if the group has 1 or 2 flat regions, or if its width is more than `PLANE_WIDTH_RATIO` (5) times the lower median width of the other flat regions of the group. Each plane is one face. The facets of a curve from a CAD export can differ in width by up to 4 times, so the ratio is more than 4.
4. The other flat regions (the facets of a curve) that touch at a normal angle below `FACE_ANGLE_DEG` are one curved face.

Thus two planes with a tangent fillet are 3 faces, and two planes at a crease below 30° are 2 faces. A cylinder side or a sphere stays one face. Two curved faces that touch tangentially stay one face. The edge between a plane and its fillet is a tangent edge (see "Tangent edges and the mesh"). `FACE_ANGLE_DEG` and `EDGE_ANGLE_DEG` have a margin of 1e-6°, so an angle of exactly 30° (a 3-segment fillet on a right angle) stays in the face. A saved study keeps its face ids (`part.vtp`), so only a new import uses this rule.

The size field reads the curvature at each STL edge with a normal angle below `FACE_ANGLE_DEG`, also at a tangent edge between two faces. Thus a narrow plane or fillet next to a curve gets the size of the curve. A free end is the end of one sharp edge where no other sharp edge stops or goes through. Tangent edges at this point do not count. At a free end, the faces turn sharply around one point, as at the tip of a cone. The size at a free end is 1/18 of the length of its sharp edge. Thus it does not change with the STL triangle size.

| `teardrop.stl`             | Now      | After this task                         |
| -------------------------- | -------- | --------------------------------------- |
| Faces                      | 3        | 3                                       |
| Edges                      | 2 (rims) | 4 (2 rims, the side edge, the top edge) |
| Vertices                   | 2 (tips) | 3 (the two tips, the free end)          |
| Sharp STL edges in no edge | 2        | 0                                       |

The bracket has no sharp STL edge inside a face. Its faces, edges and vertices do not change.

## Tangent edges and the mesh

A tangent edge is a face boundary where each STL edge joins two triangles at a normal angle below `FACE_ANGLE_DEG` (`Geometry::tangent_edges`). The faces, the face selection, the face display and the edge lines keep it. The volume mesh does not:

- `mesh/imprint.rs` joins the two faces at each tangent edge that is not in `Constraints::edges`. Thus the surface mesh can go across this edge, as inside one face. A narrow round between two planes does not give long thin triangles.
- A tangent edge of a support or load target stays a feature edge (see `docs/design/0010-supports-loads.md`). Thus the face of a support or a load keeps its exact boundary and its own mesh triangles.
- After meshing, a boundary triangle on joined faces gets the face of the STL triangle nearest to its centroid. A node gets the face of the STL triangle nearest to it. A node on an edge that goes through more than one source edge gets the source edge of the nearest STL segment.
- The size field does not change. It reads the curvature also at a tangent edge, and a free end does not count tangent edges. A round that the sag rule leaves free can be narrower than the element size. The mesh then goes across the round on a chord. On a small part with planes near the element size, the volume error is then larger, and the mesh gives the volume warning.

## 1. Geometry

- [x] An STL edge is a feature edge if it does not have 2 triangles, if its 2 triangles are on different faces, or if their normal angle is `FACE_ANGLE_DEG` or more. Use the same test as the face growth.
- [x] `Edge::faces` keeps one face id for each triangle, sorted, without removal of duplicates. An edge inside one face has `faces = [f, f]`. `features::check` then stays correct (1 = open, 3 or more = not manifold).
- [x] A free end has one edge. It is a vertex (the current rule for an end with one edge).
- [x] Find all code that reads `Edge::faces`. Make sure that it accepts `[f, f]` (supports, feature separation, `simplify.rs`).

## 2. Mesher

- [x] Surface remeshing and feature separation: the edges inside one face are feature edges like the others (locked chains, `Edge(id)` nodes). Find the rules that assume two different faces on an edge, and change only these.
- [x] Projection to a face (`project_face` in `surface.rs`, the TET10 mid-edge projection in `tet10.rs`): at an acute edge inside one face, the closest STL triangle can be on the other side. Use only the triangles with a normal within 90° of the normal of the node's triangle. Make this change only if the teardrop test shows a node on the wrong side.
- [x] The size field: check that the curvature term does not make very small elements along the new edges. The sharp edge is not a curvature.

## 3. Supports and loads

- [x] "Resting" (`fem/supports.rs`) now adds one normal for each node and each face. At a node on an edge inside the face, it adds the average normal of the two sides, which is wrong. Collect the normals of the triangles of the face at the node, in groups with an angle below `FACE_ANGLE_DEG` between them. Each group gives one direction.
- [x] Pressure and force use the triangle normals and areas. No change. Check it with the teardrop test.
- [x] The viewer: the selection of the new edges and vertices works like for the other edges and vertices. The shading already divides the normals at sharp STL edges (`render_surface`). No change.
- [x] `src/rigid.ts`: check that the rigid-body check does not assume one normal for each face.

## 4. Simplify geometry

- [x] Operation 3 of `docs/design/0005-simplify.md` merges faces but does not change the STL. With section 1, the sharp STL edges between the merged faces become edges again. `Geometry` keeps the set of STL edges that the simplification makes smooth. `from_faces` does not make them feature edges. `simplify.rs` adds the STL edges of the removed loops and of the common edges of the merged faces.
- [x] `simplify.rs` accepts edges with `faces = [f, f]`. Operation 3a does not apply to them (one face only). A small loop of this type is made smooth (added to the set) instead.

## 5. Tests

- [x] Geometry of `assets/teardrop.stl`: 3 faces, 4 edges, 3 vertices, `features::check` passes. Each sharp STL edge is in an edge.
- [x] Mesh of `assets/teardrop.stl` in release: closed and manifold, the volume within 1 %, the feature chains of the 4 edges, the minimum dihedral angle above `θ_reject`.
- [x] Solve on `assets/teardrop.stl`: bottom face fixed, a force on the top face. The result is finite and the reaction check passes.
- [x] "Resting" on the side face: the projector of a node on the side edge removes the two side normals (rank 1 left).
- [x] The bracket, cube and cylinder tests pass with no change of counts.

Results: the teardrop now has 3 faces, 4 edges and 3 vertices. The bracket keeps 19 faces, 41 edges and 20 vertices. `src/rigid.ts` uses the normal of each render vertex, so it needs no change. The teardrop tests did not show a projection to the wrong side, so the projection code has no change. The sharp same-face STL edges do not contribute to the curvature size.

The release teardrop test uses `h_global = diagonal / 16`. It gives 409 nodes, 1,315 tetrahedra, a minimum dihedral angle of 15.021° and a volume error of 0.425 %. The force solve is finite, its reaction check passes and the Resting projector has rank 1 at the side edge. The Delaunay recovery bounds include all STL vertices, which also bounds projected Steiner points.

## 6. Wave

| Wave | Content         | Files                                                                                                                                                | Needs            |
| ---- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- |
| G1   | Sections 1 to 5 | `crates/core/src/geometry.rs`, `crates/core/src/geometry/simplify.rs`, `crates/core/src/mesh/*.rs`, `crates/core/src/fem/supports.rs`, new test file | S1 (simplify.rs) |
