import type { BucklingData, GeneratedMesh, PartMesh, StoredMesh, StoredPart } from './core'
import type { Rotation } from './orientation'
import type {
  Load,
  MaterialValues,
  Result,
  StressResult,
  StudyEntry,
  Support,
  Unit,
} from './stores/project'
import {
  type VtkArray,
  dataArray,
  fromVtkStress,
  PRISM15_ORDER,
  readVtk,
  resultVtu,
  toVtkStress,
} from './vtu'
import { unzipSync, zipSync } from 'fflate'

export const FORMAT_VERSION = '1.0.0'

type ResultScalars = Pick<
  Result,
  | 'minSafetyFactor'
  | 'minSafetyFactorAt'
  | 'weakestCause'
  | 'maxDeformation'
  | 'maxDeformationAt'
  | 'maxDeformationNode'
  | 'maxVonMises'
  | 'maxVonMisesAt'
  | 'loadFraction'
  | 'note'
  | 'warnings'
  | 'maxStrain'
  | 'maxPlasticStrain'
  | 'openFaces'
>

export interface StudyJson {
  formatVersion: string
  part: { name: string; unit: Unit; simplify: { enabled: boolean; t: number } }
  orientation: { rotation: Rotation; printRotation: Rotation; printFace: number | null }
  material: { preset: string; values: MaterialValues }
  print: { infill: number; walls: number; lineWidth: number; followCurvature: boolean }
  points: number[]
  supports: Support[]
  loads: Load[]
  solve: {
    selfWeight: boolean
    largeRotation: boolean
    largeStrain: boolean
    plasticity: boolean
    buckling: boolean
  }
  mesh:
    | (Pick<GeneratedMesh, 'passes' | 'warnings' | 'wallVolume' | 'coreVolume'> & {
        current: boolean
      })
    | null
  results: ResultScalars | null
  buckling: { factors: Float64Array } | null
  convergence: StudyEntry[]
}

export interface SavedStudy {
  json: StudyJson
  stl: Uint8Array
  part: PartMesh
  scale: number
  /** The result mesh, else the current mesh. */
  mesh: GeneratedMesh | null
  result: Result | null
  buckling: BucklingData | null
}

export interface OpenedStudy {
  json: StudyJson
  stl: Uint8Array
  part: StoredPart
  mesh: StoredMesh | null
  points: Record<string, VtkArray>
  scale: number
}

const NUMBERS = new Map<unknown, number>([
  ['NaN', NaN],
  ['Infinity', Infinity],
  ['-Infinity', -Infinity],
])
const CELL_SIZES: Record<number, number> = { 24: 10, 26: 15, 27: 13 }

const scatter = (values: Float32Array, nodes: Uint32Array, count: number, size: number) => {
  const out = new Float32Array(count * size)
  nodes.forEach((node, i) => out.set(values.subarray(i * size, i * size + size), node * size))
  return out
}

const gather = (values: Float32Array, nodes: Uint32Array, size: number) => {
  const out = new Float32Array(nodes.length * size)
  nodes.forEach((node, i) => out.set(values.subarray(node * size, node * size + size), i * size))
  return out
}

const header = (type: string) =>
  `<?xml version="1.0"?>\n<VTKFile type="${type}" version="1.0" byte_order="LittleEndian" header_type="UInt64" compressor="vtkZLibDataCompressor">\n<${type}>\n`

const cells = async (connectivity: ArrayLike<number>, sizes: number[]) => {
  let end = 0
  const offsets = Int32Array.from(sizes, (size) => (end += size))
  return (
    (await dataArray('connectivity', 'Int32', 1, Int32Array.from(connectivity))) +
    (await dataArray('offsets', 'Int32', 1, offsets))
  )
}

/** VTK PolyData of the processed part: corners (`Verts`), feature edges (`Lines`), triangles (`Polys`). */
async function partVtp(mesh: PartMesh, scale: number) {
  const index = new Map<string, number>()
  const vertices: number[] = []
  const vertex = (positions: Float32Array, at: number) => {
    const point = [...positions.subarray(at * 3, at * 3 + 3)]
    const key = point.join()
    let id = index.get(key)
    if (id === undefined) {
      index.set(key, (id = index.size))
      vertices.push(...point)
    }
    return id
  }
  const triangles = Array.from(mesh.indices, (at) => vertex(mesh.positions, at))
  const edges: number[][] = Array.from({ length: mesh.edgeCount }, () => [])
  for (let segment = 0; segment < mesh.edgeIds.length / 2; segment++) {
    const edge = edges[mesh.edgeIds[segment * 2]!]!
    if (!edge.length) edge.push(vertex(mesh.edgePositions, segment * 2))
    edge.push(vertex(mesh.edgePositions, segment * 2 + 1))
  }
  const corners = Array.from({ length: mesh.vertexPositions.length / 3 }, (_, at) =>
    vertex(mesh.vertexPositions, at),
  )
  const counts = [corners.length, edges.length, mesh.triangleFace.length]
  const ids = (cell: number) =>
    Int32Array.from({ length: counts[0]! + counts[1]! + counts[2]! }, (_, at) => {
      for (let kind = 0; kind < cell; kind++) at -= counts[kind]!
      return at >= 0 && at < counts[cell]! ? (cell === 2 ? mesh.triangleFace[at]! : at) : -1
    })
  return `${header('PolyData')}<Piece NumberOfPoints="${vertices.length / 3}" NumberOfVerts="${counts[0]}" NumberOfLines="${counts[1]}" NumberOfStrips="0" NumberOfPolys="${counts[2]}">
<CellData Scalars="face_id">
${await dataArray('vertex_id', 'Int32', 1, ids(0))}${await dataArray('edge_id', 'Int32', 1, ids(1))}${await dataArray('face_id', 'Int32', 1, ids(2))}</CellData>
<Points>
${await dataArray(
  'Points',
  'Float64',
  3,
  Float64Array.from(vertices, (value) => value * scale),
)}</Points>
<Verts>
${await cells(
  corners,
  corners.map(() => 1),
)}</Verts>
<Lines>
${await cells(
  edges.flat(),
  edges.map((edge) => edge.length),
)}</Lines>
<Polys>
${await cells(
  triangles,
  counts.slice(2).flatMap((count) => Array(count).fill(3)),
)}</Polys>
</Piece>
</PolyData>
</VTKFile>
`
}

/** The mesh and the result fields. With no result, the mesh only. */
async function studyVtu(
  mesh: GeneratedMesh,
  result: Result | null,
  buckling: BucklingData | null,
  scale: number,
) {
  const count = mesh.nodeCount
  const surfaceNodes = mesh.surfaceNodes
  const points = [await dataArray('node_tag', 'UInt32', 2, mesh.nodeTags)]
  if (result) {
    points.push(
      await dataArray(
        'surface_von_mises',
        'Float32',
        1,
        scatter(result.fields.stress, surfaceNodes, count, 1),
      ),
    )
    const optional: [string, Float32Array | undefined, number][] = [
      ['core_stress', result.coreStressComponents && toVtkStress(result.coreStressComponents), 6],
      ['deformation_gradient', result.deformationGradients, 9],
      ['core_deformation_gradient', result.coreDeformationGradients, 9],
    ]
    for (const [name, data, size] of optional)
      if (data?.length === count * size) points.push(await dataArray(name, 'Float32', size, data))
  }
  const surface = surfaceNodes.length * 3
  const modes = buckling?.modes ?? new Float32Array()
  for (let mode = 0; mode < modes.length / surface; mode++)
    points.push(
      await dataArray(
        `buckling_mode_${mode + 1}`,
        'Float32',
        3,
        scatter(modes.subarray(mode * surface, (mode + 1) * surface), surfaceNodes, count, 3),
      ),
    )
  const fieldData =
    (await dataArray('boundary_faces', 'UInt32', 6, mesh.boundaryTriangles)) +
    (await dataArray(
      'boundary_face_id',
      'UInt32',
      1,
      mesh.boundaryFaceIds.filter((_, i) => i % 4 === 0),
    ))
  return resultVtu(result ?? { mesh, nodePositions: mesh.linePositions }, scale, points, fieldData)
}

export async function writeStudy(study: SavedStudy): Promise<Uint8Array> {
  const { mesh, result, scale, buckling } = study
  const json = JSON.stringify(
    study.json,
    (_, value) =>
      ArrayBuffer.isView(value)
        ? Array.from(value as Float64Array)
        : typeof value === 'number' && !Number.isFinite(value)
          ? String(value)
          : value,
    1,
  )
  const encoder = new TextEncoder()
  return zipSync({
    'study.json': encoder.encode(json),
    'part.stl': study.stl,
    'part.vtp': encoder.encode(await partVtp(study.part, scale)),
    ...(mesh && {
      'results.vtu': encoder.encode(await studyVtu(mesh, result, buckling, scale)),
    }),
  })
}

/** Throws an error with a message for the user if the file is not a valid study. */
export async function readStudy(
  bytes: Uint8Array,
  units: Record<Unit, number>,
): Promise<OpenedStudy> {
  const foreign = 'this is not a FEAther study'
  let entries: Record<string, Uint8Array>
  try {
    entries = unzipSync(bytes)
  } catch {
    throw new Error(foreign)
  }
  const text = (name: string) => {
    if (!entries[name]) throw new Error(`the study has no ${name}`)
    return new TextDecoder().decode(entries[name])
  }
  const raw = text('study.json')
  let json: StudyJson
  try {
    json = JSON.parse(raw, (_, value) => (NUMBERS.has(value) ? NUMBERS.get(value) : value))
  } catch {
    throw new Error(foreign)
  }
  if (typeof json?.formatVersion !== 'string') throw new Error(foreign)
  if (json.formatVersion !== FORMAT_VERSION)
    throw new Error(
      `the study has format version ${json.formatVersion}, and this FEAther opens version ${FORMAT_VERSION}`,
    )
  const scale = units[json.part?.unit]
  const valid =
    typeof json.part.name === 'string' &&
    scale !== undefined &&
    (json.mesh === null || typeof json.mesh?.passes === 'number') &&
    typeof json.results === 'object' &&
    (json.mesh !== null || json.results === null) &&
    [json.points, json.supports, json.loads, json.convergence].every(Array.isArray) &&
    [...json.supports, ...json.loads].every((item) => Array.isArray(item?.target?.ids))
  const invalid = 'the study is not valid'
  if (!valid) throw new Error(invalid)
  const stl = entries['part.stl']
  if (!stl) throw new Error('the study has no part.stl')
  const vtp = await readVtk(text('part.vtp')).catch(() => ({}) as never)
  const required = (section: Record<string, unknown> | undefined, name: string) => {
    const data = section?.[name]
    if (!data) throw new Error(invalid)
    return data as never
  }
  const verts = required(vtp.Verts, 'connectivity') as Int32Array
  const lineOffsets = required(vtp.Lines, 'offsets') as Int32Array
  const faceIds = required(vtp.CellData, 'face_id') as Int32Array
  const part: StoredPart = {
    vertices: Float64Array.from(
      required(vtp.Points, 'Points') as Float64Array,
      (value) => value / scale,
    ),
    triangles: Uint32Array.from(required(vtp.Polys, 'connectivity') as Int32Array),
    triangleFace: Uint32Array.from(faceIds.subarray(verts.length + lineOffsets.length)),
    edgePoints: Uint32Array.from(required(vtp.Lines, 'connectivity') as Int32Array),
    edgeOffsets: Uint32Array.from(lineOffsets, (_, i) => (i ? lineOffsets[i - 1]! : 0)),
    corners: Uint32Array.from(verts),
  }
  if (!json.mesh) return { json, stl, part, mesh: null, points: {}, scale }
  const vtu = await readVtk(text('results.vtu')).catch(() => ({}) as never)
  const connectivity = required(vtu.Cells, 'connectivity') as Int32Array
  const offsets = required(vtu.Cells, 'offsets') as Int32Array
  const types = required(vtu.Cells, 'types') as Uint8Array
  const regions = required(vtu.CellData, 'region') as Uint8Array
  const groups: Record<number, number[]> = { 24: [], 26: [], 27: [] }
  const rawTets: number[] = []
  types.forEach((type, cell) => {
    const vtk = connectivity.subarray(cell ? offsets[cell - 1]! : 0, offsets[cell]!)
    const group = groups[type]
    if (!group || vtk.length !== CELL_SIZES[type]) throw new Error(invalid)
    group.push(...(type === 26 ? PRISM15_ORDER.map((_, i) => vtk[PRISM15_ORDER.indexOf(i)]!) : vtk))
    if (type === 24) rawTets.push(regions[cell] ? 0 : 1)
  })
  const field = required(vtu, 'FieldData') as Record<string, Uint32Array>
  const positions = required(vtu.Points, 'Points') as Float32Array
  const arrays = json.results ? ['displacement', 'stress', 'region', 'surface_von_mises'] : []
  for (const name of [...arrays, 'node_tag']) required(vtu.PointData, name)
  if (Object.values(vtu.PointData!).some((data) => data.length % (positions.length / 3)))
    throw new Error(invalid)
  const mesh: StoredMesh = {
    ...json.mesh,
    nodes: Float64Array.from(positions, (value) => value / scale),
    tets: Uint32Array.from(groups[24]!),
    prisms: Uint32Array.from(groups[26]!),
    pyramids: Uint32Array.from(groups[27]!),
    rawTets: Uint8Array.from(rawTets),
    nodeTags: required(vtu.PointData, 'node_tag'),
    boundaryTriangles: required(field, 'boundary_faces'),
    faceIds: required(field, 'boundary_face_id'),
  }
  return { json, stl, part, mesh, points: vtu.PointData!, scale }
}

/** The solve result and the buckling result of an opened study, on the restored mesh. */
export function restoreResult(study: OpenedStudy, mesh: GeneratedMesh) {
  const { points, scale } = study
  const json = study.json as StudyJson & { results: ResultScalars }
  const nodes = mesh.surfaceNodes
  const count = mesh.nodeCount
  const array = (name: string) => points[name] as Float32Array | undefined
  const unscaled = (name: string) => array(name)?.map((value) => value / scale)
  const volumeDisplacement = unscaled('displacement')!
  const volumePlasticStrain = array('plastic_strain') ?? new Float32Array(count)
  const volumePermanentDisplacement = unscaled('permanent_displacement')
  const core = array('core_stress')
  const deformation = new Float32Array(nodes.length)
  nodes.forEach((node, i) => {
    deformation[i] = Math.hypot(
      ...volumeDisplacement.subarray(node * 3, node * 3 + 3).map((value) => value * scale),
    )
  })
  const result: StressResult = {
    ...json.results,
    mesh,
    stressComponents: fromVtkStress(array('stress')!),
    coreStressComponents: core ? fromVtkStress(core) : new Float32Array(),
    nodeRegions: points.region as Uint8Array,
    nodePositions: mesh.linePositions.slice(),
    volumeDisplacement,
    volumePermanentDisplacement,
    surfaceNodes: nodes,
    openFaces: Uint32Array.from(json.results.openFaces),
    volumePlasticStrain,
    deformationGradients: array('deformation_gradient') ?? new Float32Array(),
    coreDeformationGradients: array('core_deformation_gradient') ?? new Float32Array(),
    fields: {
      displacement: gather(volumeDisplacement, nodes, 3),
      deformation,
      stress: gather(array('surface_von_mises')!, nodes, 1),
      plasticStrain: gather(volumePlasticStrain, nodes, 1),
      permanentDisplacement:
        volumePermanentDisplacement && gather(volumePermanentDisplacement, nodes, 3),
    },
  }
  const factors = json.buckling && Float64Array.from(json.buckling.factors)
  const modes: Float32Array[] = []
  for (let mode = 1; array(`buckling_mode_${mode}`); mode++)
    modes.push(gather(array(`buckling_mode_${mode}`)!, nodes, 3))
  const all = new Float32Array(modes.length * nodes.length * 3)
  modes.forEach((mode, i) => all.set(mode, i * nodes.length * 3))
  const buckling: BucklingData | null = factors && { factors, modes: all }
  return { result, buckling }
}
