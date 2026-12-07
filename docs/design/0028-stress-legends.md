# Stress legends for walls and infill

Status: Done

## 1. Rule

This rule applies to the "stress" result field when `infill < 100 %`. At `infill = 100 %`, the display does not change.

| Item            | Walls                                             | Infill                                                                 |
| --------------- | ------------------------------------------------- | ---------------------------------------------------------------------- |
| Stress          | Von Mises of `stressComponents` at wall nodes     | Von Mises of `coreStressComponents` at core nodes                      |
| Strength        | `S_w = strengthXY`                                | `S_i = strengthXY * coreStrength`, the same value as the safety factor |
| Maximum         | `M_w`, the largest wall stress                    | `M_i`, the largest infill stress                                       |
| Color scale top | `k S_w`                                           | `k S_i`                                                                |
| Legend          | "Von Mises stress walls (MPa)", from 0 to `k S_w` | "Von Mises stress infill (MPa)", from 0 to `k S_i`                     |

`k = min(1, max(M_w / S_w, M_i / S_i))`. Thus the same color means the same fraction of the strength in the two regions. The region with the highest usage uses the full color range. When `k = 1`, each legend whose maximum is more than its strength shows "≥" at its top value, as now.

The surface and the slice use the wall scale on prisms and the infill scale on core tets, with the same element split as the safety factor field. The bands mode applies to each legend.

## 2. Wave SL1

| Content                                                                                                                                                                                                   | Acceptance                                                                                                                                                                                                                                                         |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `ViewPort.vue`: the two maxima, `k`, the two legends and the "≥" marks. `viewer.ts`: one color scale for each region on the surface and in the slice. One shared helper gives `k` and the two scale tops. | Tests: a helper test with the example `M_w = 20`, `S_w = 50`, `M_i = 3`, `S_i = 10` gives the tops 20 and 4. A component test shows one legend at 100 % infill and two legends with their labels below 100 %. A "≥" test for each legend. vitest and vue-tsc pass. |

## 3. Wave SL2

| Content                                                                                                                                                                                                                                                                                                                                                   | Acceptance                                                                                                                                                                                                                                                                                                          |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The infill legend shows only when the slice is on, because the infill is not visible without the slice. The safety factor legend puts `SF = 1` at exactly 2/3 of the ramp width, `SF = 2` at 1/3, `∞` at 0 and `0.67` at the end. The color map uses `1 / SF` divided by 1.5, so each tick sits at its value position, not at a `space-between` position. | Component tests: with the slice off, one stress legend ("Von Mises stress walls (MPa)"). With the slice on, two legends. The tick `1` of the safety factor legend has its center at 2/3 of the ramp (CSS `left: 66.667%` or equal). A test shows that the color map gives `SF = 1` at 2/3. vitest and vue-tsc pass. |
