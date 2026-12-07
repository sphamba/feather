# Results step

Component: `src/components/steps/ResultsStep.vue`. The step answers "Will it break?", "Where is it weak?" and "How much does it bend?". The fields are in [result fields](../result-fields.md).

| Control or text       | Rule                                                                                                                                                   |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Minimum safety factor | With the verdict of `safetyVerdict`: "Strong enough" from 2, "Near the limit" from 1, else "Will break". **Show** moves the view to the weakest point. |
| Weak points           | The number of weak point labels on the part.                                                                                                           |
| Buckling              | The first load factor and a verdict, when the buckling check ran.                                                                                      |
| Notes                 | Large rotation, large strain, yield and stopped-solve notes, and the mesh warnings.                                                                    |
| Maximum values        | Maximum deformation and maximum von Mises stress.                                                                                                      |
| Show                  | The field. **Buckling mode** selects the mode.                                                                                                         |
| Color scale           | **Continuous** or **Bands** (2 to 20 bands).                                                                                                           |
| Deformation scale     | The scale of the shown displacement.                                                                                                                   |
| Slice                 | Plane normal X, Y or Z, the plane offset in mm, and **Swap side**. Refer to [results](../../architecture/results.md#slice).                            |
| Refine simulation     | Meshes again where the error is large and solves again. After a refinement, the **Convergence study** chart shows the weak point stress.               |
| Export .vtu           | Writes the result for ParaView or PyVista. Disabled while a solve runs.                                                                                |
| Export FEAther study  | Writes the `.fea` file.                                                                                                                                |

An outdated result stays visible, and the timeline shows the Results step as failed until a new solve.
