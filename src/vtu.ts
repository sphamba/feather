import type { Rotation } from './orientation'
import type { Result } from './stores/project'
import { stressValues } from './viewer/result'

export type VtuResult = Pick<
  Result,
  | 'mesh'
  | 'nodePositions'
  | 'volumeDisplacement'
  | 'stressComponents'
  | 'nodeRegions'
  | 'volumePlasticStrain'
  | 'volumePermanentDisplacement'
>

function base64(bytes: Uint8Array) {
  let text = ''
  for (let i = 0; i < bytes.length; i += 0x8000)
    text += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  return btoa(text)
}

/** One zlib block, header and data in separate base64 runs (vtkZLibDataCompressor, header_type UInt64). */
async function dataArray(name: string, type: string, components: number, data: ArrayBufferView) {
  const stream = new Response(data as ArrayBufferView<ArrayBuffer>).body!.pipeThrough(
    new CompressionStream('deflate'),
  )
  const compressed = new Uint8Array(await new Response(stream).arrayBuffer())
  const size = BigInt(data.byteLength)
  const header = new BigUint64Array([1n, size, size, BigInt(compressed.length)])
  return `<DataArray type="${type}" Name="${name}" NumberOfComponents="${components}" format="binary">${base64(new Uint8Array(header.buffer))}${base64(compressed)}</DataArray>\n`
}

function rotateVectors(data: Float32Array, rotation: Rotation, scale: number) {
  const out = new Float32Array(data.length)
  for (let i = 0; i < data.length; i += 3)
    for (let row = 0; row < 3; row++)
      out[i + row] =
        scale *
        (rotation[row * 3]! * data[i]! +
          rotation[row * 3 + 1]! * data[i + 1]! +
          rotation[row * 3 + 2]! * data[i + 2]!)
  return out
}

/** R S R^T in the VTK symmetric order XX, YY, ZZ, XY, YZ, XZ. Input order is XX, YY, ZZ, YZ, ZX, XY. */
function rotateStress(components: Float32Array, r: Rotation) {
  const out = new Float32Array(components.length)
  for (let i = 0; i < components.length; i += 6) {
    const [xx, yy, zz, yz, zx, xy] = components.subarray(i, i + 6) as unknown as number[]
    const s = [xx!, xy!, zx!, xy!, yy!, yz!, zx!, yz!, zz!]
    const at = (a: number, b: number) => {
      let sum = 0
      for (let k = 0; k < 3; k++)
        for (let l = 0; l < 3; l++) sum += r[a * 3 + k]! * s[k * 3 + l]! * r[b * 3 + l]!
      return sum
    }
    out.set([at(0, 0), at(1, 1), at(2, 2), at(0, 1), at(1, 2), at(0, 2)], i)
  }
  return out
}

/** VTK wedge node for each FEAther prism node: the VTK triangle 0, 1, 2 turns toward the triangle 3, 4, 5. */
const PRISM15_ORDER = [0, 2, 1, 3, 5, 4, 8, 7, 6, 11, 10, 9, 12, 14, 13]

/** VTK XML UnstructuredGrid in the view frame, mm and MPa. See docs/vtu-export.md. */
export async function resultVtu(result: VtuResult, rotation: Rotation, scale: number) {
  const { tets, prisms, pyramids, rawTets } = result.mesh
  const groups: [Uint32Array, number[], number][] = [
    [tets, [...Array(10).keys()], 24],
    [prisms, PRISM15_ORDER, 26],
    [pyramids, [...Array(13).keys()], 27],
  ]
  const cellCount = tets.length / 10 + prisms.length / 15 + pyramids.length / 13
  const connectivity = new Int32Array(tets.length + prisms.length + pyramids.length)
  const offsets = new Int32Array(cellCount)
  const types = new Uint8Array(cellCount)
  const regions = new Uint8Array(cellCount)
  let cell = 0
  let end = 0
  for (const [nodes, order, type] of groups)
    for (let i = 0; i < nodes.length; i += order.length) {
      for (const local of order) connectivity[end++] = nodes[i + local]!
      offsets[cell] = end
      types[cell] = type
      regions[cell] = type === 24 && !rawTets[i / 10] ? 1 : 0
      cell++
    }
  const nodeCount = result.nodePositions.length / 3
  const points = [
    await dataArray(
      'displacement',
      'Float32',
      3,
      rotateVectors(result.volumeDisplacement, rotation, scale),
    ),
    await dataArray('von_mises', 'Float32', 1, stressValues(result.stressComponents)),
    await dataArray('stress', 'Float32', 6, rotateStress(result.stressComponents, rotation)),
    await dataArray('region', 'UInt8', 1, result.nodeRegions),
  ]
  if (result.volumePlasticStrain && result.volumePermanentDisplacement)
    points.push(
      await dataArray(
        'plastic_strain',
        'Float32',
        1,
        result.volumePlasticStrain.subarray(0, nodeCount),
      ),
      await dataArray(
        'permanent_displacement',
        'Float32',
        3,
        rotateVectors(result.volumePermanentDisplacement, rotation, scale),
      ),
    )
  return `<?xml version="1.0"?>
<VTKFile type="UnstructuredGrid" version="1.0" byte_order="LittleEndian" header_type="UInt64" compressor="vtkZLibDataCompressor">
<UnstructuredGrid>
<Piece NumberOfPoints="${nodeCount}" NumberOfCells="${cellCount}">
<PointData Scalars="von_mises" Vectors="displacement" Tensors="stress">
${points.join('')}</PointData>
<CellData Scalars="region">
${await dataArray('region', 'UInt8', 1, regions)}</CellData>
<Points>
${await dataArray('Points', 'Float32', 3, rotateVectors(result.nodePositions, rotation, scale))}</Points>
<Cells>
${await dataArray('connectivity', 'Int32', 1, connectivity)}${await dataArray('offsets', 'Int32', 1, offsets)}${await dataArray('types', 'UInt8', 1, types)}</Cells>
</Piece>
</UnstructuredGrid>
</VTKFile>
`
}
