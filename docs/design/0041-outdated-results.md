# Outdated results

Status: Done

The user can go to all steps at all times. A change of a setting after a solve does not delete the result or the convergence study. The Solve and Results steps show that the result is outdated. A button next to the step title restores the settings of the shown result. The result and the study stay until a new solve finishes and replaces them.

## 1. Rules

| Item               | Rule                                                                                                                                                                        |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Navigation         | No dialog. A step change does not delete the study                                                                                                                          |
| Solved settings    | At the start of a solve, the app keeps a copy of all study settings (`setup()`). A finished solve or refinement makes this copy the solved settings                         |
| Outdated           | The current settings are not equal to the solved settings. All saved settings count, also the buckling and vibration switches. A change back to the solved value removes it |
| Other outdated     | A solve in progress with a shown result, or a result of an other solver version                                                                                             |
| Stepper            | Solve and Results get the state `outdated`: amber badge, text "Outdated". Red stays for failures                                                                            |
| Restore button     | Next to the title of each step while the settings are outdated. No dialog. It applies the solved settings and gives back the solved mesh. Disabled while the app is busy    |
| Safety             | The shown result keeps the safety of the solved settings. A material, infill or print direction change does not change it                                                   |
| Refine             | Disabled while outdated                                                                                                                                                     |
| Failed or stopped  | The previous result and study stay                                                                                                                                          |
| Geometry edit      | With a result, an app dialog asks to delete the result and the study. Cancel stops the edit                                                                                 |
| Saved study (.fea) | Holds the solved settings, the result and the study. No format change                                                                                                       |
| Local changes      | The current settings, when outdated, go to `localStorage` (`feather-edits-<id>`). An open applies them on top of the .fea. A delete removes them                            |
| Download, copy     | The .fea content only: solved settings, result and study                                                                                                                    |
| Study list         | The summary of the .fea content: solved settings and result. A setting change does not change it                                                                            |

## 2. Code

| File                                   | Change                                                                                                                              |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `src/stores/use-studies.ts`            | `studySetup()` as a pure function. `restoreSolved()`. The .fea gets the solved settings. Local changes in and out of `localStorage` |
| `src/stores/use-solve.ts`              | `solvedSetup` copy and `settingsChanged`. Refine stops while outdated                                                               |
| `src/stores/use-results.ts`            | No live safety update. No outdated watches. One result delete dialog                                                                |
| `src/stores/project.ts`                | `goTo` without dialog. `outdated` step state. Dialog before a geometry edit                                                         |
| `src/components/StepSection.vue`       | Restore button next to the title. Status text for Solve and Results                                                                 |
| `src/components/StepTimeline.vue`      | Amber badge for `outdated`                                                                                                          |
| `src/components/steps/ResultsStep.vue` | Refine disabled while outdated                                                                                                      |
