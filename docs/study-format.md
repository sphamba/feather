# FEAther study file (.fea)

A study file holds the full state of a study: the part, the settings, the supports and loads, the mesh and the results. A study can have no mesh and no result. **Open FEAther study** restores this state, and the results show at once, with no new mesh and no new solve.

The format is in the [.fea format specification](fea-format-specification/README.md). This page tells how the app writes, checks and opens a study file.

The app also keeps the studies as study files in the browser. Refer to [development.md](development.md#studies-in-the-browser).

## 1. Write

- `writeStudy` in `src/study.ts` writes the zip with `fflate`. `exportStudy` in the project store collects the state.
- `results.vtu` uses the same writer as **Export .vtu** (`resultVtu` in `src/vtu.ts`, refer to [vtu-export.md](vtu-export.md)), with the extra arrays that the restore needs.
- With an outdated result, the file holds the mesh of the result.
- `part.vtp` holds the processed part. Open does not run the face detection or the simplification again, so the ids stay the same after an app update.

## 2. Check

- `readStudy` unzips the file and calls `validateStudy` of `docs/fea-format-specification/validate.js` with `study.schema.json`. The validator also decodes the VTK arrays, and `readStudy` uses these arrays.
- An error stops the open. The message shows the first 3 errors. A damaged file, a zip from another app, a missing entry or a newer `formatVersion` gives an error and keeps the current study.
- Warnings (extra data) do not stop the open.

## 3. Open

1. Read `study.json`, then set the part, the settings, the supports and the loads. A material with no `shearZ` gets the `shearZ` of its preset, else `0.64 strengthZ`. A study without `material.layered` opens with the layered material off. A study without `Ez`, `nuZ` and `Gxz` gets the preset values, or the isotropic values for `Custom` (`docs/layered-material.md`).
2. Read the processed part from `part.vtp`.
3. If the study has a mesh, read the mesh and the fields from `results.vtu`. Open also accepts Float32 node positions. A missing `plastic_strain` array gives zero plastic strain.
4. If the study has a result, compute the derived data again with the same code as after a solve: the surface fields, the safety factor, the failure cause.
5. Show the latest step that the state permits, with the same checks as the steps in the app:
   - Results, if the study has a result and the supports and loads pass the checks.
   - Else Solve, if the study has a result or a mesh, and the supports and loads pass the checks.
   - Else Supports and loads, if the study has a result, a mesh, a support, a load or a point.
   - Else Part.

   A new solve with the same setup sends the stored mesh to the worker and does not mesh again. A change to the setup makes the results outdated, as after a solve.
