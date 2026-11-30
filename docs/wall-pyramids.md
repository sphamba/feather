# Exact wall thickness with pyramid transitions

This plan replaces the height reduction, the component tet fallback and the retry loops of `docs/wall-prisms.md` section 3. The element and solve rules of that document stay, except where this plan adds the pyramid.

## 1. Goal

1. The surface mesh is made one time.
2. The prism layer is exactly `t` thick at each surface vertex, except at a collapsed vertex.
3. A vertex collapses (height 0) only where the part is thin or where a prism at full height is not valid.
4. A prism with one collapsed vertex becomes a PYRA13. A prism with two collapsed vertices becomes a TET10. A prism with three collapsed vertices has no cell, and its outer face is on the core boundary.
5. The core is made from the resulting boundary. No core step moves, splits or removes a boundary node, edge or face.
6. Only the layer rebuild of section 5 can change the layer after the core starts. It never changes the wall thickness. If the core cannot be made after the rebuild, the mesher stops with a clear error.

## 2. Mesh steps

1. **Bypass.** At `r = 1` or `t = 0`, use the Delaunay mesher with no layer, as now.
2. **Surface.** One remesh with the size `min(size(p), size(p - t n))`, as now.
3. **Directions.** As now: the miter vector `d` with `|d| <= 2`. If the limit applies, or if `n_i . d <= 0` for an incident face, the vertex collapses.
4. **Thin rule.** `c_i` is the inward ray clearance of vertex `i`. The vertex collapses if `c_i < 2t + a size(p_i)`, with `a = 0.5`. The core gap between two walls is then at least half an element. A collapsed area becomes tets, and the material rule of `docs/wall-prisms.md` section 2.2 makes these tets raw.
5. **Heights.** `h_i = t` at each vertex that does not collapse. There is no smoothing and no 0.9 reduction.
6. **Envelope check.** Make the cells of rule 1.4. Check each PENTA6, PYRA5 and TET4 for a positive volume and a positive `det J` at the sample points. Check that no two inner faces that do not share a vertex intersect, and that no extrusion segment crosses a face. Check that no two inner faces that do not share a vertex are nearer than `0.25 size(p)`. Each check that fails collapses its vertices. Repeat until no check fails. A vertex never returns to full height, so the loop stops after at most one pass for each vertex.
7. **Core boundary.** The exposed faces of the layer cells and the outer faces of the fully collapsed prisms. Each node of this boundary is frozen: the inner nodes have `Inner`, and the outer nodes keep their STL lock and become frozen too. An outer face on the core boundary keeps its STL face id.
8. **Core.** Delaunay insertion, boundary recovery, refinement, quality and feature separation on each connected component. All new nodes are `Free` interior nodes. Section 4 lists the quality methods.
9. **Materials.** Prisms, pyramids and layer tets are raw. Core tets use the rule of `docs/wall-prisms.md` section 2.2.
10. **Quadratic conversion.** As now, with the PYRA13 mid-edge nodes in the same global mid-edge map. The quad base of a pyramid shares its 4 corner and 4 mid-edge nodes with the side face of the next prism, so the mesh is conforming.
11. **Output.** As now, plus `pyramids: Vec<[u32; 13]>`.

## 3. PYRA13 element

| Item              | Decision                                                                                                                                                                     |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Nodes             | 0 to 3 quad base, 4 apex, 5 to 8 base mid-edges, 9 to 12 lateral mid-edges. Wave S2 confirms the order.                                                                      |
| Shapes            | The 13-node serendipity pyramid with rational shape functions. Wave S2 gives the formulas and the source.                                                                    |
| Integration       | A collapsed-hexahedron rule, or the pyramid rule that S2 recommends. Use the same rule for stiffness, mass, geometric stiffness, the nonlinear laws and the stress recovery. |
| Coarse level      | PYRA5 in the mixed multigrid.                                                                                                                                                |
| Preconditioner    | Each full vertical edge of the pyramid is a column block, as for prisms.                                                                                                     |
| Display and slice | The pyramid splits into sub-tets for the slice, through its quadratic nodes, as the TET10 and PENTA15 do.                                                                    |
| Surface           | The outer triangle of a pyramid is a TRI6 outer face.                                                                                                                        |

## 4. Core quality with a frozen boundary

| Method              | Changes                                                                                                                         |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Edge and face flips | Interior faces and edges only                                                                                                   |
| Smoothing           | Free interior nodes only                                                                                                        |
| Refinement          | Free interior points. A point that would be on or too near the boundary moves to the interior or is not used.                   |
| Sliver repair       | Perturb or exude the free nodes of a sliver. If all four nodes of a sliver are on the boundary, insert one free interior point. |
| Feature separation  | Only free interior points                                                                                                       |

The quality of a tet at the boundary is limited by its boundary triangle. The quality report gives the worst tets at the boundary and in the interior separately.

## 5. Retries

| Retry                                                                                                                                                                             | Status  | Reason                                                                                                                                                                    |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Envelope collapse (step 6)                                                                                                                                                        | Stays   | It runs before the core and only collapses vertices.                                                                                                                      |
| Recovery with a larger enclosure                                                                                                                                                  | Stays   | It changes only the auxiliary points outside the part.                                                                                                                    |
| Recovery with free interior seed points                                                                                                                                           | Stays   | It adds only free interior points.                                                                                                                                        |
| A larger Steiner budget                                                                                                                                                           | Stays   | It adds only free interior points.                                                                                                                                        |
| Quality retry with more rounds                                                                                                                                                    | Stays   | It changes only the interior.                                                                                                                                             |
| Layer rebuild at the failure position: first flip the outer diagonals, then split the outer surface locally (at most 2 times at one position), then collapse the failing vertices | Stays   | Each action keeps the wall thickness. A flip never repeats a triangle set, a split has a limit at each position, and a vertex collapses only one time, so the loop stops. |
| Height reduction (`0.9 h`)                                                                                                                                                        | Removed | It makes the wall thinner than `t`.                                                                                                                                       |
| Remesh of the full part with a smaller size                                                                                                                                       | Removed | The local split does the same work only where it is necessary.                                                                                                            |
| Component tet fallback (`docs/wall-prisms.md` section 3.3)                                                                                                                        | Removed | Pyramids replace it.                                                                                                                                                      |

The error names the cause and the position: for example "The core boundary near (x, y, z) cannot be recovered". The user can then change the mesh size, the wall count or the simplification. A collapsed vertex keeps the wall thickness through the material rule of `docs/wall-prisms.md` section 2.2: the tets there are raw if their centroid is nearer than `t` to the surface.

## 6. Waves

| Wave | Content                                                                                                                                                                                                                                                                                                                     | Acceptance                                                                                                                                                                                                                                                                                                                                                                                                                | Needs                              |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| S2   | Search, with no repository code. (1) PYRA13 shape functions, node order, conformity with PENTA15 and TET10 faces, and the apex singularity. (2) Integration rules for PYRA13 and PYRA5. (3) Boundary recovery with only interior Steiner points: when it can fail, and the known methods. Write the results into section 7. | Each question has an answer with a source, or a scratch calculation.                                                                                                                                                                                                                                                                                                                                                      | none                               |
| Y1   | PYRA13 kernel in `fem/pyramid.rs`: shapes, integration, `B`, stiffness, self-weight, recovery, geometric stiffness, nonlinear laws.                                                                                                                                                                                         | Partition of unity, finite-difference derivatives, exact integration of the S2 monomials, symmetry, rank 33, constant-strain patch, a face trace equal to the PENTA15 quad face and the TET10 triangle face.                                                                                                                                                                                                              | S2                                 |
| Y2   | Solve and display: assembly, mixed multigrid with PYRA5, column blocks, contact, buckling, post-processing, API, TypeScript transfer, slice and element labels.                                                                                                                                                             | Mixed patch test with prisms, pyramids and tets. Thread-count identity. `r = 1` bit for bit. Slice tests on pyramids.                                                                                                                                                                                                                                                                                                     | Y1                                 |
| Y3   | Mesher of section 2 and section 5 in `mesh/layer.rs` and `mesh/delaunay_mesher.rs`. Replace the layer rebuild with the flip, local split and collapse order of section 5. Delete the height smoothing, the 0.45 and 0.9 rules, the height reduction, the remesh retry and the component tet fallback.                       | Each vertex that does not collapse has `h = t` exactly. A cube has no pyramid. A rib thinner than `2t` is fully raw. A slot and a sharp concave corner give pyramids with positive `det J`. The core boundary is the same before and after the core steps. The rebuild never changes `h` of a vertex that does not collapse. The bracket meshes in less time than now. Bracket wall iterations at most 3 times the solid. | none (mesh only), Y2 (solve tests) |
| Y4   | Validation and docs: thin-plate bending, cylinder stress ratio, bracket, and the update of `docs/wall-prisms.md` sections 2.2, 3 and 7.                                                                                                                                                                                     | Tip displacement within 5 % of the TET10 reference. All app assets mesh with no error at the default settings.                                                                                                                                                                                                                                                                                                            | Y2, Y3                             |

Order: S2, then Y1 and the mesh part of Y3 at the same time, then Y2, then the rest of Y3, then Y4.

## 7. Results

No results yet.
