# VTU export

Status: Done

The **Export .vtu** button at the end of the results section writes the result as `<part name>.vtu`. ParaView and PyVista can open this file. The button is disabled while a solve runs.

## 1. File

- The file is a VTK XML `UnstructuredGrid`, version 1.0, little endian, `header_type="UInt64"`.
- Each data array is inline binary in base64 with `vtkZLibDataCompressor`. Each array has one zlib block and a `NumberOfTuples` attribute.
- The cells are the quadratic cells of the solve mesh. One grid can contain all three types.

| FEAther cell | VTK cell                | VTK type |
| ------------ | ----------------------- | -------- |
| TET10        | `VTK_QUADRATIC_TETRA`   | 24       |
| PRISM15      | `VTK_QUADRATIC_WEDGE`   | 26       |
| PYRA13       | `VTK_QUADRATIC_PYRAMID` | 27       |

## 2. Frame and units

- The coordinates, the vectors and the tensors use the part frame (the frame of the STL file). The view rotation does not change the file.
- Lengths are in mm. Stresses are in MPa.

## 3. Point data

| Array                    | Type    | Components | Unit | Content                                                     |
| ------------------------ | ------- | ---------- | ---- | ----------------------------------------------------------- |
| `displacement`           | Float32 | 3          | mm   | Displacement                                                |
| `von_mises`              | Float32 | 1          | MPa  | von Mises stress                                            |
| `stress`                 | Float32 | 6          | MPa  | Stress tensor in the order XX, YY, ZZ, XY, YZ, XZ           |
| `region`                 | UInt8   | 1          |      | Region of the node, see section 5                           |
| `plastic_strain`         | Float32 | 1          |      | Equivalent plastic strain. Only for a solve with plasticity |
| `permanent_displacement` | Float32 | 3          | mm   | Displacement after unload. Only for a solve with plasticity |

Each node has the stress of its own region. A node on the wall has the wall stress. A node in the core has the core stress.

## 4. Cell data

| Array    | Type  | Content                           |
| -------- | ----- | --------------------------------- |
| `region` | UInt8 | Region of the cell, see section 5 |

## 5. Region codes

| Code | Point `region`                              | Cell `region`             |
| ---- | ------------------------------------------- | ------------------------- |
| 0    | Wall or solid. The node touches a raw cell. | Prism, pyramid or raw tet |
| 1    | Core. The node touches only infill cells.   | Infill tet of the core    |

A part with no wall and 100 % infill has only code 0.

## 6. Node order

- TET10 and PYRA13 use the VTK node order. No change is necessary.
- The PRISM15 triangle 0, 1, 2 turns away from the triangle 3, 4, 5. In the VTK wedge, the triangle 0, 1, 2 turns toward the triangle 3, 4, 5. Thus the writer changes the order of the nodes. VTK node `k` is FEAther node `m[k]`:

  `m = [0, 2, 1, 3, 5, 4, 8, 7, 6, 11, 10, 9, 12, 14, 13]`

- Source: the parametric coordinates and the faces of `vtkWedge` and `vtkQuadraticWedge`. From VTK 9.7, the wedge faces and the cell volume agree with these parametric coordinates. With this map, all cells have a positive volume in ParaView 6.2.1 and in PyVista with VTK 9.7.
