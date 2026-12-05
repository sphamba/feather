# Validation report

A set of benchmark cases with analytical solutions. Each case runs a small convergence study on hand-built meshes of each element type. The results go into an interactive report page of the app.

## 1. Decisions

| Item          | Decision                                                                                                                                                                                                                       |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Physics       | Linear elasticity, plasticity, large rotations, large strain, linear buckling                                                                                                                                                  |
| Material      | Isotropic solid only (no walls, no infill). Ceiling: the printed-part model is not validated. Upgrade: an orthotropic case with a known solution                                                                               |
| Levels        | 4 mesh levels for each case and each element family: `n`, `2n`, `4n`, `8n` divisions                                                                                                                                           |
| Families      | 5 series for each case: all TET10, all PENTA15, all PYRA13, a conforming mix of the 3, and the app mesher ("Production") on a subset of the cases                                                                              |
| Code path     | The 4 hand-built families call the Rust solver functions of `feather_core::fem` directly. The Production series goes through the same Rust path as the app: an STL built in code, `mesh`, then the solve                       |
| Repeatability | One command makes all the results. No random input. The thread count does not change the meshes. Each run gives the same values within the solver tolerances                                                                   |
| Run time      | The full run takes at most 1 hour in release at 8 threads. The case runner can run 1 case and a smaller number of levels for development                                                                                       |
| Pass or fail  | None. The report shows the errors and the observed rates. Nothing runs in CI                                                                                                                                                   |
| Results       | One file `validation/results.json`. It is committed one time, at the end of the work, and again only when the solver changes. Do not commit intermediate versions                                                              |
| Report        | A page of the app with its own Vite entry, Vue 3, no new dependency. The URL is not decided yet (`/feather/<name>`). Tabs, SVG schematics of the cases and of the cell patterns, HTML and SVG charts. No images and no 3D view |
| Text          | ASD-STE100 Simplified Technical English, as the app                                                                                                                                                                            |

## 2. Cases

All cases use consistent units (mm, N, MPa). `E = 2000 MPa`, `ν = 0.3` unless the case gives other values. For the plastic cases, `σ_y = 40 MPa`. The solver accepts the hardening `H = 0`, so PL-2 and PL-3 use it. PL-1 has a force load and uses `H = E/10`.

| Id   | Physics        | Case                                                                                              | Reference                                                                                                        | Measured value                                                     |
| ---- | -------------- | ------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| LE-1 | Linear         | Bar in tension, square section, one end on a sliding support, force on the other end              | `δ = PL/(EA)`, `σ = P/A`. Exact for each mesh (patch test)                                                       | End displacement, stress                                           |
| LE-2 | Linear         | Cantilever, square section `a`, `L/a = 10`, tip shear force                                       | `δ = PL³/(3EI) + PL/(κGA)`, `κ = 5/6`. Bending deflection `Δ = P/(EI)(l²c/2 − l³/6)`, `l = 0.4L`, `c = 0.7L`     | Tip deflection (mean on the tip face), `Δ`                         |
| LE-3 | Linear         | Square shaft in torsion, moment on the end face                                                   | Saint-Venant: `θ = TL/(0.1406 G a⁴)`, `τ_max = T/(0.208 a³)`                                                     | Twist at mid-length band, `τ` at mid-side                          |
| LE-4 | Linear         | Thick hollow sphere, internal pressure, 1/8 model with 3 symmetry planes, `b/a = 2`               | Lamé: `u(r)`, `σ_r(r)`, `σ_θ(r)`                                                                                 | Inner radial displacement, `σ_θ` at the inner radius               |
| PL-1 | Plasticity     | LE-1 bar loaded past yield, with hardening `H`                                                    | Exact bilinear curve                                                                                             | End displacement at `1.5σ_y` and `1.25σ_y`, curve                  |
| PL-2 | Plasticity     | LE-2 cantilever loaded to collapse                                                                | `M_p = σ_y a³/4`, `P_lim = M_p/L`                                                                                | Highest tip force reached, curve                                   |
| PL-3 | Plasticity     | LE-4 sphere loaded to collapse                                                                    | Hill: plastic front `c`, `p = 2σ_y ln(c/a) + (2σ_y/3)(1 − c³/b³)`, `p_lim = 2σ_y ln(b/a)`                        | Highest pressure reached, inner displacement at `0.9 p_lim`, curve |
| LR-1 | Large rotation | Slender cantilever (`L/a = 20`), moment on the tip face that bends the beam into a quarter circle | Constant curvature `M/EI`. Quarter circle at `M = πEI/(2L)`                                                      | Tip position against `M`                                           |
| LS-1 | Large strain   | Block in uniaxial stretch to `λ = 2`, sliding supports on 3 faces                                 | Compressible neo-Hookean of `docs/nonlinear-material.md`: lateral stretch from a scalar equation, then the force | Force against stretch                                              |
| LS-2 | Large strain   | Block in simple shear to `γ = 1`, sliding supports on the top face and the 2 `z` faces            | `σ₁₂ = μγ` for an isochoric shear                                                                                | Shear force against `γ`                                            |
| BK-1 | Buckling       | Fixed-free column, rectangle `b × 1.5b`, `L/b = 20`, axial force on the free end                  | Euler `P = π²EI/(4L²)` with the Engesser shear correction `P/(1 + P/(κGA))`                                      | First eigenvalue (load factor)                                     |

Notes:

- LE-1, PL-1, LS-1 and LS-2 have a homogeneous solution. The error must be at the round-off level for each mesh. The report shows them as "exact for each mesh", with the load-response curve. The PL-1 errors are at the plastic Newton tolerance (`1e-5`), so some are between `1e-8` and `2e-7`.
- PL-2 and PL-3: the solve stops at the highest load that converges. The step cuts of the solver set the resolution of this load to approximately 2 % of the total load. Thus the limit loads have no expected rate. A coarse mesh is too stiff and can carry the total load. Then the value is a lower bound of the limit load of that mesh. The second load step of the solver ends at 0.7 of the total load, so the PL-3 total load is `(0.9/0.7) p_lim`, and this step ends at `0.9 p_lim`.
- LS-2: a proportional load does not keep the shear homogeneous, so each `γ` of the curve has its own solve. Under dead tractions on all faces the state is not stable. The top face and the 2 `z` faces slide, because `u_y = u_z = 0` on them in this state.
- LR-1: the `Moment` load turns with the face (follower load), so LR-2 is not necessary. The follower loads of the solver integrate only on TRI6 faces. Thus LR-1 runs only TET10 and PENTA15. The PYRA13 and Mix end faces are QUAD8. The root face slides on `x = 0`, so it takes the Poisson and anticlastic strains of pure bending. 2 root nodes at `y = a/2` hold the rigid body modes. The tip position is relative to the root. The elastica has no axial strain. The St. Venant-Kirchhoff solid in bending shortens its centroid line by approximately `(κa)²/8`. Thus `tip_x` has a floor of some `3e-3`, and `tip_z` a floor of some `2e-4`. These values have no expected rate. `L/a = 20` and the quarter circle keep the case inside the time budget.
- BK-1: the clamped 3D column and the Engesser shear model differ by approximately `3e-3`. The finite element value is above the reference for each family. Thus the critical load has no expected rate.
- LE-2: the clamped solid is stiffer than the shear term of `δ`. Each family converges to a value 0.7 % below `δ`, so `δ` has no expected rate. `Δ` is the deflection of the centroid line at `0.7L` from the tangent at `0.3L`. The curvature of the centroid line is `M/(EI)` in the 3D flexure solution, so `Δ` is exact far from the 2 ends and has the expected rate 2.
- Do not measure the stress at a clamped face. The stress there is singular in a 3D solid. Measure the values that the table gives.
- The Production series runs LE-2, LE-3, LE-4, PL-2 and BK-1.

## 3. Hand-built meshes

| Family  | Cell pattern                                                                                                                                                                                                                                                                                                                                                                                            |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TET10   | Each hex of a structured grid splits into 6 tetrahedra along one main diagonal (Kuhn split). The face diagonals agree between neighbours                                                                                                                                                                                                                                                                |
| PENTA15 | Each hex splits into 2 prisms. The triangles are on the faces normal to the prism axis, with the same diagonal in each layer                                                                                                                                                                                                                                                                            |
| PYRA13  | Each hex splits into 6 pyramids with a new node at the hex center. All the hex faces stay quadrilaterals                                                                                                                                                                                                                                                                                                |
| Mix     | A 2 × 2 pattern of hex columns: (even, even) TET10, (odd, odd) PYRA13, (even, odd) and (odd, even) PENTA15. Pyramid hexes touch prism hexes only through quadrilateral faces. Tetrahedron hexes touch prism hexes only through triangle faces with the same diagonal. The pattern is symmetric, so the 3 sphere blocks agree. The finest levels have 37.5 % TET10, 25 % PENTA15 and 37.5 % PYRA13 cells |

- The midside nodes of the quadratic cells are on the true geometry. On the sphere, the grid is a mapped block of the 1/8 shell (for example 3 blocks of a cubed-sphere patch), and the midside nodes are on the mapped surfaces.
- Each mesh goes through a check before the solve: each interior face has exactly 2 cells with the same node set, each boundary face has 1 cell, and the Jacobian determinant is positive at each quadrature point.
- The boundary faces get face ids for the supports and the loads (end faces, symmetry planes, inner and outer surfaces).
- Symmetry planes and sliding supports block only the normal displacement. `rests_on_faces` gives this two-sided constraint through the projectors. Each node of the plane is a one-node face with the face id of the plane, and `point_normals` gives the plane normal, as for a resting point. Clamps use `fixed_nodes`.
- The core loads integrate only on TRI6 faces. The validation crate adds the consistent nodal forces of the tractions on the TRI6 and QUAD8 faces itself, and then uses the linear solve path of the core (`assemble_mixed`, `projectors`, `Multigrid::new_mixed`, PCG) with a relative residual of `1e-10`. The nonlinear cases give these forces to `solve_nonlinear_external` as a dead load vector. Its step callback gives the load-response curve, the Newton iterations and the load steps. The buckling case uses `buckling::check` on the linear prestress.
- Level sizes: choose `n` for each case so that the finest level of the slowest family keeps the case inside the 1-hour budget.
- The PENTA15 and PYRA13 preconditioner (`ColumnJacobi`) joins the prism and pyramid columns into dense blocks. In the 6-pyramid hex, the base edges chain through the mesh, so one block has 35 % to 60 % of the nodes (11 GB at `n = 8` on the LE-1 bar). The prism columns of the bars go along the bar axis. Thus each case gives a level count for each family, and `results.json` gives the reason for a missing level. The linear cases run in about 200 s, the nonlinear and buckling cases in about 1350 s.

## 4. Error and rate

- Relative error: `e = |value − reference| / |reference|`.
- Mesh size: `h = (V / cells)^(1/3)`, and also the DOF count.
- Observed rate between 2 levels: `p = ln(e₁/e₂) / ln(h₁/h₂)`. The report shows each pair and the expected rate (about 2 for displacement-type values of smooth TET10 solutions, lower for stresses).
- Errors below `1e-8` are at the round-off level. They are shown as "exact" and get no rate.
- For the load-response cases, the error is at the given load points (for example the limit load, `λ = 2`, `M = 2πEI/L`), and the curve of the finest level is shown with the reference curve.

## 5. Code layout

```
validation/
  Cargo.toml          # workspace member `feather-validation`, binary, depends on feather-core
  src/main.rs         # case runner: --case <id>, --levels <k>, --family <name>, --out <file>
  src/meshes.rs       # structured grids and the 4 cell patterns, mesh checks
  src/cases/*.rs      # one file per physics: geometry, supports, loads, reference, measured value
  results.json        # committed one time
  report/             # Vue page: index.html, main.ts, components, schematics
```

- `pnpm validation` runs `cargo run --release -p feather-validation -- --out validation/results.json`.
- `results.json` has, for each case: the id, physics, parameters, reference values and curves, and for each family a note on missing levels, and for each family and level: `h`, DOF, cells, solve time, PCG iterations, Newton iterations, load steps, the measured values, the errors and the load-response curve.
- The report page imports `results.json` at build time.

## 6. Report page

| Item       | Decision                                                                                                                                                                                                                                    |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Tabs       | Overview, Linear, Plasticity, Large rotation, Large strain, Buckling, Meshes. The tab is in the URL hash                                                                                                                                    |
| Overview   | A table: case, physics, the error of the finest level and the last observed rate for each family. A short text on the method                                                                                                                |
| Case card  | Title and description, an SVG schematic (geometry, dimensions, support hatching, load arrows), the reference formula, the convergence chart, the load-response chart for nonlinear cases, the cost table                                    |
| Charts     | Hand-written SVG, in the style of `src/components/ConvergenceChart.vue`: log-log error against `h` (or DOF) with one series for each family, a slope triangle for the expected rate, a legend that switches series, a tooltip on each point |
| Cost table | DOF, cells, solve time, PCG iterations, Newton iterations and load steps for each family and level                                                                                                                                          |
| Meshes tab | SVG drawings of the cell patterns of the 4 hand-built families (exploded hex), and the cell counts of each level                                                                                                                            |
| Data table | Each chart has a table with the same values (for screen readers and for copying)                                                                                                                                                            |
| Style      | The CSS variables of `src/styles.css`. Works on a phone width                                                                                                                                                                               |

## 7. Waves

| Wave | Scope                                                                                                                                                                 |
| ---- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| VA   | `validation/` crate, the case runner, the 4 mesh families with their checks, the linear cases LE-1 to LE-4, the JSON writer. Fast unit tests for the mesh checks only |
| VB   | The nonlinear and buckling cases PL-1 to PL-3, LR-1 (or LR-2), LS-1, LS-2, BK-1, with the load-response curves                                                        |
| VC   | The Production series (STL built in code, app mesher), and the run time tuning to stay inside 1 hour                                                                  |
| VD   | The report page: Vite entry, tabs, schematics, charts, tables. Developed with a local `results.json` that is not committed                                            |
| VE   | The full run, a review of the rates (an unexpected rate is investigated, not hidden), then one commit of `validation/results.json`                                    |
