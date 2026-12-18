# Result fields

The Results step shows one field at a time on the part. The list is `showFields` in `src/components/steps/ResultsStep.vue`. The legend titles are in `src/components/view/ViewPort.vue`. The `.fea` and `.vtu` array names are in the [.fea specification](fea-format/README.md).

| Field               | Legend                  | Value at a node                                                                               | Shows when                           |
| ------------------- | ----------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------ |
| Stress              | Von Mises stress (MPa)  | Von Mises stress of the 6 stress components (`stressValues` in `src/viewer/render/result.ts`) | Always                               |
| Deformation         | Deformation (mm)        | Length of the displacement vector                                                             | Always                               |
| Safety factor       | Safety factor           | `1 / FI`, with the failure index of [results](../architecture/results.md)                     | Always                               |
| Plastic deformation | Plastic deformation (%) | Equivalent plastic strain                                                                     | Plasticity is on and the part yields |
| Buckling            | Buckling mode \|φ\|     | Length of the normalized mode shape                                                           | A buckling check gave a mode         |

## Walls and infill

With an infill below 100 %, the Stress field has two legends: "Von Mises stress walls (MPa)" and "Von Mises stress infill (MPa)". The infill legend shows only when the slice is on. The two scales use the same fraction of the strength of their region. A "≥" before the top value tells that the stress is more than the strength.

## Colour scale

- **Continuous** or **Bands**. The default band count is 3 for the safety factor and 10 for the other fields.
- The **Deformation scale** multiplies the displacement of the shown shape. It does not change the values.

## Weak points

The weak points are the nodes with the smallest safety factor, at a minimum spacing. Each one has a label with its safety factor and the failure cause.
