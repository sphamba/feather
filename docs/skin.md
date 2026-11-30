# Skin and core: walls and infill in the linear solve

The part is printed with walls (solid material, thickness `t = walls × line width`) around an infill (a lattice with the volume fraction `ρ` = the infill percentage). This task uses these values in the linear solve (`PLAN.md` section 6.4):

- The walls are a skin of 6-node triangle membrane elements on the outer surface, with thickness `t` and the solid material.
- The infill is the core: the TET10 elements, with a material scaled from the solid by `ρ`.

The infill type (gyroid, grid, ...) is removed. Only the percentage has an effect.

The linear solve is isotropic. The skin and the core are isotropic in this task. The transversely isotropic material about the print direction (`PLAN.md` sections 6.4 and 12.1) is a later item.

## 1. Model

| Item               | Decision                                                                                                                                                                                                                                      |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Skin elements      | One membrane element on each boundary TRI6 face when `wall_thickness > 0` and `infill < 1`, with the same 6 nodes. No new DOFs. No new matrix entries. The 6 nodes of a face are in one tet, so all node pairs are already in the BSR pattern |
| Skin stiffness     | Plane stress, linear, small strain: `K = ∫ Bᵀ C B t_f dA` with the 6-point TRI6 rule. `C = plane_stress(E − E_core, ν)`. The tet below the wall supplies `E_core`, so the wall layer has `E` in total                                         |
| Core stiffness     | Every TET10 uses `core_material(E, ν, ρ)`. Below 100 % infill, `E_core = C_E · E · ρ^n_E` and `ν_core = ν`. At 100 % infill, `E_core = E`                                                                                                     |
| Wall thickness     | Each face has `t_f = min(t, d / 2)`. The value `d` is the distance from the face center along the inward normal to the next surface hit. Use `t_f = t` if there is no hit or no geometry                                                      |
| Thin regions       | A section thinner than `2t` has two membranes with `t_f = d / 2`. Their in-plane stiffness with the core below them is `E · d`                                                                                                                |
| Overlap            | The core fills the full volume, including the wall volume. The membrane modulus is `E − E_core`, so there is no extra stiffness in the wall layer                                                                                             |
| Infill 100 %       | There is no skin. Every tet has the solid material. The result is bit for bit the same as the solid solve                                                                                                                                     |
| Infill lower limit | 5 %. A skin with no core needs shell elements with bending stiffness, which is a later item                                                                                                                                                   |
| Self weight        | `density × (ρ · V + (1 − ρ) · Σ t_f · A_f)`. The tets use `density · ρ`. Each skin face adds `density · (1 − ρ) · t_f` times its area                                                                                                         |

### 1.1 Infill scaling law

| Item   | Decision                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Law    | Gibson-Ashby: `E_core / E = C_E ρ^n_E`, `S_core / S = min(1, C_S ρ^n_S)` for the strengths `S`. `C_E = 1` gives `E_core = E` at 100 % infill, so the modulus law is continuous at full density                                                                                                                                                                                                                                 |
| Values | `C_E = 1`, `n_E = 1.37`, `C_S = 1.32`, `n_S = 1.89`. The modulus law uses `C_E = 1` with `n_E = 1.37` from the cited fit. Lambiase et al. fitted the exponents and strength coefficient to compression tests of FDM PEEK gyroid specimens at 10, 20 and 30 % relative density. [Design guidelines for FDM-processed PEEK lattice structures](https://doi.org/10.1007/s00170-025-16774-3), equations 3 and 4 and section 3.2.2. |
| Place  | Constants in `crates/core/src/fem/elastic.rs`, next to the isotropic `D` matrix                                                                                                                                                                                                                                                                                                                                                |

Ceiling: the fit comes from 10 to 30 % PEEK gyroid compression tests. The modulus law extends this fit to full density with `C_E = 1`. Upgrade: a fit over the full density range for the filaments of the application.

## 2. Stress and failure

| Item                             | Decision                                                                                                                                                                                                                                                 |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Wall stress                      | The membrane strain times `plane_stress(E, ν)`, the full wall material. Extrapolate the 6 quadrature values to the 6 nodes and average the values over the wall elements at each node. Store the 6 components in the global frame                        |
| Infill stress                    | The TET10 stress with `D_core`. Extrapolate and average it over all tets as now. Keep the infill stress at wall nodes for the failure check                                                                                                              |
| Von Mises field                  | At a node with a wall: the wall stress. At every other node: the infill stress                                                                                                                                                                           |
| Failure index (`docs/safety.md`) | At a node with a wall: the worse of the wall check with the filament strengths and the infill check with the strengths times `core_strength_scale(ρ)`. At every other node: the infill check. The cause is "Infill fails" when the infill check is worse |
| Region output                    | `nodeRegions` has one value for each volume mesh node. Codes: 0 for wall and 1 for infill                                                                                                                                                                |

For nonlinear wall results, the reduced wall law scales the modulus, yield stress and hardening by `(E − E_core) / E`. Post-processing multiplies the reduced wall Cauchy stress by `E / (E − E_core)`, which gives the full wall material response. A guard uses a scale of 1 when `E − E_core` is not positive. At 100 % infill, there are no wall triangles.

Ceiling: the stress multiplier increases near full infill and can increase numerical error until wall prisms replace the membrane model.

## 3. Implementation

- [x] `crates/core/src/fem/membrane.rs`: `tri6_membrane_stiffness(positions, c, t) -> [[f64; 18]; 18]` and `tri6_membrane_stresses(positions, displacement, c) -> [[f64; 6]; 6]`. Tests in the same file.
- [x] `crates/core/src/fem/elastic.rs`: `plane_stress(E, ν)`, the scaling constants and `core_material(E, ν, ρ)`.
- [x] `crates/core/src/fem/assembly.rs`: all tets use `D_core`. The wall elements use their own thicknesses and the same matrix pattern.
- [x] `crates/core/src/fem/mod.rs`: the solve input gets `wall_thickness` and `infill`. It gets the wall thickness of each boundary face, assembles, and passes the regions to `post`.
- [x] `crates/core/src/fem/post.rs`: skin stresses, the von Mises rule of section 2, the failure index of section 2.
- [x] `crates/core/src/api.rs`, `src/core.ts`, `src/core.worker.ts`: the new inputs (wall thickness in mm, infill fraction).
- [x] `src/stores/project.ts`: send the walls and the infill to the solve. The weight uses section 1. Remove `pattern` and `PATTERNS` (store, summary, details, the watch list, tests).
- [x] `src/components/steps/MaterialStep.vue`: remove the pattern select. The infill slider stays (5 to 100 %).
- [x] `PLAN.md`: remove the infill type line of section 6.3 and "for each pattern" in section 6.4. Tick the items of section 6.4 that this task completes.

## 4. Tests

- [x] Membrane patch test: a flat and a curved TRI6 element under a linear in-plane displacement give a constant stress equal to `C ε`. A rigid motion gives zero stress.
- [x] Skin and core bar: a square bar `a × a × L` in tension along its length, with the skin on the 4 long sides. The axial stiffness agrees with `(E_core a² + 4 (E − E_core) t a) / L` within 2 %.
- [x] Sandwich beam: a cantilever with skin and core. The tip displacement agrees with the beam theory with the bending stiffness of skin + core within 5 %.
- [x] Infill 100 %: the result is the same as the current solve, with no skin and the solid material in every tet.
- [x] Thin wall: a plate thinner than `2t` gets two membranes of `d / 2`. Its in-plane stiffness agrees with `E d w / L`.
- [x] Bracket (release): the solve converges with the p-multigrid, with a number of iterations that is near the solid solve.
- [x] Store test: the pattern is removed. The solve input has the wall thickness and the infill fraction. The weight follows section 1.

## 5. Waves

| Wave | Content                                                   | Files                                                                                                                    | Needs                                                        |
| ---- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------ |
| K1   | Sections 1 and 2, the Rust parts of section 3, Rust tests | `crates/core/src/fem/{membrane,elastic,assembly,mod,post}.rs`, `crates/core/src/api.rs`, new `crates/core/tests/skin.rs` | SF1 (it changes `post.rs` and `api.rs`)                      |
| K2   | The UI parts of section 3, the store test                 | `src/core.ts`, `src/core.worker.ts`, `src/stores/project.ts`, `src/components/steps/MaterialStep.vue`, `PLAN.md`         | K1, R3 and P1 (they change the store and `MaterialStep.vue`) |

## 6. Walls on an all-infill core (wave K3)

All tets are infill, and the walls are membranes on top of the surface tets.

| Item                                 | Decision                                                                                                                                                                                              |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Tets                                 | All tets use `core_material(E, ν, ρ)`. `SkinRegions::solid_tets` is removed                                                                                                                           |
| Wall stiffness                       | One membrane on each boundary face with `plane_stress(E − E_core, ν) · t_f`. The tets below the wall already have `E_core`, so the wall layer has `E` in total and the infill starts at the depth `t` |
| Wall thickness                       | `t_f = min(t, d / 2)` for each face, with `d` the ray thickness of section 1. A section thinner than `2t` gets two membranes of `d / 2`, so its in-plane stiffness is `E · d`                         |
| Wall stress                          | The membrane strain × `plane_stress(E, ν)` (the stress in the wall material)                                                                                                                          |
| Infill stress                        | The tet stress with `D_core`                                                                                                                                                                          |
| Failure                              | At a node with a wall: the worse of the wall stress against the filament strengths and the infill stress against the strengths × `core_strength_scale(ρ)`. At other nodes: the infill check           |
| Self weight                          | `density × (ρ · V + (1 − ρ) · Σ t_f · A_f)`                                                                                                                                                           |
| `nodeRegions`                        | 0 for wall, 1 for infill                                                                                                                                                                              |
| Infill 100 %                         | No skin, the same result as the solid solve                                                                                                                                                           |
| Linear, nonlinear, buckling, contact | The same rules in all paths                                                                                                                                                                           |

Ceiling: the membrane has no bending stiffness and sits on the surface, but the wall center is `t / 2` below it. The wall part of the bending stiffness is too large by about `2t / h` for a section depth `h` (about 20 % at `h = 10 t`). Upgrade: a shell element with an offset of `t / 2`, or a prism boundary layer of thickness `t` in the mesh.

### 6.1 Tests

- [x] Skin and core bar: the axial stiffness agrees with `(E_core a² + 4 (E − E_core) t a) / L` within 2 %.
- [x] Thin plate in tension (`d < 2t`): the stiffness agrees with `E d w / L` within 2 %.
- [x] Sandwich cantilever: the tip displacement agrees with beam theory with the walls at the surface within 5 %. The error against beam theory with the real wall position is in the bound `2t / h` of the ceiling.
- [x] Smoothness: a cantilever at 20 % infill. The largest jump of the surface von Mises between neighbour nodes along the top edge is at most 1.5 × the largest jump of the solid solve.
- [x] Infill 100 %: bit for bit the same as the solid solve.
- [x] Weight: the resultant agrees with the self weight row.

| Wave | Content                                      | Files                                                                                                                                                               |
| ---- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| K3   | Section 6, sections 1 and 2 updated to match | `crates/core/src/fem/{mod,elastic,assembly,nonlinear,buckling,post}.rs`, `crates/core/src/api.rs`, `crates/core/tests/{skin,nonlinear}.rs`, `src/stores/project.ts` |

## 7. Thickness rays on curved faces

Compute the face center and the inward normal with the TRI6 geometry map. Project the center to the closest point on the STL before the inward ray. Use this projected point as the ray origin. The origin and the intersection then use the same surface geometry.

- [x] Curved cylinder at 20 % infill: every face gets the requested thickness, or `d / 2` in a thin region. The ratio of p95 to median axial surface stress in the middle half of the side is less than 1.35.
