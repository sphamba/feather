# TPU (thermoplastic polyurethane, focus on Shore 95A, also 85A and 98A)

TPU is a flexible thermoplastic elastomer. Hard urethane segments act as physical crosslinks in a soft segment matrix. Printed TPU is used for grips, seals, gaskets, hinges, sleeves, snap fits, vibration dampers and wear pads. It has large elongation and high tear and abrasion resistance. It does not yield.

## 1. Physical

| Property                                       | Value                                                                                                                                                      | Unit      | Source                                               |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ---------------------------------------------------- |
| Density (filament)                             | 1 120 to 1 250                                                                                                                                             | kg/m^3    | [1], [2], [6], [7], [8], [9], [10], [11], [12], [13] |
| Density (printed part, 100% infill)            | 1 139                                                                                                                                                      | kg/m^3    | [4]                                                  |
| Density (bulk, moulded)                        | 1 150 to 1 420                                                                                                                                             | kg/m^3    | [14], [15]                                           |
| Shore hardness                                 | 85A to 98A (filament range). 95A is the common grade.                                                                                                      | -         | [1], [2], [4], [5], [6], [7], [8]                    |
| Glass transition temperature                   | -50 to -25                                                                                                                                                 | degrees C | [4], [10], [15], [28], [32]                          |
| Melting temperature (hard segment disordering) | 144 to 235                                                                                                                                                 | degrees C | [2], [3], [4], [5], [7], [11]                        |
| Heat deflection temperature, 0.45 MPa          | 50.3 (printed) to 70                                                                                                                                       | degrees C | [5], [11]                                            |
| Heat deflection temperature, 1.8 MPa           | 78.6                                                                                                                                                       | degrees C | [1]                                                  |
| Vicat softening temperature, A                 | 101.6 to 138                                                                                                                                               | degrees C | [1], [5], [9], [12]                                  |
| Moisture absorption, 24 h                      | 0.02 to 0.22                                                                                                                                               | %         | [1], [8]                                             |
| Moisture absorption, equilibrium               | 0.82 (at 70% RH) to 1.16 (at 55% RH)                                                                                                                       | %         | [2], [6]                                             |
| Effect of moisture                             | Important. TPU is hygroscopic. Wet filament gives steam bubbles, voids and a weak part. Dry the filament at 70 degrees C for 5 to 8 hours before printing. | -         | [1], [2], [4]                                        |

Notes:

- Glass transition: Ultrafuse -25 degrees C [4], Filaflex 82A -42 degrees C [10], Elastollan 1 195 A -30 degrees C [15], Qi and Boyce approximately -40 degrees C [32], Scetta et al. -34 to -50 degrees C [28].
- Melting temperature: Ultrafuse 144 degrees C [4], Fiberlogy 160 degrees C [11], Bambu 183 and 185 degrees C [2], [3], UltiMaker 216.8 degrees C [5], Fillamentum 215 to 235 degrees C [7]. The "melting" point is the disordering temperature of the hard segments. It is not a true melting point of a semi-crystalline polymer. Thus the value changes with the hard segment content.
- The glass transition is far below room temperature. Thus printed TPU keeps its flexibility at low temperature. The service temperature is limited by creep and by the hard segment disordering, not by Tg.

## 2. Elastic

| Property                                  | Bulk (moulded)         | Printed XY             | Printed Z              | Unit | Source                                                |
| ----------------------------------------- | ---------------------- | ---------------------- | ---------------------- | ---- | ----------------------------------------------------- |
| Young's modulus, 85A                      | 12 to 20               | 12 to 24.4             | 12 to 24.4             | MPa  | [8], [16], [17]                                       |
| Young's modulus, 95A                      | 60 to 64               | 9.2 to 101.2           | 7.4 to 77.2            | MPa  | [2], [3], [4], [5], [8], [16], [17], [27], [33], [34] |
| Young's modulus, 98A                      | 150                    | 130.9 to 147.2         | 130.9 to 147.2         | MPa  | [12], [17]                                            |
| Poisson's ratio                           | 0.45 to 0.48           | 0.36 to 0.40           | No reliable data       | -    | [17], [18]                                            |
| Shear modulus G (in-plane and transverse) | Equal to mu, see below | Equal to mu, see below | Equal to mu, see below | MPa  | [20], [21], [24]                                      |
| Initial shear modulus mu (neo-Hookean)    | 2.48                   | 2.87 to 9.70           | No reliable data       | MPa  | [20], [22], [23], [24], [25]                          |
| Bulk modulus K                            | 1 250                  | 807.8                  | No reliable data       | MPa  | [25], [26]                                            |

Notes on the Young's modulus scatter. The initial slope of TPU depends on the strain window used for the measurement, because TPU is nonlinear from approximately 2% strain. Thus the printed values change by a factor of 10 between sources:

- Low values: Bambu 9.2 MPa XY and 7.8 MPa Z [2], 9.8 MPa XY and 7.4 MPa Z for the HF grade [3]. These use the first part of the curve to large strain.
- Middle values: Cheetah 26 MPa [8], Ultrafuse 48.4 MPa XY and 46.7 MPa ZX [4], UltiMaker 67 MPa XY, 67 MPa YZ and 56 MPa Z [5].
- High values: 101.2 MPa XY for UltiMaker TPU 95A and 24.4 MPa for NinjaFlex 85A, measured with digital image correlation over 0 to 9% strain [17]. Adrover-Monserrat et al. give 77.2 MPa in Z and 102.4 MPa in Y [34].
- Bulk reference: 20 MPa for Elastollan 1 185 A [16] and 60 to 64 MPa for Elastollan 1 195 A [15], [16].
- Thus a printed part is not stiffer than a moulded part. The high DIC values come from the small strain window.

Notes on Poisson's ratio and compressibility:

- Bulk TPU is almost incompressible. Digital image correlation gives 0.45 at the first load and 0.48 after some cycles [18]. The measured bulk modulus of a printed TPU 80A part in confined compression is 807.8 MPa [26]. Reyes et al. assign K = 1 250 MPa for a bulk TPU 95A [25].
- Printed TPU is more compressible than bulk TPU, because the layers contain voids. Measured values are 0.36 for NinjaFlex 85A, 0.37 and 0.38 for two 98A materials, and 0.40 for TPU 95A [17].
- The ratio E_Z / E_XY of printed TPU is 0.84 [5], 0.85 [2], 0.75 [34] and 1.00 [17]. The modulus is almost isotropic. The strength is not (see section 4).

Hyperelastic fits found in the literature:

| Model                      | Material                     | Coefficients                                                                     | Strain range of fit         | Source |
| -------------------------- | ---------------------------- | -------------------------------------------------------------------------------- | --------------------------- | ------ |
| Neo-Hookean                | NinjaFlex 85A, printed       | mu = 2.93 MPa                                                                    | 0 to 70%                    | [21]   |
| Neo-Hookean                | TPU 95A, bulk                | mu = 2.476 MPa                                                                   | Tension and compression     | [25]   |
| Mooney-Rivlin, 2 parameter | NinjaFlex 85A, printed       | C10 = 0.385 MPa, C01 = 1.47 MPa                                                  | 0 to 450%                   | [21]   |
| Mooney-Rivlin, 3 parameter | NinjaFlex 85A, printed       | C10 = -0.0803 MPa, C01 = 2.348 MPa, C11 = 0.030 7 MPa                            | Not stated, FEA used to 16% | [22]   |
| Mooney-Rivlin, 3 parameter | NinjaFlex 85A, printed       | C10 = -0.204 to -2.33 MPa, C01 = 1.64 to 5.70 MPa, C11 = 0.063 to 0.293 MPa      | Tension                     | [23]   |
| Mooney-Rivlin, 5 parameter | NinjaFlex 85A, printed       | C10 = -0.23 MPa, C01 = 2.56 MPa, C20 = 0.12 MPa, C11 = -0.56 MPa, C02 = 0.90 MPa | Not stated                  | [24]   |
| Ogden, 2 term              | NinjaFlex 85A, printed       | mu_1 = 1.13 MPa, alpha_1 = 3.11, mu_2 = -13.17 MPa, alpha_2 = -0.60              | 0 to 450%                   | [21]   |
| Ogden, 2 term              | NinjaFlex 85A, printed       | mu_1 = 5.544 MPa, alpha_1 = 2.131, mu_2 = -0.0976 MPa, alpha_2 = -9.028          | Tension to break            | [20]   |
| Ogden, 2 term              | PolyMaker TPU90 95A, printed | mu_1 = 11.514 MPa, alpha_1 = 1.457, mu_2 = -0.332 MPa, alpha_2 = -7.883          | Tension to break            | [20]   |
| Generalized Yeoh           | TPU 95A, bulk                | C10 = 1.238 MPa, C20 = 0.986 MPa, C30 = 0.158 MPa                                | Tension and compression     | [25]   |

Notes on the fits:

- The initial shear modulus follows from the coefficients: mu = 2 (C10 + C01) for Mooney-Rivlin, and mu = 1/2 sum(mu_i alpha_i) for Ogden.
- Many published Mooney-Rivlin fits have a negative C10. A negative C10 means the model is not physically valid at small strain. Use such a fit only inside its strain range. Do not use it to derive mu.
- A fit from uniaxial tension alone cannot separate C10 from C01. Thus the coefficients from a tension test are not unique.
- The printed modulus also changes with the process parameters. Gallup et al. give mu from 2.87 MPa at 225 degrees C to 6.74 MPa at 250 degrees C for the same NinjaFlex [23]. A higher nozzle temperature gives more interlayer bonding and a stiffer part.
- No published hyperelastic coefficient set for a 98A printed TPU was found. Only E and nu exist for 98A [17].

## 3. Plastic

TPU is not elastoplastic. Use a hyperelastic model, as in docs/design/0001-plan.md section 12.3. TPU has no yield point and no plastic range. The stress increases without limit up to rupture, thus a "yield strength" or a "hardening modulus" is not applicable. Unload curves do not follow the load curve (see section 5).

| Property                                | Bulk                                          | Printed XY     | Printed Z        | Unit | Source                         |
| --------------------------------------- | --------------------------------------------- | -------------- | ---------------- | ---- | ------------------------------ |
| Yield strength                          | No yield. The material is hyperelastic.       | No yield       | No yield         | MPa  | [5]                            |
| Strain at yield                         | Not applicable                                | Not applicable | Not applicable   | %    | [5]                            |
| Tangent (hardening) modulus after yield | Not applicable. Use the hyperelastic tangent. | Not applicable | Not applicable   | MPa  | -                              |
| Stress at 100% strain                   | 6 (85A) to 10 (95A to 96A)                    | 8.9 to 11.1    | 9.9              | MPa  | [1], [4], [6], [9], [14], [15] |
| Stress at 300% strain                   | 7.8 (85A) to 18 (95A to 96A)                  | 18 to 21.3     | No reliable data | MPa  | [1], [4], [6], [9], [14], [15] |
| Secant modulus at 100% strain           | No reliable data                              | 8.9            | No reliable data | MPa  | [1]                            |
| Cyclic softening                        | See section 5                                 | See section 5  | No reliable data | %    | [28], [30]                     |

Notes:

- Printed values at 100% strain: Polymaker 11.1 MPa [6], Ultrafuse 10.5 MPa XY [4], Prusament 8.9 MPa [1], Filaflex 95A 11 MPa [9]. At 300% strain: Polymaker 21.0 MPa [6], Ultrafuse 20.3 MPa XY [4], Prusament 21.3 MPa [1], Filaflex 95A 18 MPa [9].
- The slope of the stress-strain curve falls after 100% strain and then rises again (strain hardening). Thus there is no single modulus.
- UltiMaker reports no yield for the XY, YZ and Z orientations [5].

## 4. Strength and failure

| Property                                       | Bulk                        | Printed XY           | Printed Z                        | Unit   | Source                                                                           |
| ---------------------------------------------- | --------------------------- | -------------------- | -------------------------------- | ------ | -------------------------------------------------------------------------------- |
| Tensile strength                               | 23 (85A) to 55 (95A to 96A) | 23.7 to 54.3         | 6.4 to 23.2                      | MPa    | [2], [3], [4], [5], [6], [7], [8], [9], [12], [13], [14], [15], [19], [21], [23] |
| Compressive strength                           | No reliable data            | No reliable data     | No reliable data                 | MPa    | -                                                                                |
| Flexural strength                              | No reliable data            | 4.1                  | 4.3                              | MPa    | [5]                                                                              |
| Flexural modulus                               | No reliable data            | 62.6 (XY), 55.1 (YZ) | 62.6                             | MPa    | [5]                                                                              |
| Shear strength                                 | No reliable data            | No reliable data     | No reliable data                 | MPa    | -                                                                                |
| Tear strength                                  | 55 to 100                   | 90                   | 14                               | kN/m   | [4], [8], [9], [11], [14], [15]                                                  |
| Impact strength, Charpy notched, 23 degrees C  | No reliable data            | 36.0 to 125.2        | 88.7 (Bambu) to 16.8 (Ultrafuse) | kJ/m^2 | [2], [3], [4], [5]                                                               |
| Impact strength, Charpy notched, -30 degrees C | No reliable data            | 120 to 128           | 14.9                             | kJ/m^2 | [4]                                                                              |
| Elongation at break                            | 450 to 660                  | 318 to 800           | 82 to 500                        | %      | [1], [2], [3], [4], [5], [6], [7], [8], [9], [12], [19], [21]                    |

Failure:

- XY: ductile and rubbery. The specimen does not yield. It necks into a thin ligament and breaks at very large strain. Many sources report "no break" in impact and flexure [4], [9].
- Z: less ductile. The part separates between the layers. UltiMaker gives 82.3% elongation in Z at 6.4 MPa, against more than 560% in XY at 23.7 MPa [5].
- Interlayer adhesion ratio Z/XY (tensile strength): 0.27 (UltiMaker [5]), 0.28 (Ultrafuse [4]), 0.79 (Bambu [2]), 0.82 (Bambu HF [3]).
- Interlayer adhesion ratio Z/XY (tear strength): 0.16 (Ultrafuse 14 kN/m against 90 kN/m [4]).
- The modulus ratio is near 1 (see section 2). Thus the Z direction is as stiff as XY but much weaker. A FEAther failure index must show this. The Z tensile strength controls the design.
- Prusament quotes an interlayer adhesion of 9.5 MPa from an ISO 527 test [1]. This is a peel-type value and it is lower than the Z tensile strength of the other sources.

Variation: The printed values depend much more on the process than for rigid filaments, because the layer bonding controls the result. A higher nozzle temperature increases the strength. Gallup et al. show 225 to 250 degrees C changes the neo-Hookean mu by a factor of 2.3 [23]. Raster angle also matters. Bruère et al. report a tensile strength 34% lower at a 90 degrees raster than at 0/45 degrees [35]. The specimen geometry and the strain window change the reported modulus by up to a factor of 10 [17]. Moisture is critical: the filament must be dried, because water becomes steam in the nozzle. Annealing printed TPU is not recommended, because thin walls deform [2]. The tensile strength falls by 29% after 42 days in water at 80 degrees C [14]. Service temperature above approximately 50 degrees C increases creep strongly (see the HDT in section 1).

## 5. Cyclic (fatigue)

| Property                                                 | Value                                                                              | Conditions                                                                                                                                                             | Source              |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| Fatigue strength at 10^6 cycles                          | 3.35 and 3.66 (median stress amplitude), 19.6% and 33.3% (strain amplitude)        | Zero-to-tension, R = 0, 5 Hz, room temperature, XY, 0.15 mm layers, 100% infill, +/-45 degrees raster, unnotched dogbone. Material: Lubrizol Carbothane AC-4095A (95A) | [19]                |
| Fatigue strength at 10^6 cycles, porous                  | 1.12 and 1.31 (18% porosity), 0.95 and 0.98 (31% porosity)                         | Same as above, crosshatch infill                                                                                                                                       | [19]                |
| Fatigue strength at 10^7 cycles, moulded reference       | 10.25                                                                              | R = 0.1, 5 Hz, load control, TPU 80AE plate with end notches. Not printed.                                                                                             | [29]                |
| Basquin coefficients for printed TPU                     | No reliable data                                                                   | -                                                                                                                                                                      | -                   |
| Basquin coefficients for moulded TPU                     | sigma_a = 1.697 N^(-0.0935), with sigma_a in MPa                                   | R = 0.1, 5 Hz, TPU 80AE                                                                                                                                                | [29]                |
| Stress ratio R                                           | 0 (printed), 0.1 (moulded)                                                         | Tension-tension                                                                                                                                                        | [19], [29]          |
| Frequency                                                | 5                                                                                  | Hz                                                                                                                                                                     | [19], [29]          |
| Print orientation and infill                             | XY (layers parallel to the load), 100% rectilinear +/-45 degrees with 3 perimeters | -                                                                                                                                                                      | [19]                |
| Mullins effect, peak stress drop from cycle 1 to cycle 2 | 3.9 to 5.6                                                                         | FFF TPU 95A, ASTM D412 strip, 500 mm/min, 10 to 60 mm grip displacement                                                                                                | [30]                |
| Hysteresis energy, first cycle                           | 2.8 to 6.9                                                                         | Same as above, grip displacement 20 to 60 mm                                                                                                                           | [30]                |
| Permanent set after the first cycle                      | 21% to 32% of the grip displacement                                                | Same as above. 4.2, 10.1 and 19.4 mm for 20, 40 and 60 mm                                                                                                              | [30]                |
| Residual stretch after a cycle                           | Approximately one third of the maximum stretch                                     | Injection moulded TPU, step-cyclic tension                                                                                                                             | [28]                |
| Cyclic stiffening                                        | The modulus falls, then rises again above a Hencky strain of approximately 1.5     | Injection moulded TPU, 23 and 60 degrees C                                                                                                                             | [28]                |
| Self-heating                                             | Less than 5 degrees C                                                              | Injection moulded TPU, notched, 3 Hz                                                                                                                                   | [31]                |
| Stress relaxation                                        | 50% of the total in the first 2 to 5 s                                             | Bulk TPU 92A to 94A, compression                                                                                                                                       | [32]                |
| Stress relaxation, printed                               | Half of the total in 52 to 92 s, equilibrium in 2 to 6 days                        | FFF Filaflex 70A, relaxation at 70% elongation                                                                                                                         | [35]                |
| Cyclic creep (ratcheting)                                | Three stages: fast to 10^3 cycles, then a plateau, then acceleration to failure    | TPU 80AE, R = 0.1, 5 Hz                                                                                                                                                | [29]                |
| Compression set, 23 degrees C, 72 h                      | 20 to 38                                                                           | Printed and bulk 95A                                                                                                                                                   | [4], [8], [9], [15] |
| Compression set, 70 degrees C, 24 h                      | 45 to 90                                                                           | Bulk 95A                                                                                                                                                               | [4], [15]           |

Notes:

- The published S-N data for printed TPU is very scarce. The only tensile S-N curve with 10^6 cycle runouts is Miller's thesis [19]. The material is a polycarbonate-based TPU. The test is displacement controlled, so the stress falls during the test because of stress relaxation. The quoted stress is the value at the median life.
- Miller also shows that FDM samples are equal to or better than injection moulded samples in strain-life [19]. The voids do not reduce the fatigue life at 100% infill.
- Fatigue damage appears as a crack across the gage length. The fracture surface is similar to that of a moulded specimen [19].
- The endurance limit is approximately 6 to 7 MPa in maximum stress, that is 6% to 7% of the static tensile strength. This is a low ratio. Thus a static design is not safe under repeated load.
- No fatigue data for the Z orientation of printed TPU was found. No fatigue data for a 98A printed TPU was found.
- Mullins effect: the first cycle softens the material. Later cycles repeat the same path up to the maximum strain already reached [28], [30]. A large pre-strain thus changes the response of the part. This is a source of scatter between the first and the later load cycles.
- Cyclic stiffening: after the initial softening, TPU becomes stiffer again with more cycles. Scetta et al. relate this to the fragmentation of the hard domains [28]. Do not model TPU as a material that only degrades.
- Self-heating and creep: a low frequency and a low amplitude keep the self-heating small [31]. At high frequency or at a high mean stress the temperature rises, the modulus falls and creep accelerates [19], [29]. The glass transition is far below room temperature, thus the modulus is not sensitive to a small temperature change near 23 degrees C. Long term load, however, gives large creep, because TPU is a thermoplastic with physical crosslinks only.

## 6. Recommended preset values

| Parameter         | Value                                  | Unit   | Basis                                                                                                                                                       |
| ----------------- | -------------------------------------- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| density           | 1 220                                  | kg/m^3 | [2], [6], [8]                                                                                                                                               |
| model type        | hyperelastic, compressible neo-Hookean | -      | docs/design/0001-plan.md section 12.3                                                                                                                       |
| mu                | 10                                     | MPa    | Published fit for a printed 95A TPU, mu = 9.70 MPa [20]. Rounded.                                                                                           |
| K                 | 500                                    | MPa    | Below the measured 807.8 MPa of a printed 80A part [26] and the 1 250 MPa assigned to a bulk 95A [25]. Printed TPU has voids, thus it is more compressible. |
| E_xy              | 30                                     | MPa    | Derived: 3 mu.                                                                                                                                              |
| E_z               | 24                                     | MPa    | Derived: 0.8 E_xy, from the measured ratio 0.75 to 0.85 [2], [5], [34].                                                                                     |
| nu_xy             | 0.49                                   | -      | Derived from mu and K.                                                                                                                                      |
| nu_z              | 0.39                                   | -      | Derived: nu_xy E_z / E_xy, thus nu_xz = nu_xy. A larger value makes the stiffness matrix not positive definite.                                             |
| G_xz              | 10                                     | MPa    | Equal to mu for an isotropic neo-Hookean material.                                                                                                          |
| yield_xy, yield_z | 6.75                                   | MPa    | Formal 0.2 % offset intersection for the optional Plasticity switch [36]. This is a low-strain numerical approximation, not a physical yield point.         |
| hardening modulus | 5                                      | MPa    | Numerical approximation for the optional Plasticity switch, based on the low-strain curve of [36]. It is not measured plastic hardening.                    |
| tensile_xy        | 25                                     | MPa    | Low range of the printed data [5], [8], [2].                                                                                                                |
| tensile_z         | 9                                      | MPa    | Between the UltiMaker 6.4 MPa [5] and the Ultrafuse 12.2 MPa [4].                                                                                           |
| shear strength    | 5                                      | MPa    | Derived: tensile_z / sqrt(3). No measured data.                                                                                                             |

The values are conservative because mu and tensile_z come from the low half of the measured ranges, K is well below the measured bulk modulus, and the Z direction controls the shear strength.

Note on the implementation: the measured TPU is almost incompressible, with a Poisson's ratio near 0.49 in all directions. The layered material of the app (`docs/design/0034-layered-material.md`) uses nu_z = 0.39, because E_z is less than E_xy and nu_z = 0.49 gives a stiffness matrix that is not positive definite. Thus with the layered material on, a linear solve gives a TPU part that is a little more compressible across the layers than the real part. The Large strain (neo-Hookean) solve does not use E_z, nu_z and G_xz. It uses mu and K, the same in all directions.

## 7. Sources

1. Prusa Polymers, Prusament TPU 95A technical data sheet, v1.0, 2025. https://assets.prusa3d.com/media/file/69448e85-3569-4b68-a033-0fe9d36d0a61.pdf
2. Bambu Lab, TPU 95A technical data sheet V3.0 (mirror copy). https://www.machines-3d.com/images/Image/File/Fiches%20techniques/CONSOMMABLES/FILAMENTS%20BAMBU%20LAB/Bambu_TPU_95A_Technical_Data_Sheet.pdf
3. Bambu Lab, TPU 95A HF technical data sheet V1.0 (mirror copy). https://apple-tree.co.jp/wp/wp-content/themes/appletree/uploads/bambulab/datasheet/Bambu_TPU_95A_HF_TDS_EN.pdf
4. BASF Forward AM, Ultrafuse TPU 95A technical data sheet v1.0, 2021. https://forward-am.com/wp-content/uploads/2021/08/Ultrafuse_TPU-95A_TDS_EN_v1.0.pdf
5. UltiMaker, TPU 95A technical data sheet v2.01, 2025. https://um-support-files.ultimaker.com/materials/2.85mm/tds/TPU-95A/TDS-TPU95A-V2.01-250915.pdf
6. Polymaker, PolyFlex TPU95 technical data sheet V5.5, 2025. https://polymaker.com/wp-content/uploads/TDS_Polymaker_PolyFlex-TPU95_V5.5_2025_12_29_EN.pdf
7. Fillamentum, Flexfill TPU 98A technical data sheet. https://fillamentum.com/wp-content/uploads/2020/10/Technical-Data-Sheet_Flexfill-TPU-98A_26082019.pdf
8. NinjaTek, technical specifications (NinjaFlex 85A, Cheetah 95A, Armadillo 75D). https://ninjatek.com/wp-content/uploads/tech-data-metric.pdf
9. Recreus, Filaflex 95A technical data sheet, 2025. https://www.comprise.de/pdf/FILAFLEX-95A_TECHNICAL-DATA-SHEET_TDS_2025.pdf
10. Recreus, Filaflex 82A technical data sheet, 2025. https://www.comprise.de/pdf/FILAFLEX-82A_TECHNICAL-DATA-SHEET_TDS_2025.pdf
11. Fiberlogy, FiberFlex 40D technical data sheet, 2025. https://www.comprise.de/pdf/FIBERLOGY_FIBERFLEX_40D_TDS_012025.pdf
12. Formfutura, Python Flex 98A technical data sheet. https://www.formfutura.com/web/content/256621?download=true
13. eSUN, eTPU-95A technical data sheet V4.0, 2021 (injection moulded specimens). https://www.esun3d.com/media/esun/catalog/certification/product/TPU-95A/eSUN_TPU-95A_Filament_TDS_V4.0.pdf
14. BASF Polyurethanes, Elastollan 1 185 A 10 HFFR000 general product information (bulk, 86A). https://hasepm.com/wp-content/uploads/2025/08/Elastollan-1185A-TDS.pdf
15. BASF Polyurethanes, Elastollan 1 195 A 10 FC general product information (bulk, 96A / 48D). http://5.imimg.com/data5/SELLER/Doc/2024/5/419104453/CP/TT/SA/158050530/basf-tpu-elastollan-1195-a-10.pdf
16. M-Base Material Data Center, Elastollan 1 185 A (bulk modulus values). https://www.materialdatacenter.com/ms/en/Elastollan/BASF+Polyurethanes+GmbH/Elastollan%C2%AE+1185+A/65a16011/906
17. Haid D.M., Duncan O., Hart J., Foster L., "Characterisation of TPU for additive manufacturing", spinfortec 2022, pp. 85 to 89. https://monarch.qucosa.de/api/qucosa%3A80786/attachment/ATT-0/
18. Xu Y.-X., Juang J.-Y., "Measurement of Poisson's ratio of TPU by digital image correlation", Polymers 13(9):1498, 2021. https://pmc.ncbi.nlm.nih.gov/articles/PMC8125632/
19. Miller A.T., "Fatigue and Cyclic Loading of 3D Printed Soft Polymers for Orthopedic Applications", PhD thesis, Georgia Institute of Technology, 2017. https://hdl.handle.net/1853/58292
20. Smith L., MacCurdy R., "Mechanical Characterization and Constitutive Modeling of 3D Printable Soft Materials", 3D Printing and Additive Manufacturing 11(3):e1209 to e1212, 2024 (preprint). https://matterassembly.org/assets/pdf/preprints/2024_smith_modeling_softmaterials.pdf
21. Reppel T., Weinberg K., "Experimental Determination of Elastic and Rupture Properties of Printed Ninjaflex", Technische Mechanik 38(1):104 to 112, 2018. https://journals.ub.ovgu.de/techmech/article/view/564
22. Gallup C., Trabia M., O'Toole J., Fahmy A., "Predicting the Bending of 3D Printed Hyperelastic Polymer Components", Polymers 15(2):368, 2023. https://pmc.ncbi.nlm.nih.gov/articles/PMC9861503/
23. Gallup C., Trabia M., O'Toole J., Fahmy A., "Influence of FDM Process Parameters on the Constitutive Model of Hyperelastic TPU", Polymers 17(1):26, 2025. https://pmc.ncbi.nlm.nih.gov/articles/PMC11723214/
24. Mutlu R., Singh S., Tawk C., Sariyildiz E., "A 3D-Printed Soft Haptic Device with Built-in Force Sensing", Biomimetics 8(1):127, 2023. https://pmc.ncbi.nlm.nih.gov/articles/PMC10099733/
25. Reyes J., Vassiliou M.F., Konstantinidis D., "Hyperelastic characterization of a polyurethane elastomer for seismic isolation bearings", Journal of the Mechanics and Physics of Solids 186:105582, 2024. https://www.research-collection.ethz.ch/server/api/core/bitstreams/824959de-acd3-4c87-a9c5-68bb5ce8aa7d/content
26. Pires P., "Study of the Hyperelastic Behavior of TPU Structures Manufactured by FDM", MSc thesis, Instituto Superior Tecnico, Lisbon, 2023. https://fenix.tecnico.ulisboa.pt/downloadFile/3378094857519130/ResumoAlargado_PedroPires90344.pdf
27. Tüfekci M., "Thermomechanical characterization of TPU-95A lattice airless tires", Polymers 18(21):2752, 2026. https://pmc.ncbi.nlm.nih.gov/articles/PMC13765999/
28. Scetta G., Ju J., Selles N., Heuillet P., Ciccotti M., Creton C., "Strain Induced Strengthening of Soft Thermoplastic Polyurethanes Under Cyclic Deformation", Journal of Polymer Science 59:685 to 696, 2021. https://arxiv.org/abs/2104.02504
29. Wang Y., Tang C., He Y. et al., "Fatigue behaviour of a medical grade TPU under tension-tension loading", Polymers 15(4):899, 2023. https://doi.org/10.3390/polym15040899
30. Ricci M., Pagano C., Ceccacci S. et al., "Cyclic Behaviour of FFF Printed 95 Shore A TPU", Engineering Proceedings 85:18, 2025. https://doi.org/10.3390/engproc2025085018
31. Wang C., Stiller T., Hausberger A. et al., "Fatigue Behaviour of Thermoplastic Polyurethane", Lubricants 7:60, 2019. https://doi.org/10.3390/lubricants7070060
32. Qi H.J., Boyce M.C., "Stress-strain behavior of thermoplastic polyurethanes", Mechanics of Materials 36:389 to 407, 2004. https://web.mit.edu/cortiz/www/Jerry/TPU_final.pdf
33. Ursini C., Collini L., "Fused Deposition Modeling of a TPU: Mechanical Behaviour and Additive Manufacturing", Materials 14(19):5645, 2021. https://pmc.ncbi.nlm.nih.gov/articles/PMC8510261/
34. Adrover-Monserrat B. et al., "Anisotropy of FFF printed TPU", Polymer 282:126241, 2023. https://doi.org/10.1016/j.polymer.2023.126241
35. Bruère V., Lion A. et al., "Mechanical behaviour and relaxation of FFF printed Filaflex 70A", Progress in Additive Manufacturing, 2023. https://doi.org/10.1007/s40964-023-00418-7
36. Mian A. et al., "An Insight into the Characteristics of 3D Printed Polymer Materials for Orthoses Applications", Polymers 16(3):403, 2024, formal TPU 0.2 % offset intersection 6.75 MPa. https://doi.org/10.3390/polym16030403
