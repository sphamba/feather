# PETG (polyethylene terephthalate glycol)

PETG is an amorphous copolyester. It is tough, it has good layer adhesion, and it is more heat resistant than PLA. Use it for functional and mechanical parts.

## 1. Physical

| Property                                | Value                                                                                                                           | Unit      | Source        |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | --------- | ------------- |
| Density (filament)                      | 1 250 to 1 270                                                                                                                  | kg/m^3    | [1], [2], [3] |
| Glass transition temperature            | 80 to 81                                                                                                                        | degrees C | [1], [3]      |
| Melting temperature                     | Not applicable. PETG is amorphous.                                                                                              | degrees C | [1]           |
| Heat deflection temperature, 1.8 MPa    | 64 (bulk) to 75 (printed)                                                                                                       | degrees C | [1], [2], [3] |
| Heat deflection temperature, 0.45 MPa   | 70 (bulk) to 78 (printed)                                                                                                       | degrees C | [1], [3]      |
| Moisture absorption, 24 h, 23 degrees C | 0.13 (bulk, ISO 62)                                                                                                             | %         | [1]           |
| Effect of moisture                      | Small. Printed tensile strength is almost the same with dried and not dried filament. Wet filament gives stringing and bubbles. | -         | [11]          |

## 2. Elastic

| Property                          | Bulk (moulded)                              | Printed XY       | Printed Z        | Unit | Source                        |
| --------------------------------- | ------------------------------------------- | ---------------- | ---------------- | ---- | ----------------------------- |
| Young's modulus                   | 2 100                                       | 1 110 to 2 120   | 1 090 to 1 900   | MPa  | [1], [2], [3], [4], [5], [12] |
| Poisson's ratio                   | 0.38 (manufacturer value used in FE models) | No reliable data | No reliable data | -    | [7]                           |
| Shear modulus, in-plane G_xy      | No reliable data                            | No reliable data | -                | MPa  | -                             |
| Shear modulus, transverse G_xz    | No reliable data                            | -                | No reliable data | MPa  | -                             |
| Compressive modulus (100% infill) | No reliable data                            | 1 120 to 1 124   | 1 330            | MPa  | [7]                           |

Notes:

- Printed XY values: Prusament 1 500 MPa [2], Bambu PETG HF 1 810 MPa [4], PolyLite V5.4 2 117 MPa [3], Martins et al. 1 110 MPa [5].
- Printed Z values: Prusament 1 400 MPa [2], Bambu PETG HF 1 540 MPa [4], PolyLite V5.4 1 899 MPa [3], PolyLite V5.2 1 087 MPa [12].
- Guessasma et al. [6] give 478 to 491 MPa for printed +/-45 degrees specimens. This value is much lower than all other sources. We do not use it.

## 3. Plastic

| Property                                       | Bulk                                           | Printed XY                    | Printed Z                  | Unit | Source             |
| ---------------------------------------------- | ---------------------------------------------- | ----------------------------- | -------------------------- | ---- | ------------------ |
| Yield strength (peak stress at yield, ISO 527) | 50                                             | 39 to 47                      | 30                         | MPa  | [1], [2]           |
| Strain at yield                                | 4 (film)                                       | 5.1                           | 2.5                        | %    | [1], [2]           |
| Tangent (hardening) modulus                    | Softens after yield (yield drop, then necking) | Softens after yield (necking) | No plastic range (brittle) | MPa  | [1], [6]           |
| Elongation at break                            | 100 to 130                                     | 7.3 to 11.7                   | 3.3                        | %    | [1], [3], [5], [6] |

Notes:

- Bulk PETG has a yield peak at 50 MPa and breaks at 28 MPa after large drawing [1]. Thus the stress falls after yield.
- Printed XY specimens show necking before rupture [6].
- The XY yield range includes the Prusament "vertical ZX" (on edge) value of 50 MPa as an upper bound only. Its layers are parallel to the load.

## 4. Strength and failure

| Property                                  | Bulk                | Printed XY          | Printed Z        | Unit   | Source                  |
| ----------------------------------------- | ------------------- | ------------------- | ---------------- | ------ | ----------------------- |
| Tensile strength                          | 50 (at yield)       | 33 to 51            | 23 to 43         | MPa    | [1], [2], [3], [4], [5] |
| Compressive strength (yield, 100% infill) | No reliable data    | 14 to 31            | 22.5             | MPa    | [7], [8]                |
| Flexural strength                         | 68 to 70            | 64 to 70            | 48               | MPa    | [1], [3], [4]           |
| Flexural modulus                          | 2 000 to 2 100      | 1 900 to 2 050      | 1 810            | MPa    | [1], [3], [4]           |
| Shear strength (interlayer)               | No reliable data    | No reliable data    | No reliable data | MPa    | -                       |
| Impact strength, notched                  | 6.2 (Izod, ISO 180) | 2.6 to 6.2 (Charpy) | No reliable data | kJ/m^2 | [1], [3], [4]           |
| Elongation at break                       | 100 to 130          | 7.3 to 11.7         | 3.3              | %      | [1], [3], [5], [6]      |

Failure:

- XY: ductile. The specimen necks, shows stress whitening, and fails gradually [6], [9]. Notched specimens crack along the +/-45 degrees rasters (shear mode) [6].
- Z: brittle. The part breaks between layers at low strain (2.5 to 3.3%) [2], [3].
- Interlayer adhesion ratio Z/XY (tensile strength): 0.64 (Prusament [2]), 0.68 (Bambu [4]), 0.84 (PolyLite [3]).

Variation: The data sheets use different printers, nozzle temperatures (235 to 250 degrees C) and cooling settings. Thus the printed values change by a factor of up to 2 between sources. A higher nozzle temperature and less part cooling increase the Z strength. Guessasma et al. [6] show a better strength at 250 degrees C than at 240 degrees C. Heat treatment can increase the compressive strength by approximately 50% [8]. Moisture has a small effect on PETG strength [11].

## 5. Cyclic (fatigue)

| Property                           | Value                                                                             | Conditions                                                             | Source   |
| ---------------------------------- | --------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | -------- |
| Fatigue strength at 10^6 cycles    | No reliable data                                                                  | -                                                                      | -        |
| Longest life found                 | 0.8x10^5 to 1.9x10^5 cycles at sigma_max = 10.2 MPa (30% of UTS)                  | R = 0.2, 7 Hz, room temperature, XY, +/-45 degrees raster, 100% infill | [5]      |
| Other points                       | 1.2x10^4 to 1.5x10^4 cycles at 20.4 MPa. 1.7x10^4 to 4.1x10^4 cycles at 15.3 MPa. | Same as above                                                          | [5]      |
| Basquin coefficients (sigma_f', b) | No reliable data                                                                  | -                                                                      | -        |
| Stress ratio R                     | 0.2 [5], 0.4 [9]                                                                  | Tension-tension                                                        | [5], [9] |
| Frequency                          | 7 Hz                                                                              | -                                                                      | [5]      |
| Self-heating                       | No reliable data                                                                  | -                                                                      | -        |
| Creep                              | No reliable data                                                                  | -                                                                      | -        |

Notes:

- Published S-N data for printed PETG is scarce [9]. Dolzyk and Jung [10] studied the raster angle effect, but the data set is small [9].
- The S-N slope of PETG becomes steeper at low stress than the slope of PLA [5]. Thus do not extrapolate the S-N curve to 10^6 cycles.
- Fatigue damage shows as cracks and stress whitening [9].
- PETG has a low Tg (80 degrees C). Creep and self-heating can be important at high frequency or warm temperatures. No PETG data was found to quantify this.

## 6. Recommended preset values

| Parameter         | Value | Unit   | Basis                                                                          |
| ----------------- | ----- | ------ | ------------------------------------------------------------------------------ |
| density           | 1 270 | kg/m^3 | [1], [2]                                                                       |
| E_xy              | 1 600 | MPa    | Mid range of data sheets [2], [3], [4]                                         |
| E_z               | 1 400 | MPa    | Prusament Z [2], low range                                                     |
| nu_xy             | 0.38  | -      | [7]                                                                            |
| nu_z              | 0.38  | -      | [7] (no Z data)                                                                |
| G_xz              | 500   | MPa    | Derived: E_z / (2 (1 + nu))                                                    |
| yield_xy          | 35    | MPa    | Low range of [2], [4], [5]                                                     |
| yield_z           | 25    | MPa    | Between Bambu [4] and Prusament [2]                                            |
| hardening modulus | 20    | MPa    | Engineering choice: almost perfectly plastic, because PETG softens after yield |
| tensile_xy        | 38    | MPa    | Low to mid range [3], [4], [5]                                                 |
| tensile_z         | 25    | MPa    | Low range [2], [4]                                                             |
| shear strength    | 14    | MPa    | Derived: yield_z / sqrt(3). No measured data.                                  |

The values are conservative because they use the low half of the data sheet ranges, the weak Z direction controls the shear values, and the hardening is almost zero.

## 7. Sources

1. Eastman Eastar 6 763 copolyester, data sheet (Formerra, 2023). https://protolabs.com/media/pzub5tfo/eastar-6763.pdf
2. Prusa Polymers, Prusament PETG technical data sheet. https://cdn.shopify.com/s/files/1/1745/6181/files/PETG_TechSheet_ENG.pdf
3. Polymaker, PolyLite PETG technical data sheet V5.4. https://wiki.polymaker.com/polymaker-products/more-about-our-products/documents/technical-data-sheets/petg-pet/polylite-tm-petg
4. Bambu Lab, PETG HF technical data sheet (mirror copy). https://device.report/m/786f742fa054b8cdfea6c523800949d26b5fa3639447ef2cc6199ea0b27ad72e.pdf
5. Martins R.F. et al., "Mechanical Properties of Additively Manufactured Polymeric Materials, PLA and PETG, for Biomechanical Applications", Polymers 16(13):1868, 2024. https://pmc.ncbi.nlm.nih.gov/articles/PMC11243948/
6. Guessasma S., Belhabib S., Nouri H., "Printability and Tensile Performance of 3D Printed Polyethylene Terephthalate Glycol Using Fused Deposition Modelling", Polymers 11(7):1220, 2019. https://pmc.ncbi.nlm.nih.gov/articles/PMC6680790/
7. Mercado-Colmenero J.M. et al., "Experimental and Numerical Analysis for the Mechanical Characterization of PETG Polymers Manufactured with FDM Technology under Pure Uniaxial Compression Stress States for Architectural Applications", Polymers 12(10):2202, 2020. https://pmc.ncbi.nlm.nih.gov/articles/PMC7600181/
8. Zisopol D.G. et al., compressive strength of FDM printed PETG versus infill density, Engineering, Technology and Applied Science Research. https://etasr.com/index.php/ETASR/article/download/7063/3556/26796
9. Kim H.S., Huang S., "S-N Curve Characterisation for Composite Materials and Prediction of Remaining Fatigue Life Using Damage Function", Journal of Composites Science 5(3):76, 2021. https://www.mdpi.com/2504-477X/5/3/76
10. Dolzyk G., Jung S., "Tensile and Fatigue Analysis of 3D-Printed Polyethylene Terephthalate Glycol", Journal of Failure Analysis and Prevention 19(2):511-518, 2019. https://doi.org/10.1007/s11668-019-00631-z
11. Polytechnic of Leiria, thesis on filament dehumidification and printed tensile strength (PLA and PETG). https://iconline.ipleiria.pt/bitstreams/2e9720d9-91f5-428b-aad8-3b47b78c7b53/download
12. Polymaker, PolyLite PETG technical data sheet V5.2. https://cdn.shopify.com/s/files/1/0789/2979/files/PolyLite_PETG_TDS_V5.2.pdf
