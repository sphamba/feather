# Infill solid

Status: Done

A printed part has walls and infill. The wall is a layer of thickness `t = walls × line width` below the outer surface. The infill is the part minus the wall. The core computes the infill solid as a closed triangle surface with face ids and feature edges. The Material step shows its feature edges when the infill is less than 100 %. The mesher does not use the infill solid yet. The code is in `crates/core/src/geometry/infill.rs`.

## 1. Rules

| Item             | Rule                                                                                                                                                                                                            |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Thickness        | One wall thickness `t` for the sides, the top and the bottom                                                                                                                                                    |
| Convex edge      | Sharp miter: the intersection of the 2 shifted planes                                                                                                                                                           |
| Concave edge     | Sharp miter if the notch angle (the open angle outside the material) is 90° or more. Below 90°, a cut plane at distance `t` from the notch edge, perpendicular to the bisector of the notch. This is a new face |
| Convex vertex    | Sharp miter                                                                                                                                                                                                     |
| Concave vertex   | Sharp miter if all its concave edges have a miter. If one of its edges has a cut plane, the vertex also gets a cut plane at distance `t` from the corner                                                        |
| Thin infill      | An infill part that does not hold a ball of diameter `line width` is removed. It becomes wall                                                                                                                   |
| Walls that touch | Where the part is `2t` thick or less, there is no infill. Thus the infill can have more than one part                                                                                                           |
| Small features   | Infill edges shorter than `MERGE × t` (`MERGE = 0.05`) merge                                                                                                                                                    |
| Result           | Closed, manifold, no self-intersection. Each point is at `t − MERGE × t` or more from the outer surface. The miters make the distance larger at convex edges and vertices                                       |

At a 90° notch the wall at the tip is `t√2`. Below 90° it is `t`. This step at 90° is intended.

## 2. Wall elements

The wall is the union of convex elements. Each element is a set of half-spaces. The planes are the inputs of the computation. Each point is the intersection of 3 planes.

| Element              | Half-spaces                                                                                                                                                                                                |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Prism                | One for each triangle of the part: below the face plane, above the plane shifted by `t`, and inside the 3 side planes through the triangle edges, perpendicular to the face plane                          |
| Concave edge wedge   | One for each concave edge: between the side planes of the 2 faces, between 2 caps at the edge ends, above the 2 shifted planes. A notch below 90° adds the cut plane                                       |
| Concave vertex piece | One for each vertex on a concave edge: inside the caps to all neighbor vertices (with an overlap of `CAP × t`), above the shifted planes of all its faces, with the cut planes of the vertex and its edges |

The face planes come from plane groups. Adjacent triangles with almost the same normal (`COPLANAR`) share one plane. A flat face of the part (all vertices at `FLAT × t` or less from its fitted plane) is one plane. A sliver joins the group of its most coplanar neighbor. Planes nearer than `PLANE × t` are the same plane. Thus a tessellated flat face gives one infill face, and a near-flat sliver does not give a new edge.

The side of a point to a plane is the sign of a 4×4 determinant. A floating-point filter gives the sign. If the filter cannot decide, expansion arithmetic (Shewchuk 1997) gives the exact sign. A value inside the error bound of the filter is zero. Thus all decisions on one point agree, and nearly concurrent planes meet at one point.

## 3. Boundary

The infill boundary is the part of the element faces that has wall on one side and part interior on the other side.

1. For each element face on a shifted plane, a cut plane or a cap, the face polygon is the frame of the plane cut by the other half-spaces of the element.
2. The elements near the polygon split it. A piece inside another element is removed. A piece on the same plane of another element with the wall on the same side belongs to the element with the lower index. A piece with wall on both sides is removed.
3. The remaining pieces are the boundary cells. This step runs in parallel.

Each element face has a half-space at `t/2` that limits its cells. A part of an element nearer than `t/2` to the outer surface has no infill boundary.

## 4. Stitch

The stitch joins the cells into one triangle surface.

1. Two cell vertices with the same 3 planes are one vertex. Two vertices where all planes of one go through the other (exact side test) are also one vertex.
2. Two cells on the same plane with opposite directions cancel.
3. A vertex on the edge of another cell goes into that edge. This continues until each directed edge has an opposite edge.
4. Each cell becomes a fan of triangles from a corner vertex.

## 5. Inside parts

The surface splits into parts at the edges with one triangle on each side. One probe for each part, next to its largest triangle and away from the wall, tells if the part is in the part interior (winding number). A part is kept if the probe is in the interior and the center of the triangle is more than `FAR × t` (`FAR = 0.8`) from the outer surface. Thus the faces of the wall that touch the outer surface are removed.

## 6. Simplify

Two steps make the surface smaller without a change of shape.

| Step           | Rule                                                                                                                                                                                                                                                                                                           |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Vertex removal | A vertex inside one plane, or a vertex on a straight feature edge between 2 planes, moves onto a neighbor (on the feature edge for the second type). The move is done only if the 2 vertices have 2 common neighbors, no triangle turns over and no new triangle is thinner than `THIN` times its longest edge |
| Short edges    | Edges shorter than `MERGE × t` collapse, the shortest first. A collapse is done only if no triangle turns over or turns more than approximately 78° away from its plane, and no new triangle crosses another triangle (exact test with a box tree that grows with each change)                                 |

The two steps run again until no short edge collapses. The result has approximately the triangle count of the part or less.

## 7. Thin infill

An infill part is kept if it holds a ball of diameter `line width`. The test points are the midpoints of the inward rays from the triangle centers. A part is kept if one test point is at `line width / 2` or more from the infill surface.

## 8. Face ids

A triangle on a shifted plane gets the face id of its part face. A triangle on a cut plane gets a new id after the part faces. The face detection of the geometry stage then gives the feature edges.

## 9. Display

- The main view of the Material step shows the feature edges of the infill solid as x-ray lines over the opaque part. The lines have no depth test against the part. They are thinner than the part edges and have a low opacity. The part look does not change.
- The main view shows the part in its own frame. Thus the lines need no rotation, and a change of the print direction does not move them. The print direction view does not show the lines.
- The lines show only when the infill is less than 100 %.
- The worker computes the edges after a change of the walls, the line width, the infill (100 % or not) or the geometry. A change of units does not start a computation. The UI does not wait for the result. Each new request makes the older results stale.
- `Part.infillEdges(thickness, lineWidth)` returns 6 values (2 end points) for each segment, in part units.

## 10. Validation

The tests in `crates/core/tests/infill.rs` use parts that the test code makes. Each test checks that the surface is closed and manifold, that no 2 triangles cross, that each point is at `t − MERGE × t` or more from the outer surface, and the count of infill parts.

| Test                   | Check                                                             |
| ---------------------- | ----------------------------------------------------------------- |
| Cube                   | Volume `(a − 2t)³`, 12 feature edges                              |
| Cylinder               | Volume of the tessellated section × `(h − 2t)`                    |
| L bracket              | Volume, 90° notch with a miter, 18 feature edges                  |
| Box with a hole        | Volume, ring topology, 24 feature edges                           |
| Box with a cavity      | Volume, 2 surface shells (outside and cavity), 24 feature edges   |
| Knife 10° and 30°      | Volume of the narrow convex edges, 9 feature edges                |
| Notch 10° and 45°      | Cut plane at distance `t` from the notch edge, 24 feature edges   |
| Pyramid and cone apex  | One apex vertex where more than 3 planes meet, `2n` feature edges |
| Thin plates            | `2t + 2w` kept (volume), `2t + 0.5w`, `2t` and `1.5t`: no infill  |
| Dumbbell               | 2 infill parts with the volume of the 2 blocks                    |
| Plate with a thin area | No infill in the thin area                                        |

Larger tessellated parts with 1 to 4 walls also give valid surfaces. A part with approximately 22 000 triangles takes approximately 2 s with 8 threads (native release build).

## 11. Limits

- One wall thickness for all faces.
- The thin infill rule removes full infill parts only. A thin zone that connects to thick infill stays.
- The time increases with the count of wall elements, thus with the triangle count of the part. The web build runs the computation in the worker, but it is slower than the native build.
- The mesher does not use the infill solid yet.
