# Documentation

## Index

### Reference

- [fea-format](reference/fea-format/README.md): the published `.fea` study file specification, schema and validator
- [materials](reference/materials/README.md): the filament data and the sources of the material presets
- [result-fields](reference/result-fields.md): the result fields and their meaning
- [units](reference/units.md): the units and the frame
- [ui/layout](reference/ui/layout.md): the shared layout of the app
- [ui/part](reference/ui/part.md): the Part step
- [ui/material-print](reference/ui/material-print.md): the Material and print step
- [ui/supports-loads](reference/ui/supports-loads.md): the Supports and loads step
- [ui/solve](reference/ui/solve.md): the Solve step
- [ui/results](reference/ui/results.md): the Results step

### Architecture

- [overview](architecture/overview.md): the goals, the conventions and the parts of the system
- [geometry](architecture/geometry.md): import, faces, simplify, seams
- [mesher](architecture/mesher.md): Delaunay mesh, walls, prisms, pyramids, refinement, robustness, parallel mesh
- [solver](architecture/solver.md): linear solve, multigrid, nonlinear solve, contact, buckling, plasticity
- [materials](architecture/materials.md): the material model and the layered material
- [results](architecture/results.md): safety, slice, stress range, legends, VTU export
- [viewer](architecture/viewer.md): impostors, labels, print layers, print bed
- [app](architecture/app.md): steps, store, study files, code structure
- [platform](architecture/platform.md): worker, threads, WebAssembly, service worker
- [gpu](architecture/gpu.md): GPU element tangents and linear solves, variants, fallbacks, app rule

### Development

- [setup](development/setup.md): tools, first run, layout, hooks
- [build](development/build.md): scripts, features, SIMD, Wasm sizes, outputs, deployment
- [tests](development/tests.md): test commands and CI
- [benchmarks](development/benchmarks.md): bench harness, thread speed-up, GPU break-even points
- [performance](development/performance.md): speed with SIMD and with the GPU for each case and size
- [validation](development/validation.md): the validation cases and the report

### Design

- [0001](design/0001-plan.md): FEAther plan (Partly done)
- [0002](design/0002-mesh-delaunay.md): Volume mesh generation: bottom-up Delaunay (Done)
- [0003](design/0003-fem-linear.md): Linear elastic solve (Done)
- [0004](design/0004-p-multigrid-research.md): p-multigrid for TET10 linear elasticity in FEAther (Done)
- [0005](design/0005-simplify.md): Simplify geometry (Done)
- [0006](design/0006-seams.md): Sharp edges inside one face (Done)
- [0007](design/0007-refine.md): Refine simulation (Done)
- [0008](design/0008-safety.md): Safety factor and weak point (Done)
- [0009](design/0009-print-bed.md): Print direction on a print plate (Done)
- [0010](design/0010-supports-loads.md): Supports and loads interface (Done)
- [0011](design/0011-slice.md): Slice of the results (Done)
- [0012](design/0012-convergence.md): Convergence study (Done)
- [0013](design/0013-large-rotation.md): Large rotations (Done)
- [0014](design/0014-buckling.md): Buckling (Partly done)
- [0015](design/0015-parallel.md): Multi-core meshing and solving (Partly done)
- [0046](design/0046-optimize.md): the shape optimization with holes
- [0016](design/0016-print-layers.md): Print layers on the shaded part (Done)
- [0017](design/0017-nonlinear-material.md): Large strain and plasticity (Done)
- [0018](design/0018-solve-switches.md): Solve switches and result fields (Done)
- [0019](design/0019-ui-layout.md): UI layout plan (Done)
- [0020](design/0020-material-chart.md): Material chart and custom material (Done)
- [0021](design/0021-print-orientation.md): Full print orientation plan (Done)
- [0022](design/0022-edge-impostors.md): Edge and vertex impostors (Done)
- [0023](design/0023-stress-range.md): Stress colour range (Done)
- [0024](design/0024-wall-prisms.md): Walls as quadratic prism elements (Done)
- [0025](design/0025-wall-pyramids.md): Exact wall thickness with pyramid transitions (Done)
- [0026](design/0026-part-units.md): Part units in the viewer and the mesher (Done)
- [0027](design/0027-name.md): Name and README (Done)
- [0028](design/0028-stress-legends.md): Stress legends for walls and infill (Done)
- [0029](design/0029-plastic-solve.md): Solve with plasticity (Done)
- [0030](design/0030-mesher-robustness.md): Robust layered meshing (Done)
- [0031](design/0031-vtu-export.md): VTU export (Done)
- [0032](design/0032-landing.md): Start page (Done)
- [0033](design/0033-validation.md): Validation report (Done)
- [0034](design/0034-layered-material.md): Layered material (Done)
- [0035](design/0035-print-advice.md): Print advice (Done)
- [0036](design/0036-displacement-control.md): Displacement control (Done)
- [0038](design/0038-load-history.md): Load history (Done)
- [0039](design/0039-arc-length.md): Arc-length control (Done)
- [0043](design/0043-substeps.md): Substeps (Done)
- [0045](design/0045-reaction-forces.md): Reaction forces (Done)

## Design docs that are not done

- [0001](design/0001-plan.md): the open items of the phase plan
- [0014](design/0014-buckling.md): the nonlinear buckling solve
- [0015](design/0015-parallel.md): the stage times, the speed targets and the phone check
- [0046](design/0046-optimize.md): the shape optimization with holes

## Rules

| Folder          | Content                                                                                     |
| --------------- | ------------------------------------------------------------------------------------------- |
| `reference/`    | Exact facts for the users of the formats and the app: formats, materials, fields, units, UI |
| `architecture/` | How the system works, one doc for each subsystem. Current behaviour only, no task lists     |
| `development/`  | How to set up, build, test, measure and validate                                            |
| `design/`       | The plans and the research, with the reasons for each choice                                |

- Link, never repeat. A doc gives only what its source cannot say (the reasons, the limits, the links between the parts). For the facts, it links to the code, the tests, the `.fea` specification or the validation report.
- Write in ASD-STE100 Simplified Technical English.
- A new plan goes to `design/` with the next number, and the line `Status: Open` under its title.
- The change that finishes a plan moves its current rules to `architecture/` or `reference/`, and sets the status of the plan to `Done` or `Partly done`.
