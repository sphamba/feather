# Units

## Core

The core uses one consistent unit system: mm, N, MPa and tonne. The core keeps the part coordinates in the units of the STL file. The app scales the lengths, the pressures and the density before each request (`UNITS` in `src/stores/project.ts`).

## User interface

| Quantity                    | Unit              | Note                                                         |
| --------------------------- | ----------------- | ------------------------------------------------------------ |
| Part file                   | mm, cm, m or inch | "Units in the file" in the Part step. The default is mm.     |
| Lengths that the user gives | mm                | Line width, wall thickness, load radius, slice offset.       |
| Force                       | N or kg           | A force in kg is a weight: `F = m g`, with `g = 9.81 m/s²`.  |
| Pressure                    | kPa or MPa        | Push or pull, normal to the face.                            |
| Moduli, strengths           | MPa               |                                                              |
| Density                     | kg/m³             | The part weight uses the density and the volume of the mesh. |
| Infill                      | %                 |                                                              |
| Results                     | MPa, mm, %        | Refer to [result fields](result-fields.md).                  |

## Number format

- The app, the validation report and the docs put a narrow no-break space (U+202F) between groups of 3 digits, for example 12 345.6 and 0.123 45. They group the digits on a side of the decimal point only when that side has 4 digits or more.
- The decimal sign is a point. Do not use a comma between groups of digits.
- Input fields, `.fea` files, JSON and code do not group digits.
- `group` in `src/stores/project.ts` applies this rule.

## Files

The units and frames of each value in a `.fea` file are in the [.fea specification](fea-format/README.md) section 9. **Export .vtu** writes the positions and the displacement in mm.

## Frame

The frame is right-handed. In the usage frame, +Z points up and gravity points to -Z. The print direction is the plate up axis in the part frame.
