# Supports and loads step

Component: `src/components/steps/SupportsStep.vue`, with `src/components/PickDialog.vue` for each item. The step sets where the part is held and what pushes on it.

## Pick dialog

A click on a face, an edge, a vertex or a point opens the pick dialog. The user selects **Support** or **Load**, then the kind and the values.

| Kind               | Rule                                                                      |
| ------------------ | ------------------------------------------------------------------------- |
| Fixed              | Blocks all motion of the target.                                          |
| Resting            | The part rests on a rigid plane. It needs one face or points.             |
| Resting (can lift) | As Resting, but the part can lift off.                                    |
| Contact            | Frictionless contact between two regions of the part.                     |
| Force              | In N or kg. The direction is an axis, the face normal or a custom vector. |
| Pressure           | In kPa or MPa, push or pull, normal to the face. It needs a face.         |

Refer to [solver](../../architecture/solver.md#supports-and-loads) for the models and [0010](../../design/0010-supports-loads.md) for the symbols.

## Lists and checks

The step lists the supports and the loads. A click on a row opens it, and a row with a problem shows its reason. The switch "Include the weight of the part" adds the weight from the density and the mesh volume.

The checks must all pass before the Solve step opens:

- At least one support is set.
- At least one load is set, or the weight is on.
- The supports prevent all rigid-body motions. If not, the check names the free motion, and **Show the motion** animates it in the 3D view.
- No load is on a fixed face.
- Each item is valid.

On mobile, a status chip above the drawer peek shows the check state and opens the checks.
