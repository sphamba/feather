# Supports and loads interface

This plan changes the "Supports & loads" step: the viewer symbols, the selection display, the load targets and the support and load cards.

## 1. Viewer

| Item           | Decision                                                                                                                                                                                                                                                      |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Vertex size    | The vertex quads get 2 × the current size (`uWidth` 6 → 12 px, 8 → 16 px for hover and selection). The pick pass uses a 20 px quad, so a vertex is easy to hit on a touch screen. The vertex pick wins over the edge and the face below it in the pick radius |
| Edge pick size | The pick width of the edges increases to 12 px. The drawn width does not change                                                                                                                                                                               |
| X-ray display  | Selected, hovered and highlighted entities are drawn a second time with no depth test and 35 % opacity, after the opaque pass. Thus an entity behind the part shows through the volume. The normal pass with the depth test stays on top at full opacity      |
| Highlight      | A new viewer state `highlight` (a list of entities) for the hovered support or load card. It uses the x-ray pass in the color of the support or the load                                                                                                      |

## 2. Symbols

The symbols are line glyphs at a constant size on the screen (as the force arrows now). Each support shows one glyph at each sample point of its target (the face samples of `loadArrows`, the edge mid-points, the vertex).

| Support            | Symbol                                                                                                                        | Meaning                                    |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| Fixed              | A triangle with its tip on the surface, on a base line with 3 hatch lines (the ground symbol)                                 | No motion                                  |
| Resting            | A triangle with its tip on the surface, on a base line with 2 small circles below it (the roller symbol)                      | No motion along the normal. It can slide   |
| Resting (can lift) | The roller symbol with a gap between the tip and the surface, and a small arrow away from the surface                         | It cannot go into the support. It can lift |
| Force              | An arrow with the tip on the target (as now). On an edge or a vertex: arrows at the surface samples in the sphere or the pill | Force                                      |
| Pressure           | Arrows along the normal on the face (as now)                                                                                  | Pressure                                   |

- [ ] `src/viewer/viewer.ts`, `src/stores/project.ts`: a `supportGlyphs` function next to `loadArrows`, with line segments in the same format, drawn with the existing line program.

## 3. Forces on edges and vertices

| Item         | Decision                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Load target  | `Load.faceIds` becomes `Load.target: SupportTarget` (the same type as the supports). Pressure: faces only. Force: faces, edges or vertices                                                                                                                                                                                                                                                 |
| Force value  | `Load.vector: [x, y, z]` in the usage frame replaces `value` and `direction` for a force. The unit stays N or kg (kg × 9.81 for each component). The card shows the 3 components and the magnitude. A zero vector is not valid                                                                                                                                                             |
| Face force   | As now: the total force is spread over the area                                                                                                                                                                                                                                                                                                                                            |
| Load radius  | A force on an edge or a vertex is spread over the surface near the target, so the stress does not increase with each refinement. `Load.radius` (in the part unit) is a field of the card. Default: 0.05 × half the bounding box diagonal of the part. It must be larger than zero                                                                                                          |
| Vertex force | The loaded surface is the part of the boundary inside a sphere of the radius around each selected vertex. The total force is divided equally between the selected vertices, then spread over the loaded area of each vertex                                                                                                                                                                |
| Edge force   | The loaded surface is the part of the boundary inside a pill around each selected edge: all the points at a distance of the radius or less from the edge polyline (a curved edge gives a curved pill). The total force is spread over the loaded area                                                                                                                                      |
| Loaded area  | Only the boundary faces that connect to the target in the sphere or the pill are loaded (a flood fill from the faces at the target over adjacent faces). Thus a near surface on the other side of a thin wall gets no load. The load is integrated at the TRI6 quadrature points inside the region. If no quadrature point is inside (a coarse mesh), the faces at the target get the load |
| Solve input  | `loadFaces` becomes `loadIds`. The first value of each load in `loadValues` gives the type: 0 pressure, 1 face force, 2 edge force, 3 vertex force. Edge and vertex forces have a 5th value, the radius                                                                                                                                                                                    |

- [ ] `crates/core/src/fem/loads.rs`: `Load::EdgeForce` and `Load::VertexForce`. `api.rs`: the new type codes and `loadIds`.
- [ ] `src/stores/project.ts`: the `Load` type, `addLoad`, `validateSupportOrLoad`, `makeSolveInput`, `resultant`, `loadArrows`.
- [ ] Rust tests: the sum of the nodal forces is the applied force for an edge and a vertex load. On a box, a vertex load loads only the faces at the corner, in the sphere. An edge load on a straight box edge loads a strip of width `radius` on each of the 2 faces at the edge. A thin wall: the face on the other side gets no load. With a smaller radius, the loaded area decreases. A cantilever with a force on the tip edge agrees with the beam deflection `F L³ / (3 E I)` within 5 %.
- [ ] Store tests: `makeSolveInput` writes the type codes 2 and 3 and the ids. A force on an edge with the vector (0, 0, -10) N gives the resultant (0, 0, -10) N in the part frame. A zero vector and a radius of zero are not valid.

## 4. Cards

| Item           | Decision                                                                                                                                                                                                                                                                              |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Collapsed card | One line: the symbol, the kind, a short value ("10 N, (0, 0, -1)" or "100 kPa, push"), the target ("2 edges") and the "×" button. No settings, no resultant, no "Change" button                                                                                                       |
| Hover          | Hover on a card (or keyboard focus) highlights its entities in the viewer with the x-ray pass and shows a label at the target in the viewer with the kind, the value and the target                                                                                                   |
| Open card      | A click on a card opens it and closes the other cards. The open card shows all the settings and the resultant. Its target is the viewer selection: a click in the viewer adds or removes entities of the card. A click on the card head, Escape or a click on an other card closes it |
| Add            | "Add" with a selection makes a new card and opens it                                                                                                                                                                                                                                  |
| Target check   | If the selection in an open card is not valid for its kind (for example 2 faces for "Resting"), the card shows the error of `validateSupportOrLoad` and the solve stays blocked                                                                                                       |

- [ ] `src/components/steps/SupportsStep.vue`: the "Change" buttons and functions are removed. `openId` in the store, with the selection linked to the open card.
- [ ] Component test: hover on a card sets the viewer highlight. A click opens the card, and a viewer click changes its target. Escape closes it.

## 5. Waves

Work in a worktree on the branch `feat/supports-loads`.

| Wave | Content          | Files                                                                                                                                                    | Needs                                      |
| ---- | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| L1   | Sections 1 and 2 | `src/viewer/*`, `src/stores/project.ts` (`supportGlyphs`)                                                                                                | None                                       |
| L2   | Section 3        | `crates/core/src/fem/loads.rs`, `crates/core/src/api.rs`, `crates/core/tests/*`, `src/stores/*`, `src/core*.ts`, `src/components/steps/SupportsStep.vue` | The contact fix (it changes `crates/core`) |
| L3   | Section 4        | `src/components/steps/SupportsStep.vue`, `src/stores/project.ts`, `src/viewer/viewer.ts` (highlight)                                                     | L1 and L2                                  |
