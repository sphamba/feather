# Mesh slice

Status: Planned

The Solve step can cut the volume mesh with a plane, to show the elements inside the part. The colors show the element type or the aspect ratio of the tetrahedra. A second mode keeps the cut elements whole.

## 1. Rules

| Item            | Rule                                                                                                                                                                                                                                                                                    |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Place           | Meshing section of the Solve step, below **Show mesh lines**, only when a volume mesh is available                                                                                                                                                                                      |
| Controls        | The same as the Results step: **Slice** switch, **Plane normal** X, Y, Z, **Plane offset**, **Swap side**. When **Slice** is on, also **Color by** (segmented control: **Element type**, **Aspect ratio**) and the checkbox **Show whole elements** (off)                               |
| State           | One shared `slice` for the Solve and Results steps. New fields `colorBy: 'type' \| 'aspect'` and `whole: boolean`. The Results step ignores them                                                                                                                                        |
| Range and reset | In the Solve step, the range comes from the bounding box of the volume mesh. In the Results step, from the result. The slice resets when the shown mesh or result has a different bounding box                                                                                          |
| Element type    | Okabe-Ito colors. Tetrahedron blue `#0072B2`, prism orange `#E69F00`, pyramid bluish green `#009E73`                                                                                                                                                                                    |
| Aspect ratio    | Tetrahedra only: normalized radius ratio `R / (3 r)` of the 4 corner nodes, 1 for a regular tetrahedron. Scale 1 to 10 with the stress color map and the **Bands** setting of the Results step. Prisms and pyramids are gray (not rated)                                                |
| Colored faces   | The cut, the inner faces and the outer surface of the part all get the element colors while **Slice** is on                                                                                                                                                                             |
| Clean cut       | **Show whole elements** off. The fragment shader clips the outer surface (as in the Results step). The cap is the section of each element, in the color of the element                                                                                                                  |
| Whole elements  | **Show whole elements** on. An element is hidden when all its corner nodes are on the hidden side or on the plane. The view shows all the faces of the kept elements that have no kept neighbor: outer and inner faces. The outer surface is not clipped                                |
| Faces           | TET10 triangle faces: 4 triangles through the midside nodes. Quad faces with 8 nodes: 8 triangles around the serendipity center `-¼ Σ corners + ½ Σ midsides`                                                                                                                           |
| Mesh lines      | **Show mesh lines** also controls the element outlines on the cut (the section of each element face) and on the inner faces (element edges through the midside nodes)                                                                                                                   |
| Legend          | At the place of the color bar of the Results step. **Element type**: one row per type in the mesh, with a swatch, the name and the count. **Aspect ratio**: a ramp `1` to `10` (`≥ 10` if a tetrahedron is above), and a gray row **Prism, pyramid (not rated)** when the mesh has them |
| Update          | The mesh data (face neighbors, aspect ratios, element of each boundary triangle) is computed once for each mesh. The cut and the kept faces are computed again once for each animation frame after a plane change                                                                       |
| Other steps     | The Results step keeps its field slice with the same plane. The element colors show only in the Solve step                                                                                                                                                                              |

## 2. Code

| File                                 | Change                                                                                                                                                                                         |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/stores/use-results.ts`          | `slice.colorBy`, `slice.whole`. `sliceRange` and the reset use the volume mesh in the Solve step                                                                                               |
| `src/viewer/slice.ts`                | Pure functions: element faces and face neighbors, tetrahedron aspect ratio, kept faces for the whole mode, element section and outline segments for the clean cut. Reuse the cut of `sliceCap` |
| `src/viewer/slicing.ts`, `render.ts` | Mesh slice path for the Solve step: colored cap, colored outer surface (element of each boundary triangle), kept faces, outlines. The Results path does not change                             |
| `src/components/steps/SolveStep.vue` | The controls                                                                                                                                                                                   |
| `src/components/ViewPort.vue`        | `setSlice` in step 3, the legend                                                                                                                                                               |
| `docs/reference/ui/solve.md`         | The controls and the legend                                                                                                                                                                    |

## 3. Tests

- `slice.spec.ts`: the aspect ratio of a regular tetrahedron is 1, a flat tetrahedron gives more than 1. Two tetrahedra with a shared face: a plane that hides one gives the 4 faces of the other, a plane that cuts both gives the 6 outer faces and not the shared face. An element with all corners on the hidden side or on the plane is hidden. A prism and a pyramid give their faces with the correct triangle count. The section of one TET10 gives its outline segments.
- `SolveStep.spec.ts`: the **Slice** switch shows only with a volume mesh. **Color by** and **Show whole elements** show only when the slice is on.
- `ViewPort.spec.ts`: the Solve step legend shows only the element types of the mesh with their counts, and the aspect ratio ramp with the gray row.
- Store: in the Solve step, `sliceRange` comes from the volume mesh.

## 4. Waves

| Wave | Content         | Files                  | Needs |
| ---- | --------------- | ---------------------- | ----- |
| MS   | Sections 1 to 3 | The files of section 2 | none  |
