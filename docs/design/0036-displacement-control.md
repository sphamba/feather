# Displacement control

Status: Done

A displacement item moves a region of the part by a set distance. The solve gives the reaction force: the force that the item applies to the part to move it by this distance.

## 1. Item

The Supports and loads step has a third category, **Displacement**, next to **Support** and **Load**. The item applies to faces, edges, vertices and picked points.

| Control          | Rule                                                                                                         |
| ---------------- | ------------------------------------------------------------------------------------------------------------ |
| Direction        | An axis, the face normal or a custom vector, as for a force.                                                 |
| Magnitude        | In mm. The default is 1 mm.                                                                                  |
| Radius           | On an edge, a vertex or a point, the region rule of a fixed support. The default is the default load radius. |
| Other directions | **Free** (default) or **Fixed**.                                                                             |

- **Free** sets only the component along the direction. The region can move freely across the direction.
- **Fixed** sets all 3 components. The other 2 components are zero.

Thus the region moves as a rigid translation. It cannot turn.

The rigid-body check counts a displacement item as a fixed support. With **Free**, the item holds only its direction. A study with displacement items and no force or pressure is valid.

These conflicts give an item error:

- An entity is in a fixed support and in a displacement item.
- An entity is in 2 displacement items.

## 2. Nodes

`resolve` in `supports.rs` gives the nodes of each item with the region rule of a fixed support. A node that is fixed, or that is in an item before it, is not in the item. Thus a fixed support wins over a displacement item, and an earlier item wins over a later item.

## 3. Linear solve

The projector `P` of a node of an item removes the set directions. With **Fixed**, these are the 3 axes. With **Free**, the item direction is the first vector of the basis, before the directions of the other supports at the node.

`ū` is the set displacement at each node (`Supports::prescribed`), and zero at the other nodes. The solve:

1. `f_eff = f − K ū`.
2. The projected PCG solves `P K P w = P f_eff` for `w`.
3. `u = w + ū`.

`f_eff` is large on the item nodes. The PCG relative tolerance is `1e-8` when a displacement item is set, the same as for the contact solve. At the default `1e-4`, the reaction force has an error of some 5 %.

## 4. Reaction force

`r = K u − f` is the reaction at each node. The reaction force of an item is the sum of the constrained part `r − P r` on its nodes (`Supports::reactions`). It is the force that the item applies to the part, in N, in the part frame. A pull along the item direction gives a positive component along the direction.

The Results step shows one line for each item: "Reaction force: X N". If the reaction force is not along the direction, the line also shows the component along the direction.

## 5. Nonlinear solves

The forces and the displacements ramp with the same load fraction. A load step from `λ₀` to `λ₁` sets `ū` to `λ₁` × the set values after the projection. After the first step, the start of a step is the last displacement plus the last increment × `(λ₁ − λ₀)` / the last step size. This start includes the region. Without this start (the first step, or a step after a cut in the first step), a linear predictor moves the region: it solves `K Δu = r − K Δū` on the free directions, with `Δū = (λ₁ − λ₀)` × the set values and the tangent `K` at the start, and adds `Δū` to `Δu`. The predictor uses the tolerance of the linear solve with displacement items. The Newton iterations start from the predictor, and their tolerance uses the residual after the predictor as the reference. Thus the region and the elements adjacent to it move together, and the step does not turn an element inside out. With the GPU f32 solve, the predictor also assembles `K` on the CPU for `K Δū`. The linear solve stays on the GPU. If a step does not converge after 5 cuts, the note does not tell about snap-through, because a peak of the reaction force does not stop a displacement-controlled path. The convergence norm adds the norm of the reactions on the constrained directions, so a study with no force has a load norm that is not zero.

With plasticity, the unload releases the items, as a tool that is removed. The reaction on each item node at the end of the load path becomes a load, and the unload decreases it to zero with the item nodes free. Thus the item region springs back, and the reaction force at zero load is zero.

The safety factor scales the forces and the displacements. The buckling check uses the static stress of the solve, thus it includes the displacements.

## 6. Study file

The format version is 1.2.0. A displacement item is in `loads` with `kind: "displacement"`, `unit: "mm"`, `vector`, `others` (`free` or `fixed`) and an optional `radius`. `results.reactions` keeps the reaction force of each item. Files of an earlier version load without a change. Refer to the [study format](../reference/fea-format/README.md).

## 7. Validation

DC-1 is the LE-2 cantilever with a displacement item on the tip face. The reaction force agrees with the beam force to 2 %. Refer to [0033](0033-validation.md).

## 8. Limits

- The item cannot turn the region.
- The vector cannot be zero.
- The contact ties do not include `ū`.
- At a node that is also in a resting support, the reaction force includes the reaction of the resting support.

## 9. View

Each displacement item has purple arrows along its direction, with one head, at true scale. Each arrow starts on the surface at a sample point, and its tip is at the sample point moved by the set displacement. Thus the tips touch the ghost. The parts of the arrows inside or behind the part show faded. With **Fixed** other directions, a small square is at the tail of each arrow.

A purple ghost shows the target moved by the set displacement at true scale: a transparent fill and a boundary line for a face, a line for an edge, a dot for a vertex or a picked point. The ghost shows the target, not the region of the radius. The ghost does not show in the Results step. Refer to [viewer](../architecture/viewer.md#symbols).
