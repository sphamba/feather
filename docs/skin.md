# Skin and core: walls and infill in the linear solve

The part is printed with walls (solid material, thickness `t = walls × line width`) around an infill (a lattice with the volume fraction `ρ` = the infill percentage). This task uses these values in the linear solve (`PLAN.md` section 6.4):

- The walls are a skin of 6-node triangle membrane elements on the outer surface, with thickness `t` and the solid material.
- The infill is the core: the TET10 elements, with a material scaled from the solid by `ρ`.

The infill type (gyroid, grid, ...) is removed. Only the percentage has an effect.

The linear solve is isotropic. The skin and the core are isotropic in this task. The transversely isotropic material about the print direction (`PLAN.md` sections 6.4 and 12.1) is a later item.

## 1. Model

| Item               | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Skin elements      | One membrane element on each boundary TRI6 face of the TET10 mesh (`fe.faces`), with the same 6 nodes. No new DOFs. No new matrix entries: the 6 nodes of a face are in one tet, so all node pairs are already in the BSR pattern                                                                                                                                                                                                                                                                                                                                                      |
| Skin stiffness     | Plane stress, linear, small strain: `K = ∫ Bᵀ C B t dA` with the 6-point TRI6 rule (`quadrature.rs`). `B` gives the in-plane strain in a local tangent frame at each quadrature point (`e1` along the first tangent, `e2 = n × e1`). `C` is the isotropic plane stress matrix of the solid `E`, `ν`                                                                                                                                                                                                                                                                                    |
| Core stiffness     | TET10 as now, with `E_core = C_E · E · ρ^n_E` and `ν_core = ν`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Overlap            | The core fills the full volume, also below the skin. The overlap adds `C_E ρ^n_E` of the stiffness in the wall volume, which is small (`PLAN.md` section 6.4)                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Thin regions       | Where the local thickness of the part is less than `2t`, the slicer prints solid material. A boundary face is "thin" if the ray from its center along the inward normal hits the surface again within `2t` (the same ray test as `bvh::local_thickness`, which gives the thickness at the STL vertices). A tet is "solid" if the closest boundary face to its center is thin. Solid tets get `E`, `ν`. Thin faces get no skin element. Ceiling: the closest-face rule gives a staircase boundary at the size of one tet. Upgrade: a smooth transition with the distance to the surface |
| Infill 100 %       | All tets are solid, with no skin. The result is the same as the current solve                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Infill lower limit | 5 % (a skin with no core needs shell elements with bending stiffness, a later item)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Self weight        | Mass = `density × (t · A_skin + ρ · V_core + V_solid)`, with `A_skin` the area of the skin elements. The body force on the tets uses the density of each element (`ρ · density` for the core, `density` for solid tets). The skin adds its weight to its nodes                                                                                                                                                                                                                                                                                                                         |

### 1.1 Infill scaling law

| Item   | Decision                                                                                                                                                                                                                                                                                                                                                                      |
| ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Law    | Gibson-Ashby: `E_core / E = C_E ρ^n_E`, `S_core / S = min(1, C_S ρ^n_S)` for the strengths `S`                                                                                                                                                                                                                                                                                |
| Values | `C_E = 0.37`, `n_E = 1.37`, `C_S = 1.32`, `n_S = 1.89`. Lambiase et al. fitted these values to compression tests of FDM PEEK gyroid specimens at 10, 20 and 30 % relative density. [Design guidelines for FDM-processed PEEK lattice structures](https://doi.org/10.1007/s00170-025-16774-3), equations 3 and 4 and section 3.2.2. The solid material is used at 100 % infill |
| Place  | Constants in `crates/core/src/fem/elastic.rs`, next to the isotropic `D` matrix                                                                                                                                                                                                                                                                                               |

Ceiling: the fit comes from 10 to 30 % PEEK gyroid compression tests. The core modulus goes from about 0.34 E at 95 % infill to E at 100 % infill, where all tets are solid. Upgrade: a fit over the full density range for the filaments of the application.

## 2. Stress and failure

| Item                             | Decision                                                                                                                                                                                                                                                                                       |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Skin stress                      | Plane stress at each quadrature point of each skin element, extrapolated to the 6 nodes, averaged at the nodes over the skin elements. Stored as the 6 components in the global frame (the normal components are zero)                                                                         |
| Core stress                      | As now (TET10, nodal average over the tets). Solid tets and core tets are averaged separately, so a jump at the solid region boundary stays visible                                                                                                                                            |
| Von Mises field                  | At a surface node: the skin stress if the node has a skin element, else the tet stress. At an interior node: the tet stress                                                                                                                                                                    |
| Failure index (`docs/safety.md`) | Skin and solid tets: the filament strengths. Core tets: the strengths × `C_S ρ^n_S`. A skin node uses the skin stress only. Ceiling: the core stress at a skin node is not returned. Upgrade: return it and use the worse of the skin and the core. The cause gets a new value: "Infill fails" |

| Region output | `nodeRegions` has one value for each volume mesh node. Codes: 0 for skin, 1 for core and 2 for solid. A skin region takes priority over a solid region at a shared node. A solid region takes priority over a core region |

## 3. Implementation

- [x] `crates/core/src/fem/membrane.rs`: `tri6_membrane_stiffness(positions, c, t) -> [[f64; 18]; 18]` and `tri6_membrane_stresses(positions, displacement, c) -> [[f64; 6]; 6]`. Tests in the same file.
- [x] `crates/core/src/fem/elastic.rs`: `plane_stress(E, ν)`, the scaling constants and `core_material(E, ν, ρ)`.
- [x] `crates/core/src/fem/assembly.rs`: `assemble` takes one `D` for each tet (or an index into a short list of materials) and adds the skin elements to the same pattern.
- [x] `crates/core/src/fem/mod.rs`: the solve input gets `wall_thickness` and `infill`. It classifies the thin faces and the solid tets, assembles, and passes the regions to `post`.
- [x] `crates/core/src/fem/post.rs`: skin stresses, the von Mises rule of section 2, the failure index of section 2.
- [x] `crates/core/src/api.rs`, `src/core.ts`, `src/core.worker.ts`: the new inputs (wall thickness in mm, infill fraction).
- [x] `src/stores/project.ts`: send the walls and the infill to the solve. The weight uses section 1. Remove `pattern` and `PATTERNS` (store, summary, details, the watch list, tests).
- [x] `src/components/steps/MaterialStep.vue`: remove the pattern select. The infill slider stays (5 to 100 %).
- [x] `PLAN.md`: remove the infill type line of section 6.3 and "for each pattern" in section 6.4. Tick the items of section 6.4 that this task completes.

## 4. Tests

- [x] Membrane patch test: a flat and a curved TRI6 element under a linear in-plane displacement give a constant stress equal to `C ε`. A rigid motion gives zero stress.
- [x] Skin and core bar: a square bar `a × a × L` in tension along its length, with the skin on the 4 long sides. The axial stiffness agrees with `(E_core a² + 4 E t a) / L` within 2 %.
- [x] Sandwich beam: a cantilever with skin and core. The tip displacement agrees with the beam theory with the bending stiffness of skin + core within 5 %.
- [x] Infill 100 %: the result is the same as the current solve (no skin, all tets solid).
- [x] Thin wall: a plate thinner than `2t` gives all tets solid and no skin. The result is the same as a solid solve.
- [x] Bracket (release): the solve converges with the p-multigrid, with a number of iterations that is near the solid solve.
- [x] Store test: the pattern is removed. The solve input has the wall thickness and the infill fraction. The weight follows section 1.

## 5. Waves

| Wave | Content                                                   | Files                                                                                                                    | Needs                                                        |
| ---- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------ |
| K1   | Sections 1 and 2, the Rust parts of section 3, Rust tests | `crates/core/src/fem/{membrane,elastic,assembly,mod,post}.rs`, `crates/core/src/api.rs`, new `crates/core/tests/skin.rs` | SF1 (it changes `post.rs` and `api.rs`)                      |
| K2   | The UI parts of section 3, the store test                 | `src/core.ts`, `src/core.worker.ts`, `src/stores/project.ts`, `src/components/steps/MaterialStep.vue`, `PLAN.md`         | K1, R3 and P1 (they change the store and `MaterialStep.vue`) |

## 6. Walls on an all-infill core (wave K3)

This section replaces the solid tets of section 1. All tets are infill, and the walls are membranes on top of the surface tets.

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

- [ ] Skin and core bar: the axial stiffness agrees with `(E_core a² + 4 (E − E_core) t a) / L` within 2 %.
- [ ] Thin plate in tension (`d < 2t`): the stiffness agrees with `E d w / L` within 2 %.
- [ ] Sandwich cantilever: the tip displacement agrees with beam theory with the walls at the surface within 5 %. The error against beam theory with the real wall position is in the bound `2t / h` of the ceiling.
- [ ] Smoothness: a cantilever at 20 % infill. The largest jump of the surface von Mises between neighbour nodes along the top edge is at most 1.5 × the largest jump of the solid solve.
- [ ] Infill 100 %: bit for bit the same as the solid solve.
- [ ] Weight: the resultant agrees with the self weight row.

| Wave | Content                                      | Files                                                                                                                                                               |
| ---- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| K3   | Section 6, sections 1 and 2 updated to match | `crates/core/src/fem/{mod,elastic,assembly,nonlinear,buckling,post}.rs`, `crates/core/src/api.rs`, `crates/core/tests/{skin,nonlinear}.rs`, `src/stores/project.ts` |
