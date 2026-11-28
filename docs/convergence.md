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

- [ ] `chartTicks(min, max)` and `logTicks(min, max)` are pure functions in the component script or in `src/viewer/result.ts`, with tests.

## 3. Verdict

| Condition                                                                           | Text                                                                                                             |
| ----------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| The last change is less than 5 %                                                    | "The stress converges (less than 5 % change)."                                                                   |
| 3 or more entries, the stress increases each time, and the change does not decrease | "The stress increases with each refinement. The weak point is probably a sharp corner. The real value is lower." |
| An entry has `moved: true`                                                          | "The weak point moved. Refine again to check the new point."                                                     |
| Other                                                                               | "Refine again to check the convergence."                                                                         |

## 4. Confirm

| Item    | Decision                                                                                                                                                                                                                                                     |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Changes | All the changes that clear the result now (the store watcher on the part, the unit, the orientation, the filament, the infill, the walls, the line width, the supports, the loads and the self weight), plus "Generate mesh" for a new initial mesh          |
| Dialog  | If the study is started, the native `confirm()`: "This change deletes the convergence study (N meshes). Continue?". Ceiling: the browser dialog style. Upgrade: a `<dialog>` element with the app style                                                      |
| Cancel  | The change is undone. The store keeps a snapshot of the watched values (`structuredClone` of the supports and the loads) when the study starts and after each accepted change. On cancel, the watcher writes the snapshot back and does not clear the result |
| OK      | As now: the result and the study are cleared. After this, the next changes do not ask again                                                                                                                                                                  |
| Mesh    | `generateMesh` asks before it starts. On cancel, it does nothing                                                                                                                                                                                             |

## 5. Tasks

- [ ] `src/stores/project.ts`: `study`, the entries in `runSolve` and `refine`, `studyStarted`, the guard in the clear watcher and in `generateMesh`.
- [ ] `src/components/ConvergenceChart.vue` and `src/components/steps/ResultsStep.vue`: the chart and the verdict, below the "Refine simulation" field.

## 6. Tests

- [ ] Store: a solve and 2 refine solves give 3 entries with the tetrahedra and the stress. A stopped refine adds no entry. A new initial mesh solve starts a new study.
- [ ] Store: with a started study, a change of the loads with `confirm` false restores the loads and keeps the result and the study. With `confirm` true, it clears both. With 1 entry, no dialog shows. `generateMesh` with `confirm` false does not start a mesh.
- [ ] Chart: `logTicks(3000, 120000)` gives 10⁴ and 10⁵. `chartTicks(0, 37)` gives 0, 10, 20, 30, 40. The verdict for 3 increasing values with an increasing change is the sharp corner text. The hollow dot shows for a moved entry.

## 7. Waves

| Wave | Content         | Files                                                                                                                                | Needs                                                             |
| ---- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------- |
| CV1  | Sections 1 to 6 | `src/stores/project.ts`, `src/stores/project.spec.ts`, `src/components/ConvergenceChart.vue`, `src/components/steps/ResultsStep.vue` | The orientation task (it changes the watched values of the store) |
