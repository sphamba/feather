# Solver

The solve turns the mesh, the material, the supports and the loads into the nodal displacements and stresses. The entry points are `Part::solve` in `crates/core/src/api/solve.rs`, and `Part::check_buckling` and `Part::check_modal` in `crates/core/src/api/modes.rs`. The element code is in `crates/core/src/fem/`. The linear algebra is in `crates/core/src/solver/`.

## Elements

The mesh has quadratic elements: TET10 in the core, PENTA15 and PYRA13 in the walls (`tet10.rs`, `prism.rs`, `pyramid.rs`, `quadrature.rs`). Reason: quadratic elements give a good stress with few elements, and a bent wall needs no fine mesh. Refer to [0003](../design/0003-fem-linear.md), [0024](../design/0024-wall-prisms.md) and [0025](../design/0025-wall-pyramids.md).

## Supports and loads

`supports.rs` gives a 3 × 3 projector at each node that removes the blocked directions. The solver works on the projected system, so a support needs no change of the matrix layout. At a node, "Resting" puts the face normals into groups by angle (`FACE_ANGLE_DEG`) and blocks one direction for each group. Thus a node on a sharp edge inside a "Resting" face can move only along the edge. "Resting (can lift)" adds all face normals at a node into one normal, because each node has one contact state for each face. "Resting (can lift)" and "Contact" are unilateral, and `contact.rs` solves them with an active set (at most `MAX_ACTIVE_SET_STEPS` steps). "Contact" is frictionless between two regions of the part. A displacement item sets the displacement `ū` of its nodes: the solve uses `f − K ū`, then adds `ū`. A nonlinear load step does this in a linear predictor for the increment of `ū`, or it starts from the extrapolated last increment. The reaction force of each item is the sum of `r − P r` on its nodes, with `r = K u − f`. `loads.rs` gives the force and pressure vectors and the weight. Refer to [0010](../design/0010-supports-loads.md) and [0036](../design/0036-displacement-control.md).

## Linear solve

The linear system uses a block sparse matrix (3 × 3 blocks) and a projected flexible conjugate gradient (`pcg.rs`). The preconditioner is a p-multigrid (`pmg.rs`) with two levels: the quadratic mesh and the linear mesh on the corner nodes. The fine level uses a Chebyshev smoother (`chebyshev.rs`) with block Jacobi scaling. The coarse level uses a block Jacobi PCG with a loose tolerance and an iteration limit, so the outer CG must be flexible. The transfer keeps the support projectors, so the coarse level sees the same supports. Refer to [0003](../design/0003-fem-linear.md) section 17 and [0004](../design/0004-p-multigrid-research.md).

## Nonlinear solves

The Solve step has four opt-in switches. Each one selects a Total Lagrangian Newton solve with load steps (`nonlinear.rs`). Each Newton step uses the same linear solver.

| Switch              | Model                                             | Code                           | Design                                                                                          |
| ------------------- | ------------------------------------------------- | ------------------------------ | ----------------------------------------------------------------------------------------------- |
| Large rotations     | Large displacement, small strain                  | `nonlinear.rs`, `geometric.rs` | [0013](../design/0013-large-rotation.md)                                                        |
| Large strain        | Compressible neo-Hookean (`neo_hookean_point`)    | `material.rs`                  | [0017](../design/0017-nonlinear-material.md) section 2                                          |
| Follow snap-through | Large rotations with arc-length control           | `nonlinear.rs` (`ArcStep`)     | [0039](../design/0039-arc-length.md)                                                            |
| Plasticity          | J2 radial return with hardening (`radial_return`) | `material.rs`                  | [0017](../design/0017-nonlinear-material.md) section 3, [0029](../design/0029-plastic-solve.md) |

Large strain and Follow snap-through switch on Large rotations. With Plasticity, the Permanent deformation switch (on by default) adds the unload to zero load. Refer to [0018](../design/0018-solve-switches.md).

## Buckling

The buckling check is linear. `buckling.rs` builds the geometric stiffness from the static stress and solves the eigenvalue problem with LOBPCG (`lobpcg.rs`), with the p-multigrid as preconditioner. It gives the smallest load factors and their mode shapes. The nonlinear buckling solve of [0014](../design/0014-buckling.md) section 3 is not in the code.

## Modal analysis

The vibration check is linear and uses the last static solve only for the mesh and the supports. `modal.rs` assembles the consistent mass matrix and finds the lowest natural frequencies of `K φ = ω² M φ` with LOBPCG on `M φ = θ K φ`, `ω² = 1 / θ`, with the same preconditioner as the buckling check. Fixed supports hold the part. Resting supports, also Resting (can lift), hold the normal in both directions. Contacts and loads have no effect. Refer to [0037](../design/0037-modal-analysis.md).

## Threads

With the `threads` feature, the assembly, the matrix products and the smoothers use rayon. The results do not depend on the thread count. Refer to [platform](platform.md).

## Limits

- The material is isotropic, or transversely isotropic with the layered material. The plasticity and the large strain laws are isotropic (refer to [materials](materials.md)).
- The contact has no friction.
- A displacement item moves its region as a translation only. The contact ties do not include the set displacement.
- The arc-length path has no GPU linear solve and no detection of bifurcation points.
- The buckling check does not include the nonlinear effects before the buckling load.
- The vibration check has no prestress, no damping and no contact.
