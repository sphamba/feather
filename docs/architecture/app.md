# App

The app is a Vue 3 single-page app with one Pinia store. The entry is `src/main.ts`, the root component is `src/App.vue`.

## Code structure

| Path                                                 | Role                                                                                                   |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `src/stores/project.ts`                              | The project store: the step rules. It joins the `use-*.ts` composables and exports the store helpers.  |
| `src/stores/use-*.ts`                                | The store state of each concern: part, print, supports and loads, mesh, solve, results, studies.       |
| `src/stores/logic/`                                  | Pure store helpers: filaments, safety factor, print advice, load history, support checks, solve input. |
| `src/components/steps/`                              | One component for each step. Refer to [reference/ui](../reference/ui/layout.md).                       |
| `src/components/app/`                                | The shared layout: timeline, step section, substeps, actions, save status, study rows.                 |
| `src/components/start/`                              | The start page.                                                                                        |
| `src/components/view/`                               | The 3D view and the axes gizmo.                                                                        |
| `src/components/charts/`, `src/components/controls/` | The charts and the small controls (segmented control, tips, icons, the pick dialog, the app dialog).   |
| `src/viewer/`                                        | The WebGL viewer. Refer to [viewer](viewer.md).                                                        |
| `src/engine/`                                        | The worker requests, the threads and the GPU rule. Refer to [platform](platform.md).                   |
| `src/study/study.ts`                                 | The `.fea` file: write, check and open.                                                                |
| `src/study/storage.ts`                               | The studies in the browser (IndexedDB and local storage).                                              |
| `src/study/vtu.ts`, `src/study/files.ts`             | The `.vtu` export, the file downloads and the example files.                                           |
| `src/model/`                                         | Pure helpers for the part mesh, the rotations and the rigid-motion check.                              |
| `src/ui/dialog.ts`, `AppDialog.vue`                  | `askConfirm` and the app dialog. The app uses no native dialog.                                        |
| `src/ui/`                                            | Other UI helpers: number text (`format.ts`), slider values, the material chart.                        |

## Steps

`STEPS` in the store has the five steps. `canGo(i)` gives the steps the user can open: Part always, the next two steps with a part, Solve when the support checks pass, and Results with a result. `stepState` gives the timeline state of each step. The solve keeps a copy of the study settings (`solvedSetup`). When the current settings are different (`settingsChanged`), Solve and Results are outdated, and `restoreSolved` applies the copy again. The result and the convergence study stay until a new solve. A geometry edit with a result asks first (`confirmResultDelete`), then deletes them.

## Store

The store keeps the inputs (part, units, material, print, supports, loads, solve switches) and the outputs (mesh, result, buckling, convergence study). The derived values (safety factor, weak points, legends) are `computed` values, so they change with the inputs and need no new solve. Refer to [results](results.md).

Each request to the core has an id. The store ignores the answer of an earlier request. Reason: the user can change the inputs while a request runs.

## Study file

`writeStudy` in `src/study/study.ts` writes the `.fea` zip with `fflate`. `exportStudy` in the store collects the state. `results.vtu` uses the writer of **Export .vtu** with the extra arrays that the restore needs. `part.vtp` holds the processed part, so the ids stay the same after an app update. `exportStudy` writes `app.version` (the version in `package.json`) and `results.solver` (the version of `crates/core`). The Vite `define` constants `__APP_VERSION__` and `__SOLVER_VERSION__` give these versions.

`readStudy` unzips the file and calls `validateStudy` of the published validator with the JSON Schema. An error stops the open and shows the first 3 errors. Warnings (extra data) do not stop the open. Then `readStudy` calls `migrate` of the validator, which applies the migration steps to an older format version. A newer minor version gives a note (`studyNote`), and the step section shows it. A newer major version stops the open. The format is in the [.fea specification](../reference/fea-format/README.md).

On open, the store sets the inputs, reads the part, the mesh and the fields, then computes the derived data with the same code as after a solve. If `results.solver` is missing or is not the current solver version, the result keeps that version in `Result.solver`, and the store marks the result as outdated. The Results step tells the user to solve again. A save keeps that version until a new solve. It shows the latest step that the state reaches and that `canGo` permits. A new solve with the same setup uses the stored mesh.

## Studies in the browser

The app keeps many studies in IndexedDB (`src/study/storage.ts`), so a page reload does not lose them.

- The `studies` store has one summary record for each study. The `files` store has the bytes of the study file. The start page list does not read the bytes.
- The local storage key `feather-open-study` has the id of the open study. A reload opens it. The start page removes the key.
- The study file has the solved settings. When the current settings are different, the local storage key `feather-edits-<id>` has them, and an open applies them on top of the file. A delete of the study removes the key.
- An import of a part, an example or a `.fea` file makes a new study.
- The app saves the open study 1 s after the last change, and at once after an import, a mesh, a solve, a refine or a buckling check. It does not save while one of these operations runs.
- Each save gets a WebP thumbnail from the viewer (`snapshot`).
- If a save fails, the app keeps the last saved bytes. The save status shows **Not saved**, the error and a **Download .fea** button. The app tries the save again after 1 s, 2 s, 4 s and so on, with a maximum of 60 s. Refer to [layout](../reference/ui/layout.md#save-status).
- A study of the old single-record format opens as a new study, and the same transaction deletes the old record.
- A study in the browser opens with `readStudy`, so the same version rules and migration steps apply as for a `.fea` file.

Refer to [0032](../design/0032-landing.md).
