# Solve step

Component: `src/components/steps/SolveStep.vue`. The step makes the volume mesh, sets the solve options and runs the simulation. Refer to [mesher](../../architecture/mesher.md) and [solver](../../architecture/solver.md).

| Control                      | Rule                                                                                                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Fine mesh on curved surfaces | Adds nodes on small fillets and curves.                                                                                                                            |
| Generate mesh                | Makes the mesh with its progress stage. **Run simulation** makes the mesh first if there is no mesh.                                                               |
| Show mesh lines              | Shows the element edges on the part.                                                                                                                               |
| Mesh warnings                | The mesher warnings, if any.                                                                                                                                       |
| Large rotations              | Nonlinear solve for large rotations with small strain. On and disabled when Large strain is on.                                                                    |
| Large strain                 | Neo-Hookean solve for rubber-like materials.                                                                                                                       |
| Plasticity                   | Elastoplastic solve with the yield and hardening values. The result also gives the permanent deformation.                                                          |
| Buckling                     | A linear buckling check after the static solve.                                                                                                                    |
| Cores                        | Shows only on a cross-origin isolated page. **Detect** measures the speed and selects the thread count. Refer to [platform](../../architecture/platform.md#cores). |

The three nonlinear switches each make the solve about 10 times longer. A click on a switch keeps the result, the convergence study and the buckling result. Refer to [0018](../../design/0018-solve-switches.md).

**Run simulation** is enabled when the support checks pass and no mesh or solve runs. **Stop** stops the mesh, the solve or the buckling check. A stopped mesh puts the old mesh back, or no mesh if there was none. The result does not change. A stopped refinement keeps the old mesh and the old result. A stopped nonlinear solve keeps the last converged load step.
