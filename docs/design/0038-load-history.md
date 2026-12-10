# Load history

Status: Done

A nonlinear solve goes to the full load in steps. The load history keeps each converged step, and the Results step shows a force-displacement curve for each load item and a time bar that shows the part at each step. The core code is in `crates/core/src/api.rs` (`History`) and the app code is in `src/stores/history.ts`.

## 1. Data of each step

| Item       | Decision                                                                                                                                                                                                                 |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Steps      | Each converged load step of the nonlinear solve, also the unload steps to zero load of a plastic solve. The app adds a step at zero load before the first step                                                           |
| Linear     | A linear solve has one step at the full load. With the zero step, the curve is a straight line and the time bar scales the result                                                                                        |
| Unload     | Only with Permanent deformation on. A linear unload (small rotations and strains, no unilateral support) adds one step at zero load from the permanent displacement. A nonlinear unload adds each of its converged steps |
| Failure    | If the unload fails, the history stops at the step of the result                                                                                                                                                         |
| Scalars    | The load fraction, the maximum deformation, the maximum von Mises stress and the maximum plastic strain                                                                                                                  |
| Fields     | The displacement, the von Mises stress, the stress tensor, the core stress tensor and the plastic strain at all the nodes                                                                                                |
| Load items | For each core load: the mean displacement of its nodes and its force. The force is the load fraction × the load. A pressure on a part with large rotations uses the deformed area at each step                           |
| Reactions  | The exact core reaction of each displacement item at each step. The unload releases the items, thus the reaction at zero load is zero                                                                                    |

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

The time is a step index, with fractions between the steps. Between two steps, the app interpolates the scalars, the node fields and the reaction forces linearly, and calculates the safety factor again.

| Item                | At the time bar    |
| ------------------- | ------------------ |
| Fields in the view  | Move               |
| Maximum values      | Move               |
| Reaction forces     | Move               |
| Weak points         | Move               |
| Verdict, minimum SF | Stay at the result |
| Color scale         | Stays              |
| Slice               | Moves              |

The color scale of the von Mises stress, the deformation and the plastic deformation goes from 0 to the largest value over all the steps (also the unload steps) and over the full part. Thus a color has the same value at each step. `historyMaxima` in `src/viewer/result.ts` calculates these maxima one time for each history: the 3 maxima come from the scalars, and the wall and infill legends use the largest von Mises stress of each node over the steps. The cost is one pass over the node stress of all the steps. The stress scale stops at the strength, and the legend shows "≥" when the largest stress is more than the strength.

The step of the result is the last step at the load fraction of the result. With arc-length control, the steps before it can go down and up ([0039](0039-arc-length.md)). At the step of the result, the app shows the result itself. A new result moves the time bar to the step of the result.

## 4. File

Format `1.6.0` (`docs/reference/fea-format/README.md`). `results.history` in `study.json` has the scalars and the items. The node fields of step `s` are the arrays `history_<field>_<s>` in `results.vtu`. A file of version 1.3.0 or 1.4.0 has the surface values only, with zero inside: the slice then stays at the result. A file of version 1.2.0 or older opens with no history, and the Results step shows no chart.

## 5. Limits

- Between the steps, the safety factor uses the print direction of the undeformed part.
- A plastic solve with large rotations has no unload steps if its result is after a limit point (the force decreases when the displacement increases). The unload controls the force, thus it cannot go through the limit point.
- Each step keeps 17 values of 4 bytes for each node (68 bytes). A part with 32 719 nodes uses 2.2 MB for each step, 3.6 times the surface fields. 200 steps use 445 MB in the solver and again in the app.
- Ceiling: the memory and the file keep all the steps of all the nodes. `results.vtu` is one text, and a browser cannot make a text larger than approximately 500 MB. Upgrade: keep only each n-th step, or the surface fields only, if the files become too large.
