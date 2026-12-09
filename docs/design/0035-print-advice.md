# Print advice

Status: Done

The Results step gives a rough print advice: the least infill and a print direction that give a target safety factor. The advice uses the current stresses. It does not solve again. The functions are in `src/stores/advice.ts`.

## 1. Target

The "Target SF" field below "Estimate only, not certified." sets the target. The default is 2, the value of "Strong enough". The value must be more than 0. The study file does not keep it.

## 2. Candidates

`printCandidates` gives the print directions to examine:

- The current print direction.
- The direction that puts a face on the plate, for each flat face (`meanNormal(...).flat`) with at least 5 % of the surface area. `faceOnPlate` in `src/stores/use-print.ts` gives the rotation, the same as **Set face on plate**.

The faces go from the largest area. A direction parallel to a direction before it (`|d1 · d2| > 0.9999`) is not added, because `d` and `-d` give the same failure index.

For each candidate, `updateSafety` gives the failure index at each node with the candidate direction. `failureIndices` takes the largest index in the walls (`W`, the solid index of the nodes that are not core nodes) and in the core (`C`, the core index of the core and wall nodes).

## 3. Laws

Symbols: `r` is the current infill fraction, `r'` the new fraction, `m` the infill strength exponent, `n` the infill stiffness exponent. `S(x) = min(1, 1.32 x^m)` is the strength scale (`infillStrength`). `K(x) = V_w + V_c x^n` is the stiffness of the walls and the core side by side, with the wall volume `V_w` and the core volume `V_c` of the mesh.

The estimated safety factor is `1 / max(W', C')`.

### 3.1 Core, `r' < 1`

```
C' = C S(r) / S(r') max(1, r'/r)^n
```

- Less infill (`r' < r`): the core stress cannot be more than the stress of a core that carries the same strain. A softer core takes less stress at the same strain. Thus `C' = C S(r) / S(r')` is safe. Below the cap, the safety factor scales with `(r'/r)^m`.
- More infill (`r' > r`): the stiffer core takes at most `(r'/r)^n` more stress at the same strain. The strength grows with `(r'/r)^m`. Thus the safety factor scales with `(r'/r)^(m-n)`. The strain does not increase, because the part is stiffer.
- The cap: above `x = (1/1.32)^(1/m)` (approximately 86 % for `m = 1.89`), `S(x) = 1` and the strength does not grow. The stress continues to grow with `r'^n`. Thus the safety factor goes down above the cap.

### 3.2 Core, `r' = 1` (solid)

At 100 %, the core becomes solid material with the full strength. The estimate is

```
C' = C S(r) r^-n K(r) / K(1)
```

The term `C S(r) r^-n` is the failure index of a solid core at the current strain. The factor `K(r) / K(1)` is the decrease of the strain when the core is solid and the walls and the core carry the load side by side. This is safe: a load in series gives a larger decrease of the strain.

### 3.3 Walls

```
W' = W                    for r' >= r
W' = W K(r) / K(r')       for r' < r
```

- More infill: a stiffer core takes a part of the wall load. The estimate ignores this gain. This is safe.
- Less infill: the core takes less of the load. In the worst case, the walls and the core carry one load side by side. Then the strain, and thus the wall stress, scales with `K(r) / K(r')`. A load in series does not increase the wall stress. Thus the factor is an upper bound.

### 3.4 Solid result

A result at 100 % infill, or a mesh with no core volume, has no core nodes. Then each node can become a core node or a wall node. The estimate uses `V_w = 0`, `V_c = 1` and `C = W`. With these values, the laws give the bounds of a part that is all core.

## 4. Infill steps

`infillOption` examines the infill values 5 %, 10 %, ..., 100 % and the current infill. It gives the least value with an estimate of at least the target. If no value reaches the target, it gives the value with the largest estimate. The current infill is in the list, thus the advice never gives more infill than the current infill when the current infill reaches the target.

## 5. Ranking

`rankOptions` sorts the options:

1. The options that reach the target come first, from the least infill.
2. Then the higher safety factor.
3. Then the least infill.
4. Then the current print direction.

The first option is the advice. The UI shows the next 3 options in the closed "Other options" list.

## 6. UI

- When the first option has the current infill and the current direction, and it reaches the target, the UI shows no advice.
- When no option reaches the target, the UI shows: "The design is not strong enough for the target SF. The best is SF ≈ X at Y % infill, with Z. Change the shape, the material or the loads." Z is "the current print direction" or a face name with "on the plate", for example "the 2nd largest flat face (+X side) on the plate". **Apply** sets this best option.
- The advice is in its own "Improve printing parameters" section, below the results. One grey note under the options says that the values are rough estimates.
- When the result is outdated, the UI shows no advice.
- **Apply** opens the Material step and moves the print view into view. It changes the infill in approximately 400 ms, then turns the part in approximately 600 ms. With reduced motion, it sets the two values at once. The result becomes outdated. The app does not solve again.

## 7. Limits

- The estimate uses the stresses of the current solve. It does not find a new load path.
- With the layered material, the stiffness changes with the print direction. Thus the stresses of a new direction are approximate. Without the layered material, the stresses do not change with the direction, and the failure index of a new direction is exact.
- The laws are for a linear solve. With large rotation, large strain or plasticity, the estimate is approximate.
- The infill laws are for a common infill pattern. Other patterns can have other exponents (refer to [materials](../architecture/materials.md)).
