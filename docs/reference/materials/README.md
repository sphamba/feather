# Materials

These files give the property ranges of the printed materials, with sources. Each file ends with the recommended preset values for `docs/design/0001-plan.md` section 6.1. The presets are for 100% infill and typical print settings. XY is the layer plane. Z is the print direction.

| Material | File                 | Model                                   |
| -------- | -------------------- | --------------------------------------- |
| PLA      | [pla.md](pla.md)     | Elastoplastic                           |
| ABS      | [abs.md](abs.md)     | Elastoplastic                           |
| PETG     | [petg.md](petg.md)   | Elastoplastic                           |
| Nylon    | [nylon.md](nylon.md) | Elastoplastic                           |
| PC       | [pc.md](pc.md)       | Elastoplastic                           |
| TPU 95A  | [tpu.md](tpu.md)     | Hyperelastic (compressible neo-Hookean) |

## Preset values

| Parameter         | Unit   | PLA   | ABS   | PETG  | Nylon | PC    | TPU 95A |
| ----------------- | ------ | ----- | ----- | ----- | ----- | ----- | ------- |
| density           | kg/m^3 | 1 240 | 1 040 | 1 270 | 1 040 | 1 200 | 1 220   |
| E_xy              | MPa    | 2 900 | 1 900 | 1 600 | 1 200 | 2 000 | 30      |
| E_z               | MPa    | 2 500 | 1 600 | 1 400 | 950   | 1 600 | 24      |
| nu_xy             | -      | 0.36  | 0.35  | 0.38  | 0.40  | 0.37  | 0.49    |
| nu_z              | -      | 0.36  | 0.32  | 0.38  | 0.40  | 0.33  | 0.39    |
| G_xz              | MPa    | 920   | 600   | 500   | 340   | 600   | 10      |
| yield_xy          | MPa    | 45    | 29    | 35    | 40    | 45    | 6.75    |
| yield_z           | MPa    | 24    | 20    | 25    | 22    | 28    | -       |
| hardening modulus | MPa    | 20    | 50    | 20    | 150   | 200   | 5       |
| tensile_xy        | MPa    | 45    | 31    | 38    | 42    | 52    | 25      |
| tensile_z         | MPa    | 26    | 21    | 25    | 22    | 30    | 9       |
| shear strength    | MPa    | 14    | 18    | 14    | 13    | 16    | 5       |
| mu                | MPa    | -     | -     | -     | -     | -     | 10      |
| K                 | MPa    | -     | -     | -     | -     | -     | 500     |

nu_z is nu_zx: the strain in the layer plane divided by the strain along Z, for a load along Z. The reverse ratio is nu_xz = nu_z E_xy / E_z.

The nylon values are between the dry and the conditioned values. Moisture decreases the stiffness and the strength of nylon by a large amount (refer to [nylon.md](nylon.md)).

The TPU yield and hardening values are only a low-strain numerical approximation for the optional Plasticity switch. The TPU material has no physical yield point (refer to [tpu.md](tpu.md)).
