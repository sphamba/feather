# Reaction forces

Status: Done

The Results step gets a "Show forces" checkbox. It shows the load arrows, as on the Supports step, and one reaction arrow per support item, with a chip that gives the magnitude.

## 1. Rules

| Item         | Rule                                                                                                                                                                                                                                                                                                                           |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Items        | One reaction arrow for each Fixed, Resting and Resting (can lift) support, and for each displacement item. No arrow for Contact (an internal pair)                                                                                                                                                                             |
| Value        | The force that the support applies to the part, in N, in the usage frame. The constrained part `r - P r` of the residual `r` on the nodes of the item                                                                                                                                                                          |
| Shared nodes | A node that more than one item holds gives a part of its reaction to each item. A Resting or Resting (can lift) item gets only the part along its normal at the node. The Fixed items that hold the node get equal parts of the remainder. Items of only one kind get equal parts. The sum of all arrows is the total reaction |
| Load history | The reactions of each converged step are kept. The arrows and chips follow the step slider, with the same interpolation as the other history values                                                                                                                                                                            |
| Load arrows  | The same arrows as on the Supports step. Displacement items show their reaction arrow, not the displacement glyph                                                                                                                                                                                                              |
| Position     | All arrows follow the shown deformed shape: each anchor moves by the shown displacement, at the shown deformation scale                                                                                                                                                                                                        |
| Anchor       | The point of the support region nearest to its area centroid                                                                                                                                                                                                                                                                   |
| Direction    | Along the force. The head touches the surface when the force pushes into the part, the tail touches it when the force pulls out, as for the load arrows                                                                                                                                                                        |
| Length       | One N scale for the reactions and the load items: length = 0.4 × part radius × \|R\| / max(\|R\| of all reactions, \|total\| of all load items). The longest load sample arrow keeps its length of 0.4 × radius                                                                                                                |
| Width        | Wider than the load arrows                                                                                                                                                                                                                                                                                                     |
| Chip         | The magnitude, for example "123 N", at the arrow. The tooltip gives the x, y and z components in the usage frame. The label layout of the Supports step places the chips                                                                                                                                                       |
| Checkbox     | "Show forces" in the Results display options, on by default. Not shown for a buckling or vibration mode                                                                                                                                                                                                                        |
| Saved study  | The reactions of each support item and each step are saved with the result. Minor format version bump. An older file opens without reaction arrows                                                                                                                                                                             |
| Outdated     | The arrows belong to the shown result, also when the settings are outdated                                                                                                                                                                                                                                                     |

## 2. Code

| File                                        | Change                                                                                                                                                     |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/core/src/fem/supports.rs`           | The item of each fixed, rest and lift entity. A reaction per item from the residual, with the split of shared nodes. One function for all items            |
| `crates/core/src/api.rs`                    | Input: the item index of each support entity. Output: `supportReactions` and `historySupportReactions`, 3 values per item, in the order of the input items |
| `src/core.ts`, `src/core.worker.ts`         | The new input and output fields                                                                                                                            |
| `src/stores/solve-input.ts`                 | The item index of each support entity                                                                                                                      |
| `src/stores/use-solve.ts`                   | `result.reactions` for all items: `{ id, force }` for the supports and the displacement items                                                              |
| `src/stores/history.ts`                     | The support reactions per step, interpolated like the displacement reactions                                                                               |
| `src/study.ts`, `src/stores/use-studies.ts` | Save and open the reactions. Format version bump                                                                                                           |
| `src/viewer/symbols.ts`                     | `reactionArrows()`: one anchor per item and the shared N scale. `loadArrows()` gives the load totals for the scale                                         |
| `src/viewer/viewer.ts`, shaders             | Arrow width per arrow set. Anchors moved by the shown displacement                                                                                         |
| `src/components/ViewPort.vue`               | Arrows and chips on the Results step when "Show forces" is on                                                                                              |
| `src/components/steps/ResultsStep.vue`      | The "Show forces" checkbox                                                                                                                                 |

## 3. Checks

| Check                                       | Pass                                                                                                                                                        |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Equilibrium (Rust test)                     | Cantilever with a force: the sum of the support reactions plus the load total is zero within the solve tolerance                                            |
| Shared nodes (Rust test)                    | 2 fixed faces with a common edge: the sum of the 2 reactions equals the reaction of 1 support on the same 2 faces                                           |
| Shared nodes, Resting and Fixed (Rust test) | A fixed face and a resting face with a common edge, a load with a tangential part: the resting reaction is along its normal only, and the total is the same |
| Displacement item                           | Its reaction is the same value as before the change                                                                                                         |
| History (TS test)                           | The interpolated support reactions follow the step slider                                                                                                   |
| Study (TS test)                             | Save and open keeps the reactions. An older file opens without them                                                                                         |
| Arrows (TS test)                            | One arrow per support item. The largest force gets 0.4 × radius. Contact gives no arrow                                                                     |
| App                                         | Screenshot of the bracket with "Show forces" on, deformed shape, chips placed                                                                               |
