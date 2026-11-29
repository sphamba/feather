# Convergence study

After 1 or more "Refine simulation" runs (`docs/refine.md`), the Results step shows the stress at the weak point as a function of the number of tetrahedra. The user can see if the value converges or if it increases with each refinement (a stress peak at a sharp corner, `docs/safety.md` proposal F).

## 1. Data

| Item       | Decision                                                                                                                                                                                                                                                                                                               |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Entry      | `{ tets, nodes, stress, safetyFactor, at }`: `result.mesh.tetCount`, `result.mesh.nodeCount`, `minSafetyStress` (von Mises at the point of the minimum safety factor, MPa), `minSafetyFactor` and `minSafetyFactorAt`                                                                                                  |
| Study      | `study: Entry[]` in the store. A solve of the initial mesh sets `study` to its entry. A refine solve that gets to "Done" adds its entry. A stopped or failed solve adds nothing                                                                                                                                        |
| Started    | The study is started when it has 2 or more entries                                                                                                                                                                                                                                                                     |
| Weak point | Each entry uses its own weak point. If the weak point of an entry is more than 10 % of the bounding box diagonal from the point of the previous entry, the entry has `moved: true`. Ceiling: the earlier meshes are not sampled at the new point. Upgrade: sample each new result at the points of the earlier entries |
| Safety     | A change of the print direction or of the strengths does not change the stress, so the study stays. The `safetyFactor` of an entry is its value at the time of its solve. The chart shows the stress only                                                                                                              |

## 2. Chart

A custom inline SVG in a new component `src/components/ConvergenceChart.vue`, with no chart library. It shows only when the study is started.

| Item          | Decision                                                                                                                                                                                                          |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Size          | The width of the panel (read with a `ResizeObserver`), 160 px high. The SVG uses the pixel width as its `viewBox` width, so the text does not stretch                                                             |
| X axis        | `log10(tets)`. Ticks at each power of 10 in the range, plus the first and the last value if there are fewer than 2 powers of 10. Labels with a short format ("12k", "1.2M"). Axis title: "Tetrahedra (log scale)" |
| Y axis        | Stress in MPa, from 0 or a rounded minimum to a rounded maximum with 3 or 4 ticks ("nice" steps of 1, 2 or 5 × 10ⁿ). Axis title: "Stress at the weak point (MPa)"                                                 |
| Marks         | A line through the entries and a dot at each entry. The last dot is larger. An entry with `moved: true` has a hollow dot. Each dot has a `<title>` with the tetrahedra, the stress and the safety factor          |
| Colors        | The CSS variables of `src/styles.css`: `--ink` for the line and the dots, `--muted` for the labels, `--line` for the grid lines                                                                                   |
| Summary       | A line below the chart: "Change from the previous mesh: +3.2 %". Then one verdict (section 3)                                                                                                                     |
| Accessibility | `role="img"` with an `aria-label` that gives the summary, and a visually hidden table (`sr-only`) with the values of each entry                                                                                   |

- [x] `chartTicks(min, max)` and `logTicks(min, max)` are pure functions in the component script or in `src/viewer/result.ts`, with tests.

## 3. Verdict

| Condition                                                                           | Text                                                                                                             |
| ----------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| The last change is less than 5 %                                                    | "The stress converges (less than 5 % change)."                                                                   |
| 3 or more entries, the stress increases each time, and the change does not decrease | "The stress increases with each refinement. The weak point is probably a sharp corner. The real value is lower." |
| An entry has `moved: true`                                                          | "The weak point moved. Refine again to check the new point."                                                     |
| Other                                                                               | "Refine again to check the convergence."                                                                         |

## 4. Clearing and confirmation

| Item          | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Input changes | Material, print, support, load, solve, mesh, unit, orientation and simplification changes keep the result, the study and the buckling result. The next "Run simulation" uses the new values                                                                                                                                                                                                                                                      |
| Mesh          | `generateMesh` makes a new volume mesh without a dialog. It keeps the result and study. Each result keeps its own mesh for display                                                                                                                                                                                                                                                                                                               |
| Leave         | Navigation from Solve or Results to Part, Material and print, or Supports and loads clears only the study. It keeps the latest result and its buckling result. It does not stop a running solve. Navigation between Solve and Results keeps the study too                                                                                                                                                                                        |
| Dialog        | If the study is started, navigation to an earlier step opens the app dialog of section 5: "This change deletes the convergence study (N meshes).", with the buttons "Cancel" and "Delete study"                                                                                                                                                                                                                                                  |
| Cancel        | Cancel and Escape keep the current step, the result, its buckling result and the study                                                                                                                                                                                                                                                                                                                                                           |
| OK            | The app goes to the requested step and clears only the study. The result and its buckling result stay                                                                                                                                                                                                                                                                                                                                            |
| New part      | A new STL starts a new project. An import by drag and drop, the file picker or an example opens one app dialog when a step after Part is complete. The text is "All current work will be lost: the part, material edits, supports and loads, mesh, result and convergence study." Cancel keeps everything. Confirm imports the part and clears the result, the study and the buckling result. With no completed step after Part, no dialog opens |

## 5. Dialog component

| Item      | Decision                                                                                                                                                                                                                                                                                        |
| --------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Component | `src/components/AppDialog.vue`, one instance in `App.vue`. It uses the native `<dialog>` element with `showModal()`, so the focus trap, Escape and the backdrop come from the browser                                                                                                           |
| API       | `askConfirm({ title, text, confirm, cancel = 'Cancel', danger = false }): Promise<boolean>` in `src/dialog.ts`. A second call while a dialog is open waits for the first answer. The store calls `askConfirm` and does not import the component                                                 |
| Style     | The panel style of `src/styles.css`: `--panel` background, `--line` border, 12 px radius, the shadow of `.pop` in `StepTimeline.vue`, the `.btn` and `.btn.ghost` buttons. A `danger` confirm button uses `--fail`. The backdrop is `rgba(24, 33, 43, 0.35)`. Width: `min(420px, 100vw - 32px)` |
| Focus     | The cancel button gets the focus at open (the safe answer). The focus goes back to the element that had it before                                                                                                                                                                               |
| Use       | The app has no other dialogs now. All the next dialogs use `askConfirm` or this component                                                                                                                                                                                                       |

## 6. Tasks

- [x] `src/stores/project.ts`: `study`, the entries in `runSolve` and `refine`, `studyStarted`, and the confirmation and clearing in `goTo`.
- [x] `src/dialog.ts`, `src/components/AppDialog.vue` and `src/App.vue`: the dialog of section 5.
- [x] `src/components/ConvergenceChart.vue` and `src/components/steps/ResultsStep.vue`: the chart and the verdict, below the "Refine simulation" field.

## 7. Tests

- [x] Store: a solve and 2 refine solves give 3 entries with the tetrahedra and the stress. A stopped refine adds no entry. A new initial mesh solve starts a new study.
- [x] Store: with a started study, input changes and `generateMesh` keep the result and study without a dialog. Navigation between Solve and Results keeps them. Navigation to an earlier step with `askConfirm` (mocked) false keeps them. With true, it clears only the study and keeps the result and its buckling result. With 1 entry, no dialog shows and the result stays. Navigation does not stop a running solve.
- [x] Store: an STL replacement with a completed step after Part opens one dialog that warns about the loss of all current work. Cancel keeps the core and store unchanged. Confirm imports the replacement and clears the old result and study. With no completed step after Part, no dialog opens.
- [x] Dialog: `askConfirm` resolves true on the confirm button and false on Cancel and on Escape. The cancel button has the focus at open. The focus goes back after close.
- [x] Chart: `logTicks(3000, 120000)` gives 10⁴ and 10⁵. `chartTicks(0, 37)` gives 0, 10, 20, 30, 40. The verdict for 3 increasing values with an increasing change is the sharp corner text. The hollow dot shows for a moved entry.

## 8. Waves

| Wave | Content         | Files                                                                                                                                                                                                | Needs                                       |
| ---- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| CV1  | Sections 1 to 7 | `src/stores/project.ts`, `src/stores/project.spec.ts`, `src/components/ConvergenceChart.vue`, `src/components/steps/ResultsStep.vue`, `src/dialog.ts`, `src/components/AppDialog.vue`, `src/App.vue` | The orientation task (it changes the store) |
