# PC (polycarbonate)

PC is a tough amorphous thermoplastic with high impact strength and a high glass transition temperature. It keeps its stiffness up to about 120 degrees C. Use it for strong functional parts and for parts that must resist heat and impact.

## 1. Physical

| Property                                             | Value                                                                                                                                   | Unit      | Source                            |
| ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------- | --------------------------------- |
| Density (filament)                                   | 1 180 to 1 220                                                                                                                          | kg/m^3    | [4], [5], [6], [8], [9]           |
| Glass transition temperature, bulk                   | 144 to 145                                                                                                                              | degrees C | [1], [2]                          |
| Glass transition temperature, printed, DSC           | 142.5 to 150                                                                                                                            | degrees C | [4], [11]                         |
| Glass transition temperature, PC blend filament, DSC | 113                                                                                                                                     | degrees C | [8], [9]                          |
| Melting temperature                                  | Not applicable. PC is amorphous.                                                                                                        | degrees C | [1]                               |
| Heat deflection temperature, 1.8 MPa                 | 124 (bulk, ISO 75) to 143 (bulk, ASTM D648). Printed: 93 to 142                                                                         | degrees C | [1], [2], [4], [5], [6], [8], [9] |
| Heat deflection temperature, 0.45 MPa                | 137 (bulk) to 144 (printed)                                                                                                             | degrees C | [1], [4], [6], [8], [9]           |
| Moisture absorption, 24 h, 23 degrees C              | 0.13 to 0.20                                                                                                                            | %         | [2], [5]                          |
| Moisture absorption, saturation                      | 0.25 to 0.40                                                                                                                            | %         | [1], [2], [6]                     |
| Effect of moisture                                   | Moderate. Wet filament gives bubbles, poor layer adhesion and a loss of strength. Dry the filament at 75 to 80 degrees C for 6 to 12 h. | -         | [6], [8], [13]                    |

Notes:

- The printed glass transition and heat deflection values come from a printer with a heated chamber (Stratasys F900) [4] and from a printer without a heated chamber [6]. A PC blend shows a lower glass transition of 113 degrees C [8], [9].
- No source gives the exact strength loss as a function of moisture content. The drying conditions are from the manufacturers [8], [13].

## 2. Elastic

| Property                          | Bulk (moulded)   | Printed XY     | Printed Z        | Unit | Source                                              |
| --------------------------------- | ---------------- | -------------- | ---------------- | ---- | --------------------------------------------------- |
| Young's modulus                   | 2 200 to 2 400   | 1 550 to 2 500 | 1 450 to 2 400   | MPa  | [1], [2], [4], [5], [6], [8], [9], [10], [11], [12] |
| Poisson's ratio                   | 0.37             | 0.29 to 0.39   | 0.31 to 0.38     | -    | [3], [10]                                           |
| Shear modulus, in-plane G_xy      | No reliable data | 490 to 790     | -                | MPa  | [10], [12]                                          |
| Shear modulus, transverse G_xz    | -                | -              | No reliable data | MPa  | -                                                   |
| Compressive modulus (100% infill) | 2 070            | 1 950          | 2 110            | MPa  | [2], [4]                                            |

Notes:

- Printed XY values: Rodrigues et al. 1 549 MPa [11], Cantrell et al. 1 620 to 2 000 MPa depending on the raster [10], Prusament 1 900 MPa [5], Bambu 2 110 MPa [6], Stratasys 2 250 MPa [4], PolyMax 2 435 MPa [9], PolyLite 2 497 MPa [8].
- Printed Z values: Bambu 1 450 MPa [6], Cantrell et al. 1 630 to 1 770 MPa [10], Gomez-Gras et al. 1 806 to 1 976 MPa [12], Prusament 2 000 MPa [5], Stratasys 2 130 MPa [4], PolyMax 2 149 MPa [9], PolyLite 2 371 MPa [8].
- The measured in-plane shear modulus is 540 to 680 MPa [10] and 486 to 785 MPa [12]. Both values are below the isotropic relation E / (2 (1 + nu)) of about 730 MPa. The shear stiffness of the layer bonds is lower than the in-plane value. No source isolates G_xz.
- The modulus does not change much with the raster angle, but the strength does [10].

## 3. Plastic

| Property                                           | Bulk                                                      | Printed XY                                  | Printed Z                  | Unit | Source                             |
| -------------------------------------------------- | --------------------------------------------------------- | ------------------------------------------- | -------------------------- | ---- | ---------------------------------- |
| Yield strength (peak stress, ISO 527 or ASTM D638) | 65                                                        | 40 to 63                                    | 34 to 63                   | MPa  | [1], [4], [5], [10]                |
| Strain at yield                                    | 6.0                                                       | 4.9 to 5.8                                  | 5.8                        | %    | [1], [4], [5]                      |
| Tangent (hardening) modulus                        | Very small. The stress stays almost constant after yield. | 100 to 850 (apparent, from raster rotation) | No plastic range (brittle) | MPa  | [1], [4], [10]                     |
| Elongation at break                                | 100 to 125                                                | 3.8 to 12.2                                 | 2.0 to 2.8                 | %    | [1], [2], [4], [5], [8], [9], [11] |

Notes:

- Bulk PC yields at 65 MPa and breaks at 125% strain at the same stress [1]. Thus the hardening is almost zero. There is no yield drop.
- Printed XY: Cantrell et al. report a yield of 39.7 MPa and a maximum stress of 56.6 MPa for a +/-45 degrees raster [10]. This apparent hardening comes from the rotation of the raster, not from the material. In the Stratasys test the stress is constant from yield to break (57.9 to 57.3 MPa) [4].
- Printed Z: the Stratasys specimens show no yield point. They break at 35.5 MPa and 2.0% strain [4]. Cantrell et al. measure a yield of 34.5 to 35.8 MPa on upright specimens [10].
- The Prusament value of 63 MPa in the Z column is not a true interlayer value. Most of the load is carried by the perimeter roads. The interlayer tensile strength of the same filament is 21 MPa [5].

## 4. Strength and failure

| Property                                  | Bulk                             | Printed XY         | Printed Z                     | Unit   | Source                                                   |
| ----------------------------------------- | -------------------------------- | ------------------ | ----------------------------- | ------ | -------------------------------------------------------- |
| Tensile strength                          | 65 to 72                         | 42 to 69           | 21 to 53                      | MPa    | [1], [2], [4], [5], [6], [7], [8], [9], [10], [11], [12] |
| Compressive strength (yield, 100% infill) | 79 (at 10% strain)               | 244                | 290                           | MPa    | [2], [4]                                                 |
| Flexural strength                         | 90 to 97                         | 81 to 108          | 55 to 94                      | MPa    | [1], [2], [4], [5], [6], [8], [9]                        |
| Flexural modulus                          | 2 350 to 2 410                   | 2 050 to 2 640     | 1 620 to 2 200                | MPa    | [1], [2], [4], [5], [6], [8], [9]                        |
| Shear strength (in-plane, Iosipescu)      | 63.4 (ASTM D732)                 | 26 to 37           | No reliable data (interlayer) | MPa    | [2], [10], [12]                                          |
| Impact strength, notched                  | 65 (Charpy), 80 J/m (Izod, 3 mm) | 4.1 to 12 (Charpy) | No reliable data              | kJ/m^2 | [1], [2], [5], [6], [8]                                  |
| Elongation at break                       | 100 to 125                       | 3.8 to 12.2        | 2.0 to 2.8                    | %      | [1], [4], [8], [9], [11]                                 |

Failure:

- XY: ductile. The specimens show crazing and then crack slowly. The break surface shows opened crazes and river patterns [10], [11].
- Z: brittle. The part breaks between the layers at low strain (2.0 to 2.8%) and the strength is low [4], [6], [9].
- Under cyclic load PC fails by the joining of microcracks. This is more brittle than the monotonic behaviour [11].
- Interlayer adhesion ratio Z/XY (tensile strength): 0.35 (Bambu PC FR [7]), 0.42 to 0.46 (Gomez-Gras et al. [12]), 0.62 (Bambu PC [6]), 0.62 (Stratasys [4]), 0.76 (PolyLite [8]), 0.78 (PolyMax [9]). The interlayer tensile test of Prusament gives 21 MPa against 63 MPa, a ratio of 0.33 [5].

Variation: The chamber temperature controls the Z strength more than any other setting. The Stratasys tests use a chamber at 145 degrees C and give a Z/XY ratio of 0.62 [4], [10]. Desktop printers give 0.35 to 0.46 [12]. The nozzle temperature is 245 to 290 degrees C in the sources. Print speed and part cooling change the bond quality. The porosity of printed PC is high (11% in [11]) and the voids sit between the roads. Annealing at 85 to 100 degrees C for 6 to 12 h reduces the porosity and improves the strength [6]. Wet filament gives voids and weak bonds [13].

## 5. Cyclic (fatigue)

| Property                         | Value                                                                                                                                                          | Conditions                                                               | Source     |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | ---------- |
| Fatigue strength at 10^6 cycles  | Delta sigma 3.6 (7% of the tensile strength)                                                                                                                   | R = 0.05, 10 Hz, room temperature, XY, +/-45 degrees raster, 100% infill | [11]       |
| Longest life found               | 10^6 cycles at sigma_max 3.74 MPa and at 2.67 MPa (run-out)                                                                                                    | Same as above                                                            | [11]       |
| Other points                     | 8.3x10^5 cycles at 4.27 MPa. 6.0x10^5 cycles at 4.54 MPa. 2.2x10^5 to 3.0x10^5 cycles at 4.80 MPa. 1.1x10^4 cycles at 13.35 MPa. 3.4x10^3 cycles at 21.35 MPa. | Same as above                                                            | [11]       |
| Basquin coefficients, low cycle  | Delta sigma = 478.49 N^(-0.389), Delta sigma in MPa                                                                                                            | -                                                                        | [11]       |
| Basquin coefficients, high cycle | Delta sigma = 101.77 N^(-0.247), Delta sigma in MPa                                                                                                            | -                                                                        | [11]       |
| Stress ratio R                   | 0.05 (tension-tension), -1 and -0.5 (flexural)                                                                                                                 | -                                                                        | [11], [14] |
| Frequency                        | 10 Hz (tension-tension). The flexural test frequency is not given.                                                                                             | -                                                                        | [11], [14] |
| Self-heating                     | Measured, but no values. The hysteresis loop and the surface temperature increase during the test.                                                             | -                                                                        | [14]       |
| Creep                            | Bulk tensile creep modulus 2 200 MPa at 1 h and 1 900 MPa at 1 000 h. Printed: no reliable data.                                                               | 23 degrees C                                                             | [1]        |

Notes:

- The S-N curve of printed PC changes slope at about 10^5 cycles. Use the high cycle fit for long lives [11].
- The fatigue limit is very low (7% of the tensile strength) compared with PLA and PETG. The high porosity of the specimens is one cause [11].
- Puigoriol-Forcada et al. [14] tested printed PC in three point bending with the layers in three orientations. The XY orientation gives the shortest life and the YZ orientation the longest. The paper does not give a Basquin fit.
- The published fatigue data is for one material, one orientation and one infill. No data was found for the Z direction.

## 6. Recommended preset values

| Parameter         | Value | Unit   | Basis                                                                                                         |
| ----------------- | ----- | ------ | ------------------------------------------------------------------------------------------------------------- |
| density           | 1 200 | kg/m^3 | [1], [2], [4], [9]                                                                                            |
| E_xy              | 2 000 | MPa    | Mid range of the printed data [4], [5], [6], [9]                                                              |
| E_z               | 1 600 | MPa    | Low range: Bambu [6] and Cantrell et al. [10]                                                                 |
| nu_xy             | 0.37  | -      | [3], [10]                                                                                                     |
| nu_z              | 0.33  | -      | Low end of the Z range [10]                                                                                   |
| G_xz              | 600   | MPa    | Derived: E_z / (2 (1 + nu_z)). Below the measured in-plane value [10]                                         |
| yield_xy          | 45    | MPa    | Low half of the XY range [4], [5], [10]                                                                       |
| yield_z           | 28    | MPa    | Below the Z strength of Stratasys [4] and Gomez-Gras et al. [12], because the Z direction does not yield      |
| hardening modulus | 200   | MPa    | Engineering choice: the apparent XY hardening is about 800 MPa [10], and the Z direction does not harden      |
| tensile_xy        | 52    | MPa    | Low range of the data sheets [6], [9], [11]                                                                   |
| tensile_z         | 30    | MPa    | Low range of the desktop printer data [6], [10], [12]                                                         |
| shear strength    | 16    | MPa    | Derived: yield_z / sqrt(3). In the low part of the measured in-plane shear yield range, 14.7 to 22.8 MPa [10] |

The values are conservative because they use the low half of the data sheet ranges, the desktop printer results and not the heated chamber results, the weak Z direction controls the yield and shear values, and the hardening is one quarter of the apparent value.

## 7. Sources

1. Covestro, Makrolon 2 405 polycarbonate, ISO data sheet, edition 01.09.2015. https://www.picoplast.nl/uploads/Makrolon%202405%20-%20MDS%20-%20EN.pdf
2. Mitsubishi Chemical Advanced Materials, PC 1 000 extruded polycarbonate, ASTM product data sheet. https://polymershapes.com/wp-content/uploads/2025/08/Polymershapes_MitsubishiChemicalAdvancedMaterials_DataSheet-PC-1000.pdf
3. Goodfellow, polycarbonate supplier data (bulk typical values). https://www.azom.com/article.aspx?ArticleID=1934
4. Stratasys, FDM PC data sheet, values measured as printed (F900, T16 tip). https://www.stratasys.com/siteassets/materials/materials-catalog/fdm-materials/pc/mds_fdm_pc_0921a.pdf
5. Prusa Polymers, Prusament PC Blend technical data sheet v1.1. https://prusament.com/wp-content/uploads/2022/10/PCBlend_Prusament_TDS_2022_16_EN.pdf
6. Bambu Lab, PC technical data sheet V3.0. https://c.cdnmp.net/828809388/content/Info/BambuLab/Bambu_PC_Technical_Data_Sheet.pdf
7. Bambu Lab, PC FR technical data sheet V1.0. https://www.3ditaly.it/datasheet/Filamenti/bambu_lab_pc_fr/Bambu_PC_FR_Technical_Data_Sheet.pdf
8. Polymaker, PolyLite PC technical data sheet V5.5. https://polymaker-imweb.pages.dev/tds/polylite-pc.pdf
9. Polymaker, PolyMax PC technical data sheet v5.3. https://incept3d.com/datasheets/polymaker-polymax-pc-v5.3.pdf
10. Cantrell J. et al., "Experimental Characterization of the Mechanical Properties of 3D-Printed ABS and Polycarbonate Parts", Rapid Prototyping Journal, 2017. https://web.mae.ufl.edu/rapidpro/pages/3D%20Printing%20Paper%20Final%20Manuscript.pdf
11. Rodrigues A. et al., "Mechanical, Fatigue, and Thermal Characterization of ASA, Nylon 12, PC, and PC-ABS Manufactured by Fused Filament Fabrication (FFF)", Polymers 18(2):302, 2026. https://doi.org/10.3390/polym18020302
12. Gomez-Gras G., Abad M.D., Perez M.A., "Mechanical Performance of 3D-Printed Biocompatible Polycarbonate for Biomechanical Applications", Polymers 13(21):3669, 2021. https://doi.org/10.3390/polym13213669
13. Bambu Lab, filament drying guide. https://wiki.bambulab.com/en/filament-acc/filament/dry-filament
14. Puigoriol-Forcada J.M., Alsina A., Salazar-Martin A.G., Gomez-Gras G., Perez M.A., "Flexural fatigue properties of polycarbonate fused-deposition modelling specimens", Materials and Design 155:414-421, 2018. https://doi.org/10.1016/j.matdes.2018.06.018
