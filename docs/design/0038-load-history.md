# Load history

Status: Done

A nonlinear solve goes to the full load in steps. The load history keeps each converged step, and the Results step shows a force-displacement curve for each load item and a time bar that shows the part at each step. The core code is in `crates/core/src/api.rs` (`History`) and the app code is in `src/stores/history.ts`.

## 1. Data of each step

| Item       | Decision                                                                                                                                                                                       |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Steps      | Each converged load step of the nonlinear solve, also the unload steps to zero load of a plastic solve. The app adds a step at zero load before the first step                                 |
| Linear     | A linear solve has one step at the full load. With the zero step, the curve is a straight line and the time bar scales the result                                                              |
| Unload     | A linear unload (small rotations and strains, no unilateral support) adds one step at zero load from the permanent displacement. A nonlinear unload adds each of its converged steps           |
| Failure    | If the unload fails, the history stops at the step of the result                                                                                                                               |
| Scalars    | The load fraction, the maximum deformation, the maximum von Mises stress and the maximum plastic strain                                                                                        |
| Fields     | The surface displacement, the surface von Mises stress, the stress tensor and the core stress tensor at the surface nodes, and the plastic strain. The values inside the part are not kept     |
| Load items | For each core load: the mean displacement of its nodes and its force. The force is the load fraction × the load. A pressure on a part with large rotations uses the deformed area at each step |
| Reactions  | The exact core reaction of each displacement item at each step. The linear unload step has the reaction of the loaded state minus the elastic reaction                                         |

The nonlinear solver calls `on_step` with the solution of each accepted step. The step post-processes the solution with the same code as the result, so the step of the result has the same values as the result.

## 2. Curves

The app groups the core loads of one load item (a force on edges and on picked points gives more than one core load). The mean displacement of the item is the mean of its core loads, and its force is their sum. The displacement of a displacement item is the load fraction × its displacement.

| Axis | Value                                                                                            |
| ---- | ------------------------------------------------------------------------------------------------ |
| X    | The displacement in mm along the item direction                                                  |
| Y    | The force in N along the item direction. For a displacement item, the reaction force on the part |
| Dir. | The force of the item at the result. For a displacement item, its displacement at the result     |

An item with no force at the result has no curve. The curves are not in the study file. The app calculates them from the saved items.

## 3. Time bar

The time is a step index, with fractions between the steps. Between two steps, the app interpolates the scalars, the surface fields and the reaction forces linearly. It puts the surface values on the volume nodes, with zero inside the part, and calculates the safety factor again.

| Item                | At the time bar                   |
| ------------------- | --------------------------------- |
| Fields in the view  | Move                              |
| Maximum values      | Move                              |
| Reaction forces     | Move                              |
| Weak points         | Move, from the surface nodes only |
| Verdict, minimum SF | Stay at the result                |
| Color scale         | Stays at the result               |
| Slice               | Stays at the result               |

The step of the result is the last step at the load fraction of the result. With arc-length control, the steps before it can go down and up ([0039](0039-arc-length.md)). At the step of the result, the app shows the result itself. A new result moves the time bar to the step of the result.

## 4. File

Format `1.3.0` (`docs/reference/fea-format/README.md`). `results.history` in `study.json` has the scalars and the items. The surface fields of step `s` are the arrays `history_<field>_<s>` in `results.vtu`, with zero inside. A file of version 1.2.0 or older opens with no history, and the Results step shows no chart.

## 5. Limits

- Between the steps, the safety factor uses the print direction of the undeformed part.
- Between the steps, the weak points come from the surface nodes only.
- The slice shows the result, not the step of the time bar.
- A plastic solve with a displacement item and large rotations has no unload steps, because the nonlinear unload with displacement items does not converge.
- Ceiling: the file keeps all the steps of the surface fields. Upgrade: keep only each n-th step if the files become too large.
