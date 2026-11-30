# Feather plan

Feather is a finite element analysis (FEA) web application for 3D printed parts. The users are enthusiasts, not engineers. The application runs fully in the browser. The user interface uses Vue. The core (mesher, solver, materials) uses Rust, compiled to WebAssembly.

## 1. Goals

- [ ] The user can analyze a part in less than 5 minutes, without FEA knowledge.
- [ ] The application answers 3 questions: "Will it break?", "Where is it weak?" and "How much does it bend?".
- [ ] The results include the effects of print direction, infill and walls.
- [ ] All computation occurs on the user's computer. The application does not send files to a server.

## 2. Phases

| #   | Phase            | Content                                                               |
| --- | ---------------- | --------------------------------------------------------------------- |
| 1   | Part             | Import the STL file, check the units, orient the part as it is in use |
| 2   | Material & print | Material preset, print direction, infill, wall thickness              |
| 3   | Supports & loads | Where the part is held, where and how much it is loaded               |
| 4   | Solve            | Automatic checks, automatic mesh, solve                               |
| 5   | Results          | Weak points, von Mises stress, deformation, summary                   |

## 3. Conventions

- [ ] Use the unit system mm, N, MPa, tonne (consistent units) in the core.
- [ ] Show mm, N, kg and MPa in the user interface. Convert kg to N with g = 9.81 m/s².
- [ ] Use a right-handed frame. In the usage frame, +Z points up and gravity points to -Z.
- [ ] Store the print direction as a unit vector in the part frame.
- [ ] Use `f64` for all computations in the core.
- [ ] Keep one shared state for the project in a Pinia store. Each phase reads and writes this state.

## 4. Architecture

- [ ] Run the Rust core in a Web Worker, so that the user interface does not freeze.
- [ ] Send progress messages (stage, percent, Newton iteration, residual) from the worker to the user interface.
- [ ] Let the user cancel a mesh or a solve operation.
- [ ] Transfer large arrays (nodes, connectivity, fields) as typed arrays, without copies where possible.
- [ ] Write the 3D viewer with WebGL2 and no external library: camera (turn, zoom, pan), shading, edges, screen-space ambient occlusion, face picking, color maps, cut plane.
- [ ] Shade the part with the color of the selected filament.
- [ ] Enable WebAssembly threads (rayon with `wasm-bindgen-rayon`). This needs `SharedArrayBuffer`, so it needs COOP/COEP headers. GitHub Pages cannot set headers, so use a service worker that adds them (`coi-serviceworker`).
- [ ] Keep a single-thread fallback if `SharedArrayBuffer` is not available.
- [ ] Estimate the memory before the solve. Stop with a clear message if the estimate is more than the WebAssembly 32-bit limit (4 GB).

Core crate modules (`crates/core/src/`):

- [ ] `stl`: STL import and repair
- [ ] `geometry`: BVH, signed distance, winding number, surface patches
- [ ] `mesh`: volume mesh generation, TET10 conversion, quality
- [ ] `fem`: shape functions, quadrature, element kernels, assembly
- [ ] `material`: constitutive models
- [ ] `solver`: Newton-Raphson, load stepping, linear solvers
- [ ] `failure`: failure index
- [ ] `api`: `wasm-bindgen` interface

## 5. Phase 1: Part

### 5.1 Import

- [ ] Accept drag-and-drop and a file selection button.
- [ ] Read binary STL and ASCII STL. Detect the format from the content, not from the extension.
- [ ] Merge duplicate vertices with a tolerance relative to the bounding box.
- [ ] Remove degenerate triangles (zero area).
- [ ] Make the triangle orientation consistent. Make the normals point outwards.
- [ ] Find open edges and non-manifold edges. Show them in the viewer.
- [ ] Find self-intersections. Show a warning.
- [ ] Reject the file if it is too damaged. Tell the user why, in simple words.
- [ ] Load the sample parts from `assets/` with one click ("Try an example").

### 5.2 Unit check

- [ ] Assume mm.
- [ ] Show the bounding box dimensions (for example "120 × 40 × 25 mm").
- [ ] Show a familiar object next to the part for scale (for example a coin).
- [ ] Let the user change the units: mm, cm, m, inch.
- [ ] Suggest a different unit if the part is very small (less than 1 mm) or very large (more than 2 m).

### 5.3 Usage orientation

- [ ] Show a ground plane and a gravity arrow (-Z).
- [ ] Let the user turn the part in 90° steps around X, Y and Z.
- [ ] Let the user click a face to put it down on the ground ("This face is at the bottom").
- [ ] Let the user turn the part freely with a gizmo (advanced).
- [ ] Store the orientation as a rotation matrix. Do not change the STL vertices.

### 5.4 Simplify geometry

- [ ] Let the user remove the features smaller than a size (short edges, thin faces, small holes). A checkbox and a slider with a square root scale. The plan is in `docs/simplify.md`.
- [ ] Find the sharp edges inside one face (a face that touches itself, an edge with a free end). The plan is in `docs/seams.md`.

## 6. Phase 2: Material & print

### 6.1 Material presets

- [ ] Make one JSON file with the material presets.
- [ ] Include PLA, PETG, ABS, PA (nylon), PC and TPU 95A.
- [ ] For each preset, store these values: density, model type (elastoplastic or hyperelastic), elastic constants in the layer plane (XY) and across layers (Z), shear modulus, yield and tensile strength in XY and Z, hardening, data source.
- [ ] Use data from tests on printed samples, not on injection-molded samples. Write the source of each value.
- [ ] Let the user make a custom material from a preset (advanced).

### 6.2 Print direction

- [x] Let the user click the face that touches the print bed. The plan is in `docs/print-bed.md`.
- [x] Show a small preview of the part on a print bed, with layer lines.
- [ ] Show the layer lines as a texture on the part in the main viewer.

### 6.3 Infill and walls

- [ ] Let the user set the infill density (5 to 100 %).
- [ ] Let the user set the wall thickness in mm. Add a helper: number of walls × line width.
- [ ] Use the same wall thickness for all outer surfaces, including the top and bottom layers.
- [ ] Show a cut view of the part with walls and infill in different colors.

### 6.4 Skin and core model

The wall-prism replacement plan is in `docs/wall-prisms.md`.

- [x] Model the walls as a skin of membrane elements (6-node triangles) on the outer surface. The skin uses the TET10 boundary face nodes, so it does not add DOFs. The plan for the linear solve is in `docs/skin.md`.
- [ ] Give the skin the wall thickness and the solid printed material, transversely isotropic about the print direction.
- [ ] Model the infill as a core of TET10 elements with a homogenized material, transversely isotropic about the print direction.
- [x] Let the core fill the full volume, also below the skin. The overlap adds infill stiffness in the wall volume only, which is small.
- [ ] Get the infill stiffness and strength from the solid values with Gibson-Ashby scaling: `E* = C · E · ρ^n`. Store `C` and `n` for each direction.
- [x] Get `C` and `n` from published test data. Write the source of each value.
- [x] Where the local thickness is less than 2 × wall thickness, the slicer prints solid walls. There, give the tetrahedra the solid material and do not add skin elements.
- [x] If the infill is 100 %, use solid tetrahedra only, with no skin.
- [x] Limit the infill to 5 % or more. A skin with no core needs shell elements with bending stiffness (later upgrade).

## 7. Phase 3: Supports & loads

### 7.1 Selection

- [x] Divide the STL surface into faces, edges and vertices (`Geometry`). Faces stop at sharp edges.
- [ ] Highlight a face, an edge or a vertex when the pointer is on it. Select it with one click. Use a pixel tolerance for edges and vertices.
- [ ] Let the user select more than one entity (Shift + click). One support or load item holds one entity type only.
- [ ] Store the selections as geometry IDs, not on the mesh, so that a new mesh keeps them.

### 7.2 Supports

- [ ] **Fixed** (faces, edges, vertices): the entity does not move (glued or clamped).
- [ ] **Resting** (one face only): the face does not move in its normal direction. It can slide. This is a bilateral approximation of contact. Contact is a later upgrade.
- [ ] If Fixed and Resting share nodes, Fixed wins.
- [ ] Show each support with an icon on the entity.

### 7.3 Loads

- [ ] Loads apply to faces only. For a force, the value is the total for all the selected faces.
- [ ] **Pressure** (kPa or MPa): along the local normal of each face. The user selects push (into the face) or pull (out of the face). Apply it as a dead load first. Follower pressure is a later upgrade.
- [ ] **Force** (N or kg): along a direction that the user selects (±X, ±Y, ±Z buttons or a vector, in the usage frame). Use kg and −Z for a hanging weight. Spread it as a uniform traction F / A along the direction.
- [ ] **Self-weight**: on or off. Use the density and the infill.
- [ ] Add the loads that are on the same face.
- [ ] Use consistent nodal forces for the 6-node triangle faces.
- [ ] Show each load with arrows. Make the arrow length relative to the force.
- [ ] Show the total force in N and in kg. For pressure, show the resultant vector.

### 7.4 Load cases

- [ ] Support one load case in the first version.
- [ ] Add more load cases later (for example "normal use" and "drop on a table"), if the users ask for them.

### 7.5 Checks

These checks use the geometry, not the mesh. The "Next" button stays disabled while a check fails. If the user is at a later phase and a check fails, the application goes back to this phase. Refer to `docs/fem_linear.md` section 4.

- [ ] The part has at least one support.
- [ ] The part has at least one load (or self-weight).
- [ ] The supports prevent all rigid-body motions. Make a 6-column matrix of the rigid-body modes, keep the rows of the constrained DOFs, and check that its rank is 6.
- [ ] If the part can move, show which motion is free (for example "The part can turn around this axis") with an animation.
- [ ] A load is not on a fixed face.

## 8. Phase 4: Solve

### 8.1 Checks

- [ ] The material and the print direction are set.
- [ ] The estimated number of DOFs, memory and time are in the limits.
- [ ] Show each check with a green tick or a red cross and a short fix.

### 8.2 Mesh (hidden by default)

- [ ] Let the user select the quality with one slider: "Quick", "Normal", "Accurate".
- [ ] Generate the mesh automatically when the user clicks "Solve".
- [ ] Show the mesh only in an "Advanced" view: element count, node count, quality histogram, wireframe.
- [ ] Keep the mesh if only the material values or the load values change.

### 8.3 Solve

- [ ] Show a progress bar with stages: mesh, assembly, load steps, Newton iterations.
- [ ] Show a live plot of the residual (advanced).
- [ ] Let the user stop the solve and see the results of the last converged load step.
- [ ] If the solve does not converge, tell the user the load at which it stopped and what this means ("The part probably fails at about 70 % of this load").
- [ ] Opt-in large rotations with a small strain, for compliant mechanisms (`docs/large-rotation.md`).
- [ ] Buckling: a linear buckling check of the result, then a nonlinear buckling solve (`docs/buckling.md`).
- [ ] Multi-core meshing and solving on desktop computers and phones, with a single-thread fallback (`docs/parallel.md`).

## 9. Phase 5: Results

### 9.1 Display

- [ ] Show the deformed shape at true scale. Add a scale slider for small deformations (1× to automatic).
- [ ] Color the part by the failure index. Green: safe. Yellow: near the limit. Red: fails.
- [ ] Show the von Mises stress (MPa) at the pointer position (probe), with the failure index and the region (wall or infill).
- [ ] Show the maximum von Mises stress and its position.
- [ ] Let the user select other fields: displacement magnitude, von Mises stress, equivalent plastic strain.
- [ ] Add a cut plane to see the stresses inside the part (walls and infill). The user moves the plane with the "Plane offset" slider and can swap the visible side. The plan is in `docs/slice.md`.
- [ ] Add a load step slider and an animation from zero load to full load.
- [ ] Show the undeformed shape as a ghost outline.

### 9.2 Summary

- [ ] Show the minimum safety factor (1 / maximum failure index) in large text. The plan for the linear solve is in `docs/safety.md`.
- [ ] Show the maximum displacement in mm and its position.
- [ ] Show the load fraction at the first yield and at failure (from the load steps).
- [ ] Show a verdict in simple words: "Strong enough", "Near the limit", "Will break".
- [ ] Tell the user the cause of the weak point: layer adhesion (Z), walls or infill.

### 9.3 Tips

- [ ] If layer adhesion causes the weak point, suggest a different print direction.
- [ ] If the infill causes the weak point, suggest more infill or thicker walls.
- [ ] Compare all 6 print directions automatically and show the best one (later milestone).

### 9.4 Export

- [ ] Export a PNG image of the view.
- [ ] Export the results as a VTU file for ParaView (advanced).

### 9.5 Refine simulation

- [x] A "Refine simulation" button at the end of the results. It makes a mesh with about 2 × the DOFs, finer where the stress changes quickly, and runs the simulation again. The plan is in `docs/refine.md`.
- [ ] After 1 or more refinements, show the stress at the weak point as a function of the number of tetrahedra (log scale). A change that clears the result asks for a confirmation first, because it deletes the study. The plan is in `docs/convergence.md`.

## 10. Core: mesh generation

### 10.1 Geometry tools

- [ ] Build a BVH of the STL triangles.
- [ ] Compute the unsigned distance to the surface with the BVH.
- [ ] Compute the inside/outside sign with the generalized winding number. This method also works on STL files with small holes.
- [ ] Estimate the local thickness at each surface point (ray cast in the opposite direction of the normal).
- [ ] Find the sharp edges and the corners (dihedral angle threshold).

### 10.2 Size field

- [ ] Make the target size from the minimum of these values:
  - [ ] Local thickness / 2 (at least two quadratic elements through thin parts)
  - [ ] Curvature radius × factor
  - [ ] Global size from the quality slider
- [ ] Limit the size gradient (each element is at most approximately 1.5× its neighbors).
- [ ] Scale the size field to stay in the DOF budget.

### 10.3 Volume mesh

- [ ] Use isosurface stuffing (Labelle and Shewchuk, 2007) on a graded octree or BCC lattice. This method gives tetrahedra with guaranteed dihedral angle limits.
- [ ] Use the signed distance as the implicit surface.
- [ ] Capture the corners and the sharp edges before the stuffing: feature nodes, octree refinement at conflicts, feature warp and edge paths. See `docs/mesh_octree.md`.
- [ ] Improve the quality with smoothing and edge/face flips. Do not let any element invert.
- [ ] Measure the quality: minimum and maximum dihedral angle, radius ratio. Reject elements below a threshold.
- [ ] Compare the mesh volume with the STL volume. Show a warning if the difference is more than 1 %.

### 10.4 Flat elements

- [ ] Do not use flat (sliver) tetrahedra. They make the stiffness matrix ill-conditioned and give incorrect stresses.
- [ ] Make thin regions with well-shaped TET10 elements, sized from the local thickness.
- [ ] Do not mesh the walls with tetrahedra. The skin membrane elements (section 6.4) model them.

### 10.5 TET10

- [ ] Add a mid-edge node on each edge (shared between neighbors).
- [ ] Move the boundary mid-edge nodes to the STL surface.
- [ ] After each move, check that the Jacobian is positive at all quadrature points. If not, move the node back.
- [ ] Tag each boundary face with its STL patch (nearest triangle), for supports and loads.
- [ ] Make one skin element on each boundary face, except in the solid regions (section 6.4).

### 10.6 Node order

- [ ] Renumber the nodes with reverse Cuthill-McKee, for better cache use.

## 11. Core: finite elements

- [ ] Implement the TET10 shape functions and their derivatives. Use the node order of `docs/fem_linear.md` section 5.
- [ ] Implement the quadrature rules for the tetrahedron and the 6-node triangle.
- [ ] Use a Total Lagrangian formulation.
- [ ] Compute the deformation gradient `F` at each quadrature point.
- [ ] Compute the internal force vector from the first Piola-Kirchhoff stress.
- [ ] Compute the tangent stiffness: material part and geometric part.
- [ ] Implement the 6-node triangle membrane element: Total Lagrangian, plane stress, constant thickness, internal force and tangent (material part and geometric part).
- [ ] Assemble a symmetric sparse matrix (CSR). Make the sparsity pattern once from the connectivity.
- [ ] Apply the supports by elimination of the constrained DOFs.
- [ ] Apply the "Resting" support with a local rotation of the DOFs to the face normal. For each "Resting" support at a node, block one direction: the average normal of its face at that node. If more than one "Resting" support is at a node, block one direction for each support.
- [ ] Parallelize the element loop with rayon (color the elements or use per-thread buffers).

## 12. Core: materials

### 12.1 Common

- [ ] Use one trait for all materials: input `F` and history, output stress, tangent and new history.
- [ ] Store the history (plastic strain, hardening variable) at each quadrature point.
- [ ] Rotate the material frame so that its axis 3 is the print direction.
- [ ] Give each material a plane-stress version for the skin. Iterate on the thickness strain so that the normal stress is zero.
- [ ] Test each material tangent against a finite-difference tangent.
- [ ] Test objectivity: a rigid rotation gives zero stress.

### 12.2 Elastoplastic (PLA, PETG, ABS, PA, PC)

- [ ] Use logarithmic (Hencky) strain in the reference frame, with additive plasticity (Miehe, Apel and Lambrecht, 2002). This method keeps the small-strain return mapping and supports anisotropy.
- [ ] Elasticity: transversely isotropic, linear in the logarithmic strain.
- [ ] Yield: Hill 1948 criterion, with the yield stresses in XY and Z.
- [ ] Hardening: linear isotropic. Use a radial return mapping.
- [ ] Use the consistent (algorithmic) tangent.
- [ ] Check that the Hill criterion gives the von Mises criterion when the XY and Z values are equal.

### 12.3 Hyperelastic (TPU)

- [ ] Use a compressible neo-Hookean model.
- [ ] Use isotropic behaviour in the first version. Use the anisotropic failure index only.

### 12.4 Infill

- [ ] Use the same models with the homogenized values from section 6.4.

## 13. Core: solver

### 13.1 Nonlinear

- [ ] Use Newton-Raphson with load stepping.
- [ ] Start with a small number of load steps. Make the step smaller if Newton does not converge. Make it larger if Newton converges quickly.
- [ ] Use a line search.
- [ ] Converge on the relative residual norm and the energy norm.
- [ ] Stop the step if an element inverts (`det F ≤ 0`) and make the step smaller.
- [ ] Save the results of each converged step for the load step slider.
- [ ] If the tangent is not positive definite (possible buckling), stop and tell the user. Arc-length control is a later upgrade.

### 13.2 Linear

- [ ] Implement a preconditioned conjugate gradient (PCG) solver.
- [ ] Start with a 3×3 block Jacobi preconditioner.
- [ ] Add an incomplete Cholesky (IC(0)) preconditioner.
- [ ] Add smoothed aggregation algebraic multigrid with the rigid-body modes as the near null space, if the PCG iteration count is too large.
- [ ] Use the last solution as the initial guess for the next Newton iteration.
- [ ] Detect negative curvature in PCG (sign of a non-positive-definite tangent).

## 14. Core: failure index

- [ ] Compute the failure index at each quadrature point, in the material frame.
- [ ] Use the Tsai-Hill criterion with the tensile strengths in XY and Z and the shear strength.
- [ ] Use the wall strengths in the skin and in the solid regions. Use the infill strengths in the core.
- [ ] Show the worse value of the skin and the core at each surface point.
- [ ] Compute the von Mises stress from the Cauchy stress.
- [ ] Extrapolate the quadrature point values to the nodes for display.
- [ ] Return the maximum value and its position.

## 15. User interface

- [ ] Show the 5 phases as a stepper. Let the user go back to a previous phase at any time.
- [ ] Mark a phase as done (tick) or incomplete (warning).
- [ ] Use simple words. Show technical terms only in the "Advanced" panels.
- [ ] Add a short help text (1 to 2 sentences) to each control.
- [ ] Support the keyboard and screen readers for all controls except the 3D view.
- [ ] Support touch for the 3D view (turn, zoom, select).
- [ ] Use a layout that works on a tablet.
- [ ] Show a disclaimer: the results are approximate, and print quality has a large effect. Do not use the results for safety-critical parts.
- [ ] Save the project (STL, settings, selections) in IndexedDB. Restore it when the user opens the application again.
- [ ] Export and import a project file.

## 16. Verification

### 16.1 Unit tests (Rust)

- [ ] STL: binary and ASCII import, vertex merge, normals.
- [ ] Shape functions: partition of unity, derivatives against finite differences.
- [ ] Quadrature: exact integration of polynomials up to the rule degree.
- [ ] Patch test: a linear displacement field gives a constant stress.
- [ ] Each material: tangent against finite differences, objectivity, uniaxial stress against the analytical solution.
- [ ] Rigid-body mode check: correct rank for fixed, partly fixed and free parts.

### 16.2 Benchmarks

- [ ] Cantilever beam: compare the tip displacement with Euler-Bernoulli theory. Show convergence when the mesh is refined.
- [ ] Thin plate (1 mm): compare 1 and 2 TET10 elements through the thickness with plate theory.
- [ ] Orthotropic bar: tension in XY and in Z gives the correct stiffness.
- [ ] Sandwich beam: compare skin and core with sandwich beam theory.
- [ ] Skin and core against fully meshed walls: on a small part, mesh the walls with tetrahedra and compare stiffness and failure index.
- [ ] Cook's membrane: large-strain neo-Hookean reference values.
- [ ] Uniaxial bar with plasticity: compare the force-displacement curve with the analytical curve.

### 16.3 End-to-end

- [ ] `assets/bracket.stl`: import, mesh, solve and results with no error.
- [ ] Mesh quality and volume tests on a set of difficult STL files (thin walls, small holes, sharp edges).
- [ ] Measure the time and the memory for 50k, 100k and 300k DOFs.
- [ ] Run the end-to-end test in CI.

## 17. Milestones

### M0: Base

- [ ] Web Worker with the WebAssembly core
- [ ] STL import and repair
- [x] User interface: 5-step timeline, step panels, project store, placeholder solve
- [ ] WebGL2 3D viewer with turn, zoom and face picking
- [ ] Phase 1 complete (unit check, usage orientation)

### M1: Linear isotropic analysis

The plan for the TET10 mesh, the linear solve and the results is in `docs/fem_linear.md`.

- [ ] Geometry tools and size field
- [ ] Volume mesh and TET10
- [ ] Linear elastic isotropic material
- [ ] Phase 3 (supports, loads) and checks
- [ ] PCG solver
- [ ] Von Mises stress display
- [ ] Benchmarks 16.2 for linear elasticity

### M2: Printed material

- [ ] Material presets
- [ ] Print direction and transversely isotropic elasticity
- [ ] Infill and walls (skin and core model)
- [ ] Failure index colors and summary

### M3: Large strain

- [ ] Total Lagrangian formulation and Newton-Raphson
- [ ] Neo-Hookean material (TPU)
- [ ] Load stepping and load step slider

### M4: Plasticity

- [ ] Logarithmic strain framework
- [ ] Hill 1948 plasticity with hardening
- [ ] Equivalent plastic strain display

### M5: Polish

- [ ] Tips and print direction comparison
- [ ] Project save and restore
- [ ] Threads, IC(0) or AMG preconditioner
- [ ] Tablet and accessibility checks

## 18. Out of scope

- Creep and time-dependent behaviour
- Contact and assemblies of more than one part
- Dynamics, impact and vibration
- Buckling analysis (eigenvalues)
- Thermal loads and warping
- Fatigue
- Shell elements with bending stiffness (needed for 0 % infill and for vase mode)
- Explicit infill geometry (each infill line as a solid)
