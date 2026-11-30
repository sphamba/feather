# Walls as quadratic prism elements

## 1. Background

The current model puts TRI6 membranes with the reduced modulus `E - E_core` on the outer faces of a TET10 core. It has these limits:

- The wall stiffness is on the outer surface, not at the true wall position. The sandwich beam test has a 5.089 % displacement error for this reason.
- A membrane has no bending stiffness of its own.
- The wall and the core overlap. The model removes the overlap with `E - E_core`, and then shows the wall stress with the factor `E / (E - E_core)`. Nonlinear laws also scale yield and hardening with `1 - E_core / E`. These are corrections, not material laws.
- The wall thickness comes from one inward ray per face. On a curved surface, the centre of a TRI6 face can be outside the STL. On the cylinder, 156 of 736 faces got less than 5 % of the requested thickness, and the axial surface stress had `p95 / median = 3.265`. With the ray origin projected to the STL, the ratio became 1.197.

The new model has two materials and no corrections. The walls are one layer of PENTA15 prisms extruded inward from the outer surface by `t`. The prisms use the raw filament material. The remaining volume is TET10 with the reduced infill material. The prisms and the tets share their TRI6 interface faces, so the displacements are conforming. The displayed stress is the stress of the element, with no scale factor.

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

The prism layer of a vertex is as thick as the mesh permits, up to `t` (section 3, step 4). A prism can be thinner than `t` where the part is thin, at a concave corner or where the tets near the surface are small.

The tet rule completes the wall in these areas. A tet whose centroid is nearer than `t` to the STL is raw. The query is `Bvh::closest`. It is a distance, not a ray. The results are:

- **Part thinner than `2t`:** the prisms from the two sides each stop at about half the part thickness, and the tets between them are raw. The full section is raw, with no reduced core.
- **Thick part:** the inner prism faces are at distance `t`, so the centroids of the tets behind them are farther than `t`. These tets are reduced.
- **Transition from thin to thick:** each tet gets its material from its own distance. No flood fill and no pocket logic is necessary.

This rule defines the wall as the volume nearer than `t` to the surface. At the boundary of this volume, the material steps from one tet to the next. In ordinary areas, this boundary is the prism inner face, so the step has no error.

### 2.3 Items to remove

Remove each item in the wave that replaces it. Do not keep the old model behind a flag.

| File                                                                                   | Remove                                                                                                                            | Replacement                                                               |
| -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `fem/membrane.rs`                                                                      | The whole module                                                                                                                  | `fem/prism.rs` (PENTA15 kernel). Keep the TRI6 shape functions for faces. |
| `fem/mod.rs`                                                                           | `SkinRegions`, `face_frame`, `classify_skin`, `add_skin_weight`, `solve_linear_skin`, `solve_linear_contact_skin` and their tests | Mixed-cell solve. Material and density come from each cell.               |
| `fem/elastic.rs`                                                                       | `INFILL_MODULUS_C`, `plane_stress`, `wall_material`                                                                               | `core_modulus = E * r^1.37`                                               |
| `fem/assembly.rs`                                                                      | `assemble_skin`, the membrane branch and its tests                                                                                | Mixed TET10 and PENTA15 assembly                                          |
| `fem/material.rs`                                                                      | `PlaneStressPoint`, `PlaneStressError`, `neo_hookean_plane_stress`, `plastic_plane_stress` and their tests                        | The current 3D material points                                            |
| `fem/nonlinear.rs`                                                                     | All `Tri6Membrane*` and `tri6_*` items, `NonlinearError::PlaneStress`, `wall_scale`, all `skin_*` fields and branches             | Nine states and histories per prism, a law per cell                       |
| `fem/geometric.rs`                                                                     | `tri6_global_gradients`, `tri6_membrane_geometric_stiffness` and their tests                                                      | PENTA15 geometric stiffness through `stress_gradient_product`             |
| `fem/buckling.rs`                                                                      | `SkinRegions`, the membrane stresses and the `plane_stress` path                                                                  | Per-cell stresses                                                         |
| `fem/post.rs`                                                                          | `SkinPost`, `Region::Skin`, `triangle_extrapolation`, `post_process_skin`, `skin_stress_scale` and all other `skin_*` items       | Per-cell recovery. Rename the region to `Wall`.                           |
| `api.rs`                                                                               | `classify_skin`, `LastSolve.regions`, the per-face thickness and all skin branches                                                | The mixed mesh with its cell materials                                    |
| `tests/skin.rs`                                                                        | The whole file                                                                                                                    | `tests/walls.rs` (section 5)                                              |
| `tests/nonlinear.rs`, `tests/plasticity.rs`                                            | The `SkinRegions` helpers and all TRI6 membrane cases                                                                             | The same cases on PENTA15                                                 |
| `docs/skin.md`                                                                         | The whole document                                                                                                                | One line that points to this document                                     |
| `docs/{nonlinear-material,buckling,large-rotation,parallel,mesh_octree}.md`, `PLAN.md` | All text about membranes, plane stress and the wall scale                                                                         | The prism layer and the two materials                                     |
| `src/` specs                                                                           | Tests that use the membrane dual stress, the weight from `t * area`, or tet-only labels                                           | Interface values, cell volumes and mixed cell counts                      |

`coreStressComponents` and `coreDeformationGradients` stay. They now hold the reduced-material value at a node that also touches a raw cell.

## 3. Mesh

### 3.1 Steps

The layer step runs after the current TET4 mesher (octree or Delaunay) and before the quadratic conversion. It does not make a second volume mesh. It moves the boundary of the TET4 mesh inward and puts prisms in the gap.

1. **Bypass.** At `r = 1` or `t = 0`, use the current path.
2. **Split the boundary nodes.** For each TET4 boundary vertex, add a new outer node at the same position, with the same lock. The old node stays in its tets, becomes the inner node and loses its lock. Each boundary triangle `(a, b, c)` gives a PENTA6 with outer `(a', b', c')` and inner `(a, b, c)`.
3. **Directions.** For each boundary vertex, find the shortest vector `d` with `n_i . d >= 1` for each inward normal `n_i` of the incident STL faces. Use a few projection passes. On a smooth surface, `d` is the mean normal with a length near 1. At a sharp edge or corner, `d` is the miter vector, so the wall is `t` thick on each face. Limit `|d|` to 2. Where the limit applies, the tet rule completes the wall.
4. **Move and relax.** The target position of an inner node is `p + t * d`. Move the interior TET4 nodes with a few passes of Laplacian smoothing of the displacement, so the tets near the surface do not collapse. Then check each tet and each prism (positive volume, and a quality limit near the current one). Multiply `h` by 0.7 at each vertex of a cell that fails the check, and repeat. The mesh is conforming, so two fronts that cross always make a cell inverted. No front-to-front intersection test is necessary. The size field already limits the element size to the local part thickness, so a thin area has tets across it.
5. **Minimum thickness.** If a vertex cannot reach `h >= t / 20`, the mesh step stops with an error that gives the position. Wave P7 replaces this error with the tet layer in section 3.3.
6. **Materials.** Prisms are raw. Each tet gets its material from the rule in section 2.2.
7. **Quadratic conversion.** Use one global mid-edge map for the tets and the prisms. Project each outer mid-edge node to the STL with the current `project_face` and `project_edge`. Put each inner mid-edge node at `outer mid + (offset_a + offset_b) / 2`, where `offset` is the vector from the outer corner to the inner corner. Put each through-thickness mid node at the middle of its edge. Then check `det J` at the 15 nodes and the 9 integration points of each prism, and use the current TET10 check for the tets. If a check fails, use the straight position for that node.
8. **Output.** `nodes`, `locks`, `tets: Vec<[u32; 10]>`, `prisms: Vec<[u32; 15]>`, `raw_tets: Vec<bool>`, outer `faces` with `face_ids`, `wall_volume`, `core_volume` and `warnings`. Keep the corner nodes before the mid-edge nodes, as the multigrid needs. The outer faces are the outer triangles of the prisms.

Prism node order: 0 to 2 outer corners, 3 to 5 inner corners, 6 to 8 outer mid-edges `(01, 12, 20)`, 9 to 11 inner mid-edges, 12 to 14 through-thickness mid-edges. The outer triangle normal points out of the part.

### 3.2 Refinement

Refinement regenerates the full mesh with the refined size field, as now. The layer step runs again with the same `t`. The STL face ids keep the supports and the loads. The error indicator stays per cell and per material. Convergence entries and labels count elements (tets plus prisms) instead of tets.

### 3.3 Tet layer where a prism layer cannot fit

A prism shares its quadrilateral side faces with its neighbours. A prism next to a collapsed vertex cannot become tets alone, because its quadrilateral face would not conform to the prism on the other side. For this reason, the fallback applies to a full connected surface component:

1. If a vertex of a surface component cannot reach `h >= t / 20`, set `h = 0` at each vertex of that component that fails. Do not split these vertices.
2. Split each PENTA6 of that component into three TET4. On each quadrilateral face, the diagonal starts at the vertex with the smallest global index. This rule gives the same diagonal on both sides of each face, and each prism split is valid.
3. Remove the tets with zero volume. These are the tets at the collapsed vertices.
4. The layer tets are raw. They go through the same quadratic conversion and checks as the other tets.

The rest of the part keeps its prisms. This fallback has more elements than the prism layer, but the same materials and the same wall volume. A local fallback (pyramid elements at the boundary of a small tet region) is an upgrade if the full-component fallback is too expensive.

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

## 5. Post-processing, API and display

- **Nodal values:** average the values in each material separately, weighted by element volume. At a node that touches a raw cell, the primary value is the raw value. If the node also touches a reduced cell, the reduced value goes to `coreStressComponents`. The failure check uses each material with its own strengths. There is no stress scale.
- **Mesh inputs:** the wall thickness and `r = 1` now change the mesh. `Part::mesh` and `Part::refine` take `wall_thickness` and `infill`. The store remeshes when the wall count, the line width or the change across 100 % infill changes the layer. A change of infill below 100 % only changes the reduced material and keeps the mesh.
- **Transfer:** `VolumeMesh` gets `prisms`, the cell materials, `wall_volume` and `core_volume`. `surface_nodes` stays, so displacements and buckling modes keep their layout.
- **Weight:** `rho g (V_wall + r V_core)`, with the volumes from the cells.
- **Surface:** built from the outer prism faces, with the same four render triangles for each TRI6.
- **Slice:** for the slice cap only, split each prism into three tets and use the current tet slice code. Use the values of the cut cell, so a reduced cell never shows the raw value of a shared node.

## 6. Waves

Every wave leaves the checks in `docs/development.md` green.

| Wave | Content                                                                                                                                                                                                                                                                                                    | Acceptance                                                                                                                                                                                                                | Needs  |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| S1   | Search, with no repository code. (1) Accuracy of one PENTA15 layer in thin-wall bending at an aspect ratio of 5 to 20. (2) Robustness of the shrink and relax layer insertion. (3) Multigrid behaviour with flat prisms and a 1 to 10 modulus contrast. Write the results into section 7 of this document. | Each question has an answer with a source, or a scratch calculation                                                                                                                                                       | none   |
| P1   | PENTA15 kernel in `fem/prism.rs`: shapes, integration, `B`, stiffness, self-weight, recovery                                                                                                                                                                                                               | Partition of unity, finite-difference derivatives, exact monomial integration, symmetry, rank 39, constant-strain patch, uniaxial response, recovery of a field in the fitted basis                                       | none   |
| P2   | Layer step in `mesh/layer.rs`: boundary split, directions, move and relax, materials, quadratic conversion                                                                                                                                                                                                 | On a slab, a cylinder, a cube and an L-bracket: all `det J` are positive, the interfaces are conforming, `V_wall + V_core = V_part`, and `V_wall` is within 5 % of the exact value. A rib thinner than `2t` is fully raw. | none   |
| P3   | Linear solve: mixed BSR pattern, mixed multigrid (coarse TET4 and PENTA6), materials per cell, loads, supports, contact, post-processing per material, API. Remove the linear membrane code.                                                                                                               | Mixed patch test, axial bar `K = (E A_wall + E_core A_core) / L` within 2 %, cylinder `p95 / median < 1.35`, bracket multigrid iterations near the solid solve, thread-count identity, `r = 1` bit for bit                | P1, P2 |
| P4   | Nonlinear and buckling on PENTA15. Remove the remaining membrane code.                                                                                                                                                                                                                                     | 90-degree rigid rotation gives zero stress, tangents match finite differences for each law, history restore, Euler columns, small-load match with the linear wall solve                                                   | P3     |
| P5   | TypeScript: transfer, store remesh rules, weight, slice of prisms, element labels                                                                                                                                                                                                                          | Slice tests on prisms, no value mixing at an interface, weight and study tests                                                                                                                                            | P3     |
| P6   | Validation and cleanup: thin-plate bending against a resolved TET10 reference (tip displacement within 5 %), remaining docs                                                                                                                                                                                | No live `SkinRegions`, `classify_skin`, `wall_scale`, `skin_stress_scale`, `wall_material` or `tri6_membrane`                                                                                                             | P4, P5 |
| P7   | Tet layer fallback (section 3.3) in `mesh/layer.rs`                                                                                                                                                                                                                                                        | A part with a feature thinner than `t / 10` meshes with no error. The interfaces are conforming, there are no zero-volume cells, and `V_wall + V_core = V_part`. The other components keep their prisms.                  | P2     |

P1, P2 and S1 can run at the same time.

## 7. Open questions

| Question                                                            | Treatment until S1 answers it                                                                                              |
| ------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Is one PENTA15 layer accurate enough in bending?                    | P6 measures it. If the error is more than 5 %, P2 adds a second layer (two prisms through `t`).                            |
| Do flat prisms slow the solver too much?                            | P3 measures the bracket iterations. Keep the aspect ratio of the prisms below about 10 with the size field near the walls. |
| How often does step 5 stop the mesh?                                | P2 reports it on the test assets. P7 removes the error.                                                                    |
| The material step at the boundary of the wall volume, in thin areas | Accept it. It converges with refinement.                                                                                   |
| The layer uses a nominal wall thickness, not the slicer toolpath    | Accept it. Seams and overlaps are out of scope.                                                                            |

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

**Plan effect:** do not add a second wall layer now. Extend P6 to cover aspect ratios 5, 10 and 20 and modulus ratios 3 and 20, including a curved or distorted wall. If a test fails, check in-plane refinement before adding a layer.

#### 7.1.2 Shrink, relaxation and back-off

[Ito and Nakahashi](https://doi.org/10.1002/fld.669) validate the basic approach on complex aircraft meshes. They shift the tetrahedra inward, fill the gap with prisms, smooth the tetrahedra, and stop local growth after negative volume or insufficient space. They use special direction treatment at sharp corners. Later results still report skewed prisms at sharp trailing edges.

The [snappyHexMesh layer procedure](https://www.openfoam.com/documentation/user-guide/4-mesh-generation-and-conversion/4.4-mesh-generation-with-the-snappyhexmesh-utility) explicitly projects, relaxes, validates, reduces thickness at errors, and retries. Its `errorReduction = 0.75` is close to the planned factor 0.7. OpenFOAM also identifies local distortion from medial-axis shrinking, poor layer coverage on coarse curved meshes, collapsed layers, and warped cells. [Ansys prism guidance](https://ansyshelp.ansys.com/public/Views/Secured/corp/v261/en/flu_ug/tgd_user_prism.html) gives the same usual failures and remedies.

| Failure                                                | Simple remedy                                                                                        |
| ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Opposing fronts meet in a narrow gap                   | Limit thickness by opposite-surface or medial-axis distance. Reduce thickness locally, then use P7.  |
| Directions cross at concave corners or high curvature  | Smooth directions and offsets. Reduce local thickness, or use the tet fallback.                      |
| Miter directions become too long at ridges             | Keep the direction projection and the planned length limit. Complete the wall with raw tets.         |
| The background tets collapse or become too skewed      | Start with valid, sufficiently fine tets. Relax the interior and apply quality checks with back-off. |
| Thickness changes or curved mid-edge nodes warp a cell | Smooth neighbour thicknesses. Check `det J` after quadratic conversion and straighten failed nodes.  |

Smoothing alone does not guarantee validity. Thin gaps and sharp features can still force zero local coverage.

**Plan effect:** keep the validate-and-back-off loop and P7. Add an explicit opposite-surface clearance limit to section 3, step 4. Do not rely only on element failure to detect a narrow gap.

#### 7.1.3 CG and multigrid with flat prisms and material jumps

Flat elements create strong through-thickness coupling and weak in-plane coupling. With ordinary Jacobi-scaled CG, spectral bounds give iteration growth of order the aspect-ratio increase and of order the square root of the modulus contrast. These are trends, not fixed iteration predictions.

[Sundar, Stadler and Biros](https://arxiv.org/abs/1402.5938) find that `p`-multigrid and `h`-multigrid can give mesh-independent counts, but not order-independent counts. Variable coefficients and deformed geometry are harder. CG acceleration reduces the cycle count, and Chebyshev or SSOR smoothing works better than plain Jacobi in their variable-coefficient tests. Reducing PENTA15 to PENTA6 removes the polynomial-order cost, but it does not remove the thin-element anisotropy.

Standard smoothed aggregation can degrade on elements stretched by an order of magnitude. [Tuminaro et al.](https://www.sandia.gov/app/uploads/sites/127/2021/10/sisc_amg_ice.pdf) use semi-coarsening in the strong thin direction, followed by ordinary AMG. [Xiao et al.](https://doi.org/10.1002/cnm.1140) also obtain robust elasticity convergence on thin elements by changing coarse-grid selection. For modulus jumps, [interface-preserving AMG](https://www.sciencedirect.com/science/article/abs/pii/S0378475406002758) recovers fast convergence where usual multigrid becomes slow.

Expect the planned two-level CG preconditioner to grow modestly at aspect ratio 5 to 10, with more risk near 20. Use a planning allowance of two times the solid-model outer iterations at aspect ratio 10 and contrast 20, and three times at aspect ratio 20. This is a test budget, not a convergence guarantee.

**Plan effect:** P3 must sweep aspect ratios 5, 10 and 20 at contrasts 1, 3 and 20, with several mesh sizes. Keep the aspect-ratio target near 10 until these measurements exist. If growth exceeds the budget, use the same materials on the Galerkin coarse level, preserve material interfaces in aggregates, and add anisotropy-aware aggregation or semi-coarsening before tuning only the smoother.

### 7.2 P3 solver measurements

The conditioning sweep used an axial bar with 2 or 4 cells along its length. Each value is an outer CG iteration count with the mixed p-multigrid preconditioner.

| Prism aspect ratio | Modulus ratio | 2 cells | 4 cells |
| ------------------ | ------------- | ------- | ------- |
| 5                  | 1             | 14      | 16      |
| 5                  | 3             | 18      | 19      |
| 5                  | 20            | 22      | 23      |
| 10                 | 1             | 16      | 18      |
| 10                 | 3             | 20      | 20      |
| 10                 | 20            | 24      | 25      |
| 20                 | 1             | 23      | 28      |
| 20                 | 3             | 32      | 32      |
| 20                 | 20            | 35      | 45      |

The counts grow with aspect ratio and modulus ratio, but remain small in this regular mesh. The bracket is a less favourable case. Its coarse octree mesh uses the tet layer fallback and has no prisms. The solid solve used 47 iterations and the two-material fallback solve used 815.

The cylinder also uses the tet layer fallback at depth 3. The measured mid-side axial stress `p95 / median` is 1.987267. Rim vertices at `z = 0` fail the prism checks. Their prism determinants become negative. Two incident tets also lose dihedral quality, while their volumes remain positive. The original tets pass the quality checks. The exact-surface miter direction crosses the coarse chamfered rim faces. Graded surface meshing did not change this case. The solve succeeds with the fallback and reports its warning. The stress ratio is a measurement for this fallback case, not an acceptance threshold.

The default Delaunay mesher gives these results with one pass. The octree values use depth 3.

| Case     | Mesher   | Side-wall prisms | Solid iterations | Wall iterations | Stress p95 | Stress median | `p95 / median` |
| -------- | -------- | ---------------- | ---------------- | --------------- | ---------- | ------------- | -------------- |
| Cylinder | Octree   | 0                |                  |                 | 0.570206   | 0.286930      | 1.987267       |
| Cylinder | Delaunay | 57               |                  |                 | 0.615937   | 0.236371      | 2.605801       |
| Bracket  | Octree   | 0                | 47               | 815             |            |               |                |
| Bracket  | Delaunay | 5108             | 97               | 495             |            |               |                |

The Delaunay cylinder keeps its side-wall prisms and has no fallback warning. All 233 tets are reduced, so this is a clean prism and core test with no raw-tet completion cells. Its largest stresses occur in the first mid-side row above the fixed cap, near `z = 0.25`. Its prism aspect ratio has median 2.167 and p95 3.335, so flat elements and an irregular material map do not explain the end effect.

| Delaunay cylinder solve | Material in all layer cells | Wide-band ratio | 40 to 60 percent band ratio |
| ----------------------- | --------------------------- | --------------- | --------------------------- |
| TET10 bypass            | Raw                         | 1.109862        | 1.036595                    |
| Layered control         | Raw                         | 1.153829        | 1.073522                    |
| Mixed                   | Raw prisms, reduced tets    | 2.605801        | 1.411860                    |

The raw-material layered control isolates the geometry, recovery and prism assembly from the material contrast. Its ratio stays near the TET10 baseline. The high mixed ratio occurs when the soft core is added. A small independent change to the miter directions or recovery is therefore not justified. The 40 to 60 percent band reduces the contrast-driven variation, but it remains above 1.35. Both mixed ratios remain measurements.

The Delaunay bracket has 5108 prisms. Its prism aspect ratio has median 7.879, p95 49.593 and maximum 96.743. Many cells therefore exceed the aspect-ratio target of about 10. The mixed solve uses 5.103 times the solid iteration count. The Delaunay cases remain acceptance measurements for prisms and fallback warnings, with the stress ratio and iteration growth recorded. Their targets need finer cells near the wall and a stronger preconditioner for the material interfaces and flat cells. The section 3.1 miter directions are unchanged.
