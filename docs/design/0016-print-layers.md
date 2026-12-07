# Print layers on the shaded part

Status: Done

## 1. Goal

All steps except 1. Part show the print layers on the shaded surface. The layers are a lighting effect only (normal mapping). The geometry, the picking and the result values do not change.

## 2. Model

| Item                | Value                                                                                                      |
| ------------------- | ---------------------------------------------------------------------------------------------------------- |
| Layer direction `d` | The print direction in the part frame (`printDirection`). In the plate preview, the plate up axis.         |
| Layer pitch `h`     | The line width from step 2 (`lineWidth`, default 0.4 mm).                                                  |
| Layer origin        | The lowest point of the part along `d`, so that the first layer starts on the plate.                       |
| Profile             | Each layer is a circular arc. The arc angle is 40° (the surface tilts from -20° to +20° across one layer). |

In the fragment shader:

1. `s = (dot(p, d) - s0) / h` and `f = fract(s) - 0.5`, with `f` from -0.5 to 0.5.
2. `t = normalize(d - dot(n, d) n)` is the layer direction in the surface plane.
3. `a = 2 f · 20°`. The lit normal is `n' = cos(a) n + sin(a) t`. At the top of a layer the normal tilts up, at the bottom it tilts down, so each layer looks convex.
4. Fade to the plain normal `n`:
   - when the surface is almost parallel to the layers, `|dot(n, d)|` from 0.85 to 0.95 (there `t` is not defined and the arcs do not show on a real print),
   - when a layer is smaller than about 2 pixels, `fwidth(s)` from 0.3 to 0.5 (no moiré).

## 3. Scope

| Item                                          | Layers                                         |
| --------------------------------------------- | ---------------------------------------------- |
| Shaded part, steps 2 to 5                     | Yes                                            |
| Result colour map                             | Yes (the colour stays, only the light changes) |
| Plate preview (print orientation)             | Yes                                            |
| Step 1. Part                                  | No                                             |
| Slice cap, x-ray, plate surface               | No                                             |
| Normal buffer for ambient occlusion and edges | No (keep the geometric normal)                 |

## 4. Tests

- The viewer sets the layer uniforms from the step, `printDirection` and `lineWidth`, and turns them off in step 1.
- The layer origin follows the part box along `d`.
- One small TypeScript copy of the normal function with checks: `n' = n` at `f = 0`, a tilt of ±20° at the layer edges, `n'` stays unit length, and no change when `n` is parallel to `d`.
