# Walls as quadratic prism elements

Status: Done

## 1. Background

The model has two materials and no corrections. The walls are one layer of PENTA15 prisms extruded inward from the outer surface by `t`. The prisms use the raw filament material. The remaining volume is TET10 with the reduced infill material. The prisms and the tets share their TRI6 interface faces, so the displacements are conforming. The displayed stress is the stress of the element, with no scale factor.

### 1.1 Sources

| Subject                             | Source                                                                                                                                                                                                         | Result used in this plan                                                                                             |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| Layer insertion in an existing mesh | [Ito and Nakahashi, 2004](https://doi.org/10.1002/fld.669)                                                                                                                                                     | Move the boundary of an existing tet mesh inward and fill the gap with prisms. Stop where a volume becomes negative. |
| Layer shrink, relax and validate    | [snappyHexMesh layers](https://doc.openfoam.com/2212/tools/pre-processing/mesh/generation/snappyhexmesh/layers/)                                                                                               | Move the surface, relax the interior nodes, check the cells, and reduce the layer where a check fails.               |
| Directions at sharp edges           | [Aubry and Loehner, 2009](https://doi.org/10.1002/nme.2446)                                                                                                                                                    | Use the most visible direction at a ridge.                                                                           |
| Collision limits                    | [Wang and di Mare, 2016](https://doi.org/10.1002/nme.5272)                                                                                                                                                     | Limit the march near the opposite boundary and smooth the neighbour differences.                                     |
| PENTA15 element                     | [Abaqus wedge elements](https://docs.software.vt.edu/abaqusv2026/English/SIMACAETHERefMap/simathe-c-tritetwedge.htm), [CalculiX C3D15](https://web.mit.edu/calculix_v2.7/CalculiX/ccx_2.7/doc/ccx/node35.html) | A 15-node isoparametric wedge. Nine points give full integration. Its triangular faces are TRI6.                     |
| Solid skin with a homogenized core  | [Spina et al., 2023](https://pmc.ncbi.nlm.nih.gov/articles/PMC9950821/)                                                                                                                                        | A solid skin around a homogenized core is a valid reduced model for printed parts.                                   |
| Infill modulus                      | [Lambiase et al., 2025](https://doi.org/10.1007/s00170-025-16774-3)                                                                                                                                            | `E_core = E * r^m` with the default `m = 1.37`.                                                                      |

## 2. Model

### 2.1 Regions and materials

`r` is the infill fraction and `t = walls * line_width` is the wall thickness.

| Case             | Mesh                          | Material                                                                                                                                                                 |
| ---------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `r = 1`          | Current TET10 mesh, no prisms | Raw filament. The result is bit for bit the same as now.                                                                                                                 |
| `t = 0`, `r < 1` | Current TET10 mesh, no prisms | Reduced infill everywhere                                                                                                                                                |
| `t > 0`, `r < 1` | PENTA15, PYRA13 and TET10     | Prisms, pyramids and layer tets are raw. A core tet is raw if it is out of the infill solid or has a face on the STL (section 2.2). All the other core tets are reduced. |

- **Raw material:** `E`, `nu`, the full density, the full yield stress and the full hardening.
- **Reduced material:** `E_core = E * r^m` (for a layered material, `D_core = D * r^m`, refer to `docs/design/0034-layered-material.md`), the same `nu`, the density `r * rho`, the strengths multiplied by `min(1, 1.32 * r^n)`, and the same hardening. `m` and `n` are the infill stiffness and strength exponents of the material values (defaults 1.37 and 1.89).

Each cell has one material for its full volume and its full history. All solve paths (linear, large rotation, neo-Hookean, plasticity, contact, buckling) use this cell-to-material map.

### 2.2 Thin areas

Each vertex that does not collapse has height `t`, or half of the local thickness in a thin area (section 3.5). A vertex has height 0 where the part is very thin, the miter direction is not valid, or the envelope is not valid. One collapsed vertex changes a prism to a pyramid. Two collapsed vertices change it to a tet. Three collapsed vertices leave no layer cell.

The tet rule completes the wall in collapsed areas. The core is cut at the surface of the infill solid (`docs/design/0040-infill-solid.md`):

1. Bisect each inner core edge of length `t/3` (one line width of a wall with 3 lines) or more that has a quarter point or its midpoint on the other side of the infill surface.
2. Put a cut node on the infill surface on each core edge with its two ends on different sides. A cut node near an end moves that end onto the surface. Split the tets at the cut nodes, so the regions meet at conforming faces on the infill surface.
3. A core tet in the infill solid is reduced. A core tet out of the infill solid, or with a face on the part surface, is raw. A tet that the surface still cuts between its nodes, for example in an infill slab thinner than `t/3`, takes the region of its centroid.

The results are:

- **Part thinner than `2t`:** the two opposing walls each get half of the local thickness. The raw prisms and the raw tets fill the section, with no reduced core.
- **Thick part:** the inner prism faces are on the infill surface, so the core tets behind them are reduced.
- **Transition from thin to thick:** each core tet gets its material from its own side of the infill surface. No flood fill and no pocket logic is necessary.

This rule defines the wall as the part minus the infill solid. The regions meet on the infill surface, except where the surface passes between the core nodes with no cut, for example in an infill slab thinner than `t/3`. There, the material steps from one tet to the next.

## 3. Mesh

### 3.1 Steps

One mesher makes the outer surface, the mixed wall layer and the Delaunay core. The core does not move, split or remove a frozen boundary entity.

1. **Bypass.** At `r = 1` or `t = 0`, use the Delaunay mesher with no layer.
2. **Surface.** Make one feature-preserving remesh. At point `p`, use `min(size(p), size(p - t n))`, where `n` is the outward normal of the nearest STL triangle. Near a curved triangle of radius `R`, the size is also at most `sqrt(R t)` plus the gradation over the distance. Without `follow_curvature`, a triangle that the chord sag rule leaves free has no radius for this rule (see the mesh documentation). Next to a gap `g` narrower than the size, the size is at most `sqrt(d (d + g))`, where `d = max(w - t, w/2)` is the distance to the inner wall surface across the solid of thickness `w`. The core cannot split the frozen inner wall surface. This limit lets boundary recovery find an empty sphere through each face and its matched face across the gap.
3. **Directions.** Find the miter vector `d` with `n_i . d >= 1` for every incident inward normal. Limit `|d|` to 2. Collapse the vertex if the limit applies or if `n_i . d <= 0` for an incident face.
4. **Thin rule.** Let `c_i` be the clearance along the inward ray `d_i`, and `g_i = 0.25 max(size(p_i), size(p_i + t d_i))`. If `c_i < 2t`, set `h_i = c_i / 2 - g_i`. Otherwise, set `h_i = min(t, max(c_i / 2 - g_i, g_i))`. Collapse the vertex if `h_i < g_i`.
5. **Heights.** Set `h_i = t` at every other vertex. Move the inner node of a folded convex round to the true offset (section 3.5). Limit each height to the height of a neighbour plus a quarter of the edge length.
6. **Envelope checks.** Check positive volume and positive `det J` for each PENTA6, PYRA5 and TET4. The PYRA5 `det J` is bilinear over the base, so all four corner tets of the base must be positive. A tet with a volume less than `1e-9 L^3` is degenerate, where `L` is the bounding-box diagonal of its cell. Check inner-face intersections, extrusion-segment intersections and a minimum clearance of `0.25 size(p)` between inner faces that do not share a vertex. Also check that each inner node is at least half of its height from the STL. Ignore inner faces with zero area. They do not bound the core. If two inner faces intersect or are too near, collapse only the outer vertices whose inner nodes are nearer than the clearance to the other face. If no such vertex exists, collapse all the outer vertices of the two faces. Collapse the vertices of each other failed check. If a cell has merged inner nodes and one of its tets has a dihedral angle less than `θ_reject`, collapse the outer vertices of the cell that are not in this tet. This occurs near a convex edge, where two outer edge nodes and the merged inner nodes are on one plane. If two inner nodes of a cell merge and the third does not, collapse the outer vertex of the third node. The cell is then a tet, and its sides match the cells next to it. Repeat until all checks pass. Then flip each outer edge whose inner quad is not Delaunay. The core recovery cannot restore a frozen inner edge that is not Delaunay. Flip only if the two faces have the same STL face id, the edge is not a feature edge, the outer quad is less than 0.3 rad from Delaunay and no outer or inner face inverts. After each flip round, do the envelope checks again on the flipped cells. Do a maximum of 8 rounds.
7. **Core boundary.** Use the exposed layer faces and the outer faces of fully collapsed prisms. Freeze every boundary node, edge and face. Inner nodes have `Inner`. Outer nodes keep their STL locks and face ids.
8. **Core.** Run Delaunay insertion, recovery, refinement, quality and feature separation on each connected component. Add only `Free` interior nodes. Interior flips and smoothing do not change the frozen boundary.
9. **Materials.** Prisms, pyramids and layer tets are raw. Each core tet gets its material from section 2.2.
10. **Quadratic conversion.** Use one global mid-edge map for TET10, PENTA15 and PYRA13. Project only outer mid-edge nodes to the STL. Accept a curved node only if all adjacent sampled `det J` values are positive and at least 0.1 times the straight-cell values. Use the straight position otherwise. Check the TET10 cells again after shared mid-edge edits.
11. **Output.** Include `nodes`, `locks`, `tets: Vec<[u32; 10]>`, `prisms: Vec<[u32; 15]>`, `pyramids: Vec<[u32; 13]>`, `raw_tets`, outer `faces` with `face_ids`, volumes and warnings. The wall volume integrates the PENTA15 and PYRA13 cells, as the solver does. Change `Inner` locks to `Free` after the core is complete.
12. **Acceptance.** The boundary is closed. All mixed-cell interfaces are conforming. Every cell has positive volume and positive sampled `det J`. No prohibited inner-face intersections occur, and `V_wall + V_core = V_part`.

Prism node order is 0 to 2 outer corners, 3 to 5 inner corners, 6 to 8 outer mid-edges `(01, 12, 20)`, 9 to 11 inner mid-edges and 12 to 14 through-thickness mid-edges. Section 3 of `docs/design/0025-wall-pyramids.md` gives the PYRA13 node order. The outer triangle normal points out of the part.

### 3.2 Refinement

Refinement regenerates the full mesh with the refined size field, as now. It uses the same surface remesh and layer-first core with the result-driven size callback. The layer runs again with the same `t`. The STL face ids keep the supports and the loads. The error indicator stays per cell and per material. Convergence entries and labels count tets, prisms and pyramids.

### 3.3 Collapsed vertices and pyramid transitions

| Collapsed vertices | Linear cell | Quadratic cell | Core-boundary contribution |
| ------------------ | ----------- | -------------- | -------------------------- |
| 0                  | PENTA6      | PENTA15        | Inner triangular face      |
| 1                  | PYRA5       | PYRA13         | Exposed pyramid faces      |
| 2                  | TET4        | TET10          | Exposed tet faces          |
| 3                  | None        | None           | Outer triangular face      |

The PYRA13 quad base shares four corner and four mid-edge nodes with the next PENTA15. Its outer triangle is a TRI6 face. This gives a conforming local transition without a component tet fallback.

A failed envelope check collapses only the vertices that cause it. The neighbour cells change to pyramids, and the cells farther away keep their prisms. Thus one failure does not spread over a full face.

If core recovery fails, rebuild only the affected outer surface. Flip outer diagonals, split outer edges locally at most two times at one position, then collapse the failing vertices. If the core misses more faces than the outer surface has nodes, go directly to the collapse stage. On the separated surface, the collapse stage stops after four attempts without progress, because the unseparated surface follows. Recovery next to the frozen wall stops when the missing count becomes more than two times its minimum. Keep the heights of the vertices that do not collapse. If recovery still fails, stop with an error that gives the cause and position.

### 3.5 Thin areas, small rounds and local failures

**Thin areas.** Where half of the local thickness minus the core gap `g_i` is less than `t`, the wall height is this value. Where the local thickness is `2t` or more, the height is at least `g_i`. The two walls meet near the mid-surface and the raw tets fill the gap. There is no reduced core in the thin area. The height limit between neighbours gives a smooth transition to the thick area. The wall volume stays the volume nearer than `t` to the surface. An inner node goes on the infill surface if it is nearer than `t/2` to it. A node that the thin rule keeps below `t` does not move, so the core gap stays. There, the core cut at the infill surface gives the interface between the wall and the infill.

**Small convex rounds.** On a convex round with a radius less than `t`, the normal offset folds. The inner nodes of the folded triangles move to the point at distance `t` from the full surface. This point is on the sharp corner of the true offset. Inner triangles that become small or inverted merge their nearest inner nodes. The prisms with merged inner nodes change to pyramids or tets. An inner face with all its nodes merged has no area, and the envelope checks ignore it. A check that fails near the round collapses only the round vertices that cause it. The flat faces next to the round keep their prisms. No cell folds and no cell has a negative volume.

**Local failures.** The envelope checks collapse the failed vertices before the core mesh. A core failure collapses only the vertices near the failure. The core freezes only the faces that it shares with the wall. Other outer faces can split during recovery. One local failure does not remove all the prisms.

### 3.4 One mesher

The Delaunay mesher is the only mesher. There is no octree, lattice, stuffing or warp mesh path, no mesher selector and no fallback to a second mesher. The Delaunay path can use any spatial search structure.

| Case                                   | Behaviour                                                                                                                                                                                                              |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Boundary recovery makes no tets        | Return `FeatureError::NoElements` with a text that recommends a smaller simplification size. A bracket simplified with size 0.1 gives this error. Sizes 0.01 and 0.03 mesh with no error.                              |
| Bad dihedrals after feature separation | Retry the Delaunay quality steps one time, with `quality_rounds = 20` and `theta_quality = 20` before and after feature separation. If bad tets remain, keep the best-effort warning. The normal path does not change. |

The shared `volume` helper is in `mesh/mod.rs`. `Params` has only the fields that the Delaunay mesher uses.

## 4. PENTA15 element

### 4.1 Shape functions

The natural coordinates are `(xi, eta, z)`, with `L = 1 - xi - eta`, `C = (L, xi, eta)` and `-1 <= z <= 1` (`z = -1` is the outer face). With `H0 = (1 - z) / 2`, `H1 = (1 + z) / 2` and `V = 1 - z^2`:

- `N_i = C_i (2 C_i - 1) H0 - C_i V / 2` for `i = 0..2`
- `N_(i+3) = C_i (2 C_i - 1) H1 - C_i V / 2` for `i = 0..2`
- `N_6..8 = 4 (L xi, xi eta, eta L) H0` and `N_9..11 = 4 (L xi, xi eta, eta L) H1`
- `N_(12+i) = C_i V` for `i = 0..2`

Reuse `tri6_values` and `tri6_derivatives` and the product rule for the derivatives.

### 4.2 Integration, stiffness and loads

- **Rule:** the current 3-point triangle rule (weights `1/6`, sum `1/2`) times the 3-point Gauss rule on `z` (`0, ±sqrt(3/5)`, weights `8/9, 5/9`). This gives 9 points for stiffness, internal force, geometric stiffness, stress and self-weight. There is no mass matrix in the code, so no 18-point rule is necessary.
- **B:** generalize `tet10_b` to any slice of node gradients. `B` is `6 x 45`, with the current shear order. Reuse `det3` and `inv3`.
- **Stiffness:** `K_e = sum B^T D B det J w`. It is symmetric, with rank 39 and six rigid-body modes.
- **Self-weight:** `f_a += N_a rho g det J w`, with the density of the cell. There is no separate wall weight.
- **Loads, supports and contact:** these apply only to the outer TRI6 faces. They use the current TRI6 routines.

### 4.3 Nonlinear and buckling

Use the TET10 Total Lagrangian code with 15 nodes and 9 points. Store nine `NonlinearQuadratureState` and nine `MaterialHistory` values for each prism. Select the law from the cell material. Plasticity uses small kinematics, as for TET10. Buckling uses the Cauchy stress at the 9 points and `stress_gradient_product`.

### 4.4 Stress recovery

For each value, fit a field that is linear in `(xi, eta)` and quadratic in `z` to the 9 point values, and evaluate it at the 15 nodes. This is one constant `15 x 9` matrix. The maximum and the weak point also use the point values, so the fit cannot hide a peak.

### 4.5 Column block preconditioner

A flat prism couples its nodes through the thickness much more strongly than along the wall. Nodal block Jacobi cannot see this coupling. The fine Chebyshev smoother and the coarse PCG therefore use one block for each column of nodes through the wall.

- **Groups.** On PENTA15, for each `i` from 0 to 2, one group is `[p[i], p[i + 3], p[i + 12]]` (9 DOF) and one group is `[p[i + 6], p[i + 9]]` (6 DOF). On the coarse PENTA6, one group is `[p[i], p[i + 3]]` (6 DOF). Each other node is a 3 DOF group. Groups are sorted and unique, so neighbouring prisms share a group. Groups that share a node join into one block, for example at merged inner wall nodes. The solver does not join two blocks if the result has more than 16 nodes, because columns can chain through other meshes (pyramids that split a hexahedron, prisms along a bar). On the app walls, a block has a maximum of 5 nodes, so this limit does not change these blocks. A mesh with no prisms gives only 3 DOF groups and the same values as now.
- **Storage.** Flat CSR arrays: `block_offsets`, `block_nodes`, `inverse_offsets` and `inverse_values`.
- **Inverse.** For each group, invert `Q K Q + (I - Q)` with partial-pivot LU, where `Q` is the block diagonal of the nodal projectors. Apply the inverse, then apply `Q` to each output node.
- **Use.** Column-block Jacobi scaling is used in the fine Chebyshev smoother and in the coarse PCG. Each level owns its inverse data. `lambda_max` uses the fine column scaling.
- **Threads.** Each thread gets a contiguous range of groups. A group writes only its own nodes, so the result does not change with the thread count.
- **Parameters.** Degree 2, V(2, 2), coarse tolerance `1e-2` and coarse limit 150 do not change.
- **Memory.** The upper estimate is about 14.5 MB more than nodal Jacobi on the layer-first Delaunay bracket (6 722 prisms). Shared nodes reduce the actual storage.

## 5. Post-processing, API and display

- **Nodal values:** average the values in each material separately, weighted by element volume. At a node that touches a raw cell, the primary value is the raw value. If the node also touches a reduced cell, the reduced value goes to `coreStressComponents`. The failure check uses each material with its own strengths. There is no stress scale.
- **Mesh inputs:** the wall thickness and `r = 1` now change the mesh. `Part::mesh` and `Part::refine` take `wall_thickness` and `infill`. The store remeshes when the wall count, the line width or the change across 100 % infill changes the layer. A change of infill below 100 % only changes the reduced material and keeps the mesh.
- **Transfer:** `VolumeMesh` gets `prisms`, the cell materials, `wall_volume` and `core_volume`. `surface_nodes` stays, so displacements and buckling modes keep their layout.
- **Weight:** `rho g (V_wall + r V_core)`, with the volumes from the cells.
- **Surface:** built from the outer `LayerMesh` faces, with the same four render triangles for each TRI6.
- **Slice:** for the slice cap only, split each prism into three tets and use the current tet slice code. Use the values of the cut cell, so a reduced cell never shows the raw value of a shared node.

## 6. Waves

Every wave leaves the checks in `docs/development/tests.md` green.

| Wave | Content                                                                                                                                                                                                                                                                                                    | Acceptance                                                                                                                                                                                                                                                               | Needs  |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------ |
| S1   | Search, with no repository code. (1) Accuracy of one PENTA15 layer in thin-wall bending at an aspect ratio of 5 to 20. (2) Robustness of the shrink and relax layer insertion. (3) Multigrid behaviour with flat prisms and a 1 to 10 modulus contrast. Write the results into section 7 of this document. | Each question has an answer with a source, or a scratch calculation                                                                                                                                                                                                      | none   |
| P1   | PENTA15 kernel in `fem/prism.rs`: shapes, integration, `B`, stiffness, self-weight, recovery                                                                                                                                                                                                               | Partition of unity, finite-difference derivatives, exact monomial integration, symmetry, rank 39, constant-strain patch, uniaxial response, recovery of a field in the fitted basis                                                                                      | none   |
| P2   | Layer step in `mesh/layer.rs`: boundary split, directions, move and relax, materials, quadratic conversion                                                                                                                                                                                                 | On a slab, a cylinder, a cube and an L-bracket: all `det J` are positive, the interfaces are conforming and `V_wall + V_core` equals the unlayered mesh volume. Cube and cylinder wall volumes are within 5 % of the exact values. A rib thinner than `2t` is fully raw. | none   |
| P3   | Linear solve: mixed BSR pattern, mixed multigrid (coarse TET4 and PENTA6), materials per cell, loads, supports, contact, post-processing per material, API.                                                                                                                                                | Mixed patch test, axial bar `K = (E A_wall + E_core A_core) / L` within 2 %, cylinder stress ratios reported in section 7.2, bracket wall iterations at most 3 times the solid count, thread-count identity, `r = 1` bit for bit                                         | P1, P2 |
| P4   | Nonlinear and buckling on PENTA15.                                                                                                                                                                                                                                                                         | 90-degree rigid rotation gives zero stress, tangents match finite differences for each law, history restore, Euler columns, small-load match with the linear wall solve                                                                                                  | P3     |
| P5   | TypeScript: transfer, store remesh rules, weight, slice of prisms, element labels                                                                                                                                                                                                                          | Slice tests on prisms, no value mixing at an interface, weight and study tests                                                                                                                                                                                           | P3     |
| P6   | Validation and cleanup: thin-plate bending against a resolved TET10 reference (tip displacement within 5 %), remaining docs                                                                                                                                                                                | No live `SkinRegions`, `classify_skin`, `wall_scale`, `skin_stress_scale`, `wall_material` or `tri6_membrane`                                                                                                                                                            | P4, P5 |
| P7   | Tet layer fallback (section 3.3) in `mesh/layer.rs`                                                                                                                                                                                                                                                        | A prism split preserves volume and drops collapsed tets. The fallback applies only to its connected surface component. The other components keep their prisms.                                                                                                           | P2     |

| O1 | One mesher (section 3.4): the Delaunay quality retry, the clear recovery error and one Delaunay mesh path. | No octree symbol remains in the code. The six assets with two refinement levels mesh with no error. The thin-chamfer cube has no bad tets. The bracket simplified with size 0.1 gives the clear error. | none |
| M1 | Column block preconditioner (section 4.5) | Dense block apply equals a dense solve of the projected submatrix. The 18-case layer-first sweep needs 6 to 18 outer iterations. Delaunay bracket wall iterations at most 3 times the solid. Thread-count identity. `r = 1` bit for bit. | none |
| L1 | Frozen inner boundary: the lock `Inner` in recovery, refinement, feature separation and quality (section 3.1, step 8) | The node coordinates and triangle keys of an `Inner` boundary are the same before and after all core steps. No new node is on the boundary. A boundary that cannot be recovered gives a clear error. | none |
| L2 | Layer-first mesh (section 3.1): directions, clearance heights, envelope repair, residual boundary, core on the frozen boundary and the surface size rule. | Cube wall and core volumes, cylinder radial thickness, a fully raw rib below `2t`, narrow slot with no intersections, bracket with no error and all section 3.1 step 12 checks. Section 7.2 gives the measured values. | O1, L1 |
| L3 | One surface remesh and core feature separation only where the core touches the part (section 3.1, steps 2 and 8) | The size rule uses the nearest STL normal and no first remesh runs. A core component with only `Inner` boundary nodes runs no feature separation. The `r = 1` mesh is bit for bit the same. The layer, wall and frozen tests pass. The bracket meshes faster than before, with no error. | L2 |

Section 7 gives the measured results.

## 7. Results

### 7.1 Search results

#### 7.1.1 One PENTA15 layer in bending

[Abaqus solid-element guidance](https://docs.software.vt.edu/abaqusv2026/English/SIMACAETHERefMap/simathe-c-solids.htm) states that one second-order element through the thickness represents thin-component bending accurately. Its [cantilever benchmark](https://docs.software.vt.edu/abaqusv2026/English/SIMACAEBMKRefMap/simabmk-c-linbending.htm) gives good results with one fully integrated quadratic layer and four elements along the beam. Distortion and a gradient in bending stress can still cause locking.

[Manet's sandwich comparison](https://arxiv.org/abs/1201.5561) uses quadratic Plane 82 elements and a resolved solid reference. Longitudinal refinement controls displacement convergence more than the number of skin layers. Interface stresses need more refinement than displacement, and their errors increase with modulus contrast.

A scratch NumPy calculation used straight, fully integrated PENTA15 cantilevers with `nu = 0.3` and the same total transverse end load on the coarse and reference meshes. The reference used four layers for a homogeneous wall, or three layers per skin and six core layers for a sandwich. Both meshes had the same in-plane grid. The homogeneous wall had `L = 20t`, width `t`, and thickness `t`. The sandwich had `L = 100t`, width `t`, two skins of thickness `t`, and an `8t` core. Negative error means that the coarse model was too stiff.

| Mean tip-displacement error against the refined solid | Aspect ratio 5 | Aspect ratio 10 | Aspect ratio 20 |
| ----------------------------------------------------- | -------------- | --------------- | --------------- |
| Homogeneous, one layer                                | -2.26 %        | -4.49 %         | -4.71 %         |
| Sandwich, `E / E_core = 3`, one layer per skin        | -0.08 %        | -0.20 %         | -0.46 %         |
| Sandwich, `E / E_core = 20`, one layer per skin       | -0.03 %        | -0.08 %         | -0.16 %         |

One layer is therefore enough for the 5 % tip-displacement target in these straight-mesh tests. This is not a stress or nonlinear result. At homogeneous aspect ratios 10 and 20, very few elements along the length also caused large errors against beam theory, although the through-thickness comparison stayed within 5 %.

**Design consequence:** use one wall layer. P6 checks aspect ratios 5, 10 and 20 and modulus ratios 3 and 20. These straight-mesh results do not cover stress accuracy, nonlinear response or curved and distorted walls.

#### 7.1.2 Clearance, collapse and envelope checks

[Ito and Nakahashi](https://doi.org/10.1002/fld.669) show that inward layers need special directions at sharp corners and local checks where space is insufficient. The [snappyHexMesh layer procedure](https://www.openfoam.com/documentation/user-guide/4-mesh-generation-and-conversion/4.4-mesh-generation-with-the-snappyhexmesh-utility) also identifies medial-axis distortion, poor coverage on coarse curved meshes, collapsed layers and warped cells. [Ansys prism guidance](https://ansyshelp.ansys.com/public/Views/Secured/corp/v261/en/flu_ug/tgd_user_prism.html) describes the same geometric limits.

| Failure                                               | Action in the exact-thickness mesher                                  |
| ----------------------------------------------------- | --------------------------------------------------------------------- |
| Opposing fronts meet in a narrow gap                  | Apply the inward-clearance rule and collapse the affected vertices.   |
| Directions cross at concave corners or high curvature | Check the envelope and collapse each vertex that fails.               |
| Miter directions become too long at ridges            | Apply the length limit of 2 and collapse the vertex.                  |
| The background tets become too skewed                 | Keep the boundary frozen and improve only free interior nodes.        |
| Curved mid-edge nodes warp a cell                     | Check `det J` after quadratic conversion and straighten failed nodes. |

These checks do not require height reduction. A collapsed area uses PYRA13 and TET10 transitions with the material rule of section 2.2.

**Design consequence:** use exact heights and monotonic collapse. Section 3.1, step 4 gives the clearance rule. Section 3.1, step 6 gives the envelope checks.

#### 7.1.3 CG and multigrid with flat prisms and material jumps

Flat elements create strong through-thickness coupling and weak in-plane coupling. With ordinary Jacobi-scaled CG, spectral bounds give iteration growth of order the aspect-ratio increase and of order the square root of the modulus contrast. These are trends, not fixed iteration predictions.

[Sundar, Stadler and Biros](https://arxiv.org/abs/1402.5938) find that `p`-multigrid and `h`-multigrid can give mesh-independent counts, but not order-independent counts. Variable coefficients and deformed geometry are harder. CG acceleration reduces the cycle count, and Chebyshev or SSOR smoothing works better than plain Jacobi in their variable-coefficient tests. Reducing PENTA15 to PENTA6 removes the polynomial-order cost, but it does not remove the thin-element anisotropy.

Standard smoothed aggregation can degrade on elements stretched by an order of magnitude. [Tuminaro et al.](https://www.sandia.gov/app/uploads/sites/127/2021/10/sisc_amg_ice.pdf) use semi-coarsening in the strong thin direction, followed by ordinary AMG. [Xiao et al.](https://doi.org/10.1002/cnm.1140) also obtain robust elasticity convergence on thin elements by changing coarse-grid selection. For modulus jumps, [interface-preserving AMG](https://www.sciencedirect.com/science/article/abs/pii/S0378475406002758) recovers fast convergence where usual multigrid becomes slow.

The layer-first tests in section 7.2 give 6 to 18 outer iterations with column blocks. The four-cell counts increase near aspect ratio 20. These measurements are not a convergence guarantee for other meshes.

**Design consequence:** P3 sweeps aspect ratios 5, 10 and 20 at contrasts 1, 3 and 20, with two cell counts. If a later mesh has poor convergence, use the same materials on the Galerkin coarse level and preserve material interfaces in aggregates. Consider anisotropy-aware aggregation or semi-coarsening before tuning only the smoother.

### 7.2 P3 and L2 solver measurements

The conditioning sweep used the layer-first axial bar with one fixed cap and the infill of 3 walls. The mesh size is the cell length along the bar, which is the aspect ratio times `t`. Each value is an outer CG iteration count under the mixed p-multigrid preconditioner.

| Prism aspect ratio | Modulus ratio | 2 cells | 4 cells |
| ------------------ | ------------- | ------- | ------- |
| 5                  | 1             | 6       | 6       |
| 5                  | 3             | 6       | 7       |
| 5                  | 20            | 8       | 9       |
| 10                 | 1             | 6       | 6       |
| 10                 | 3             | 7       | 7       |
| 10                 | 20            | 9       | 10      |
| 20                 | 1             | 11      | 13      |
| 20                 | 3             | 11      | 13      |
| 20                 | 20            | 14      | 17      |

The layer tests check linear and quadratic cell validity, mixed-cell conformity and volume conservation. The Delaunay cases use one pass. The stress band is 25 to 75 percent of the axis length. Prism aspect is the longest in-plane edge divided by the mean through-thickness edge length.

| Case     | Prisms          | Solid iterations | Wall iterations | Stress p95 | Stress median | Aspect median | Aspect p95 | Aspect max |
| -------- | --------------- | ---------------- | --------------- | ---------- | ------------- | ------------- | ---------- | ---------- |
| Cylinder | 190, 56 in band | 7                | 8               | 0.609 372  | 0.236 902     | 2.130         | 3.518      | 4.127      |
| Bracket  | 4 688           | 97               | 125             | 0.657 458  | 0.095 147     | 7.625         | 45.866     | 105.667    |

| Cylinder stress ratio | Mixed     | Solid reference |
| --------------------- | --------- | --------------- |
| Full band             | 2.572 257 | 1.109 862       |
| 40 to 60 percent band | 1.439 511 | 1.036 595       |

The mixed bracket solve uses 1.289 times the solid iterations and stays finite. This is below the limit of 3 times the solid count.

### 7.3 Thin-plate bending validation

The test uses a cantilever with `L = 100t`, width `5t` and thickness `10t`. One PENTA15 layer forms each wall. The raw wall region and reduced core of the TET10 reference have the same dimensions. The reference uses 30 uniform layers through the thickness, with 3 cell layers in the upper and lower walls and 6 in the central core. Both models use `nu = 0.3`, the same transverse end load and `E / E_core = 3`.

The signed error is `(wall tip - reference tip) / reference tip`. Positive error means that the wall model has a larger tip-displacement magnitude.

| Nominal in-plane cell aspect ratio | Wall tip (mm) | TET10 tip (mm) | Signed error | Limit |
| ---------------------------------: | ------------: | -------------: | -----------: | ----: |
|                                 10 |  -0.025104238 |   -0.025034911 |  +0.276921 % |   5 % |

The result passes the displacement target. This result does not set a stress accuracy target.

### 7.4 Layer-first, preconditioner and one-mesher search

#### 7.4.1 Layer-first mesh

The layer is complete before Delaunay core generation. The core steps cannot invert a core tet by moving wall nodes because the `Inner` boundary nodes stay fixed.

| Subject                              | Source                                                                                                                            | Result used in section 3.1                                                                |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Envelope first, then a Delaunay core | [Tomac and Eller, 2014](https://www.sandia.gov/imr/Papers/30_IMR23_Tomac.pdf)                                                     | Check directions and the BVH envelope before the core.                                    |
| Clearance and collision checks       | [Netgen boundary layer limiter](https://raw.githubusercontent.com/NGSolve/netgen/master/libsrc/meshing/boundarylayer_limiter.hpp) | Use clearance and triangle-triangle tests. Collapse failed vertices without changing `t`. |
| Boundary preservation in the core    | [TetGen -Y](https://wias-berlin.de/software/tetgen/switches.Y.html)                                                               | A frozen boundary can leave bad tets. Improve the free interior only.                     |
| Transition where the layer stops     | [Garimella and Shephard, 2000](http://oss.jishulink.com/caenet/forums/upload/2006/8/9/7890f921-cf99-426b-b5a0-c99b537847e3.pdf)   | Use a pyramid at one collapsed vertex and a tet at two collapsed vertices.                |

#### 7.4.2 Preconditioner

On the layer-first Delaunay bracket, the coarse PCG uses tolerance `1e-2` and limit 150. The solid solve takes 97 outer iterations. The column-block wall solve takes 125.

With column blocks, the 18-case layer-first axial bar sweep of section 7.2 needs 6 to 18 outer iterations. A separate structured axial bar timing sweep compares nodal Jacobi with column blocks. In each four-cell case of that structured sweep, column blocks are 1.21 to 2.48 times as fast as nodal Jacobi. The iteration range and the speed-up range come from these different meshes. Line relaxation ([Helenbrook and Atkins](https://doi.org/10.2514/1.15497)) and separate vertex and midside blocks ([Xiao, Zhou and Shu](https://doi.org/10.1002/nla.1966)) support this choice. Aggregation AMG with the six rigid-body modes is the upgrade if a later mesh still has a poor coarse correction.

#### 7.4.3 One mesher

Two limiting cases show the behavior of the single Delaunay mesher.

| Case                                | Result                                                                                                                   |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Bracket simplified with size 0.1    | `FeatureError::NoElements`, with 16 629 edges and 17 062 faces not recovered. Sizes 0.01 and 0.03 mesh successfully.     |
| Thin-chamfer cube (width 0.001 732) | Quality retry with 20 rounds at 20 degrees gives 208 tets, 0 bad tets and dihedral angles from 2.272 to 175.957 degrees. |
