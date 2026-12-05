# FEAther study file (.fea)

A study file holds the full state of a study: the part, the settings, the supports and loads, the mesh and the results. A study can have no mesh and no result. **Open FEAther study** restores this state, and the results show at once, with no new mesh and no new solve.

The app also keeps the current study as a study file in the browser. Refer to [development.md](development.md#current-study-in-the-browser).

## 1. Container

- The file is a zip archive with the extension `.fea`. The name is `<part name>.fea`.
- Each entry uses Deflate. The app writes and reads the zip with `fflate`.
- A user can unzip the file and open `part.vtp` and `results.vtu` in ParaView or PyVista.

| Entry         | Content                                                                                                       |
| ------------- | ------------------------------------------------------------------------------------------------------------- |
| `study.json`  | Format version, settings, supports, loads, scalar results, convergence study                                  |
| `part.stl`    | The STL file as the user imported it, byte for byte                                                           |
| `part.vtp`    | The processed part: triangles with face ids, feature edges with edge ids                                      |
| `results.vtu` | The volume mesh and the result fields, written by the same writer as Export VTU. Only if the study has a mesh |

## 2. Frame and units

- `part.vtp` and `results.vtu` use the part frame (the frame of `part.stl`), in mm. Stresses are in MPa.
- **Export VTU** also writes the part frame.
- `study.json` keeps the view rotation, the print rotation and the part unit as settings.

## 3. `study.json`

```json
{
  "formatVersion": "1.0.0",
  "part": { "name": "bracket.stl", "unit": "mm", "simplify": { "enabled": false, "t": 0.1 } },
  "orientation": { "rotation": [], "printRotation": [], "printFace": null },
  "material": { "preset": "PLA", "values": { "E": 0, "nu": 0, "...": 0 } },
  "print": { "infill": 100, "walls": 3, "lineWidth": 0.4, "followCurvature": false },
  "points": [],
  "supports": [],
  "loads": [],
  "solve": {
    "selfWeight": false,
    "largeRotation": false,
    "largeStrain": false,
    "plasticity": false,
    "buckling": false
  },
  "mesh": { "passes": 1, "warnings": [], "wallVolume": 0, "coreVolume": 0, "current": true },
  "results": { "minSafetyFactor": 0, "maxDeformation": 0, "...": 0 },
  "buckling": { "factors": [] },
  "convergence": []
}
```

- `material.preset` is the name of a material in the list, or `"Custom"`. `material.values` always holds all the values, so a file opens with the same material after a change to the material list.
- `supports`, `loads` and `points` use the same fields as the store. Their face, edge and vertex ids point to `part.vtp`.
- `mesh` holds the mesh data that is not in `results.vtu`. `current` is `false` when the setup changed after the solve. Then a new solve makes a new mesh. `mesh` is `null` when the study has no mesh.
- `results` holds the scalar results, the warnings and the notes. `results` is `null` when the study has no result.
- `convergence` holds the meshes of the convergence study, also when the study has no current result.
- `buckling` is `null` when the study has no buckling modes.
- JSON has no `NaN` and no infinity. The file writes these numbers as the strings `"NaN"`, `"Infinity"` and `"-Infinity"`.
- `formatVersion` is `1.0.0`.

## 4. `part.vtp`

- VTK XML PolyData, the same encoding as the VTU file (binary, base64, zlib). The points are Float64.
- Corner vertices (`Verts`) with the cell array `vertex_id`.
- Feature edges (`Lines`) with the cell array `edge_id`. Each edge is one polyline.
- Triangles (`Polys`) with the cell array `face_id`.
- Each cell has all three arrays. The value is `-1` for the other cell types.
- Open reads the processed part from this file. It does not run the face detection or the simplification again, so the ids stay the same after an app update.

## 5. `results.vtu`

- The cells, the arrays and the region codes of [vtu-export.md](vtu-export.md).
- The node positions are Float64. Open gives the same mesh. Open also accepts Float32 node positions.
- A missing `plastic_strain` array gives zero plastic strain.
- The study adds the arrays that the restore needs and that Export VTU does not write. ParaView shows them as usual arrays.

| Array                       | Data  | Type    | Components | Content                                                    |
| --------------------------- | ----- | ------- | ---------- | ---------------------------------------------------------- |
| `surface_von_mises`         | Point | Float32 | 1          | Nodal mean von Mises stress on the surface, 0 inside (MPa) |
| `node_tag`                  | Point | UInt32  | 2          | Kind and id of the part entity that holds the node         |
| `core_stress`               | Point | Float32 | 6          | Core stress of each node (MPa)                             |
| `deformation_gradient`      | Point | Float32 | 9          | Deformation gradient. Only for a nonlinear solve           |
| `core_deformation_gradient` | Point | Float32 | 9          | Core deformation gradient. Only for a nonlinear solve      |
| `buckling_mode_<n>`         | Point | Float32 | 3          | Buckling mode `n` on the surface, 0 inside (mm)            |
| `boundary_faces`            | Field | UInt32  | 6          | Corner and midside nodes of each boundary triangle         |
| `boundary_face_id`          | Field | UInt32  | 1          | Part face of each boundary triangle                        |

- The `node_tag` kinds are 0 (free), 1 (corner), 2 (edge), 3 (face) and 4 (inside the wall). The id is `4294967295` for kinds 0 and 4.
- The buckling factors are in `study.json`.
- With a mesh and no result, the file holds the cells, the cell array `region`, `node_tag` and the field data. It has no result arrays.
- With an outdated result, the file holds the mesh of the result.

## 6. Open

1. Read `study.json`, then set the part, the settings, the supports and the loads.
2. Read the processed part from `part.vtp`.
3. If the study has a mesh, read the mesh and the fields from `results.vtu`.
4. If the study has a result, compute the derived data again with the same code as after a solve: the surface fields, the safety factor, the failure cause.
5. Show the latest step that the state permits, with the same checks as the steps in the app:
   - Results, if the study has a result and the supports and loads pass the checks.
   - Else Solve, if the study has a result or a mesh, and the supports and loads pass the checks.
   - Else Supports and loads, if the study has a result, a mesh, a support, a load or a point.
   - Else Part.

   A new solve with the same setup sends the stored mesh to the worker and does not mesh again. A change to the setup makes the results outdated, as after a solve.

The app reads and checks all entries before it changes the state. A damaged file, a zip from another app, a missing entry or a newer `formatVersion` shows an error and keeps the current study.
