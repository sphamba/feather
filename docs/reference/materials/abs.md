# ABS (acrylonitrile butadiene styrene)

ABS is an amorphous terpolymer of acrylonitrile, butadiene and styrene. It is tough and impact resistant, but it warps during printing. Use it for functional parts, enclosures, tooling and parts that need more heat resistance than PLA.

## 1. Physical

| Property                                               | Value                                                                                                                                                                                                                               | Unit      | Source                  |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ----------------------- |
| Density (filament)                                     | 1 040 to 1 050                                                                                                                                                                                                                      | kg/m^3    | [1], [3], [4], [6], [7] |
| Glass transition temperature                           | 96 (bulk grade) to 115 (printed)                                                                                                                                                                                                    | degrees C | [1], [2], [3], [18]     |
| Melting temperature                                    | Not applicable. ABS is amorphous.                                                                                                                                                                                                   | degrees C | [1]                     |
| Heat deflection temperature, 1.8 MPa                   | 78 (bulk) to 101 (printed)                                                                                                                                                                                                          | degrees C | [1], [2], [3], [4], [7] |
| Heat deflection temperature, 0.45 MPa                  | 87 (printed) to 106 (printed)                                                                                                                                                                                                       | degrees C | [1], [2], [3], [4], [7] |
| Moisture absorption, 24 h, 23 degrees C                | 0.45 (bulk, ASTM D570)                                                                                                                                                                                                              | %         | [6]                     |
| Moisture absorption, equilibrium, 23 degrees C, 50% RH | 0.24 (bulk, ISO 62)                                                                                                                                                                                                                 | %         | [4]                     |
| Moisture absorption, saturation in water               | 0.7 to 0.95 (bulk, ISO 62)                                                                                                                                                                                                          | %         | [4], [6]                |
| Effect of moisture                                     | Small. ABS absorbs less water than nylon or PC. A filament with 0.69 wt% water gives a tensile strength 9.3% lower than a dry filament. Wet filament also gives bubbles and poor layer adhesion. Dry at 60 degrees C for 4 to 16 h. | -         | [1], [10]               |

## 2. Elastic

| Property                       | Bulk (moulded)   | Printed XY     | Printed Z      | Unit | Source                                  |
| ------------------------------ | ---------------- | -------------- | -------------- | ---- | --------------------------------------- |
| Young's modulus                | 2 030 to 2 800   | 1 680 to 2 470 | 1 610 to 2 130 | MPa  | [1], [3], [4], [5], [7], [8], [9], [24] |
| Poisson's ratio                | 0.335            | 0.34 to 0.38   | 0.32 to 0.37   | -    | [8], [9]                                |
| Shear modulus, in-plane G_xy   | 1 680            | 740 to 770     | -              | MPa  | [8], [9]                                |
| Shear modulus, transverse G_xz | No reliable data | -              | 770 to 917     | MPa  | [8], [11]                               |

Notes:

- Printed XY values: Ultimaker 1 682 MPa in the XY plane [5], Ultrafuse 1 958 MPa [1], Cantrell et al. 1 910 to 2 050 MPa [9], Bambu ABS 2 200 MPa (annealed) [7], ABS Pro 2 330 MPa [3], Dev et al. 2 470 MPa along the beads [8].
- Printed Z values: Ultrafuse 1 608 MPa [1], Ultimaker 1 699 MPa [5], ABS Pro 1 950 MPa [3], Bambu ABS 1 960 MPa (annealed) [7], Dev et al. 2 130 MPa across the beads [8].
- Poisson's ratio of printed ABS: Cantrell et al. found 0.36 to 0.38 in all six raster and build orientations, so the raster has no effect [9]. Dev et al. measured three directions on printed ABSplus: 0.34 in the layer plane, 0.32 across the layers, and 0.36 between the two in-plane directions [8].
- Shear modulus, in-plane: Cantrell et al. measured 580 to 770 MPa with Iosipescu specimens. The flat build gives the highest value [9]. Dev et al. give 894 MPa from an RVE model [8].
- Shear modulus, transverse: Cole et al. measured 770 MPa across the interlayer weld of a solid ABS block [11]. Dev et al. give 917 MPa from an RVE model [8].
- The printed shear modulus is 0.5 to 0.6 of the bulk value [8]. Shear is more sensitive to the process than tension.

## 3. Plastic

| Property                                                           | Bulk             | Printed XY  | Printed Z                  | Unit | Source                        |
| ------------------------------------------------------------------ | ---------------- | ----------- | -------------------------- | ---- | ----------------------------- |
| Yield strength (0.2% offset [9], peak of the yield point [4], [5]) | 43.6 to 44       | 29 to 39    | 29 to 30                   | MPa  | [4], [5], [9]                 |
| Strain at yield                                                    | 2.4              | 3.5 to 4.8  | No reliable data           | %    | [4], [5]                      |
| Tangent (hardening) modulus                                        | No reliable data | 40 to 60    | No plastic range (brittle) | MPa  | [9]                           |
| Elongation at break                                                | 12 to 24         | 4.8 to 10.5 | 1.5 to 4.7                 | %    | [1], [3], [4], [5], [7], [24] |

Notes:

- ABS has a yield peak, a small drop, and then a long plateau with a light rise. Cantrell et al. measured a yield strength of 30.3 MPa and an ultimate strength of 32.8 MPa at 8.9% strain on the same [+45/-45] flat specimen [9]. Thus the tangent modulus is small, and the material is almost perfectly plastic after yield.
- Printed Z specimens have no plateau. They break at 1.5 to 1.8% strain directly after the yield point [1], [9].
- The printed XY yield strength is lower than the bulk value because voids reduce the load-bearing section [14].

## 4. Strength and failure

| Property                         | Bulk                                            | Printed XY     | Printed Z        | Unit   | Source                              |
| -------------------------------- | ----------------------------------------------- | -------------- | ---------------- | ------ | ----------------------------------- |
| Tensile strength                 | 44 (at yield) to 48.5                           | 30 to 38.7     | 19 to 31         | MPa    | [1], [3], [5], [7], [9], [14], [23] |
| Compressive strength             | 41 (at 10% strain) to 76                        | 29.4 to 59.3   | 34.2 to 45.5     | MPa    | [6], [12]                           |
| Flexural strength                | 65                                              | 56.6 to 70.5   | 21.5 to 41.2     | MPa    | [1], [3], [4], [5]                  |
| Flexural modulus                 | No reliable data                                | 1 830 to 2 330 | 1 590 to 2 170   | MPa    | [1], [3], [5], [7]                  |
| Shear strength (interlayer weld) | 33.2 to 34.7 (solid filament)                   | 19.9 to 34.4   | No reliable data | MPa    | [9], [11]                           |
| Impact strength, notched         | 19 to 22 (Charpy and Izod, ISO 179 and ISO 180) | 10.5 to 21.5   | 2.8 to 7.4       | kJ/m^2 | [1], [3], [4], [5], [7]             |
| Elongation at break              | 12 to 24                                        | 4.8 to 10.5    | 1.5 to 4.7       | %      | [1], [3], [4], [5], [7], [24]       |

Failure:

- XY: ductile. The specimen yields, necks over a long strain range, and then breaks. The fracture surface is rough [9].
- Z: brittle. The part separates between the layers with almost no plastic strain. The fracture surface is flat and shows the raster lines [1], [3].
- Interlayer adhesion ratio Z/XY (tensile strength): 0.56 (Ultimaker [5]), 0.59 (Ultrafuse [1]), 0.63 (ABS Pro [3]), 0.85 (Bambu ABS, annealed [7]).
- The XY tensile strength of [12] is 9.4 to 10.8 MPa. This value is much lower than all other sources because the specimens have large voids. We use the compressive data of [12] and not its tensile data.

Variation: The data sheets use different printers, nozzle temperatures (240 to 290 degrees C), chamber temperatures (45 to 90 degrees C) and infill. Thus the printed strength changes by more than 50% between sources. Bambu Lab anneal and dry the specimens at 80 degrees C for 12 h before the test, and this raises the Z strength to 0.85 of the XY strength [7]. Annealing at 140 degrees C for 60 min raises the tensile strength of printed ABS by 15% [22]. A moist filament lowers the strength by 9% [10]. A closed, warm chamber gives better layer adhesion than an open printer, and it reduces warping.

## 5. Cyclic (fatigue)

| Property                           | Value                                                                                                                                                                                                                                             | Conditions                                                                      | Source           |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- | ---------------- |
| Fatigue strength at 10^6 cycles    | No reliable data for printed ABS. No printed S-N curve in the literature reaches 10^6 cycles. Bulk moulded ABS is approximately 12 MPa at 10^6 cycles.                                                                                            | Tension fatigue, 30 Hz, staircase method, room temperature                      | [15], [18]       |
| Longest life found                 | 17 366 cycles at 45 to 50% of UTS (runout)                                                                                                                                                                                                        | R = 0.1, 0.25 Hz, triangular load, room temperature, +45/-45 raster, ASTM D7791 | [13]             |
| Other points                       | 13 628 cycles at 60% of UTS. 4 593 cycles at 75%. 1 155 cycles at 90%.                                                                                                                                                                            | Same as above                                                                   | [13]             |
| Rotating bending                   | Approximately 10^6 cycles at 7 MPa (value from the fit)                                                                                                                                                                                           | R = -1, 100 Hz, room temperature, 50% infill, 0.15 mm layers, no chamber        | [15]             |
| Bulk reference                     | 13 to 15 MPa at 3x10^6 cycles                                                                                                                                                                                                                     | R = -1, extruded ABS rod                                                        | [15]             |
| Basquin coefficients (sigma_f', b) | Bulk: 77.3 MPa, -0.119. Printed transverse: 187.4 MPa, -0.288. Printed longitudinal: 640.5 MPa, -0.430.                                                                                                                                           | sigma_a = sigma_f' N^b, R = -1, rotating bending                                | [15]             |
| Power law of the S-N curve         | N = a S^m with S in % UTS. +45/-45 raster: a = 9.59, m = -5.46. 0 degree raster: a = 11.24, m = -6.40. 45 degree: m = -6.62. 90 degree: m = -7.67.                                                                                                | R = 0.1, 0.25 Hz, tension-tension                                               | [13]             |
| Stress ratio R                     | 0.1 [13], 0 [14], -1 [15]                                                                                                                                                                                                                         | Tension-tension and rotating bending                                            | [13], [14], [15] |
| Frequency                          | 0.25 Hz [13], 1 Hz [14], 100 Hz [15]                                                                                                                                                                                                              | -                                                                               | [13], [14], [15] |
| Print orientation and infill       | Best orientation: +45/-45 raster in tension-tension, X raster in bending. Worst: 90 degrees. The life of the worst direction is 0.47 of the best direction. Infill density causes 42 to 72% of the life variation, more than any other parameter. | Flat build, room temperature                                                    | [13], [16], [20] |
| Self-heating                       | No printed data. Bulk ABS shows a temperature rise below 1 degree C at 30 Hz. Test printed ABS below 5 Hz to limit heat generation.                                                                                                               | -                                                                               | [18], [19]       |
| Creep                              | Strain follows t^k with k = 0.455 (0 degree raster), 0.243 (45 degrees), 0.200 (90 degrees).                                                                                                                                                      | Constant load, room temperature                                                 | [21]             |

Notes:

- Printed ABS is a low-cycle fatigue material. The data of Padzi et al. stop below 3x10^4 cycles: 26 948 cycles at 40% of UTS, 2 645 cycles at 60%, and 911 cycles at 80% [14].
- The printed S-N curve is 5 to 8 times steeper than the curve of bulk ABS. Thus do not extrapolate the printed curve to 10^6 cycles [13], [15].
- The Basquin strength coefficients of printed ABS in [15] are larger than its tensile strength. Treat them as curve-fit values only and not as strength values.
- The fatigue life depends strongly on the temperature. At 50, 60 and 70 degrees C the mean life is 96 545, 65 312 and 31 773 cycles [16]. Printed ABS softens near its glass transition, so keep the service temperature well below the heat deflection temperature.
- The number of cycles at 10 Hz, 20 Hz and 30 Hz changes the slope of the S-N curve [17]. The frequency effect is probably caused by self-heating.
- Fatigue cracks start at the voids and the weak bonds between the beads. The fracture surface follows the layer boundaries [13], [15].

## 6. Recommended preset values

| Parameter         | Value | Unit   | Basis                                                                                           |
| ----------------- | ----- | ------ | ----------------------------------------------------------------------------------------------- |
| density           | 1 040 | kg/m^3 | [1], [3], [4], [6]                                                                              |
| E_xy              | 1 900 | MPa    | Low half of the data sheet range [1], [3], [5], [7]                                             |
| E_z               | 1 600 | MPa    | Low value of [1], [5]                                                                           |
| nu_xy             | 0.35  | -      | Between [8] and [9]                                                                             |
| nu_z              | 0.32  | -      | Measured across the layers [8]                                                                  |
| G_xz              | 600   | MPa    | Derived: E_z / (2 (1 + nu_z)). This is below the measured 770 MPa [11]                          |
| yield_xy          | 29    | MPa    | Low value of [9]                                                                                |
| yield_z           | 20    | MPa    | Below the printed Z tensile strength [1], [3], [5]. No measured Z yield point                   |
| hardening modulus | 50    | MPa    | Derived from the curve of [9]                                                                   |
| tensile_xy        | 31    | MPa    | Low range of [3], [9]                                                                           |
| tensile_z         | 21    | MPa    | Low range of [1], [3], [5]                                                                      |
| shear strength    | 18    | MPa    | Derived: low end of the measured interlaminar shear [9], [11], reduced for the weak Z direction |

The values are conservative because they use the low half of the data sheet ranges, the weak Z direction controls the shear and yield values, and the hardening is low.

## 7. Sources

1. BASF Forward AM, Ultrafuse ABS technical data sheet, version 5.2, 2019. https://move.forward-am.com/hubfs/AES%20Documentation/Standard%20Filaments/ABS/TDS/Ultrafuse_ABS_TDS_EN_v5.2.pdf
2. Stratasys, ABS-M30 material data sheet (FDM thermoplastic filament). https://www.stratasys.com/siteassets/materials/materials-catalog/fdm-materials/abs-m30/mds_fdm_abs-m30_0921a.pdf
3. Polymaker, ABS Pro technical data sheet, version 1.1. https://polymaker.com/wp-content/uploads/lana-downloads/TDS_Polymaker_ABS-Pro_V1.1_2026_06_01_EN.pdf
4. INEOS Styrolution, Terluran GP-35 (ABS) product information. https://www.albis.com/en/products/download/doc/en/SI/styrolution/TerluranGP35.pdf
5. Ultimaker, ABS technical data sheet, version 5.00. https://um-support-files.ultimaker.com/materials/2.85mm/tds/ABS/Ultimaker-ABS-TDS-v5.00.pdf
6. Röchling Industrial, SustaABS ASTM technical data sheet, version 1.0, 2024. https://www.roechling.com/fileadmin/assets/74/79/SustaABS%20-%20ASTM%20%E2%80%93%20Technical%20Data%20Sheet%20(EN)%20[717974].pdf
7. Bambu Lab, ABS technical data sheet, version 3.0. https://wiki.bambulab.com/filament-acc/abs-asa-pc/bambu_abs_technical_data_sheet_v3.pdf
8. Dev S., Suzen E., Eren O., "Mechanical testing of FDM parts for process simulation", Science in the Age of Experience, 2017. https://www.3ds.com/assets/invest/2024-01/mechanical-testing-fdm-parts-dev-17.pdf
9. Cantrell J.T. et al., "Experimental characterization of the mechanical properties of 3D-printed ABS and polycarbonate parts", Rapid Prototyping Journal 23(4):811-824, 2017. https://doi.org/10.1108/RPJ-03-2016-0042
10. Jung et al., effect of filament moisture on the tensile strength of printed ABS, Journal of the Korean Society of Precision Engineering. https://jkspe.or.kr/journal/view.php?number=7290
11. Cole R. et al., "Interlayer weld strength of material extrusion ABS measured with in-plane shear tests", 2020. https://www.torontomu.ca/content/dam/frames/publications/Cole_et_al_2020.pdf
12. Hernandez J. et al., "Analyzing the tensile, compressive, and flexural properties of 3D printed ABS P430 plastic based on printing orientation using fused deposition modeling", Solid Freeform Fabrication Symposium, 2016. http://utw10945.utweb.utexas.edu/sites/default/files/2016/076-Hernandez.pdf
13. Ziemian C.W., Cipoletti D.E., Ziemian S.N., Okwara M.N., Haile K.V., "Monotonic and cyclic tensile properties of ABS components fabricated by additive manufacturing", Solid Freeform Fabrication Symposium, 2014. http://utw10945.utweb.utexas.edu/sites/default/files/2014-044-Ziemian.pdf
14. Padzi M.M., Bazin M.M., Muhamad W.M.W., "Fatigue characteristics of 3D printed acrylonitrile butadiene styrene (ABS)", IOP Conference Series: Materials Science and Engineering 269:012060, 2017. https://doi.org/10.1088/1757-899X/269/1/012060
15. Azadi M. et al., fatigue and mechanical behaviour of additively manufactured ABS, International Journal of Additive and Manufacturing Structures 1:1, 2022. https://doi.org/10.53964/ijams.2022001
16. He H., Khan M., "Effect of printing parameters on the fatigue life of ABS under bending vibration", Polymers 13(14):2362, 2021. https://doi.org/10.3390/polym13142362
17. Brčić M., Kršćanski S., Brnić J., "Rotating bending fatigue of printed ABS", Polymers 13(7):1020, 2021. https://doi.org/10.3390/polym13071020
18. Mura A., Ricci A., Canavese G., "Fatigue behaviour of injection moulded ABS and PC-ABS", Materials 11(10):1818, 2018. https://doi.org/10.3390/ma11101818
19. Safai L., Cuellar Lopez J.S., Smit G., Zadpoor A.A., "A review of the fatigue behavior of 3D printed polymers", Additive Manufacturing 28:87-97, 2019. https://doi.org/10.1016/j.addma.2019.03.023
20. Domingo-Espin M. et al., "Fatigue performance of ABS specimens obtained by fused filament fabrication", Materials 11(12):2521, 2018. https://doi.org/10.3390/ma11122521
21. Zhang H. et al., "Creep and fatigue behaviour of FDM ABS", Journal of Materials Engineering and Performance 27:57-62, 2018. https://doi.org/10.1007/s11665-017-3027-6
22. "The effect of annealing on the mechanical properties of printed ABS", International Journal of 3D Printing Technologies and Digital Industry. https://journal.uny.ac.id/index.php/ij3dptdi/article/view/1914634
23. D'Andrea A. et al., "Mechanical and thermal analysis of FDM ABS for the estimation of the fatigue limit", Frattura ed Integrità Strutturale 62:75-90, 2022. https://doi.org/10.3221/IGF-ESIS.62.06
24. SABIC, Cycolac MG47 ABS data sheet. https://coler.co.uk/wp-content/uploads/2024/01/05-Cycolac-MG47.pdf
