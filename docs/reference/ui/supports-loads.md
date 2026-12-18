# Supports and loads step

Component: `src/components/steps/SupportsStep.vue`, with `src/components/controls/PickDialog.vue` for each item. The step sets where the part is held and what pushes on it.

## Pick dialog

A click on a face, an edge, a vertex or a point opens the pick dialog. The user selects **Support**, **Load** or **Displacement**, then the kind and the values. On an edge, a vertex or a point, **Load** adds a force at once, because a pressure needs a face.

A first click on a face or an edge opens the dialog on a page with two buttons. **Select face** (or **Select edge**) keeps the face or the edge as the target. **Select clicked point** makes the clicked point on the surface the target. Each button opens the **Support**, **Load** or **Displacement** page. On that page, **Back** opens the first page again, and the other button changes the target. This page does not show for a click on a vertex, for a click that adds to a selection (the modifier key or **Add more**), or for an item that exists.

| Kind               | Rule                                                                      |
| ------------------ | ------------------------------------------------------------------------- |
| Fixed              | Blocks all motion of the target.                                          |
| Resting            | Each face rests on its own rigid plane. It needs faces or picked points.  |
| Resting (can lift) | As Resting, but each face can lift off from its plane.                    |
| Contact            | Frictionless contact between two regions of the part.                     |
| Force              | In N or kg. The direction is an axis, the face normal or a custom vector. |
| Pressure           | In kPa or MPa, push or pull, normal to the face. It needs a face.         |
| Displacement       | Moves the target by a set distance in mm. The direction is as for Force.  |

The axis buttons show the sign of the force, for example **−Z**. **Flip** reverses the force.

A displacement has **Other directions**: **Free** (default) lets the target move across the direction, **Fixed** holds it. The target moves as a rigid translation. On an edge, a vertex or a point, the radius rule is the rule of a fixed support. Refer to [0036](../../design/0036-displacement-control.md).

In the 3D view, a force arrow that pushes into the surface has its head on the surface. A shear force (along the surface) or a pulling force has its tail on the surface. No arrow goes into the part.

In the 3D view, a displacement has purple arrows with one head, at true scale. Each arrow starts on the surface, and its tip is at the moved position of that point. The head is short on a short arrow, so the arrow keeps its true length. The parts of the arrows inside or behind the part show faded. With **Fixed**, a small square is at the tail of each arrow. A purple ghost shows the target at its moved position, at true scale: a transparent face, a line for an edge, or a dot for a vertex or a point. The arrows and the ghost show in this step and in the Solve step, not in the Results step. A fit of the view shows all the arrows and the ghost, also when they are far from the part.

Enter in the force, pressure or displacement value field applies the value and closes the dialog. If the value is not valid, the field shows the old value again and the dialog stays open.

Refer to [solver](../../architecture/solver.md#supports-and-loads) for the models and [viewer](../../architecture/viewer.md#symbols) for the symbols.

## Lists and checks

The substeps are Supports, Loads, Displacements and Checks. The controls are in substeps on a vertical rail (`SubStep.vue`). Refer to [0043](../../design/0043-substeps.md). Displacements shows only when there is a displacement. The step lists the supports, the loads and the displacements. A click on a row opens it, and a row with a problem shows its reason. The switch "Include the weight of the part" adds the weight from the density and the mesh volume.

The checks must all pass before the Solve step opens:

- At least one support is set.
- At least one load or displacement is set, or the weight is on.
- The supports and the displacements prevent all rigid-body motions. A displacement holds its direction, or all directions with **Fixed**. If not, the check names the free motion, and **Show the motion** animates it in the 3D view.
- No load is on a fixed face.
- Each item is valid. An entity cannot be in a fixed support and in a displacement, or in 2 displacements.

On mobile, a status chip above the drawer peek shows the check state and opens the checks.
