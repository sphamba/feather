# PLA (polylactic acid)

PLA is a thermoplastic polyester made from plant starch or sugar. It is the usual filament for FDM printing of models, prototypes and light-load parts. It is stiff and strong in the layer plane, but it is brittle and it has a low glass transition temperature.

## 1. Physical

| Property                                | Value                                                                                                                                                                  | Unit      | Source                  |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ----------------------- |
| Density (filament)                      | 1 230 to 1 240                                                                                                                                                         | kg/m^3    | [1], [2], [4], [6]      |
| Density (bulk resin)                    | 1 240                                                                                                                                                                  | kg/m^3    | [1]                     |
| Glass transition temperature            | 55 (bulk) to 61 (printed)                                                                                                                                              | degrees C | [1], [2], [3], [4], [5] |
| Melting temperature                     | 145 to 160 (bulk resin, DSC)                                                                                                                                           | degrees C | [1], [3], [4], [5]      |
| Heat deflection temperature, 1.8 MPa    | 54 to 58                                                                                                                                                               | degrees C | [2], [3], [4]           |
| Heat deflection temperature, 0.45 MPa   | 55 to 60                                                                                                                                                               | degrees C | [1], [2], [3], [4], [5] |
| Moisture absorption, 24 h, 23 degrees C | 0.13                                                                                                                                                                   | %         | [2]                     |
| Moisture absorption, saturation         | 0.51                                                                                                                                                                   | %         | [3]                     |
| Effect of moisture                      | Moderate. Printed parts from filament stored 3 months at room conditions lose 24 to 36 % of the tensile strength. Wet filament also gives bubbles and a rough surface. | -         | [11]                    |

Notes:

- A printed part is almost amorphous. The crystallinity is below 3 % [19]. Thus the melting temperature applies to the resin, not to the printed part.
- NatureWorks gives a drying limit of 0.025 % water for the resin, because water decreases the viscosity [1].
- The glass transition temperature is low. A part in a hot car can soften and creep. Crystalline resin grades reach a heat deflection temperature of 144 degrees C at 0.45 MPa, but no printing process makes a part that crystalline.

## 2. Elastic

| Property                          | Bulk (moulded)   | Printed XY       | Printed Z        | Unit | Source                       |
| --------------------------------- | ---------------- | ---------------- | ---------------- | ---- | ---------------------------- |
| Young's modulus                   | 3 500 to 3 600   | 2 300 to 3 430   | 2 060 to 3 070   | MPa  | [1], [2], [3], [4], [5], [7] |
| Poisson's ratio                   | No reliable data | 0.36 to 0.38     | No reliable data | -    | [8]                          |
| Shear modulus, in-plane G_xy      | No reliable data | No reliable data | -                | MPa  | -                            |
| Shear modulus, transverse G_xz    | No reliable data | -                | No reliable data | MPa  | -                            |
| Compressive modulus (90 % infill) | No reliable data | 1 446            | No reliable data | MPa  | [8]                          |

Notes:

- Printed XY modulus: Prusament 2 300 MPa [2], Bambu PLA Basic 2 580 MPa [4], Ultimaker 3 250 MPa [5], Polymaker PolyLite 3 427 MPa [3], Megersa et al. 3 260 MPa [7].
- Printed Z modulus: Bambu 2 060 MPa [4], Megersa et al. 2 320 MPa [7], Polymaker 3 065 MPa [3], Ultimaker 3 071 MPa [5].
- The modulus decreases only 12 to 40 % in Z. The large decrease is in strength, not in stiffness.
- Poisson's ratio 0.36 to 0.38 was measured with a longitudinal and a transverse extensometer on 90 % infill specimens with a 45 degree raster [8].
- The compressive modulus is approximately 60 % of the tensile modulus on the same specimens [8].

## 3. Plastic

| Property                                  | Bulk                 | Printed XY                                       | Printed Z                  | Unit | Source                       |
| ----------------------------------------- | -------------------- | ------------------------------------------------ | -------------------------- | ---- | ---------------------------- |
| Yield strength (peak stress of the curve) | 60 (ASTM D882, film) | 42 to 53                                         | 24 to 41                   | MPa  | [1], [2], [3], [5], [7], [8] |
| Strain at yield                           | No reliable data     | 1.9 to 3.4                                       | No yield                   | %    | [2], [5], [8]                |
| Tangent (hardening) modulus               | Softens after yield  | Softens after yield (stress drop after the peak) | No plastic range (brittle) | MPa  | [1], [7]                     |
| Elongation at break                       | 6                    | 4.1 to 7.8                                       | 1.8 to 2.6                 | %    | [1], [2], [3], [5], [6], [8] |

Notes:

- Ultimaker reports no yield point for the upright (Z) specimens. The part breaks in the elastic range [5].
- Megersa et al. show that flat specimens have a stress drop after the maximum and large plastic strain. Upright specimens fail abruptly after a linear elastic range [7].
- Bambu reports a higher elongation (12.2 % in XY, 7.5 % in Z) because the specimens were annealed for 8 h at 55 degrees C before the test [4].
- Printed XY yield: 41.7 MPa [7], 51 ± 3 MPa [2], 52.5 ± 0.9 MPa [5]. The 30.8 MPa of Pastor-Artigues et al. is a 90 % infill specimen with a 45 degree raster, so it is not a solid value [8].

## 4. Strength and failure

| Property                                               | Bulk                  | Printed XY                   | Printed Z        | Unit   | Source                                  |
| ------------------------------------------------------ | --------------------- | ---------------------------- | ---------------- | ------ | --------------------------------------- |
| Tensile strength                                       | 53 (at break)         | 35 to 53                     | 19 to 41         | MPa    | [1], [2], [3], [4], [5], [6], [7]       |
| Compressive strength (90 % infill)                     | No reliable data      | 38.9                         | No reliable data | MPa    | [8]                                     |
| Flexural strength                                      | 83                    | 62 to 101                    | 52 to 59         | MPa    | [1], [2], [3], [4], [5], [6], [8], [10] |
| Flexural modulus                                       | 3 800                 | 2 640 to 3 230               | 2 370 to 2 740   | MPa    | [1], [2], [3], [4], [5], [6], [8]       |
| Shear strength, in-plane (ASTM D5379)                  | No reliable data      | 36                           | No reliable data | MPa    | [9]                                     |
| Shear strength, interlayer                             | -                     | -                            | No reliable data | MPa    | -                                       |
| Interlayer adhesion (tensile method of Prusa Polymers) | -                     | -                            | 17 ± 3           | MPa    | [2]                                     |
| Impact strength, notched                               | 1.6 (Izod, ASTM D256) | 3.3 to 7.9 (Charpy, ISO 179) | 2.5 (Izod)       | kJ/m^2 | [1], [3], [4], [5], [6]                 |
| Elongation at break                                    | 6                     | 4.1 to 7.8                   | 1.8 to 2.6       | %      | [1], [2], [3], [5], [6], [8]            |

Failure:

- XY: ductile, but the plastic range is short. The specimen yields, the stress falls, and the part breaks at 45 to 56 MPa [5], [7].
- Z: brittle. The part breaks between the layers with no yield [5], [7].
- Interlayer adhesion ratio Z/XY (tensile strength): 0.37 [7], 0.58 [6], 0.73 [5], 0.77 [3], 0.89 [4]. The Bambu value of 0.89 is high because of the anneal.
- PLA is notch sensitive. It has a low notched impact strength in all directions [3], [4], [5].
- Prusa Polymers reports a higher strength for the "vertical xz" direction than for the horizontal direction [2]. Its interlayer adhesion is 17 MPa. Thus the vertical xz specimen is probably an on-edge specimen, and this file does not use it as the Z value.
- The in-plane shear strength of 36 MPa is an Iosipescu (ASTM D5379) value at a raster angle of 45 degrees, compiled in a review [9]. It is not an interlayer value.

Variation: The printed values change with the print settings. The nozzle temperature is the main control of the interlayer bond. In a flexural test, specimens with a 90 degree raster go from 52.9 MPa at 210 degrees C to 62.2 MPa at 240 degrees C, while specimens with a 0 degree raster do not change [10]. The infill pattern and the infill density change the strength more than the layer height. Heat treatment does not give a large increase. An anneal at 55 degrees C for 8 h gives 6 % more tensile strength, and an anneal at 100 degrees C for 90 min gives 13 % more [16]. A short anneal at 60 to 120 degrees C makes PLA brittle [16].

Note on variants: PLA+ is PLA with an impact modifier and other additives. Its data sheet values are in the same range as PLA. The XY tensile strength is 53.3 MPa, the Z tensile strength is 31.2 MPa, and the notched impact strength is 5.5 kJ/m^2 in XY and 2.5 kJ/m^2 in Z [6]. PLA-CF contains short carbon fibres. The fibres increase the stiffness and decrease the elongation at break. The fibres do not increase the interlayer bond, so the Z strength stays low. No reliable data sheet with XY and Z values was found for PLA-CF.

## 5. Cyclic (fatigue)

| Property                                | Value                                                   | Conditions                                                   | Source           |
| --------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------------ | ---------------- |
| Fatigue strength at 2x10^6 cycles       | 0.10 x tensile strength (approximately 5 MPa at 50 MPa) | P_S = 90 %, R = -1 to 0.3, 10 Hz, axial, 100 % infill, flat  | [12]             |
| Endurance limit from earlier data sets  | 3.4 to 11.0 MPa maximum stress at 2x10^6 cycles         | P_S = 50 %, R = -1 or R = 0, axial                           | [12]             |
| Basquin coefficients (sigma_f', b)      | 374 MPa, -0.224                                         | R = -1, 50 Hz, rotating bending, 99 % infill, XY, 10 to 35 N | [13]             |
| Basquin exponent b of the design curve  | -0.182 (inverse slope k = 5.5)                          | R = -1 to 0.3, 10 Hz, axial, 100 % infill, flat              | [12]             |
| Basquin exponent b at other frequencies | -0.42 at 10 Hz, -0.23 at 20 Hz, -0.28 at 30 Hz          | Rotating bending, 100 % infill                               | [14]             |
| Stress ratio R                          | -1, -0.5, 0, 0.3                                        | Tension-compression and tension-tension                      | [12]             |
| Frequency                               | 2 to 50                                                 | Hz                                                           | [12], [13], [16] |
| Cycles at 22.3 MPa maximum stress       | 85 000 (mean)                                           | R = -1, 50 Hz, 99 % infill, XY                               | [13]             |
| Cycles at 44.5 MPa maximum stress       | 14 400 (mean)                                           | Same as above                                                | [13]             |
| Cycles at 77.9 MPa maximum stress       | 444 (mean)                                              | Same as above                                                | [13]             |
| Run-out                                 | 1.5x10^6 at 5 MPa                                       | Rotating bending, 50 % infill, horizontal                    | [15]             |
| Self-heating                            | No reliable data                                        | -                                                            | -                |
| Creep rupture at 15 MPa                 | 1.2 to 2.2 h at 25 degrees C                            | ASTM D2990, flat, 10 to 100 % infill                         | [17]             |

Notes:

- The scatter of the fatigue life of printed PLA is large. The same print settings give lives from 10^3 to 10^6 cycles [15].
- The S-N slope changes with the frequency [14]. Do not use one Basquin fit for all frequencies.
- PLA has a glass transition temperature near 60 degrees C, and its modulus falls by a factor of 900 between the glassy and the rubbery state [18]. Self-heating during a test can thus move the specimen above the glass transition temperature. No measurement for neat PLA was found.
- Creep is the limiting behaviour. A constant stress of 15 MPa, approximately 30 % of the tensile strength, breaks a printed specimen in 1.2 to 2.2 h at room temperature [17]. Thus do not use PLA for a part with a permanent load near the glass transition temperature.
- Heat treatment at 55 degrees C for 8 h increases the mean life by 25 % and decreases the log scatter by 24 % [16]. A short anneal at 60 to 120 degrees C decreases the life [16].

## 6. Recommended preset values

| Parameter         | Value | Unit   | Basis                                                    |
| ----------------- | ----- | ------ | -------------------------------------------------------- |
| density           | 1 240 | kg/m^3 | [1], [2]                                                 |
| E_xy              | 2 900 | MPa    | Middle of the data sheet range [2], [3], [4], [5], [7]   |
| E_z               | 2 500 | MPa    | Low middle of the printed Z range [3], [4], [7]          |
| nu_xy             | 0.36  | -      | Measured low value [8]                                   |
| nu_z              | 0.36  | -      | [8] (no Z data)                                          |
| G_xz              | 920   | MPa    | Derived: E_z / (2 (1 + nu))                              |
| yield_xy          | 45    | MPa    | Rounded measured 0.2 % offset value 45.3 [20]            |
| yield_z           | 24    | MPa    | Below the printed Z tensile strength [3], [5], [6]       |
| hardening modulus | 20    | MPa    | Engineering choice: PLA softens after the yield peak     |
| tensile_xy        | 45    | MPa    | Low half of the printed XY range [2], [3], [5], [7]      |
| tensile_z         | 26    | MPa    | Low middle of the printed Z range [4], [5], [6], [7]     |
| shear strength    | 14    | MPa    | Derived: yield_z / sqrt(3). No measured interlayer data. |

The values are conservative because they use the low half of the data sheet ranges, the weak Z direction controls the shear value, the hardening is almost zero, and the printed Z direction has no yield point, so the model must fail early.

## 7. Sources

1. NatureWorks, Ingeo Biopolymer 4043D technical data sheet, 3D printing monofilament grade. https://www.eumakers.com/pub/media/technical_sheets/EUMAKERS_TDS_PLA_Filament_DataSheet.pdf
2. Prusa Polymers, Prusament PLA technical data sheet v1.1. https://prusament.com/wp-content/uploads/2022/10/PLA_Prusament_TDS_2021_10_EN.pdf
3. Polymaker, PolyLite PLA technical data sheet V5.4, 2024. https://assets.spoolscout.com/tds-sds/polymaker/tds/polymaker-pla-polylite-tds-v5.4-2024-11.pdf
4. Bambu Lab, PLA Basic technical data sheet V3.0. https://wiki.bambulab.com/en/filament-acc/abs-asa-pc/bambu_pla_basic_technical_data_sheet.pdf
5. Ultimaker, PLA technical data sheet. https://um-support-files.ultimaker.com/materials/2.85mm/tds/PLA/Ultimaker-PLA-TDS-v5.00.pdf
6. eSUN, PLA+ technical data sheet v2.0, 2025. https://marvle3d.co.nz/img/cms/pdf/ESun/01-PLA+-TDS-EN-.pdf
7. Megersa W.J. et al., "Investigation of the Influence of Fused Deposition Modeling 3D Printing Process Parameters on Tensile Properties of Polylactic Acid Parts Using the Taguchi Method", Materials 17(23):5951, 2024. https://doi.org/10.3390/ma17235951
8. Pastor-Artigues J. et al., "Elastic Asymmetry of PLA Material in FDM-Printed Parts: Considerations Concerning Experimental Characterisation for Specimens with Large Cross Sections", Materials 13(1):15, 2020. https://doi.org/10.3390/ma13010015
9. Cojocaru V. et al., "The Influence of the Process Parameters on the Mechanical Properties of PLA Guide Wire", Polymers 14(5):886, 2022. https://doi.org/10.3390/polym14050886
10. Kontaxis G. et al., "3D-Printed PLA Mechanical and Viscoelastic Behavior Dependence on the Nozzle Temperature", Polymers 17(7):913, 2025. https://doi.org/10.3390/polym17070913
11. Quader M.A. et al., "Characterizing the Effect of Filament Moisture on Tensile Properties and Morphology of FDM PLA/PBS Parts", 3D Printing and Additive Manufacturing, 2024. https://pmc.ncbi.nlm.nih.gov/articles/PMC11442157/
12. Ezeh O.H., Susmel L., "Fatigue strength of additively manufactured polylactide (PLA): effect of raster angle and non-zero mean stresses", International Journal of Fatigue 126:319-326, 2019. https://doi.org/10.1016/j.ijfatigue.2019.05.014
13. Aguado L. et al., "Rotational Bending Fatigue Resistance of 18 Near-Full Infill Patterns in FFF 3D-Printed PLA Components", Fibers 14(12):139. https://doi.org/10.3390/fib14120139
14. Brčić M., Kršćanski S., Brnić J., "Rotating Bending Fatigue Analysis of Printed Specimens from Assorted Polymer Materials", Polymers 13(7):1020, 2021. https://doi.org/10.3390/polym13071020
15. Azadi M., Dadashi A., "Experimental fatigue dataset for additive-manufactured 3D-printed Polylactic acid biomaterials under fully-reversed rotating-bending loadings", Data in Brief 41:107846, 2022. https://doi.org/10.1016/j.dib.2022.107846
16. Jimenez-Martinez M. et al., "Enhancement of Fatigue Life of Polylactic Acid Components through Post-Printing Heat Treatment", Designs 8(1):7, 2024. https://doi.org/10.3390/designs8010007
17. Waseem M. et al., "Multi-Response Optimization of Tensile Creep Behavior of PLA 3D Printed Parts Using Categorical Response Surface Methodology", Polymers 12(12):2962, 2020. https://doi.org/10.3390/polym12122962
18. Slavković V. et al., "Thermo-Mechanical Behavior and Strain Rate Sensitivity of 3D-Printed PLA below the Glass Transition Temperature", Polymers 16(11):1526, 2024. https://doi.org/10.3390/polym16111526
19. Liparoti S. et al., "Fused Filament Deposition of PLA: The Role of Interlayer Adhesion in the Mechanical Performances", Polymers 13(3):399, 2021. https://doi.org/10.3390/polym13030399
20. Johnston S.R., Kazancı Z., "Analysis of additively manufactured (3D printed) dual-material auxetic structures under compression", Table 1, printed PLA 0.2 % offset yield. https://pureadmin.qub.ac.uk/ws/portalfiles/portal/225782683/Accepted_Manuscript.pdf
