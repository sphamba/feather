# Large strain and plasticity

Two opt-in solve modes next to Large rotations (`docs/large-rotation.md`):

- **Large strain**: a hyperelastic material for strains of more than about 3 %, for example TPU or a thin flexure that stretches.
- **Plasticity**: a von Mises material with linear isotropic hardening. The part can yield and keep a permanent strain.

The three switches are independent. Any combination is valid.

## 1. Combinations

The solver selects the kinematics and the material law from the switches. When Large strain is on, the solver uses the finite kinematics of Large rotations, because a large strain is not possible with the small kinematics.

| Large rotations | Large strain | Plasticity | Kinematics                           | Material law at a quadrature point                                                        |
| --------------- | ------------ | ---------- | ------------------------------------ | ----------------------------------------------------------------------------------------- |
| off             | off          | off        | Linear (no change)                   | `σ = D ε`                                                                                 |
| on              | off          | off        | Total Lagrangian (no change)         | Saint Venant-Kirchhoff, `S = D E`                                                         |
| any             | on           | off        | Total Lagrangian                     | Compressible neo-Hookean (section 2)                                                      |
| off             | off          | on         | Small strain, Newton with load steps | Radial return on `ε` (section 3)                                                          |
| on              | off          | on         | Total Lagrangian                     | Radial return on the Green-Lagrange strain `E = Ee + Ep` (small strain, large rotation)   |
| any             | on           | on         | Total Lagrangian                     | Multiplicative `F = Fe Fp`, radial return on the neo-Hookean Kirchhoff stress (section 3) |

When all switches are off, the solve is the current linear solve, bit for bit. When only Large rotations is on, the solve is the current large rotation solve, bit for bit.

## 2. Large strain

| Item             | Decision                                                                                                                                                                                                                 |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Law              | Compressible neo-Hookean with the split `W = κ/2 ((J² - 1)/2 - ln J) + μ/2 (tr b̄ - 3)`, `b̄ = J^(-2/3) F Fᵀ`. `μ` and `κ` come from the region modulus (core, wall) and `ν`. At a small strain it gives the linear result |
| Stress           | Kirchhoff `τ = κ/2 (J² - 1) I + μ dev b̄`. The element uses `S = F⁻¹ τ F⁻ᵀ` and the consistent material tangent in the total Lagrangian form. The Cauchy stress `τ / J` goes to the post-processing                       |
| Membrane (walls) | The same 3D law. A local Newton solves the thickness stretch so that the normal stress is zero (plane stress). The wall modulus `E - E_core` of `docs/skin.md` section 6 stays                                           |
| Strain note      | The Results step note "The strain is large. The material model is not accurate at this strain." does not show when Large strain is on                                                                                    |
| Ceiling          | One neo-Hookean term. For TPU above about 100 % stretch, the stiffening is not correct. Upgrade: a Mooney-Rivlin or Ogden law with the TPU curve                                                                         |

## 3. Plasticity

| Item             | Decision                                                                                                                                                                                                                                                                                                                 |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Law              | Von Mises yield `f = q - (σy + H ε̄p)` with linear isotropic hardening, associative flow, radial return with the consistent tangent. One shared return function for all the plastic rows of section 1                                                                                                                     |
| Finite strain    | Simo's model: the trial `b̄e` from the committed `Cp⁻¹`, radial return on `dev τ`, the volume part stays elastic. The return function is the same as for the small strain                                                                                                                                                 |
| Material data    | Each material in `src/stores/project.ts` gets `yield` (MPa) and `hardening` (MPa) with a source. The yield stress for the layer direction is not separate: the yield uses `strengthXY / strengthZ` of the layer rule only in the failure check. Ceiling: isotropic yield. Upgrade: a Hill yield with the layer direction |
| Regions          | The core yield is `σy · core_strength_scale(infill)`. The wall membrane yield is `σy (1 - E_core/E)`, because the post-processing scales the wall stress by `E / (E - E_core)`                                                                                                                                           |
| History          | At each TET10 and TRI6 quadrature point: the plastic strain (or `Cp⁻¹`) and `ε̄p`. A Newton iteration starts from the last converged load step. A converged load step stores the new history. A halved step restores it                                                                                                   |
| Load steps       | Plasticity uses the load steps and the Newton loop of the large rotation solve, also with the small kinematics. The load is monotonic, so there is no unload step. Ceiling: no load cycles. Upgrade: a load-unload option for the permanent set                                                                          |
| Results          | A new field "Plastic strain" (`ε̄p` at the nodes). The Results step shows "The part yields. The permanent strain is up to N %." when `ε̄p > 0`. The failure index and its cause do not change                                                                                                                              |
| Membrane (walls) | The same 3D return with a local Newton on the thickness strain for plane stress                                                                                                                                                                                                                                          |

## 4. Scope of the code

| Item                                                              | Place                                                                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Material laws (neo-Hookean, return mapping, plane-stress wrapper) | A new `crates/core/src/fem/material.rs`. A point function `(kinematics, law, history) -> (stress, tangent, history)`                                                                                                                                                                                                                                                                      |
| Element internal force and tangent                                | `fem/nonlinear.rs` calls the point function. The Saint Venant-Kirchhoff path stays as it is                                                                                                                                                                                                                                                                                               |
| Small kinematics with plasticity                                  | `fem/nonlinear.rs` with `F = I` in the `B` matrix and no geometric stiffness                                                                                                                                                                                                                                                                                                              |
| Flags                                                             | `api.rs`: `largeStrain` and `plasticity` next to `largeRotation`. The result gets the plastic strain field                                                                                                                                                                                                                                                                                |
| Store and UI                                                      | `src/stores/project.ts`: `largeStrain` and `plasticity` use the shared setter. A switch keeps the result, the convergence study and the buckling result. The next "Run simulation" uses its value. `SolveStep.vue`: two switches below Large rotations. When Large strain is on, the Large rotations switch shows on and disabled, with the hint "Large strain includes large rotations." |
| Buckling                                                          | No change. Buckling stays linear                                                                                                                                                                                                                                                                                                                                                          |

## 5. Tests

Large strain (LS):

1. A strain of 0.1 % gives the Saint Venant-Kirchhoff result within 0.5 %.
2. A rigid rotation of 90° gives zero stress.
3. Uniaxial stretch of a bar to 100 %: the force agrees with the analytic neo-Hookean force within 1 %.
4. Tangent check against a finite difference within 1e-5 for TET10 and TRI6.
5. Large strain alone and Large strain with Large rotations give the same result.
6. All switches off, and Large rotations only, give the current results bit for bit.
7. The same result for 1, 2, 4 and 8 threads.

Plasticity (PL):

1. A bar in tension past the yield: the stress and the strain agree with `σy + E H/(E + H) (ε - σy/E)` within 0.5 % (small kinematics).
2. The return function: the consistent tangent agrees with a finite difference within 1e-5. The Newton iterations converge quadratically.
3. A very high yield stress gives the elastic result of the same kinematics.
4. A bar in tension to 50 % with Large strain: the Kirchhoff stress and the logarithmic strain agree with the hardening curve within 1 %.
5. A rigid rotation of 90° after a yield step does not change `ε̄p` or the stress invariants (Large rotations on).
6. A cantilever for each of the 8 combinations of section 1 solves and converges.
7. A halved load step restores the history.
8. The same result for 1, 2, 4 and 8 threads.
9. Store: each switch keeps the result and study without a dialog. The plastic strain field and note show.

## 6. Waves

| Wave | Content                                                                                                | Needs |
| ---- | ------------------------------------------------------------------------------------------------------ | ----- |
| LS   | Section 2, the `material.rs` point function, the `largeStrain` flag, the switch, tests LS 1 to 7       | None  |
| PL   | Section 3, the plastic rows of section 1, the material data, the plastic strain field, tests PL 1 to 9 | LS    |
