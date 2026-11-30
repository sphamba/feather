# Walls as quadratic prism elements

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
| Infill modulus                      | [Lambiase et al., 2025](https://doi.org/10.1007/s00170-025-16774-3)                                                                                                                                            | `E_core = E * r^1.37`, already used by the code.                                                                     |

## 2. Model

### 2.1 Regions and materials

`r` is the infill fraction and `t = walls * line_width` is the wall thickness.

| Case             | Mesh                          | Material                                                                                                                              |
| ---------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `r = 1`          | Current TET10 mesh, no prisms | Raw filament. The result is bit for bit the same as now.                                                                              |
| `t = 0`, `r < 1` | Current TET10 mesh, no prisms | Reduced infill everywhere                                                                                                             |
| `t > 0`, `r < 1` | PENTA15 layer plus TET10      | Prisms are raw. A tet is raw if the distance from its centroid to the STL is less than `t` (section 2.2). All other tets are reduced. |

- **Raw material:** `E`, `nu`, the full density, the full yield stress and the full hardening.
- **Reduced material:** `E_core = E * r^1.37`, the same `nu`, the density `r * rho`, the strengths multiplied by `min(1, 1.32 * r^1.89)`, and the same hardening.

Each cell has one material for its full volume and its full history. All solve paths (linear, large rotation, neo-Hookean, plasticity, contact, buckling) use this cell-to-material map.

### 2.2 Thin areas

The prism layer of a vertex is `t` thick, or less where the inward clearance or the envelope checks limit it (section 3.1, steps 4 and 5). A prism can be thinner than `t` where the part is thin or at a concave corner.

The tet rule completes the wall in these areas. A tet whose centroid is nearer than `t` to the STL is raw. The query is `Bvh::closest`. It is a distance, not a ray. The results are:

- **Part thinner than `2t`:** the prisms from the two sides each stop at 0.45 times the part thickness, and the tets between them are raw. The full section is raw, with no reduced core.
- **Thick part:** the inner prism faces are at distance `t`, so the centroids of the tets behind them are farther than `t`. These tets are reduced.
- **Transition from thin to thick:** each tet gets its material from its own distance. No flood fill and no pocket logic is necessary.

This rule defines the wall as the volume nearer than `t` to the surface. At the boundary of this volume, the material steps from one tet to the next. In ordinary areas, this boundary is the prism inner face, so the step has no error.

## 3. Mesh

### 3.1 Steps

There is one mesher. It makes the outer surface, then the prism layer, then the Delaunay tets of the remaining volume. The core tets never move the layer, and the layer never moves a core tet.

1. **Bypass.** At `r = 1` or `t = 0`, use the Delaunay mesher with no layer.
2. **Surface.** Make the size field, the feature nodes and the outer surface triangulation, as the Delaunay mesher does now. The inner surface cannot get more nodes later, so the remesh size at a point `p` is `min(size(p), size(p - t n))`, where `n` is the outward normal of the nearest STL triangle (from the BVH). One surface remesh runs. The layer then gets its directions and heights from this surface in steps 3 and 4. The size field formulas do not change.
3. **Directions.** Start from the angle-weighted mean of the inward normals of the incident triangles. Smooth a direction only with neighbours on the same STL face, or on the same feature edge. Then find the shortest vector `d` with `n_i . d >= 1` for each inward normal `n_i` of the incident STL faces. On a smooth surface, `d` is the mean normal with a length near 1. At a sharp edge or corner, `d` is the miter vector, so the wall is `t` thick on each face. Limit `|d|` to 2. Where the limit applies, the tet rule completes the wall. If `n_i . d <= 0` for an incident face, the height of the vertex is 0.
4. **Heights.** `h_i = min(t, 0.45 c_i)`, where `c_i` is the inward ray clearance to the first nonincident STL triangle. The `local_thickness` query supplies `c_i`. Two opposite fronts then use at most 0.9 of the gap. Smooth the heights with `h_new = min(h_old, mean of the neighbour heights)`. This smoothing can only decrease a height.
5. **Envelope repair.** The inner node of vertex `i` is at `p_i + h_i d_i`. Check each PENTA6 with `valid_prism`. Put the inner triangles in a BVH and test each pair that does not share a vertex for intersection. Also test each extrusion segment against the triangles that are not incident to it. Multiply the height of each vertex of a failed check by 0.9, apply the smoothing of step 4, and repeat. At most 21 repair passes run. A failed check on the last pass sets the height to 0. A clearance ray cannot find each collision, so this check is necessary.
6. **Minimum thickness.** If a vertex cannot reach `h >= t / 20`, use the tet layer fallback of section 3.3 for its surface component. This is not an error.
7. **Residual boundary.** The core boundary is the set of exposed faces of the accepted layer cells. Where no layer cell has a positive volume, the outer triangle is on the core boundary. A residual node that occurs only on zero-height outer faces keeps its original STL lock. Every other residual node gets the lock `Inner`.
8. **Core.** Run the Delaunay insertion, recovery, refinement and quality steps on each connected component of the residual boundary. Feature separation runs only on a component that has a node with an STL lock (a zero-height outer face). A component with only `Inner` boundary nodes touches no part feature, so feature separation has nothing to do there. The solid mesh at `r = 1` keeps feature separation. A zero-height outer face has no accepted layer cell and keeps its original STL locks, so recovery can split it and output the split outer faces with their STL ids. Every other residual node is `Inner`: it does not move, and its edge or triangle does not split. Other new nodes are only `Free` interior nodes. Flips stay, because they do not change a boundary face. Recovery first retries a wider enclosure and free interior seed points. It can also flip a coplanar outer and inner diagonal without moving a node, or reduce each missing-face vertex height by 0.9 and regenerate the envelope. At most 20 of these local repairs run. If they do not recover the boundary, a new outer remesh uses 0.875 times the size field. At most four remesh retries run. If recovery still fails, return a clear error. Do not use a partial core or a different mesher.
9. **Materials.** Prisms and fallback layer tets are raw. Each core tet gets its material from the rule in section 2.2.
10. **Quadratic conversion.** Use one global mid-edge map for the tets and the prisms. Project each outer mid-edge node to the STL with the current `project_face` and `project_edge`. Never project an `Inner` node. Put each inner mid-edge node at `outer mid + (offset_a + offset_b) / 2`, where `offset` is the vector from the outer corner to the inner corner. Put each through-thickness mid node at the middle of its edge. Then check `det J` at the 15 nodes and the 9 integration points of each prism, and use the current TET10 check for the tets. Accept a projected or converted node only if each adjacent sampled `det J` is positive and at least 0.1 times the value of the straight cell at the same point. Otherwise, use the straight position for that node. After all shared mid-edge edits, run the tet checks again and straighten any remaining invalid tet mid-edges.
11. **Output.** `nodes`, `locks`, `tets: Vec<[u32; 10]>`, `prisms: Vec<[u32; 15]>`, `raw_tets: Vec<bool>`, outer `faces` with `face_ids`, `wall_volume`, `core_volume` and `warnings`. Keep the corner nodes before the mid-edge nodes, as the multigrid needs. The outer faces contain the outer triangles of the prisms, the fallback layer tets and any outer triangles recovered in the residual core. Before output, the locks `Inner` become `Free`.
12. **Acceptance.** The core boundary is closed, the prism and tet interfaces are conforming, each linear cell has a positive volume, each sampled quadratic `det J` is positive, no two inner triangles that do not share a vertex intersect, and `V_wall + V_core = V_part`. Discard a tet with `abs(volume) <= 1e-12 * longest_edge^3` as numerical zero volume before quadratic conversion.

Prism node order: 0 to 2 outer corners, 3 to 5 inner corners, 6 to 8 outer mid-edges `(01, 12, 20)`, 9 to 11 inner mid-edges, 12 to 14 through-thickness mid-edges. The outer triangle normal points out of the part.

### 3.2 Refinement

Refinement regenerates the full mesh with the refined size field, as now. It uses the same surface remesh and layer-first core with the result-driven size callback. The layer runs again with the same `t`. The STL face ids keep the supports and the loads. The error indicator stays per cell and per material. Convergence entries and labels count elements (tets plus prisms) instead of tets.

### 3.3 Tet layer where a prism layer cannot fit

A prism shares its quadrilateral side faces with its neighbours. A prism next to a collapsed vertex cannot become tets alone, because its quadrilateral face would not conform to the prism on the other side. For this reason, the fallback applies to a full connected surface component:

1. If a vertex of a surface component cannot reach `h >= t / 20`, set `h = 0` at each vertex of that component that fails. These vertices have no inner node.
2. Split each PENTA6 of that component into three TET4. On each quadrilateral face, the diagonal starts at the vertex with the smallest global index. This rule gives the same diagonal on both sides of each face, and each prism split is valid.
3. Remove the tets with zero volume. These are the tets at the collapsed vertices.
4. The layer tets are raw. Their exposed faces are part of the residual boundary of section 3.1, step 7. They go through the same quadratic conversion and checks as the other tets.

The rest of the part keeps its prisms. This fallback has more elements than the prism layer, but the same materials and the same wall volume. A local fallback (PYRA13 pyramids at a collapsed vertex) is an upgrade if the full-component fallback is too expensive.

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

- **Groups.** On PENTA15, for each `i` from 0 to 2, one group is `[p[i], p[i + 3], p[i + 12]]` (9 DOF) and one group is `[p[i + 6], p[i + 9]]` (6 DOF). On the coarse PENTA6, one group is `[p[i], p[i + 3]]` (6 DOF). Each other node is a 3 DOF group. Groups are sorted and unique, so neighbouring prisms share a group. A mesh with no prisms gives only 3 DOF groups and the same values as now.
- **Storage.** Flat CSR arrays: `block_offsets`, `block_nodes`, `inverse_offsets` and `inverse_values`.
- **Inverse.** For each group, invert `Q K Q + (I - Q)` with partial-pivot LU, where `Q` is the block diagonal of the nodal projectors. Apply the inverse, then apply `Q` to each output node.
- **Use.** Column-block Jacobi scaling is used in the fine Chebyshev smoother and in the coarse PCG. Each level owns its inverse data. `lambda_max` uses the fine column scaling.
- **Threads.** Each thread gets a contiguous range of groups. A group writes only its own nodes, so the result does not change with the thread count.
- **Parameters.** Degree 2, V(2, 2), coarse tolerance `1e-2` and coarse limit 150 do not change.
- **Memory.** The upper estimate is about 14.5 MB more than nodal Jacobi on the layer-first Delaunay bracket (6722 prisms). Shared nodes reduce the actual storage.

## 5. Post-processing, API and display

- **Nodal values:** average the values in each material separately, weighted by element volume. At a node that touches a raw cell, the primary value is the raw value. If the node also touches a reduced cell, the reduced value goes to `coreStressComponents`. The failure check uses each material with its own strengths. There is no stress scale.
- **Mesh inputs:** the wall thickness and `r = 1` now change the mesh. `Part::mesh` and `Part::refine` take `wall_thickness` and `infill`. The store remeshes when the wall count, the line width or the change across 100 % infill changes the layer. A change of infill below 100 % only changes the reduced material and keeps the mesh.
- **Transfer:** `VolumeMesh` gets `prisms`, the cell materials, `wall_volume` and `core_volume`. `surface_nodes` stays, so displacements and buckling modes keep their layout.
- **Weight:** `rho g (V_wall + r V_core)`, with the volumes from the cells.
- **Surface:** built from the outer `LayerMesh` faces, with the same four render triangles for each TRI6.
- **Slice:** for the slice cap only, split each prism into three tets and use the current tet slice code. Use the values of the cut cell, so a reduced cell never shows the raw value of a shared node.

## 6. Waves

Every wave leaves the checks in `docs/development.md` green.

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

#### 7.1.2 Shrink, relaxation and back-off

[Ito and Nakahashi](https://doi.org/10.1002/fld.669) validate the basic approach on complex aircraft meshes. They shift the tetrahedra inward, fill the gap with prisms, smooth the tetrahedra, and stop local growth after negative volume or insufficient space. They use special direction treatment at sharp corners. Later results still report skewed prisms at sharp trailing edges.

The [snappyHexMesh layer procedure](https://www.openfoam.com/documentation/user-guide/4-mesh-generation-and-conversion/4.4-mesh-generation-with-the-snappyhexmesh-utility) explicitly projects, relaxes, validates, reduces thickness at errors, and retries. Its `errorReduction = 0.75` has the same role as the factor 0.9 in section 3.1. OpenFOAM also identifies local distortion from medial-axis shrinking, poor layer coverage on coarse curved meshes, collapsed layers, and warped cells. [Ansys prism guidance](https://ansyshelp.ansys.com/public/Views/Secured/corp/v261/en/flu_ug/tgd_user_prism.html) gives the same usual failures and remedies.

| Failure                                                | Simple remedy                                                                                                      |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| Opposing fronts meet in a narrow gap                   | Limit thickness by opposite-surface or medial-axis distance. Reduce thickness locally, then use P7.                |
| Directions cross at concave corners or high curvature  | Smooth directions and offsets. Reduce local thickness, or use the tet fallback.                                    |
| Miter directions become too long at ridges             | Keep the direction projection and the length limit of 2 from section 3.1, step 3. Complete the wall with raw tets. |
| The background tets collapse or become too skewed      | Start with valid, sufficiently fine tets. Relax the interior and apply quality checks with back-off.               |
| Thickness changes or curved mid-edge nodes warp a cell | Smooth neighbour thicknesses. Check `det J` after quadratic conversion and straighten failed nodes.                |

Smoothing alone does not guarantee validity. Thin gaps and sharp features can still force zero local coverage.

**Design consequence:** use the validate-and-back-off loop and P7. Section 3.1, step 4 gives the opposite-surface clearance limit. Element failure alone is not sufficient to detect a narrow gap.

#### 7.1.3 CG and multigrid with flat prisms and material jumps

Flat elements create strong through-thickness coupling and weak in-plane coupling. With ordinary Jacobi-scaled CG, spectral bounds give iteration growth of order the aspect-ratio increase and of order the square root of the modulus contrast. These are trends, not fixed iteration predictions.

[Sundar, Stadler and Biros](https://arxiv.org/abs/1402.5938) find that `p`-multigrid and `h`-multigrid can give mesh-independent counts, but not order-independent counts. Variable coefficients and deformed geometry are harder. CG acceleration reduces the cycle count, and Chebyshev or SSOR smoothing works better than plain Jacobi in their variable-coefficient tests. Reducing PENTA15 to PENTA6 removes the polynomial-order cost, but it does not remove the thin-element anisotropy.

Standard smoothed aggregation can degrade on elements stretched by an order of magnitude. [Tuminaro et al.](https://www.sandia.gov/app/uploads/sites/127/2021/10/sisc_amg_ice.pdf) use semi-coarsening in the strong thin direction, followed by ordinary AMG. [Xiao et al.](https://doi.org/10.1002/cnm.1140) also obtain robust elasticity convergence on thin elements by changing coarse-grid selection. For modulus jumps, [interface-preserving AMG](https://www.sciencedirect.com/science/article/abs/pii/S0378475406002758) recovers fast convergence where usual multigrid becomes slow.

The layer-first tests in section 7.2 give 6 to 18 outer iterations with column blocks. The four-cell counts increase near aspect ratio 20. These measurements are not a convergence guarantee for other meshes.

**Design consequence:** P3 sweeps aspect ratios 5, 10 and 20 at contrasts 1, 3 and 20, with two cell counts. If a later mesh has poor convergence, use the same materials on the Galerkin coarse level and preserve material interfaces in aggregates. Consider anisotropy-aware aggregation or semi-coarsening before tuning only the smoother.

### 7.2 P3 and L2 solver measurements

The conditioning sweep used the layer-first axial bar with one fixed cap. Each value is an outer CG iteration count under the mixed p-multigrid preconditioner.

| Prism aspect ratio | Modulus ratio | 2 cells | 4 cells |
| ------------------ | ------------- | ------- | ------- |
| 5                  | 1             | 6       | 6       |
| 5                  | 3             | 6       | 7       |
| 5                  | 20            | 8       | 9       |
| 10                 | 1             | 6       | 7       |
| 10                 | 3             | 7       | 8       |
| 10                 | 20            | 9       | 10      |
| 20                 | 1             | 7       | 12      |
| 20                 | 3             | 8       | 14      |
| 20                 | 20            | 10      | 18      |

The layer tests give 126 prisms for the cube, 190 for the cylinder, 758 for the thin plate and 6722 for the bracket. Their linear and quadratic cells pass the mesh checks, and the prism and tet interfaces are conforming.

The Delaunay layer-first cases use one pass. The stress band is 25 to 75 percent of the axis length. Prism aspect is the longest in-plane edge divided by the mean through-thickness edge length. Fallback warnings count only the tet layer fallback.

| Case     | Prisms          | Solid iterations | Wall iterations | Stress p95 | Stress median | Aspect median | Aspect p95 | Aspect max | Fallback warnings |
| -------- | --------------- | ---------------- | --------------- | ---------- | ------------- | ------------- | ---------- | ---------- | ----------------- |
| Cylinder | 190, 56 in band | 7                | 8               | 0.620612   | 0.240589      | 2.219         | 3.956      | 5.154      | 0                 |
| Bracket  | 6722            | 97               | 108             | 0.662534   | 0.093027      | 6.645         | 40.905     | 85.184     | 0                 |

The cylinder full-band stress ratio is 2.579554. Its 40 to 60 percent band ratio is 1.425589. The solid reference full-band ratio is 1.109862. The mixed bracket solve uses 1.113 times the solid iterations and stays finite. Neither case uses the tet layer fallback. The bracket keeps all 6722 prisms.

### 7.3 P6 bending validation

The test uses a cantilever with `L = 100t`, width `5t` and thickness `10t`. One PENTA15 layer forms each wall. The raw wall region and reduced core of the TET10 reference have the same dimensions. The wall mesh comes from the layer-first Delaunay mesher. The reference mesh is structured, with `100 / aspect` cells along the length. The nominal aspect ratio changes only the reference grid, so the wall result is the same for all three aspect ratios at a given modulus ratio. The reference uses 30 uniform layers through the thickness, with 3 cell layers in the upper and lower walls and 6 in the central core. A reference tet is raw when its centroid is nearer than `t` to the box surface. Both models use `nu = 0.3` and the same transverse end load. The infill fraction gives `E / E_core = 3` or 20.

The signed error is `(wall tip - reference tip) / reference tip`. Positive error means that the wall model has a larger tip-displacement magnitude. The test asserts a 5 % bound for each case. The ignored `one_prism_layer_bending_sweep` test reproduces the full table.

| Nominal in-plane cell aspect ratio | Modulus ratio | Wall tip (mm) | TET10 tip (mm) | Signed error |
| ---------------------------------: | ------------: | ------------: | -------------: | -----------: |
|                                  5 |             3 |  -0.025545446 |   -0.025194965 |  +1.391075 % |
|                                  5 |            20 |  -0.029103016 |   -0.028362191 |  +2.612016 % |
|                                 10 |             3 |  -0.025545446 |   -0.025034911 |  +2.039291 % |
|                                 10 |            20 |  -0.029103016 |   -0.028180517 |  +3.273534 % |
|                                 20 |             3 |  -0.025545446 |   -0.024639556 |  +3.676569 % |
|                                 20 |            20 |  -0.029103016 |   -0.027746511 |  +4.888922 % |

All cases pass the 5 % target. One prism layer is sufficient for this displacement measure. This result does not set a stress accuracy target.

### 7.4 Layer-first, preconditioner and one-mesher search

#### 7.4.1 Layer-first mesh

The layer is complete before Delaunay core generation. The core steps cannot invert a core tet by moving wall nodes because the `Inner` boundary nodes stay fixed.

| Subject                               | Source                                                                                                                            | Result used in section 3.1                                                                                                   |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Envelope first, then a Delaunay core  | [Tomac and Eller, 2014](https://www.sandia.gov/imr/Papers/30_IMR23_Tomac.pdf)                                                     | Smooth directions and heights per feature, BVH collision repair, then the core.                                              |
| Clearance factor and height reduction | [Netgen boundary layer limiter](https://raw.githubusercontent.com/NGSolve/netgen/master/libsrc/meshing/boundarylayer_limiter.hpp) | A clearance limit, reduction factor 0.9 and triangle-triangle tests in a box tree. The code uses a clearance factor of 0.45. |
| Boundary preservation in the core     | [TetGen -Y](https://wias-berlin.de/software/tetgen/switches.Y.html)                                                               | A frozen boundary can leave bad tets. Do not split the interface to hide this.                                               |
| Transition where the layer stops      | [Garimella and Shephard, 2000](http://oss.jishulink.com/caenet/forums/upload/2006/8/9/7890f921-cf99-426b-b5a0-c99b537847e3.pdf)   | A collapsed vertex makes a pyramid. The component fallback avoids this extra element type.                                   |

#### 7.4.2 Preconditioner

On the layer-first Delaunay bracket, the coarse PCG uses tolerance `1e-2` and limit 150. The solid solve takes 97 outer iterations. The column-block wall solve takes 108.

With column blocks, the 18-case layer-first axial bar sweep of section 7.2 needs 6 to 18 outer iterations. A separate structured axial bar timing sweep compares nodal Jacobi with column blocks. In each four-cell case of that structured sweep, column blocks are 1.21 to 2.48 times as fast as nodal Jacobi. The iteration range and the speed-up range come from these different meshes. Line relaxation ([Helenbrook and Atkins](https://doi.org/10.2514/1.15497)) and separate vertex and midside blocks ([Xiao, Zhou and Shu](https://doi.org/10.1002/nla.1966)) support this choice. Aggregation AMG with the six rigid-body modes is the upgrade if a later mesh still has a poor coarse correction.

#### 7.4.3 One mesher

Two limiting cases show the behavior of the single Delaunay mesher.

| Case                               | Result                                                                                                                   |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Bracket simplified with size 0.1   | `FeatureError::NoElements`, with 16629 edges and 17062 faces not recovered. Sizes 0.01 and 0.03 mesh successfully.       |
| Thin-chamfer cube (width 0.001732) | Quality retry with 20 rounds at 20 degrees gives 208 tets, 0 bad tets and dihedral angles from 2.272 to 175.957 degrees. |
