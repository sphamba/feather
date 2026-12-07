# Nylon (PA6, PA12, PA6/66 copolymer filaments)

Nylon is a semi-crystalline polyamide. Printed nylon is strong and very tough, but it absorbs water and that water changes the properties a lot. Use it for living hinges, gears, clips, jigs, and ductile structural parts.

## 1. Physical

| Property                                               | Value                                                                                                                                                        | Unit      | Source                          |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------- | ------------------------------- |
| Density (filament)                                     | 1 010 (PA12) to 1 140 (PA6) . 1 120 (PA6/66)                                                                                                                 | kg/m^3    | [3], [4], [5], [9], [11], [12]  |
| Density (printed part)                                 | 1 115 (dry) to 1 050 (conditioned), PA6/66                                                                                                                   | kg/m^3    | [1]                             |
| Glass transition temperature, dry                      | 40 to 50 (PA12), 45 to 50 (PA6), 49 (PA6/66), 60 to 66 (PA66)                                                                                                | degrees C | [1], [11], [13], [16]           |
| Melting temperature                                    | 178 (PA12), 188 to 197 (PA6/66), 209 to 222 (PA6), 260 (PA66)                                                                                                | degrees C | [1], [8], [9], [10], [11], [12] |
| Heat deflection temperature, 1.8 MPa                   | 45 (PA12) to 65 (PA6/66). 70 for a PA6/66 FR grade                                                                                                           | degrees C | [1], [5], [9], [11], [12]       |
| Heat deflection temperature, 0.45 MPa                  | 110 (PA12) to 135 (PA6/66). 160 (PA6)                                                                                                                        | degrees C | [1], [4], [9], [11]             |
| Moisture absorption, 24 h                              | 0.20 (PA11)                                                                                                                                                  | %         | [6]                             |
| Moisture absorption, saturation, 23 degrees C          | 1.5 (PA12), 8 to 9 (PA66), 10.0 (PA6), 10.5 (PA6/66)                                                                                                         | %         | [9], [10], [11], [12]           |
| Moisture absorption, equilibrium, 23 degrees C, 50% RH | 0.7 (PA12), 2.5 to 3.1 (PA66), 3.0 (PA6), 3.2 (PA6/66)                                                                                                       | %         | [9], [10], [11], [12]           |
| Moisture content of a printed PA6 part                 | 2.02 (conditioned) to 2.37 (saturated)                                                                                                                       | % by mass | [19]                            |
| Effect of moisture                                     | Strong. Water acts as a plasticiser. It decreases Tg, modulus, and strength, and it increases elongation at break. See the notes in section 2 and section 3. | -         | [1], [9], [19]                  |

Notes:

- PA6 and PA6/66 absorb much more water than PA12. A PA12 part changes shape less, but it is softer and weaker when dry.
- The glass transition temperature falls by 20 to 40 degrees C when the part is wet. Do not use a wet PA6 part above approximately 40 degrees C [1], [9].
- PA6/66 does not sit halfway between PA6 and PA66. Random copolymerisation gives a melting point below both (188 to 197 degrees C) and a water uptake like PA6 [1], [12].
- BASF gives the drying condition for full mechanical properties as 80 degrees C in a vacuum oven for at least 40 hours. Wet filament gives voids and weak layers [1].
- Glass filled nylon has a much higher heat deflection temperature: 157 to 158 degrees C at 1.8 MPa and 182 to 191 degrees C at 0.45 MPa [7], [8]. The same filler doubles the in-layer modulus and does not help the Z strength.

## 2. Elastic

| Property                         | Bulk (moulded)                                                                                | Printed XY                            | Printed Z                             | Unit | Source                                                  |
| -------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------- | ------------------------------------- | ---- | ------------------------------------------------------- |
| Young's modulus                  | 3 000 (dry) / 1 000 (cond.) PA6. 3 000 / 1 100 PA66. 1 400 / 1 100 PA12. 3 500 / 1 500 PA6/66 | 820 to 2 983 (dry). 395 (conditioned) | 678 to 2 122 (dry). 334 (conditioned) | MPa  | [1], [3], [9], [10], [11], [12], [15], [16], [18], [20] |
| Poisson's ratio                  | 0.39 (PA66). No reliable data for PA6, PA12, PA6/66                                           | No reliable data                      | No reliable data                      | -    | [14]                                                    |
| Shear modulus, in-plane G_xy     | No reliable data                                                                              | No reliable data                      | -                                     | MPa  | -                                                       |
| Shear modulus, transverse G_xz   | No reliable data                                                                              | -                                     | No reliable data                      | MPa  | -                                                       |
| Compressive modulus, 100% infill | No reliable data                                                                              | 772 to 836 (dry to saturated, PA6)    | No reliable data                      | MPa  | [19]                                                    |

Notes:

- Printed XY, dry: PA6/66 2 419 [1], colorFabb PA neat 2 983 [3], PA6 1 500 to 1 810 [20], Nylon 12 916 [16], Nylon 12 818 [15].
- Printed XY, conditioned: PA6/66 395 [1]. A PA6 part at 23 degrees C and 50% RH gives 966 MPa for the moulded reference material, which is 0.35 of the dry value [17].
- Printed Z, dry: PA6/66 2 122 [1], Nylon 12 678 [15]. Thus the ratio E_z / E_xy is 0.83 to 0.88.
- colorFabb and Fiberlogy give low values (1 400 to 1 500 MPa) because their grades are soft, high-elongation nylons with a low crystallinity [3], [4].
- The transverse modulus of a printed nylon part is not much lower than the in-layer modulus. The layer bond is good when the filament is dry and the nozzle is hot. The strength in Z is much lower than the modulus in Z (see section 4).

## 3. Plastic

| Property                                       | Bulk                                                                        | Printed XY                                                         | Printed Z                            | Unit | Source                                          |
| ---------------------------------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------ | ---- | ----------------------------------------------- |
| Yield strength (peak stress at yield, ISO 527) | 80 (dry) / 40 (cond.) PA6. 85 / 50 PA66. 45 / 40 PA12. 75 / 45 PA6/66       | 42 to 63 (dry, peak). No clear yield for dry PA6/66 and Nylon 12   | 49 (dry, peak)                       | MPa  | [1], [3], [4], [6], [9], [10], [11], [12], [16] |
| Strain at yield                                | 4.0 (dry) / 20 (cond.) PA6. 4.5 / 20 PA66. 5.0 / 12 PA12                    | 3.3                                                                | 2.6                                  | %    | [3], [4], [9], [10], [11]                       |
| Tangent (hardening) modulus                    | No reliable value. The conditioned material cold-draws and hardens strongly | Approximately 290, derived from [1]: (61.4 - 45) / (0.096 - 0.040) | No reliable data                     | MPa  | [1]                                             |
| Elongation at break                            | 20 (dry) / >50 (cond.) PA6. 30 / >50 PA66. >50 (cond.) PA12                 | 8.5 to 35.4 (dry). 143.3 (conditioned)                             | 0.8 (dry). 5.7 to 12.8 (conditioned) | %    | [1], [3], [9], [10], [11], [15], [16]           |

Notes:

- Dry printed nylon usually has no clear yield point. The stress rises and then the specimen breaks, or it necks and draws. BASF reports the peak stress at break, not a 0.2% offset value [1].
- Conditioned nylon is a different material in the plastic range. Ultrafuse PA gives 33.2 MPa at 143.3% elongation when conditioned, and 61.4 MPa at 9.6% when dry [1].
- The Z direction has almost no plastic range when dry (0.8% elongation). When conditioned it can draw (12.8%) [1].
- PA12 is the most ductile printed nylon: 35.4% elongation and no brittle failure in the XY direction [16].

## 4. Strength and failure

| Property                        | Bulk                                                                                | Printed XY                                                                       | Printed Z                                              | Unit   | Source                                            |
| ------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------ | ------ | ------------------------------------------------- |
| Tensile strength                | 80 (dry) / 40 (cond.) PA6. 85 / 50 PA66. 45 (dry) / 50 (cond.) PA12. 75 / 45 PA6/66 | 33.2 (conditioned) to 61.4 (dry) for PA6/66. 37.0 to 54 for other printed nylons | 16.4 (dry) to 34.4 (dry, Nylon 12). 17.6 (conditioned) | MPa    | [1], [3], [9], [10], [11], [12], [15], [16], [20] |
| Compressive strength            | No reliable data                                                                    | 69.2 (saturated) to 92.5 (dry), PA6, peak stress                                 | No reliable data                                       | MPa    | [19]                                              |
| Compressive yield strength      | No reliable data                                                                    | 69.2 (saturated) to 77.2 (dry), PA6                                              | No reliable data                                       | MPa    | [19]                                              |
| Flexural strength               | 110 (dry) / 35 (cond.) PA6                                                          | 17.7 (conditioned) to 77.0 (dry), PA6/66. 12.5 to 63 for other printed nylons    | 16 (PA6, on edge) to 40.2 (PA6/66, upright)            | MPa    | [1], [6], [9], [17], [18]                         |
| Flexural modulus                | 2 900 (dry) / 850 (cond.) PA6. 2 900 PA66                                           | 445 (conditioned) to 2 051 (dry), PA6/66. 394 (PA6), 1 472 (PA12)                | 2 715 to 2 149                                         | MPa    | [1], [9], [10], [17], [18]                        |
| Shear strength (interlayer)     | No reliable data                                                                    | -                                                                                | 20 plus or minus 5 (PA11 with carbon fibre)            | MPa    | [6]                                               |
| Impact strength, notched Charpy | 5 to <10 (dry) / 20 (cond.) PA6. 5 / 20 PA66. 7 (cond.) PA12                        | 5.6 (dry PA6/66), 5.20 (colorFabb PA neat), 12 (PA12)                            | 1.2 (dry PA6/66), 1.7 (Izod, dry PA6/66)               | kJ/m^2 | [1], [3], [4], [5], [9], [10], [11]               |
| Elongation at break             | 20 (dry) / >50 (cond.) PA6                                                          | 8.5 to 35.4 (dry). 143.3 (conditioned)                                           | 0.8 (dry). 12.8 (conditioned)                          | %      | [1], [3], [9], [15], [16]                         |

Failure:

- XY, dry: ductile. The specimen yields, necks, and draws. The break surface shows filament pull-out and shear [16].
- XY, conditioned: very ductile. Elongation can pass 140% [1].
- Z, dry: brittle. The part breaks between the layers at low strain (0.8% for PA6/66 [1], 5.7% for Nylon 12 [15]).
- Z, conditioned: less brittle. The water makes the layer bond more ductile, so the strain at break rises to 12.8% [1].
- Interlayer adhesion ratio Z/XY on the tensile strength: 0.27 dry and 0.53 conditioned (PA6/66 [1]), 0.72 (Nylon 12 [15]).
- The interlayer strength depends on the print settings more than on the material. The weld strength of printed PA6 and PA6/66 stays below the in-plane yield stress, and it falls when the print speed rises [22]. A cold nozzle or a wet filament gives the 0.27 ratio. A hot nozzle and dry filament give 0.7 or more.

Variation: Moisture is the largest effect. A dry PA6 part loses 60 to 65% of its modulus and strength when it reaches equilibrium at 23 degrees C and 50% RH [9], [17]. A printed PA6/66 part loses 84% of its modulus and 46% of its strength between the dry and the conditioned state [1]. Nozzle temperature, layer height, and porosity change the Z strength by a factor of 2 or more [1], [15], [20]. Annealing after printing increases the crystallinity and the modulus, and it decreases the elongation [16]. Unfilled printed nylon never reaches the moulded strength because of the porosity (4 to 13% measured) and the layer boundaries [15], [16], [17].

## 5. Cyclic (fatigue)

| Property                                                 | Value                                                                          | Conditions                                                                                        | Source     |
| -------------------------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- | ---------- |
| Fatigue strength (stress range) at 10^6 cycles           | 7.4. This is 17% of the tensile strength, or a maximum stress of 7.84 MPa      | R = 0.05, 10 Hz, 23 degrees C, XY, +/-45 degrees, 100% infill, Nylon 12, run-out at 10^6 cycles   | [16]       |
| Basquin coefficients, high-cycle regime (sigma_f', b)    | 296.8 MPa and -0.274, for the stress range: delta_sigma = 296.75 N^-0.274      | Same as above                                                                                     | [16]       |
| Basquin coefficients, low-cycle regime                   | 367.9 MPa and -0.326, for the stress range                                     | Same as above                                                                                     | [16]       |
| Basquin coefficients, rotating bending                   | 302 to 339 MPa and -0.211 to -0.223, for the stress amplitude: sigma_a = A N^b | R = -1, PA6, 210 degrees C, 0.15 mm layer, 100% walls, 80 to 95% of the 50.6 MPa tensile strength | [21]       |
| S-N curve from the literature, selective laser sintering | delta_sigma = 111.1 N^-0.11                                                    | PA12, powder bed, quoted in [16]                                                                  | [16]       |
| Stress ratio R                                           | 0.05 and -1                                                                    | Tension-tension and fully reversed                                                                | [16], [21] |
| Frequency                                                | 10 Hz. Not stated in [21]                                                      | -                                                                                                 | [16]       |
| Self-heating                                             | No reliable data                                                               | -                                                                                                 | -          |
| Creep                                                    | No reliable data                                                               | -                                                                                                 | -          |

Notes:

- The fatigue limit of printed Nylon 12 is only 17% of its tensile strength [16]. This is much lower than for PLA or PETG. Use a large safety factor for cyclic loads.
- The S-N slope is steep (b = -0.274 for tension-tension, -0.215 for rotating bending). Do not extrapolate the curve below 10^6 cycles.
- Nylon 12 is the most fatigue-resistant of ASA, PC, PC-ABS, and Nylon 12 in one comparison [16]. PA12 is also better than PA6 in flexural fatigue: a printed PA6 reaches a 10% stiffness drop, a printed PA12 did not in the tested range [18].
- The fatigue damage starts at the voids and the layer boundaries. The crack then grows along the filaments [16].
- No tension-tension S-N curve with a stated fatigue limit was found for neat printed PA6. The [21] values are rotating bending on PA6 and the [16] values are tension-tension on PA12.
- Nylon creeps at room temperature, and wet nylon creeps more. No printed nylon creep data was found. The application must be checked by test for a permanent load.

## 6. Recommended preset values

| Parameter         | Value | Unit   | Basis                                                                                                 |
| ----------------- | ----- | ------ | ----------------------------------------------------------------------------------------------------- |
| density           | 1 040 | kg/m^3 | Between PA12 (1 010) and PA6 (1 140) [4], [9]                                                         |
| E_xy              | 1 200 | MPa    | Lower half of the dry printed range, above the conditioned value [1], [15], [16], [20]                |
| E_z               | 950   | MPa    | Ratio E_z / E_xy = 0.79 [1], [15]                                                                     |
| nu_xy             | 0.40  | -      | [14], [2]                                                                                             |
| nu_z              | 0.40  | -      | [14], [2]                                                                                             |
| G_xz              | 340   | MPa    | Derived: E_z / (2 (1 + nu))                                                                           |
| yield_xy          | 40    | MPa    | Representative printed value. Measured 0.2 % offset values include 34.4 [23]                          |
| yield_z           | 22    | MPa    | 0.55 of yield_xy. The measured Z/XY strength ratio is 0.27 to 0.72 [1], [15]                          |
| hardening modulus | 150   | MPa    | Derived from [1], reduced because the dry material necks and softens                                  |
| tensile_xy        | 42    | MPa    | Between the conditioned 33.2 MPa and the dry 61.4 MPa [1], [16]                                       |
| tensile_z         | 22    | MPa    | Between the dry 16.4 MPa and the Nylon 12 34.4 MPa [1], [15]                                          |
| shear strength    | 13    | MPa    | Derived: yield_z / sqrt(3). The only measured interlayer value is 20 MPa for a carbon filled PA11 [6] |

The values are conservative because they use the low half of the dry ranges, the Z direction controls the yield and the shear values, and the stiffness (1 200 MPa) is close to a part that has absorbed some water at room conditions (395 MPa when fully conditioned, 2 419 MPa when dry).

## 7. Sources

1. BASF 3D Printing Solutions, Ultrafuse PA technical data sheet, version 2.2, 2019 (dry and conditioned values, XY and ZX directions). https://forward-am.com/wp-content/uploads/2021/07/Ultrafuse_PA_TDS_EN_v2.2.pdf
2. BASF 3D Printing Solutions, Ultrafuse PAHT CF15 technical data sheet (PA with 15% carbon fibre, Poisson's ratio). https://forward-am.com/wp-content/uploads/2024/10/Ultrafuse_PAHT_CF15_TDS_EN_v3.5-1.pdf
3. colorFabb, PA Neat technical data sheet v1.0. https://colorfabb.com/media/datasheets/tds/colorfabb/TDS_E%20ColorFabb_PA-neat.pdf
4. Fiberlogy, Nylon PA12 filament product data. https://fiberlogy.com/en/product/pa12-nylon-filament/
5. Fillamentum, Nylon FX256 technical data sheet, 2020. https://fillamentum.com/wp-content/uploads/2020/10/Technical-Data-Sheet_Nylon-FX256.pdf
6. Prusa Polymers, Prusament PA11 Carbon Fiber technical data sheet v1.0, 2022 (interlayer adhesion test). https://prusament.com/wp-content/uploads/2022/08/TDS_PA11CFB.pdf
7. Polymaker, PolyMide PA6-GF technical data sheet V4.2. https://www.poly-maker.jp/download/TDS/PolyMide_PA6-GF_TDS_EN_V4.2.pdf
8. Bambu Lab, PA6-GF technical data sheet V1.0. https://wiki.bambulab.com/filament-acc/absgf-pa6gf/bambu_pa6-gf_technical_data_sheet.pdf
9. Envalior (LANXESS), Durethan B30S 000000, PA6 injection moulding data. https://www.apextechnopolymer.com/polycms/files/DURETHAN%20B30S%20000000%20BC100W_vv4nys6n.pdf
10. BASF, Ultramid A3K product data sheet (PA66). https://download.basf.com/p1/8a8082587fd4b608017fd64108ab6d3b/en/ULTRAMID_A3K_Product_Data_Sheet_Asia_PacificEurope_English.pdf
11. EMS-GRIVORY, Grilamid L 20 G product data (PA12). https://www.emsgrivory.com/fileadmin/user_upload/EMS-GRIVORY/documents/products/Grilamid_L_PA_12/3001_en_Grilamid-L-PA12.pdf
12. BASF, Ultramid C40 L technical information (PA6/66 copolymer) and Ultramid C3U data, dry and conditioned. https://chemicals.basf.com/dam/jcr:0412e7a9-0333-44c2-9491-a84aabaf81a0/TI-Ultramid-C40-L.pdf
13. Tangram Technology, Plastics data file, polyamides (glass transition temperatures). https://tangram.co.uk/wp-content/uploads/Plastics-Data-File-PA.pdf
14. Sonelastic, tables of material properties, polymers (Poisson's ratio from the Modern Plastics Encyclopedia). https://sonelastic.com/en/fundamentals/tables-of-materials-properties/polymers.html
15. Appalsamy K., Hamilton L., Kgaphola M., "Tensile Test Analysis of 3D Printed Specimens with Varying Print Orientation and Infill Density", Journal of Composites Science 8(4):121, 2024. https://doi.org/10.3390/jcs8040121
16. Rodrigues A. et al., "Mechanical, Fatigue, and Thermal Characterization of ASA, Nylon 12, PC, and PC-ABS Manufactured by Fused Filament Fabrication (FFF)", Polymers 18(2):302, 2026. https://doi.org/10.3390/polym18020302
17. Terekhina S. et al., "The effect of build orientation on both flexural quasi-static and fatigue behaviours of filament deposited PA6 polymer", International Journal of Fatigue 140:105825, 2020. https://doi.org/10.1016/j.ijfatigue.2020.105825
18. Terekhina S. et al., "Flexural quasi-static and fatigue behaviours of fused filament deposited PA6 and PA12 polymers", International Journal of Advanced Manufacturing Technology, 2021. https://doi.org/10.1007/s00170-021-07223-y
19. Spina R., Cavalcante B., "Hygromechanical Performance of Polyamide Specimens Made with Fused Filament Fabrication", Polymers 13(15):2401, 2021. https://doi.org/10.3390/polym13152401
20. Gong R., Wang X., Zhang Y., Wu H., "Influence of Filament Moisture on 3D Printing Nylon", Technologies 13(8):376, 2025. https://doi.org/10.3390/technologies13080376
21. Yankin A. et al., "Optimization of Fatigue Performance of FDM ABS and Nylon Printed Parts", Micromachines 14(2):304, 2023. https://doi.org/10.3390/mi14020304
22. Costanzo A. et al., "Fused Deposition Modeling of Polyamides: Crystallization and Weld Formation", Polymers 12(12):2980, 2020. https://doi.org/10.3390/polym12122980
23. Johnston S.R., Kazancı Z., "Analysis of additively manufactured (3D printed) dual-material auxetic structures under compression", Table 1, printed Nylon 0.2 % offset yield. https://pureadmin.qub.ac.uk/ws/portalfiles/portal/225782683/Accepted_Manuscript.pdf
