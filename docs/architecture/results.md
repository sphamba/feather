# Results

The core returns the displacement and the 6 stress components at each node. The app computes all other result values from them. Reason: a change of the print direction or of a strength gives new results with no new solve. The field list is in [result fields](../reference/result-fields.md).

## Safety factor

`updateSafety` in `src/stores/logic/safety.ts` gives a failure index at each node, from the stress, the print direction and the three strengths (refer to [materials](materials.md)). The material index uses the von Mises stress over `strengthXY`. The layer index uses the normal and shear stress on the layer plane. Core nodes use the infill strengths. The safety factor is `1 / max FI`. The node with the largest index gives the cause text. `findWeakPoints` gives the other weak points, with a minimum spacing. Refer to [0008](../design/0008-safety.md) section 2.

The safety factor is a linear check. It does not tell how a crack grows.

## Print advice

`printOptions` in `src/stores/logic/advice.ts` estimates the least infill and a print direction that give the target safety factor, from the current stresses. It examines the current direction and the directions that put a large flat face on the plate. The Results step shows the best option and 3 other options, each with **Apply**. Refer to [0035](../design/0035-print-advice.md).

## Stress colours

The stress colour scale stops at the strength, so a stress above the strength shows the top colour and the legend shows "≥". With walls and infill, `stressScaleTops` in `src/viewer/render/result.ts` gives one scale for each region with the same fraction `k` of its strength. Thus the same colour gives the same usage in the walls and in the infill. The infill legend shows only with the slice. With a load history, the scale tops use the largest values over all the steps, and the slice does not change them. Refer to [0023](../design/0023-stress-range.md) and [0028](../design/0028-stress-legends.md).

## Slice

The slice cuts the result with a plane normal to X, Y or Z in the usage frame. `src/viewer/slice/slice.ts` (`sliceCap`) colours the cut face with the element values. Refer to [0011](../design/0011-slice.md).

## Refine and convergence

"Refine simulation" meshes again where the error estimate is large (refer to [mesher](mesher.md)). After one or more refinements, the Results step shows the weak point stress as a function of the element count. A stress that increases at each refinement shows a sharp corner. Refer to [0007](../design/0007-refine.md) and [0012](../design/0012-convergence.md).

## Buckling

The buckling check gives the load factors and the mode shapes (refer to [solver](solver.md)). The Results step shows each mode as a field. Refer to [0014](../design/0014-buckling.md).

## VTU export

`resultVtu` in `src/study/vtu.ts` writes the result as a VTK XML unstructured grid in mm and MPa. The `.fea` file uses the same writer. ParaView and PyVista can open it. The arrays and the region codes are in the [.fea specification](../reference/fea-format/README.md). Refer to [0031](../design/0031-vtu-export.md).
