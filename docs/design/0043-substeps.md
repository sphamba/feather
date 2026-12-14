# Substeps

Status: Done

Each of the 5 steps has substeps. A vertical timeline (the rail) in the step panel shows them. Each substep is a fold with a title and a one-line summary. The horizontal step bar at the top does not change. All the steps use the same component, `SubStep.vue`.

## 1. Rules

| Item          | Rule                                                                                                                                                                                                                                                                                                                                                    |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Markup        | A `<details>` with a `<summary>` for each substep. A click on the summary opens or closes the body                                                                                                                                                                                                                                                      |
| Summary       | A 24 px circle with a 16 px icon, the title (bold), and a chevron on the right. The summary line (muted) is below the title. It shows also when the substep is closed                                                                                                                                                                                   |
| Rail          | A continuous 2 px vertical line through the centers of the circles, from a circle to the next circle. No line after the last substep                                                                                                                                                                                                                    |
| Geometry      | In the 430 px sidebar: the left edge of the circle at x = 14, the center and the line at x = 26, the title and the body at x = 46, the right padding 24. The step title and the lead text stay at x = 24                                                                                                                                                |
| Task state    | The step bar colors. Done: green circle (`--safe`) with a check badge, and a green line to the next substep. Problem: red badge × (`--fail`). Outdated: amber badge ! (`--warn`). Not done: dark circle (`--ink`), no badge                                                                                                                             |
| Option        | A neutral circle (`--line` border, `--muted` icon), no badge                                                                                                                                                                                                                                                                                            |
| Screen reader | The title of a task has a hidden state text, for example "Mesh, done". The badge is `aria-hidden`                                                                                                                                                                                                                                                       |
| Nested folds  | **Advanced**, **Other options**, **Material values** and **Delete small faces** stay as small folds in the substep body. The small-face mode is on only while the **Simplify** substep and its **Delete small faces** fold are both expanded. A collapse of **Simplify** sets the mode off, closes the face panel and stops face picking in the 3D view |
| Persistence   | `vFold` keeps the open state of each substep in the browser (`localStorage` key `feather-fold-<substep>`). `v-fold:open` opens a fold on the first visit. Without the argument, the fold is closed on the first visit                                                                                                                                   |
| Step titles   | The step title has no number: "Solve", not "4. Solve". The step bar gives the position                                                                                                                                                                                                                                                                  |
| Mobile        | The same tree in the drawer. No special layout                                                                                                                                                                                                                                                                                                          |

## 2. Substeps

| Step     | Substep         | First visit | Kind   | State or summary                                                                                                    |
| -------- | --------------- | ----------- | ------ | ------------------------------------------------------------------------------------------------------------------- |
| Part     | File            | Open        | Task   | Done when a part is loaded. File name and triangle count                                                            |
| Part     | Size            | Open        | Option | The size in mm, for example "80 × 40 × 30 mm"                                                                       |
| Part     | Simplify        | Closed      | Option | "Original geometry" or "Geometry edited"                                                                            |
| Part     | Orientation     | Open        | Option | "As in the file" or "Turned"                                                                                        |
| Material | Filament        | Open        | Option | The filament, and "layered" when the layered material is on. Includes **Material values**                           |
| Material | Infill          | Open        | Option | "20 %"                                                                                                              |
| Material | Walls           | Closed      | Option | "2 walls of 0.4 mm"                                                                                                 |
| Material | Print direction | Open        | Option | The axis of the layers in the use frame, for example "Layers along +Z"                                              |
| Loads    | Supports        | Open        | Task   | Done when there is a support. The support count                                                                     |
| Loads    | Loads           | Open        | Task   | Done when there is a load or the part weight. The load count. Includes the total and the part weight switch         |
| Loads    | Displacements   | Open        | Option | The displacement count                                                                                              |
| Loads    | Checks          | Open        | Task   | Done when all the checks pass, problem when one check fails. "All checks pass" or the count of the checks not done  |
| Solve    | Mesh            | Open        | Task   | Done when the volume mesh is available, problem on a mesh error. "12 408 nodes, 2 passes". Includes the mesh slice  |
| Solve    | Physics         | Closed      | Option | The physics summary, for example "Linear"                                                                           |
| Solve    | Extra checks    | Closed      | Option | The checks summary, for example "None"                                                                              |
| Solve    | Compute         | Closed      | Option | The compute summary. Red on a GPU fallback                                                                          |
| Results  | Safety          | Open        | Task   | Done when there is a result, outdated when the result is outdated or the settings changed. "SF 2.4×, strong enough" |
| Results  | Load history    | Closed      | Option | The load step count and the time, for example "12 load steps, load 100 %"                                           |
| Results  | Display         | Open        | Option | The field, the color scale and the deformation scale, for example "Stress, 8 bands, 5×"                             |
| Results  | Refine          | Closed      | Option | The node count and the node count before the refinement. Includes the convergence study                             |
| Results  | Print advice    | Closed      | Option | The advice summary                                                                                                  |
| Results  | Export          | Closed      | Option | ".vtu, FEAther study"                                                                                               |

Visibility:

- The Part substeps other than File show only when a part is loaded.
- Displacements shows only when there is a displacement. The Loads substep tells how to add one.
- Supports always shows. When there is no support, it tells how to add one.
- Load history shows only when the result has a load history. Print advice does not show when the result is outdated.
- The errors of the solve, the buckling check and the vibration check show below the rail in the Solve step.

## 3. Code

| File                             | Change                                                                 |
| -------------------------------- | ---------------------------------------------------------------------- |
| `src/components/SubStep.vue`     | The substep: the icons, the state badge, the summary line and the rail |
| `src/storage.ts`                 | `vFold` accepts the `open` argument                                    |
| `src/components/steps/*.vue`     | The substeps of each step                                              |
| `src/components/StepSection.vue` | The step title without the number                                      |
| `src/App.vue`                    | The status chip opens the Checks substep before it scrolls to it       |
| `src/styles.css`                 | The `.group` fold styles are removed                                   |

## 4. Tests

- `SubStep.spec.ts`: the badge of each task state, no badge for an option, the summary line, the open state on the first visit and the kept open state.
- `storage.spec.ts`: `v-fold:open` opens on the first visit, then the kept state applies.
- The step specs: the substep titles, the first open state and the summaries.
