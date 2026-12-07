# Stress colour range

Status: Done

## Plan

The Stress field colours show von Mises stress in MPa. The result does not keep the material used for its solve. The range therefore uses the current store value `p.strengthXY`.

1. Limit only the Stress maximum to the XY strength. Keep the real maximum in `result.maxVonMises` for the result data.

   ```ts
   if (field.value === 'stress') return Math.min(result.value?.maxVonMises ?? 0, p.strengthXY)
   ```

2. Detect an active cap. Do not add the strength prefix to a buckling legend.

   ```ts
   const stressCapped = computed(
     () =>
       bucklingMaximum.value === null &&
       field.value === 'stress' &&
       (result.value?.maxVonMises ?? 0) > p.strengthXY,
   )
   ```

3. Give the same capped `maximum.value` to `viewer.setField` and the legend. Add `p.strengthXY` to the result watch so that a material change updates the colours.

   ```ts
   viewer?.setField(field.value, maximum.value)
   ```

4. Use the existing half-range midpoint. Add the prefix only to the top label when the cap is active.

   ```vue
   <span>{{ stressCapped ? '≥ ' : '' }}{{ fmt(legendMaximum) }}</span>
   ```

5. Keep `markerText` unchanged. It continues to show the real stress from the result. Keep the other field calculations unchanged.

6. Keep `resultGradient` unchanged. It splits the normalized range into equal bands. The capped maximum maps those bands to the stress range.

## Tests

1. A maximum stress of 90 MPa with an XY strength of 45 MPa gives `viewer.setField('stress', 45)`. The banded legend has the top label `≥ 45` and no midpoint.
2. Without bands, the same result has the midpoint `22.5` and the top label `≥ 45`.
3. A maximum stress of 90 MPa with an XY strength of 100 MPa gives `viewer.setField('stress', 90)`. The legend has the midpoint `45` and the top label `90` without a prefix.
4. In both cases, the marker keeps the real maximum stress label `90 MPa`.
5. Run the component and viewer tests, all TypeScript tests, the type check, oxlint and oxfmt.
