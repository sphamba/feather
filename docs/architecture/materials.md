# Materials

The material model gives the stiffness and the strength of a printed part from the filament values and the print settings. The values are in `MaterialValues` and `FILAMENTS` in `src/stores/logic/material.ts`. The sources of the preset values are in [reference/materials](../reference/materials/README.md).

## Walls and infill

A part has walls and an infill core. The walls use the filament values. The core uses the same values, scaled by the infill fraction `r`:

- Stiffness: `E_core = E r^n` (`core_modulus` in `crates/core/src/fem/analysis/elastic.rs`, default exponent `INFILL_MODULUS_N`).
- Strength: `S_core = min(1, C r^m) S` (`core_strength_scale`, `INFILL_STRENGTH_C`, default exponent `INFILL_STRENGTH_N`). The app uses the same law in `infillStrength`.

The two exponents are editable material values. Reason: the infill pattern changes them, and the presets give the values of a common pattern. The mesher puts the walls in their own elements (refer to [mesher](mesher.md)). At 100 % infill, the part is solid and has no wall elements.

## Layered material

A printed part is stiffer in the layer plane than across the layers. With "Layered material" on, the solid is transversely isotropic with its axis along the print direction (`Layered` and `part_d` in `elastic.rs`). The values `Ez`, `nuZ` and `Gxz` give the stiffness across the layers. A study file without these values gets the preset values. Refer to [0034](../design/0034-layered-material.md).

## Strength

The failure check uses three strengths: `strengthXY` in the layer plane, `strengthZ` across the layers and `shearZ` between the layers. Refer to [results](results.md) for the safety factor.

## Nonlinear values

`yield` and `hardening` give the plastic law of the Plasticity switch. Large strain uses a compressible neo-Hookean law from `E` and `nu`. Refer to [solver](solver.md).

## Custom material and chart

Each change to a material value copies the active values to the "Custom" slot and selects it. The Material step shows the stress-strain curve of the solid filament (`src/ui/material-chart.ts`), not of the infill core. Refer to [0020](../design/0020-material-chart.md).

## Limits

- The infill law is a fit for one pattern. It does not model the infill cells.
- The TPU plastic values are a low-strain approximation.
