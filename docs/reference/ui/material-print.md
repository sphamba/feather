# Material and print step

Component: `src/components/steps/MaterialStep.vue`. The step sets the filament, the infill, the print direction and the walls. Refer to [materials](../../architecture/materials.md) for the model.

| Control          | Rule                                                                                                                                                                                                        |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Filament         | Six presets and **Custom**. The preset sources are in [materials](../materials/README.md).                                                                                                                  |
| Infill           | 5 % to 100 %. The default is 20 %.                                                                                                                                                                          |
| Material values  | A section, closed on the first visit (the browser keeps its open state), with the editable values, the source of the preset and the stress-strain chart of the solid filament. A change selects **Custom**. |
| Layered material | "Layered material (stiffer in the layer plane)". Plasticity and Large strain ignore it and use the layer plane values in all directions.                                                                    |
| Print direction  | A plate view. A click on a face puts this face on the plate. The turn buttons below the view turn the part around the plate axes.                                                                           |
| Walls            | The wall count (1 to 10) times the line width (mm) gives the wall thickness. The walls include the top and bottom layers.                                                                                   |

A change of the print direction, of a strength or of the infill gives a new safety factor from the kept stress, with no new solve. With the layered material on, a change of the print direction also marks the result outdated, because the stiffness changes.
