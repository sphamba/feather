import type { Result } from './stores/project'
import { stressValues } from './viewer/result'

/** With no `volumeDisplacement`, the file holds the mesh only. */
export type VtuResult = Pick<Result, 'mesh' | 'nodePositions'> &
  Partial<
    Pick<
      Result,
      | 'volumeDisplacement'
      | 'stressComponents'
      | 'nodeRegions'
      | 'volumePlasticStrain'
      | 'volumePermanentDisplacement'
    >
  >

function base64(bytes: Uint8Array) {
  let text = ''
  for (let i = 0; i < bytes.length; i += 0x8000)
    text += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
  return btoa(text)
}

export type VtkArray = Float32Array | Float64Array | Uint8Array | Uint32Array | Int32Array
const TYPES = {
  Float32: Float32Array,
  Float64: Float64Array,
  UInt8: Uint8Array,
  UInt32: Uint32Array,
  Int32: Int32Array,
}

/** One zlib block, header and data in separate base64 runs (vtkZLibDataCompressor, header_type UInt64). */
export async function dataArray(
  name: string,
  type: keyof typeof TYPES,
  components: number,
  data: VtkArray,
) {
  const stream = new Response(data as VtkArray & ArrayBufferView<ArrayBuffer>).body!.pipeThrough(
    new CompressionStream('deflate'),
  )
  const compressed = new Uint8Array(await new Response(stream).arrayBuffer())
  const size = BigInt(data.byteLength)
  const header = new BigUint64Array([1n, size, size, BigInt(compressed.length)])
  return `<DataArray type="${type}" Name="${name}" NumberOfComponents="${components}" NumberOfTuples="${data.length / components}" format="binary">${base64(new Uint8Array(header.buffer))}${base64(compressed)}</DataArray>\n`
}

async function inflate(text: string) {
  const bytes = Uint8Array.from(atob(text), (char) => char.charCodeAt(0))
  const stream = new Response(bytes).body!.pipeThrough(new DecompressionStream('deflate'))
  return new Uint8Array(await new Response(stream).arrayBuffer())
}

/** Arrays of a file that `dataArray` wrote, by XML section and name. Throws on other encodings. */
export async function readVtk(text: string) {
  const sections: Record<string, Record<string, VtkArray>> = {}
  for (const [, section, body] of text.matchAll(/<(\w+)[^>]*>\s*(<DataArray[\s\S]*?)<\/\1>/g)) {
    const arrays: Record<string, VtkArray> = (sections[section!] = {})
    for (const [, attributes, data] of body!.matchAll(/<DataArray([^>]*)>([^<]*)<\/DataArray>/g)) {
      const attribute = (key: string) => new RegExp(`${key}="([^"]*)"`).exec(attributes!)?.[1]
      const Type = TYPES[attribute('type') as keyof typeof TYPES]
      if (!Type || attribute('format') !== 'binary') throw new Error('unknown data array')
      const raw = await inflate(data!.trim().slice(44))
      arrays[attribute('Name')!] = new Type(raw.buffer, 0, raw.length / Type.BYTES_PER_ELEMENT)
    }
  }
  return sections
}

const scaled = (data: Float32Array, scale: number) => data.map((value) => value * scale)

/** VTK symmetric order XX, YY, ZZ, XY, YZ, XZ. Input order is XX, YY, ZZ, YZ, ZX, XY. */
const VTK_STRESS = [0, 1, 2, 5, 3, 4]
export const toVtkStress = (components: Float32Array) =>
  components.map((_, i) => components[i - (i % 6) + VTK_STRESS[i % 6]!]!)
export const fromVtkStress = (components: Float32Array) =>
  components.map((_, i) => components[i - (i % 6) + VTK_STRESS.indexOf(i % 6)]!)

/** VTK wedge node for each FEAther prism node: the VTK triangle 0, 1, 2 turns toward the triangle 3, 4, 5. */
export const PRISM15_ORDER = [0, 2, 1, 3, 5, 4, 8, 7, 6, 11, 10, 9, 12, 14, 13]

/** VTK XML UnstructuredGrid in the part frame, mm and MPa. See docs/vtu-export.md. */
export async function resultVtu(
  result: VtuResult,
  scale: number,
  extraPoints: string[] = [],
  fieldData = '',
) {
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
  const { volumeDisplacement, stressComponents, nodeRegions } = result
  const points =
    volumeDisplacement && stressComponents && nodeRegions
      ? [
          await dataArray('displacement', 'Float32', 3, scaled(volumeDisplacement, scale)),
          await dataArray('von_mises', 'Float32', 1, stressValues(stressComponents)),
          await dataArray('stress', 'Float32', 6, toVtkStress(stressComponents)),
          await dataArray('region', 'UInt8', 1, nodeRegions),
        ]
      : []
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
        scaled(result.volumePermanentDisplacement, scale),
      ),
    )
  points.push(...extraPoints)
  return `<?xml version="1.0"?>
<VTKFile type="UnstructuredGrid" version="1.0" byte_order="LittleEndian" header_type="UInt64" compressor="vtkZLibDataCompressor">
<UnstructuredGrid>
${fieldData && `<FieldData>\n${fieldData}</FieldData>\n`}<Piece NumberOfPoints="${nodeCount}" NumberOfCells="${cellCount}">
<PointData Scalars="von_mises" Vectors="displacement" Tensors="stress">
${points.join('')}</PointData>
<CellData Scalars="region">
${await dataArray('region', 'UInt8', 1, regions)}</CellData>
<Points>
${await dataArray(
  'Points',
  'Float64',
  3,
  result.mesh.nodes.map((value) => value * scale),
)}</Points>
<Cells>
${await dataArray('connectivity', 'Int32', 1, connectivity)}${await dataArray('offsets', 'Int32', 1, offsets)}${await dataArray('types', 'UInt8', 1, types)}</Cells>
</Piece>
</UnstructuredGrid>
</VTKFile>
`
}
