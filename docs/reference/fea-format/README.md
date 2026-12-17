# FEAther study file format (.fea)

Format version `1.11.0`

This specification tells how a FEAther study file (`.fea`) is made. Use it to read or write a study file with another tool. Section 1 gives an overview. Sections 2 to 14 are the full reference.

The key words "must", "must not" and "can" have their usual meaning. A reader is a tool that opens a study file. A writer is a tool that makes a study file.

## 1. Overview

A study file holds the full state of a study in FEAther: the part, the settings, the supports and the loads, the volume mesh and the results. A study can have no mesh and no result. When FEAther opens a study file, the results show at once. FEAther does not make a new mesh and does not solve again.

The file is a zip archive with 3 or 4 entries:

- `study.json`: the settings, the supports and the loads, and the scalar results.
- `part.stl`: the STL file as the user imported it.
- `part.vtp`: the processed part. Its faces, edges and corners have the ids that `study.json` uses.
- `results.vtu`: the volume mesh and the result fields. This entry is only in the file if the study has a mesh.

![The zip container of a study file and its four entries](container.svg)

You can unzip a study file and open `part.vtp` and `results.vtu` in [ParaView](https://www.paraview.org/) or [PyVista](https://pyvista.org/).

This is a short `study.json`. The part is a beam in mm. One face is fixed, and a force of 10 N pushes down on another face. The study has no mesh.

```json
{
  "formatVersion": "1.11.0",
  "app": { "version": "0.1.0" },
  "part": { "name": "beam.stl", "unit": "mm", "simplify": { "enabled": false, "t": 0.1 } },
  "orientation": {
    "rotation": [1, 0, 0, 0, 1, 0, 0, 0, 1],
    "printRotation": [1, 0, 0, 0, 1, 0, 0, 0, 1],
    "printFace": null
  },
  "material": {
    "preset": "PLA",
    "values": {
      "E": 2900,
      "nu": 0.36,
      "density": 1240,
      "yield": 45,
      "hardening": 20,
      "strengthXY": 45,
      "strengthZ": 26,
      "shearZ": 14,
      "infillExponent": 1.89,
      "infillModulusExponent": 1.37
    }
  },
  "print": { "infill": 100, "walls": 3, "lineWidth": 0.4, "followCurvature": false },
  "points": [],
  "supports": [{ "id": 1, "kind": "fixed", "target": { "type": "face", "ids": [0] } }],
  "loads": [
    {
      "id": 2,
      "kind": "force",
      "target": { "type": "face", "ids": [1] },
      "unit": "N",
      "vector": [0, 0, -10]
    }
  ],
  "solve": {
    "selfWeight": false,
    "largeRotation": false,
    "largeStrain": false,
    "plasticity": false,
    "buckling": false
  },
  "mesh": null,
  "results": null,
  "buckling": null,
  "convergence": []
}
```

## 2. Container

- The file is a zip archive. The file extension is `.fea`. FEAther gives the file the name `<part name>.fea`.
- FEAther writes each entry with Deflate. A reader must accept the zip methods Store and Deflate.
- The entry names are at the root of the archive, with no directory.

| Entry         | Required                     | Content                                      |
| ------------- | ---------------------------- | -------------------------------------------- |
| `study.json`  | Yes                          | JSON text in UTF-8. Refer to section 3       |
| `part.stl`    | Yes                          | The imported STL file. Refer to section 4    |
| `part.vtp`    | Yes                          | VTK XML PolyData. Refer to section 5         |
| `results.vtu` | Only if `mesh` is not `null` | VTK XML UnstructuredGrid. Refer to section 6 |

## 3. study.json

The [JSON Schema](study.schema.json) (draft 2020-12) gives the same rules in a form that a tool can read.

### 3.1 Numbers

JSON has no `NaN` and no infinity. A writer must write these numbers as the strings `"NaN"`, `"Infinity"` and `"-Infinity"`. Only the fields with the type "number or string" in the tables can have these strings. A reader must change these strings back to numbers only in these fields. In other fields, for example a part name, `"NaN"` is a string.

### 3.2 Top level

All the fields are required, but `app`.

| Field           | Type           | Content                                                         |
| --------------- | -------------- | --------------------------------------------------------------- |
| `formatVersion` | string         | `"1.11.0"`. Refer to section 10                                 |
| `app`           | object         | Optional. `version`: the version of the app that wrote the file |
| `part`          | object         | The part name, the unit and the simplification (3.3)            |
| `orientation`   | object         | The view rotation, the print rotation and the print face (3.4)  |
| `material`      | object         | The material (3.5)                                              |
| `print`         | object         | The print settings (3.6)                                        |
| `points`        | array          | The points that the user added on the surface (3.7)             |
| `supports`      | array          | The supports (3.8)                                              |
| `loads`         | array          | The loads (3.9)                                                 |
| `solve`         | object         | The solve switches (3.10)                                       |
| `mesh`          | object or null | The mesh data that is not in `results.vtu` (3.11)               |
| `results`       | object or null | The scalar results (3.12)                                       |
| `buckling`      | object or null | The buckling factors (3.13)                                     |
| `modal`         | object or null | Optional. The natural frequencies (3.15)                        |
| `convergence`   | array          | The convergence study (3.14)                                    |

### 3.3 part

| Field              | Type    | Allowed values          | Default | Content                                     |
| ------------------ | ------- | ----------------------- | ------- | ------------------------------------------- |
| `name`             | string  |                         |         | The name of the imported file               |
| `unit`             | string  | `mm`, `cm`, `m`, `inch` | `mm`    | The length unit of `part.stl`               |
| `simplify.enabled` | boolean |                         | `false` | `true` if FEAther deleted faces of the part |
| `simplify.t`       | number  | 0 to 1                  | 0.1     | The slider level for small faces            |
| `optimized`        | object  |                         |         | Only if FEAther optimized the shape (3.3.1) |

All the fields are required, except `optimized`. `part.vtp` holds the part after the face deletions and the shape optimization. A reader does not have to delete the faces or optimize the shape again. The faces of an optimized part keep the face ids of the part before the optimization, and the new surface has the next face id. A face that the optimization removed has no triangles. The edges and the corners keep their ids too. An edge or a corner that the optimization removed is a cell with no point, and the new edges and corners get the next ids.

#### 3.3.1 part.optimized

The values before the shape optimization, for the mass text of the Optimize subsection.

| Field        | Type   | Allowed values | Content                                                         |
| ------------ | ------ | -------------- | --------------------------------------------------------------- |
| `wallVolume` | number | 0 or more      | The wall volume of the mesh of the solved part, in part unit³   |
| `coreVolume` | number | 0 or more      | The infill volume of the mesh of the solved part, in part unit³ |
| `infill`     | number | 0 to 1         | The infill fraction of the solved part                          |
| `target`     | number | 0 to 1         | The volume to keep                                              |
| `reached`    | number | 0 to 1         | The volume fraction that the optimization reached               |

### 3.4 orientation

| Field           | Type               | Allowed values | Default  | Content                                            |
| --------------- | ------------------ | -------------- | -------- | -------------------------------------------------- |
| `rotation`      | array of 9 numbers |                | identity | The usage rotation `R`, a 3 × 3 matrix, row by row |
| `printRotation` | array of 9 numbers |                | identity | The print rotation `P`, a 3 × 3 matrix, row by row |
| `printFace`     | integer or null    | a face id      | `null`   | The face that the user put on the print bed        |

All the fields are required. Refer to section 9 for the frames.

### 3.5 material

| Field     | Type    | Allowed values                                       | Default | Content                                                                     |
| --------- | ------- | ---------------------------------------------------- | ------- | --------------------------------------------------------------------------- |
| `preset`  | string  | `PLA`, `PETG`, `ABS`, `Nylon`, `PC`, `TPU`, `Custom` | `PLA`   | The material in the app list                                                |
| `values`  | object  |                                                      |         | The material values                                                         |
| `layered` | boolean | `true`, `false`                                      | `false` | Optional. The stiffness is transversely isotropic along the print direction |

`values` always holds all the values. Thus a study opens with the same material after a change to the material list of the app. A reader must use `values` and not `preset`.

| Field in `values`       | Type   | Unit  | Allowed values | Content                                                                                                                   |
| ----------------------- | ------ | ----- | -------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `E`                     | number | MPa   | more than 0    | Young's modulus                                                                                                           |
| `nu`                    | number |       | 0 to 0.5       | Poisson's ratio                                                                                                           |
| `density`               | number | kg/m³ | 0 or more      | Density                                                                                                                   |
| `yield`                 | number | MPa   | more than 0    | Yield stress                                                                                                              |
| `hardening`             | number | MPa   | 0 or more      | Linear hardening modulus                                                                                                  |
| `strengthXY`            | number | MPa   | more than 0    | Strength in the layer plane                                                                                               |
| `strengthZ`             | number | MPa   | more than 0    | Strength across the layers                                                                                                |
| `shearZ`                | number | MPa   | more than 0    | Optional. Shear strength of the layer bond. If it is not there, the app uses the value of `preset`, else `0.64 strengthZ` |
| `infillExponent`        | number |       |                | Exponent of the infill strength law                                                                                       |
| `infillModulusExponent` | number |       |                | Exponent of the infill stiffness law                                                                                      |
| `Ez`                    | number | MPa   | more than 0    | Optional. Young's modulus across the layers                                                                               |
| `nuZ`                   | number |       | 0 to 0.5       | Optional. Poisson's ratio `nu_zx` across the layers                                                                       |
| `Gxz`                   | number | MPa   | more than 0    | Optional. Shear modulus across the layers                                                                                 |
| `id`                    | string |       |                | Optional. The name of the preset                                                                                          |
| `color`                 | string |       |                | Optional. The colour of the preset in the app                                                                             |
| `note`                  | string |       |                | Optional. A note about the material                                                                                       |
| `source`                | string |       |                | Optional. The source of the values                                                                                        |
| `plasticitySource`      | string |       |                | Optional. The source of the plasticity values                                                                             |

The first 9 fields are required. FEAther writes the optional fields for a preset, and always writes `Ez`, `nuZ` and `Gxz`. A reader uses these 3 values only when `layered` is `true`. Refer to `docs/design/0034-layered-material.md` for the stiffness and for the values of a file without these fields.

### 3.6 print

| Field             | Type    | Unit | Allowed values | Default | Content                                            |
| ----------------- | ------- | ---- | -------------- | ------- | -------------------------------------------------- |
| `infill`          | number  | %    | 5 to 100       | 100     | The infill density                                 |
| `walls`           | integer |      | 1 to 10        | 3       | The number of walls                                |
| `lineWidth`       | number  | mm   | more than 0    | 0.4     | The width of one wall line                         |
| `followCurvature` | boolean |      |                | `false` | `true` if the wall mesh follows the curved surface |
| `meshSize`        | number  | mm   | more than 0    | none    | The global element size of the volume mesh         |

All the fields are required, but `meshSize`. A file without `meshSize` uses the default size: the bounding box diagonal of the part / 4.

### 3.7 points

`points` is a flat list of x, y, z values: 3 numbers for each point. The length must be a multiple of 3. The positions are in the part frame and in the part unit. A support or a load uses a point with a vertex id. Refer to section 7.

### 3.8 supports

Each item is an object:

| Field         | Type              | Allowed values                      | Required      | Content                                                               |
| ------------- | ----------------- | ----------------------------------- | ------------- | --------------------------------------------------------------------- |
| `id`          | integer           | unique in supports and loads        | Yes           | The id of the item                                                    |
| `kind`        | string            | `fixed`, `rests`, `lift`, `contact` | Yes           | The support kind                                                      |
| `target.type` | string            | `face`, `edge`, `vertex`            | Yes           | The kind of the ids                                                   |
| `target.ids`  | array of integers | 0 or more                           | Yes           | The ids of the faces, edges or vertices                               |
| `radius`      | number or string  | 0 or more                           | No            | The radius of the region around an edge or a vertex, in the part unit |
| `bFaces`      | array of integers | face ids, 1 or more                 | For `contact` | The face ids of side B. The target is side A                          |

| Kind      | App name           | Content                                                                                   |
| --------- | ------------------ | ----------------------------------------------------------------------------------------- |
| `fixed`   | Fixed              | The target cannot move                                                                    |
| `rests`   | Resting            | The target cannot move along the surface normal. It can slide                             |
| `lift`    | Resting (can lift) | The same as `rests`, but the target can lift off. It cannot go into the support           |
| `contact` | Contact            | Side A and side B can touch and slide without friction. They cannot go through each other |

### 3.9 loads

Each item is a force, a pressure or a displacement. `kind` tells which. A force:

| Field    | Type                          | Allowed values               | Required | Content                                                                                                        |
| -------- | ----------------------------- | ---------------------------- | -------- | -------------------------------------------------------------------------------------------------------------- |
| `id`     | integer                       | unique in supports and loads | Yes      | The id of the item                                                                                             |
| `kind`   | string                        | `force`                      | Yes      |                                                                                                                |
| `target` | object                        |                              | Yes      | The same as for a support                                                                                      |
| `unit`   | string                        | `N`, `kg`                    | Yes      | `kg` is a mass. The force is the mass × 9.81 m/s²                                                              |
| `vector` | array of 3 numbers or strings |                              | Yes      | The total force on the target, in the usage frame                                                              |
| `radius` | number or string              | more than 0                  | No       | The radius of the region around an edge or a vertex, in the part unit. Required for an edge or a vertex target |

A pressure:

| Field    | Type             | Allowed values               | Required | Content                                                |
| -------- | ---------------- | ---------------------------- | -------- | ------------------------------------------------------ |
| `id`     | integer          | unique in supports and loads | Yes      | The id of the item                                     |
| `kind`   | string           | `pressure`                   | Yes      |                                                        |
| `target` | object           | faces only                   | Yes      | The same as for a support                              |
| `value`  | number or string | more than 0 in the app       | Yes      | The pressure                                           |
| `unit`   | string           | `kPa`, `MPa`                 | Yes      | The unit of `value`                                    |
| `sense`  | string           | `push`, `pull`               | Yes      | `push` acts into the part. `pull` acts out of the part |

A displacement moves the target by a set distance, as a rigid translation:

| Field    | Type                          | Allowed values               | Required | Content                                                                                                       |
| -------- | ----------------------------- | ---------------------------- | -------- | ------------------------------------------------------------------------------------------------------------- |
| `id`     | integer                       | unique in supports and loads | Yes      | The id of the item                                                                                            |
| `kind`   | string                        | `displacement`               | Yes      |                                                                                                               |
| `target` | object                        |                              | Yes      | The same as for a support                                                                                     |
| `unit`   | string                        | `mm`                         | Yes      | The unit of `vector`                                                                                          |
| `vector` | array of 3 numbers or strings | not zero                     | Yes      | The displacement of the target, in the usage frame                                                            |
| `radius` | number or string              | 0 or more                    | No       | The radius of the region around an edge or a vertex, in the part unit. The same rule as for a `fixed` support |
| `others` | string                        | `free`, `fixed`              | Yes      | `free` sets only the component along `vector`. `fixed` also holds the 2 other components at zero              |

An entity must not be in a `fixed` support and in a displacement, or in two displacements.

### 3.10 solve

The first 5 fields are booleans, are required, and have the default `false`. The last 7 fields are optional. A file without them uses the default.

| Field             | Content                                                                                                                                                              |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `selfWeight`      | Add the weight of the part. Gravity is −Z in the usage frame                                                                                                         |
| `largeRotation`   | Solve with large rotations                                                                                                                                           |
| `largeStrain`     | Solve with large strains                                                                                                                                             |
| `plasticity`      | Solve with plasticity                                                                                                                                                |
| `buckling`        | Find the buckling modes                                                                                                                                              |
| `modal`           | Find the vibration modes. Boolean, default `false`                                                                                                                   |
| `arcLength`       | Follow snap-through with arc-length control. Boolean, default `false`                                                                                                |
| `plasticUnload`   | With `plasticity`, unload to find the permanent deformation. Boolean, default `true`                                                                                 |
| `linearTolerance` | The relative residual at the end of the linear solve. Number from 1e-12 to 1e-2. Without it, 1e-4, or 1e-8 with `lift` supports, `contact` supports or displacements |
| `newtonTolerance` | The relative residual of the load at the end of each nonlinear load step. Number from 1e-12 to 1e-2. Without it, 1e-6, or 1e-5 with `plasticity`                     |
| `bucklingModes`   | The number of buckling modes. Integer from 1 to 10, default 3                                                                                                        |
| `modalModes`      | The number of vibration modes. Integer from 1 to 10, default 3                                                                                                       |

### 3.11 mesh

`mesh` is `null` if the study has no mesh. Else it is an object, and the file must have `results.vtu`.

| Field        | Type             | Unit       | Content                                                        |
| ------------ | ---------------- | ---------- | -------------------------------------------------------------- |
| `passes`     | integer          |            | The number of mesh passes                                      |
| `warnings`   | array of strings |            | The mesh warnings                                              |
| `wallVolume` | number or string | part unit³ | The volume of the walls, or of the full part with 100 % infill |
| `coreVolume` | number or string | part unit³ | The volume of the infill core                                  |
| `current`    | boolean          |            | `false` if the user changed the setup after the solve          |

All the fields are required.

### 3.12 results

`results` is `null` if the study has no result. A study with a result must have a mesh.

| Field                | Type                          | Unit      | Content                                                                                                                                                                                       |
| -------------------- | ----------------------------- | --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `minSafetyFactor`    | number or string              |           | The smallest safety factor                                                                                                                                                                    |
| `minSafetyFactorAt`  | array of 3 numbers or strings | part unit | The position of the smallest safety factor                                                                                                                                                    |
| `weakestCause`       | string                        |           | `material`, `layers` or `infill`: the strength that sets the smallest safety factor                                                                                                           |
| `maxDeformation`     | number or string              | mm        | The largest displacement                                                                                                                                                                      |
| `maxDeformationAt`   | array of 3 numbers or strings | part unit | The position of the largest displacement                                                                                                                                                      |
| `maxDeformationNode` | integer                       |           | The point index in `results.vtu` of the largest displacement                                                                                                                                  |
| `maxVonMises`        | number or string              | MPa       | The largest von Mises stress                                                                                                                                                                  |
| `maxVonMisesAt`      | array of 3 numbers or strings | part unit | The position of the largest von Mises stress                                                                                                                                                  |
| `loadFraction`       | number or string              |           | The fraction of the load that the solve applied. 1 for a full solve                                                                                                                           |
| `note`               | string                        |           | Optional. A note about the solve                                                                                                                                                              |
| `warnings`           | array of strings              |           | The solve warnings                                                                                                                                                                            |
| `maxStrain`          | number or string              |           | The largest strain of a nonlinear solve, else 0                                                                                                                                               |
| `maxPlasticStrain`   | number or string              |           | The largest plastic strain, else 0                                                                                                                                                            |
| `openFaces`          | array of integers             |           | The face ids of `lift` supports that lifted off, and the faces of `contact` supports that touch                                                                                               |
| `solver`             | string                        |           | Optional. The version of the solver that calculated the results                                                                                                                               |
| `reactions`          | array of objects              | N         | Optional. One item for each displacement and each `fixed`, `rests` and `lift` support: `id`, the id of the item, and `force`, the force that the item applies to the part, in the usage frame |
| `history`            | object                        |           | Optional. The load history (3.12.1)                                                                                                                                                           |

All the fields are required, but `note`, `solver`, `reactions` and `history`. If `solver` is missing or is not the version of the FEAther solver, FEAther shows the results as outdated, and tells the user to solve again. The positions are in the part frame. FEAther calculates the safety factor values again when it opens a study, from the stresses in `results.vtu`.

#### 3.12.1 history

`history` has the converged load steps of the solve, from zero load. Step 0 has zero load. A linear solve has 2 steps: zero load and the result. A nonlinear solve has each converged load step. With plasticity and `solve.plasticUnload`, the unload steps to zero load follow the step of the result.

| Field      | Type                        | Content                                                                                                                                                                                                     |
| ---------- | --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `scalars`  | array of numbers or strings | 4 values for each step: the load fraction, the maximum deformation in mm, the maximum von Mises stress in MPa and the maximum plastic strain                                                                |
| `items`    | array of objects            | One item for each load and each displacement, in the order of `loads`                                                                                                                                       |
| `supports` | array of objects            | Optional. One item for each `fixed`, `rests` and `lift` support: `id`, the id of the support, and `force`, 3 values for each step: the force that the support applies to the part, in N, in the usage frame |

Each object of `items` has these fields:

| Field          | Type                        | Unit | Content                                                                                    |
| -------------- | --------------------------- | ---- | ------------------------------------------------------------------------------------------ |
| `id`           | integer                     |      | The id of the load or of the displacement                                                  |
| `reaction`     | boolean                     |      | `true` for a displacement. Then `force` is its reaction force                              |
| `displacement` | array of numbers or strings | mm   | 3 values for each step: the mean displacement of the nodes of the item, in the usage frame |
| `force`        | array of numbers or strings | N    | 3 values for each step: the force that the item applies to the part, in the usage frame    |

The force of a load is the load fraction × the load. The force of a pressure on a part with large rotations is the pressure × the deformed area. The node fields of each step are the arrays `history_<field>_<step>` in `results.vtu` (6.3). The step of the result is the step with the largest load fraction. FEAther does not save the force-displacement curves. It calculates them from `items`.

### 3.13 buckling

`buckling` is `null` if the study has no buckling result. Else it has one field:

| Field     | Type                        | Content                                    |
| --------- | --------------------------- | ------------------------------------------ |
| `factors` | array of numbers or strings | The buckling load factors, from the lowest |

Mode `n` of `factors[n - 1]` is the array `buckling_mode_<n>` in `results.vtu`.

### 3.14 convergence

`convergence` holds one item for each mesh of the convergence study, from the first mesh. The list can have items when `results` is `null`.

| Field          | Type                          | Unit      | Required | Content                                                                               |
| -------------- | ----------------------------- | --------- | -------- | ------------------------------------------------------------------------------------- |
| `elements`     | integer                       |           | Yes      | The number of cells of the mesh                                                       |
| `nodes`        | integer                       |           | Yes      | The number of nodes of the mesh                                                       |
| `stress`       | number or string              | MPa       | Yes      | The stress at the smallest safety factor                                              |
| `safetyFactor` | number or string              |           | Yes      | The smallest safety factor                                                            |
| `at`           | array of 3 numbers or strings | part unit | Yes      | The position of the smallest safety factor                                            |
| `moved`        | boolean                       |           | No       | `true` if the position moved more than 10 % of the part diagonal from the item before |

### 3.15 modal

`modal` is optional. It is `null` or missing if the study has no vibration result. Else it has one field:

| Field         | Type                        | Unit | Content                                  |
| ------------- | --------------------------- | ---- | ---------------------------------------- |
| `frequencies` | array of numbers or strings | Hz   | The natural frequencies, from the lowest |

Mode `n` of `frequencies[n - 1]` is the array `vibration_mode_<n>` in `results.vtu`. Refer to `docs/design/0037-modal-analysis.md`.

## 4. part.stl

`part.stl` is the file that the user imported, byte for byte. It can be ASCII STL or binary STL. The coordinates are in the part unit (`part.unit`).

A reader does not have to read `part.stl`. `part.vtp` holds the processed part. FEAther keeps `part.stl` to process the part again, for example to restore the original geometry.

## 5. part.vtp

`part.vtp` is a VTK XML PolyData file. Refer to section 8.1 for the encoding. It holds the processed part with 3 cell types:

| VTK cells | Part entity   | Points of a cell                                             | Id array    |
| --------- | ------------- | ------------------------------------------------------------ | ----------- |
| `Verts`   | Corners       | 1, 0 for a removed corner                                    | `vertex_id` |
| `Lines`   | Feature edges | 2 or more (one polyline for each edge), 0 for a removed edge | `edge_id`   |
| `Polys`   | Triangles     | 3                                                            | `face_id`   |

`Strips` is empty.

| Section    | Array       | Type    | Components | Content                                |
| ---------- | ----------- | ------- | ---------- | -------------------------------------- |
| `Points`   | `Points`    | Float64 | 3          | The positions in mm, in the part frame |
| `CellData` | `vertex_id` | Int32   | 1          | The corner id, else −1                 |
| `CellData` | `edge_id`   | Int32   | 1          | The edge id, else −1                   |
| `CellData` | `face_id`   | Int32   | 1          | The face id, else −1                   |

Each cell array has one value for each cell. The cells are in the VTK order: all `Verts`, then all `Lines`, then all `Polys`.

- The corner id is the index of the cell in `Verts`. The edge id is the index of the cell in `Lines`.
- A face is a group of triangles. All the triangles of a face have the same `face_id`, 0 or more. The face ids do not have to be consecutive.
- Two cells can use the same point. FEAther writes each position one time.

## 6. results.vtu

`results.vtu` is a VTK XML UnstructuredGrid file. Refer to section 8.1 for the encoding. It holds the volume mesh and, if the study has a result, the result fields. **Export .vtu** in the app uses the same writer, with fewer arrays.

### 6.1 Cells

| Cell    | VTK cell                | VTK type | Nodes |
| ------- | ----------------------- | -------- | ----- |
| TET10   | `VTK_QUADRATIC_TETRA`   | 24       | 10    |
| PRISM15 | `VTK_QUADRATIC_WEDGE`   | 26       | 15    |
| PYRA13  | `VTK_QUADRATIC_PYRAMID` | 27       | 13    |

The nodes of each cell are in the VTK node order. Refer to the cell figures of the [VTK file formats](https://docs.vtk.org/en/latest/vtk_file_formats/vtk_legacy_file_format.html) and to the classes [`vtkQuadraticTetra`](https://vtk.org/doc/nightly/html/classvtkQuadraticTetra.html), [`vtkQuadraticWedge`](https://vtk.org/doc/nightly/html/classvtkQuadraticWedge.html) and [`vtkQuadraticPyramid`](https://vtk.org/doc/nightly/html/classvtkQuadraticPyramid.html). All cells have a positive volume.

### 6.2 Region codes

The walls of a print are solid. The core inside the walls has the infill density. The cells and the nodes have a region code:

| Code | Cell `region`                                               | Point `region`                     |
| ---- | ----------------------------------------------------------- | ---------------------------------- |
| 0    | A solid wall cell: a tetrahedron, prism or pyramid          | The node touches a wall cell       |
| 1    | An infill cell of the core: a tetrahedron, prism or pyramid | The node touches only infill cells |

All cell types can have each code. The wall layers are prisms and pyramids. A thin area of the part (a plate or a shell) can be columns of prisms and pyramids through its thickness, with wall and infill layers. The rules for the full part:

- With 100 % infill, all cells have code 0.
- With walls and no core (the part is thinner than two walls), all cells have code 0.
- With no wall and less than 100 % infill, all cells have code 1.

In a file of version 1.7.0 or older, only tetrahedra have code 1.

### 6.3 Arrays

The column "When" tells when the file has an array:

- Always: the file always has the array.
- Result: the file has the array if `results` is not `null`.
- Optional: the file can have the array if `results` is not `null`.

| Section     | Array                        | Type    | Components | Unit | When     | Content                                                        |
| ----------- | ---------------------------- | ------- | ---------- | ---- | -------- | -------------------------------------------------------------- |
| `Points`    | `Points`                     | Float64 | 3          | mm   | Always   | The node positions in the part frame                           |
| `Cells`     | `connectivity`               | Int32   | 1          |      | Always   | The nodes of the cells                                         |
| `Cells`     | `offsets`                    | Int32   | 1          |      | Always   | The end of each cell in `connectivity`                         |
| `Cells`     | `types`                      | UInt8   | 1          |      | Always   | The VTK cell type (6.1)                                        |
| `CellData`  | `region`                     | UInt8   | 1          |      | Always   | The cell region code (6.2)                                     |
| `PointData` | `node_tag`                   | UInt32  | 2          |      | Always   | The part entity of the node: a kind and an id (6.4)            |
| `PointData` | `displacement`               | Float32 | 3          | mm   | Result   | The displacement                                               |
| `PointData` | `von_mises`                  | Float32 | 1          | MPa  | Result   | The von Mises stress. A reader can ignore it                   |
| `PointData` | `stress`                     | Float32 | 6          | MPa  | Result   | The stress tensor in the order XX, YY, ZZ, XY, YZ, XZ          |
| `PointData` | `region`                     | UInt8   | 1          |      | Result   | The point region code (6.2)                                    |
| `PointData` | `surface_von_mises`          | Float32 | 1          | MPa  | Result   | The mean von Mises stress of the node on the surface, 0 inside |
| `PointData` | `core_stress`                | Float32 | 6          | MPa  | Optional | The core stress of each node, in the order of `stress`         |
| `PointData` | `plastic_strain`             | Float32 | 1          |      | Optional | The equivalent plastic strain. With plasticity only            |
| `PointData` | `permanent_displacement`     | Float32 | 3          | mm   | Optional | The displacement after unload. With plasticity only            |
| `PointData` | `deformation_gradient`       | Float32 | 9          |      | Optional | The deformation gradient, row by row. Nonlinear solve only     |
| `PointData` | `core_deformation_gradient`  | Float32 | 9          |      | Optional | The core deformation gradient. Nonlinear solve only            |
| `PointData` | `buckling_mode_<n>`          | Float32 | 3          | mm   | Optional | Buckling mode `n`, from 1, on the surface. 0 inside            |
| `PointData` | `vibration_mode_<n>`         | Float32 | 3          | mm   | Optional | Vibration mode `n`, from 1, on the surface. 0 inside           |
| `PointData` | `history_displacement_<s>`   | Float32 | 3          | mm   | Optional | The displacement at load step `s`, from 0                      |
| `PointData` | `history_von_mises_<s>`      | Float32 | 1          | MPa  | Optional | The mean von Mises stress at load step `s`                     |
| `PointData` | `history_stress_<s>`         | Float32 | 6          | MPa  | Optional | The stress at load step `s`, in the order of `stress`          |
| `PointData` | `history_core_stress_<s>`    | Float32 | 6          | MPa  | Optional | The core stress at load step `s`                               |
| `PointData` | `history_plastic_strain_<s>` | Float32 | 1          |      | Optional | The plastic strain at load step `s`. With plasticity only      |
| `FieldData` | `boundary_faces`             | UInt32  | 6          |      | Always   | The nodes of each boundary triangle (6.5)                      |
| `FieldData` | `boundary_face_id`           | UInt32  | 1          |      | Always   | The part face id of each boundary triangle                     |
| `FieldData` | `boundary_quads`             | UInt32  | 8          |      | Optional | The nodes of each boundary quadrilateral (6.5)                 |
| `FieldData` | `boundary_quad_id`           | UInt32  | 1          |      | Optional | The part face id of each boundary quadrilateral                |

FEAther writes `Points` as Float64 in both VTK files. A reader must also accept Float32 `Points`. Each `PointData` array has one tuple for each point. Each `CellData` array has one value for each cell. A missing `plastic_strain` array means zero plastic strain.

Each node has the stress of its own region. A node on the wall has the wall stress. A node in the core has the core stress in `stress` and in `core_stress`.

### 6.4 node_tag

`node_tag` gives 2 values for each node: the kind and the id of the part entity that holds the node.

| Kind | Content           | Id                          |
| ---- | ----------------- | --------------------------- |
| 0    | Free node         | 4294967295                  |
| 1    | On a corner       | The corner id of `part.vtp` |
| 2    | On a feature edge | The edge id of `part.vtp`   |
| 3    | On a face         | The face id of `part.vtp`   |
| 4    | Inside the part   | 4294967295                  |

### 6.5 Boundary faces

`boundary_faces` gives 6 point indices for each triangle on the surface of the mesh: the 3 corner nodes, then the 3 mid-edge nodes. `boundary_face_id` gives the part face of the same triangle, with the same index.

`boundary_quads` gives 8 point indices for each quadrilateral on the surface of the mesh: the 4 corner nodes, then the mid-edge nodes of the edges 0-1, 1-2, 2-3 and 3-0. The corners go around the face, counterclockwise when you look from outside the part. `boundary_quad_id` gives the part face of the same quadrilateral. The quadrilaterals are the sides of prisms on the surface of the part. The 2 arrays are both present or both missing. A file with no quadrilateral has neither.

The triangles and the quadrilaterals together are all the cell faces on the surface of the part. A reader of version 1.8.0 or older ignores the quadrilaterals, and then it does not have these faces.

## 7. Links between the files

The ids in `study.json` and `results.vtu` refer to the cells of `part.vtp`.

![The links from study.json and results.vtu to the ids of part.vtp](links.svg)

| From                                     | Refers to                                                                                                            |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `target.ids` with `target.type` `face`   | A `face_id` value of `part.vtp`                                                                                      |
| `target.ids` with `target.type` `edge`   | A `Lines` cell of `part.vtp`: an `edge_id` value                                                                     |
| `target.ids` with `target.type` `vertex` | A `Verts` cell of `part.vtp` if the id is less than the number of corners. Else the point `id − corners` of `points` |
| `orientation.printFace`                  | A `face_id` value of `part.vtp`                                                                                      |
| `results.openFaces`                      | A `face_id` value of `part.vtp`                                                                                      |
| `results.maxDeformationNode`             | A point index of `results.vtu`                                                                                       |
| `node_tag` ids in `results.vtu`          | A corner, an edge or a face of `part.vtp`, from the kind                                                             |
| `boundary_face_id` in `results.vtu`      | A `face_id` value of `part.vtp`                                                                                      |
| `boundary_quad_id` in `results.vtu`      | A `face_id` value of `part.vtp`                                                                                      |
| `buckling.factors[n − 1]`                | The array `buckling_mode_<n>` of `results.vtu`                                                                       |
| `modal.frequencies[n − 1]`               | The array `vibration_mode_<n>` of `results.vtu`                                                                      |
| Step `s` of `results.history`            | The arrays `history_<field>_<s>` of `results.vtu`                                                                    |
| `results.history.items[i].id`            | The `id` of an item of `loads`                                                                                       |
| `results.history.supports[i].id`         | The `id` of an item of `supports`                                                                                    |

The ids must stay the same between the files. Thus a reader must read the processed part from `part.vtp`. It must not find the faces again from `part.stl`.

## 8. VTK files

### 8.1 Encoding

`part.vtp` and `results.vtu` use the [VTK XML format](https://docs.vtk.org/en/latest/vtk_file_formats/vtkxml_file_format.html) with these attributes:

| Item                    | Value                         |
| ----------------------- | ----------------------------- |
| `VTKFile` `version`     | `1.0`                         |
| `VTKFile` `byte_order`  | `LittleEndian`                |
| `VTKFile` `header_type` | `UInt64`                      |
| `VTKFile` `compressor`  | `vtkZLibDataCompressor`       |
| `DataArray` `format`    | `binary` (inline base64)      |
| Compressed blocks       | One zlib block for each array |

Each `DataArray` has `type`, `Name`, `NumberOfComponents` and `NumberOfTuples`. The base64 text is the header of 4 UInt64 values (1, the raw size, the raw size, the compressed size), encoded alone, then the compressed data, encoded alone. The file has one `Piece`.

A reader that uses VTK can read the files with no change. A reader with its own parser must accept this encoding. Other VTK encodings (appended data, ASCII, more than one block) are not part of version `1.0.0`.

## 9. Units and frame

| Data                                                         | Frame       | Length unit |
| ------------------------------------------------------------ | ----------- | ----------- |
| `part.stl`                                                   | Part frame  | Part unit   |
| `part.vtp`, `results.vtu`                                    | Part frame  | mm          |
| `points`, positions in `results` and `convergence`, `radius` | Part frame  | Part unit   |
| `wallVolume`, `coreVolume`                                   |             | Part unit³  |
| `maxDeformation`                                             |             | mm          |
| Force `vector`                                               | Usage frame | N or kg     |
| Displacement `vector`                                        | Usage frame | mm          |
| `results.reactions`                                          | Usage frame | N           |
| `results.history.items`                                      | Usage frame | mm and N    |
| `results.history.supports`                                   | Usage frame | N           |

- The part frame is the frame of `part.stl`. The part unit is `part.unit`: 1 part unit is 1 mm, 10 mm (`cm`), 1 000 mm (`m`) or 25.4 mm (`inch`).
- Stresses and strengths are in MPa.
- The usage frame shows the part as it is used. A vector `u` in the usage frame is `R · p`, with `p` the same vector in the part frame and `R` the matrix `rotation`. Gravity is −Z in the usage frame.
- The print frame shows the part on the print bed. The print direction (the Z axis of the printer) in the part frame is `Pᵀ · [0, 0, 1]`, with `P` the matrix `printRotation`.

## 10. Version

`formatVersion` is the version of the format, with 3 numbers: major, minor and patch ([semantic versioning](https://semver.org/)). This specification describes version `1.11.0`.

| Change | Content                                                                                         | Example            |
| ------ | ----------------------------------------------------------------------------------------------- | ------------------ |
| Patch  | No change of the layout, for example a better text in this specification                        | `1.2.0` to `1.2.1` |
| Minor  | An addition that an older reader can ignore (section 12), for example an optional field         | `1.2.0` to `1.3.0` |
| Major  | A change that an older reader cannot read, for example a field with a new name, type or meaning | `1.2.0` to `2.0.0` |

Each change of the layout increases the version and adds a migration step to `MIGRATIONS` in `validate.js`. A step changes a `study.json` of one version to the subsequent version. A minor change can have no step, because its new fields are optional.

When a reader opens a file:

- If the version is older, the reader applies the migration steps in sequence, then reads the file.
- If the major version is the same and the minor version is newer, the reader opens the file and ignores the data that it does not know. FEAther shows a note.
- If the major version is newer, the reader must not open the file. FEAther shows: "This study was saved by a newer version of FEAther (format 2.0.0). Open it in the newest version of the app."
- If the major version is older and no migration step goes to the current major version, the reader must not open the file.

| Version  | Changes                                                                                                                          |
| -------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `1.0.0`  | The first version                                                                                                                |
| `1.1.0`  | The optional fields `app` and `results.solver`                                                                                   |
| `1.2.0`  | Displacement items in `loads`, and the optional field `results.reactions`                                                        |
| `1.3.0`  | The optional field `results.history` and the arrays `history_<field>_<s>`                                                        |
| `1.4.0`  | The optional field `solve.arcLength`                                                                                             |
| `1.5.0`  | The arrays `history_<field>_<s>` have the values of all the nodes                                                                |
| `1.6.0`  | The optional field `solve.plasticUnload`                                                                                         |
| `1.7.0`  | The optional fields `print.meshSize`, `solve.linearTolerance` and `solve.newtonTolerance`                                        |
| `1.8.0`  | Prisms and pyramids can have the cell region code 1 (infill)                                                                     |
| `1.9.0`  | The optional arrays `boundary_quads` and `boundary_quad_id` of `results.vtu`                                                     |
| `1.10.0` | The forces of the `fixed`, `rests` and `lift` supports in `results.reactions`, and the optional field `results.history.supports` |
| `1.11.0` | The optional field `part.optimized`                                                                                              |

## 11. Study states

A study file can hold a study in each state of the app. The table shows what each state writes.

| State                | `mesh`           | `results` | `buckling`       | `convergence`   | `results.vtu`                                 |
| -------------------- | ---------------- | --------- | ---------------- | --------------- | --------------------------------------------- |
| No mesh              | `null`           | `null`    | `null`           | `[]` or items   | No                                            |
| Mesh and no result   | `current: true`  | `null`    | `null`           | `[]` or items   | The mesh and the Always arrays only           |
| Outdated result      | `current: false` | object    | `null` or object | items           | The mesh of the result, and the result arrays |
| Current result       | `current: true`  | object    | `null`           | items           | The mesh and the result arrays                |
| Result with buckling | `current: true`  | object    | object           | items           | Also the arrays `buckling_mode_<n>`           |
| Convergence study    | `current: true`  | object    | `null` or object | 2 or more items | The mesh of the last result                   |

- A result with a vibration check also has `modal` and the arrays `vibration_mode_<n>`, the same as `buckling`.
- A result has `results.history` and the arrays `history_<field>_<s>`. A file of version 1.2.0 or older has no history. FEAther then shows no load history chart. In a file of version 1.3.0 or 1.4.0, the arrays `history_<field>_<s>` have the values of the surface nodes only, and 0 inside. FEAther then shows the slice and the color scale of the result at each step of the time bar.
- A file of version 1.9.0 or older has the reactions of the displacements only. FEAther then shows no support force arrows.
- A part with no setup is a study with no mesh, no support and no load.
- An outdated result is a result that does not agree with the setup. FEAther shows it, and a new solve makes a new mesh.

## 12. Extra data

A file can hold data that this specification does not describe:

- Unknown fields in `study.json`.
- Extra zip entries.
- Extra VTK arrays.

This data is valid. A reader must ignore it. The validator gives a warning for it, not an error. A writer that adds data must not change the meaning of the data in this specification.

## 13. Validator

This directory holds a validator, with no dependency:

- [`study.schema.json`](study.schema.json): the JSON Schema of `study.json`.
- [`validate.js`](validate.js): an ES module. `validateStudy(entries, schema)` takes the unzipped entries (entry name to bytes) and the schema. It returns the errors and the warnings. It checks the format version and applies the migration steps (`migrate`, section 10), then it checks the entries, `study.json` against the schema, the VTK arrays and their sizes, and the ids between the files. The module does not unzip. It uses `DecompressionStream` to read the VTK data.
- [`validate-cli.js`](validate-cli.js): a command for Node.js. It unzips with [fflate](https://github.com/101arrowz/fflate) and shows the result of each file.

```sh
node docs/reference/fea-format/validate-cli.js study.fea
```

The exit code is 1 if a file has an error. FEAther uses the same module when it opens a study. An error stops the open. A warning does not stop the open.

## 14. Licence

This specification text and its figures are licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The JSON Schema and the validator (`study.schema.json`, `validate.js` and `validate-cli.js`) are licensed under the [MIT licence](https://opensource.org/license/mit).
