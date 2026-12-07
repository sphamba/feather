# Layered material

Status: Done

A printed part is stiffer in the layer plane than along the print direction. The switch "Layered material (stiffer in the layer plane)" in the Material values section of the Material step selects a transversely isotropic material with its axis along the print direction `d`. The switch is on for a new study. The study file keeps it in `material.layered` (`docs/reference/fea-format/README.md` section 3.5).

When the switch is off, the solve uses the isotropic `D` from `E` and `nu` only.

## 1. Values

| Value | Field | Content                                                                                      |
| ----- | ----- | -------------------------------------------------------------------------------------------- |
| E_xy  | `E`   | Young's modulus in the layer plane                                                           |
| nu_xy | `nu`  | Poisson's ratio in the layer plane                                                           |
| E_z   | `Ez`  | Young's modulus along `d`                                                                    |
| nu_z  | `nuZ` | `nu_zx`: the strain in the layer plane divided by the strain along `d`, for a load along `d` |
| G_xz  | `Gxz` | Shear modulus in a plane that contains `d`                                                   |

The reverse ratio is `nu_xz = nu_z E_xy / E_z`. The presets are in `docs/reference/materials/README.md`.

A study file without `Ez`, `nuZ` and `Gxz` opens with the values of its preset. For `Custom`, it opens with the isotropic values `E_z = E`, `nu_z = nu` and `G_xz = E / (2 (1 + nu))`. A study file without `layered` opens with the switch off, thus its result stays valid.

## 2. Stiffness matrix

`elastic::part_d` makes `D` from the tensor form with the unit axis `n = d`:

```
C_ijkl = λ δij δkl + μT (δik δjl + δil δjk) + α (δij nk nl + ni nj δkl)
       + (μL - μT) (δik nj nl + δil nj nk + δjk ni nl + δjl ni nk) + β ni nj nk nl
```

with

```
q  = 1 - nu_xy - 2 nu_zx nu_xz
λ  = E_xy (nu_xy + nu_zx nu_xz) / ((1 + nu_xy) q)
μT = E_xy / (2 (1 + nu_xy))
μL = G_xz
α  = E_xy nu_zx / q - λ
β  = E_z (1 - nu_xy) / q - λ - 2 α - 4 μL + 2 μT
```

`D` is in the Voigt order xx, yy, zz, yz, zx, xy, with the engineering shear strains. `D` is symmetric and positive definite if `E_xy`, `E_z` and `G_xz` are more than 0, `-1 < nu_xy` and `q > 0`. The solve stops with an error if the values do not obey these conditions. For isotropic values, `D` is equal to the isotropic `D`.

All the paths use this `D`: linear, contact, refine, buckling, large rotation, and all the cell types (TET10, PENTA15, PYRA13). The reduced infill core uses `D * r^m` (`docs/design/0024-wall-prisms.md` section 2.1). With Large rotations, the axis is `d` in the reference configuration, because the Saint Venant-Kirchhoff law `S = D E` uses the reference frame.

## 3. Plasticity and Large strain

The plastic law (`docs/design/0017-nonlinear-material.md` section 3) and the neo-Hookean law (section 2) are isotropic. When Plasticity or Large strain is on, the solve uses these laws with `E_xy` and `nu_xy`, and the app shows a note below the switch. This gives a part that is too stiff along `d` by the ratio `E_xy / E_z`.

To remove this limit, use a closest point projection with the layered `D` for the plastic return, and an anisotropic hyperelastic law (for example a fibre term with the axis `d`) for Large strain.

## 4. Outdated result

When the switch is on, a change of the print direction changes `D`. Thus the result becomes outdated. When the switch is off, a change of the print direction changes only the safety factors.
