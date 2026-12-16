import type {
  BucklingData,
  GeneratedMesh,
  ModalData,
  PartMesh,
  StoredMesh,
  StoredPart,
} from './core'
import type { Rotation } from './orientation'
import { gather, stepCount, type LoadHistory } from './stores/history'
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
  resultVtu,
  toVtkStress,
} from './vtu'
import { storedMesh } from './mesh'
import { unzipSync, zipSync } from 'fflate'
import schema from '../docs/reference/fea-format/study.schema.json'
import { type VtkFile, migrate, validateStudy } from '../docs/reference/fea-format/validate.js'

export { FORMAT_VERSION } from '../docs/reference/fea-format/validate.js'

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
  | 'reactions'
  | 'note'
  | 'solver'
  | 'warnings'
  | 'maxStrain'
  | 'maxPlasticStrain'
  | 'openFaces'
>

export interface StudyJson {
  formatVersion: string
  app?: { version: string }
  part: { name: string; unit: Unit; simplify: { enabled: boolean; t: number } }
  orientation: { rotation: Rotation; printRotation: Rotation; printFace: number | null }
  material: { preset: string; values: MaterialValues; layered?: boolean }
  print: {
    infill: number
    walls: number
    lineWidth: number
    followCurvature: boolean
    meshSize?: number
  }
  points: number[]
  supports: Support[]
  loads: Load[]
  solve: {
    selfWeight: boolean
    largeRotation: boolean
    largeStrain: boolean
    plasticity: boolean
    buckling: boolean
    modal?: boolean
    arcLength?: boolean
    plasticUnload?: boolean
    linearTolerance?: number
    newtonTolerance?: number
    bucklingModes?: number
    modalModes?: number
  }
  mesh:
    | (Pick<GeneratedMesh, 'passes' | 'warnings' | 'wallVolume' | 'coreVolume'> & {
        current: boolean
      })
    | null
  results:
    | (ResultScalars & { history?: Pick<LoadHistory, 'scalars' | 'items' | 'supports'> })
    | null
  buckling: { factors: Float64Array } | null
  modal?: { frequencies: Float64Array } | null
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
  modal: ModalData | null
}

export interface OpenedStudy {
  json: StudyJson
  stl: Uint8Array
  part: StoredPart
  mesh: StoredMesh | null
  points: Record<string, VtkArray>
  scale: number
  /** A message for the user about the format version, else empty. */
  note: string
}

const NUMBERS = new Map<unknown, number>([
  ['NaN', NaN],
  ['Infinity', Infinity],
  ['-Infinity', -Infinity],
])
const NUMBER_KEYS = new Set([
  'wallVolume',
  'coreVolume',
  'minSafetyFactor',
  'minSafetyFactorAt',
  'maxDeformation',
  'maxDeformationAt',
  'maxVonMises',
  'maxVonMisesAt',
  'loadFraction',
  'force',
  'scalars',
  'displacement',
  'maxStrain',
  'maxPlasticStrain',
  'factors',
  'stress',
  'safetyFactor',
  'at',
  'radius',
  'vector',
  'value',
])
const reviveNumber = (value: unknown): unknown =>
  Array.isArray(value) ? value.map(reviveNumber) : NUMBERS.has(value) ? NUMBERS.get(value) : value

const scatter = (values: Float32Array, nodes: Uint32Array, count: number, size: number) => {
  const out = new Float32Array(count * size)
  nodes.forEach((node, i) => out.set(values.subarray(i * size, i * size + size), node * size))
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
  modal: ModalData | null,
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
    const history = result.history
    for (let step = 0; history && step < stepCount(history); step++) {
      const steps: [string, Float32Array | undefined, number][] = [
        ['displacement', history.displacement, 3],
        ['von_mises', history.stress, 1],
        ['stress', history.stressComponents, 6],
        ['core_stress', history.coreStressComponents, 6],
        ['plastic_strain', history.plasticStrain, 1],
      ]
      for (const [name, data, size] of steps) {
        const values = data?.subarray(step * count * size, (step + 1) * count * size)
        if (values)
          points.push(
            await dataArray(
              `history_${name}_${step}`,
              'Float32',
              size,
              size === 6 ? toVtkStress(values) : values,
            ),
          )
      }
    }
  }
  const surface = surfaceNodes.length * 3
  for (const [name, modes] of [
    ['buckling_mode', buckling?.modes],
    ['vibration_mode', modal?.modes],
  ] as const)
    for (let mode = 0; modes && mode < modes.length / surface; mode++)
      points.push(
        await dataArray(
          `${name}_${mode + 1}`,
          'Float32',
          3,
          scatter(modes.subarray(mode * surface, (mode + 1) * surface), surfaceNodes, count, 3),
        ),
      )
  const faceIds = storedMesh(mesh).faceIds
  const triangles = mesh.boundaryTriangles.length / 6
  let fieldData =
    (await dataArray('boundary_faces', 'UInt32', 6, mesh.boundaryTriangles)) +
    (await dataArray('boundary_face_id', 'UInt32', 1, faceIds.subarray(0, triangles)))
  if (mesh.boundaryQuads.length)
    fieldData +=
      (await dataArray('boundary_quads', 'UInt32', 8, mesh.boundaryQuads)) +
      (await dataArray('boundary_quad_id', 'UInt32', 1, faceIds.subarray(triangles)))
  return resultVtu(result ?? { mesh, nodePositions: mesh.linePositions }, scale, points, fieldData)
}

export async function writeStudy(study: SavedStudy): Promise<Uint8Array> {
  const { mesh, result, scale, buckling, modal } = study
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
      'results.vtu': encoder.encode(await studyVtu(mesh, result, buckling, modal, scale)),
    }),
  })
}

const vtkData = (file: VtkFile, section: string, name: string) =>
  file.arrays[section]![name]!.data as never

/** Throws an error with a message for the user if the file is not a valid study. */
export async function readStudy(
  bytes: Uint8Array,
  units: Record<Unit, number>,
): Promise<OpenedStudy> {
  let entries: Record<string, Uint8Array>
  try {
    entries = unzipSync(bytes)
  } catch {
    throw new Error('this is not a FEAther study')
  }
  const { errors, files } = await validateStudy(entries, schema)
  if (errors.length) throw new Error(errors.slice(0, 3).join(', '))
  const { json, note }: { json: StudyJson; note: string } = migrate(
    JSON.parse(new TextDecoder().decode(entries['study.json']), (key, value) =>
      NUMBER_KEYS.has(key) ? reviveNumber(value) : value,
    ),
  )
  const scale = units[json.part.unit]
  const stl = entries['part.stl']!
  const vtp = files['part.vtp']!
  const verts: Int32Array = vtkData(vtp, 'Verts', 'connectivity')
  const lineOffsets: Int32Array = vtkData(vtp, 'Lines', 'offsets')
  const faceIds: Int32Array = vtkData(vtp, 'CellData', 'face_id')
  const part: StoredPart = {
    vertices: Float64Array.from(
      vtkData(vtp, 'Points', 'Points') as Float64Array,
      (value) => value / scale,
    ),
    triangles: Uint32Array.from(vtkData(vtp, 'Polys', 'connectivity') as Int32Array),
    triangleFace: Uint32Array.from(faceIds.subarray(verts.length + lineOffsets.length)),
    edgePoints: Uint32Array.from(vtkData(vtp, 'Lines', 'connectivity') as Int32Array),
    edgeOffsets: Uint32Array.from(lineOffsets, (_, i) => (i ? lineOffsets[i - 1]! : 0)),
    corners: Uint32Array.from(verts),
  }
  if (!json.mesh) return { json, stl, part, mesh: null, points: {}, scale, note }
  const vtu = files['results.vtu']!
  const connectivity: Int32Array = vtkData(vtu, 'Cells', 'connectivity')
  const offsets: Int32Array = vtkData(vtu, 'Cells', 'offsets')
  const types: Uint8Array = vtkData(vtu, 'Cells', 'types')
  const regions: Uint8Array = vtkData(vtu, 'CellData', 'region')
  const groups: Record<number, number[]> = { 24: [], 26: [], 27: [] }
  const rawCells: number[] = []
  types.forEach((type, cell) => {
    const vtk = connectivity.subarray(cell ? offsets[cell - 1]! : 0, offsets[cell]!)
    groups[type]!.push(
      ...(type === 26 ? PRISM15_ORDER.map((_, i) => vtk[PRISM15_ORDER.indexOf(i)]!) : vtk),
    )
    rawCells.push(regions[cell] ? 0 : 1)
  })
  const points = Object.fromEntries(
    Object.entries(vtu.arrays.PointData!).map(([name, { data }]) => [name, data]),
  )
  const field = (name: string) =>
    (vtu.arrays.FieldData![name]?.data ?? new Uint32Array()) as Uint32Array
  const [triangleIds, quadIds] = [field('boundary_face_id'), field('boundary_quad_id')]
  const boundaryIds = new Uint32Array(triangleIds.length + quadIds.length)
  boundaryIds.set(triangleIds)
  boundaryIds.set(quadIds, triangleIds.length)
  const mesh: StoredMesh = {
    ...json.mesh,
    nodes: Float64Array.from(
      vtkData(vtu, 'Points', 'Points') as Float64Array,
      (value) => value / scale,
    ),
    tets: Uint32Array.from(groups[24]!),
    prisms: Uint32Array.from(groups[26]!),
    pyramids: Uint32Array.from(groups[27]!),
    rawCells: Uint8Array.from(rawCells),
    nodeTags: vtkData(vtu, 'PointData', 'node_tag'),
    boundaryTriangles: field('boundary_faces'),
    boundaryQuads: field('boundary_quads'),
    faceIds: boundaryIds,
  }
  return { json, stl, part, mesh, points, scale, note }
}

/** The solve result and the buckling and vibration results of an opened study, on the restored mesh. */
export function restoreResult(study: OpenedStudy, mesh: GeneratedMesh) {
  const { points, scale } = study
  const json = study.json as StudyJson & { results: NonNullable<StudyJson['results']> }
  const { solver = '', history, ...scalars } = json.results
  const nodes = mesh.surfaceNodes
  const count = mesh.nodeCount
  const array = (name: string) => points[name] as Float32Array | undefined
  const unscaled = (name: string) => array(name)?.map((value) => value / scale)
  const volumeDisplacement = unscaled('displacement')!
  const volumePlasticStrain = array('plastic_strain') ?? new Float32Array(count)
  const volumePermanentDisplacement = unscaled('permanent_displacement')
  const core = array('core_stress')
  const series = (name: string, first: number, size: number, volume = false) => {
    const list: Float32Array[] = []
    for (let index = first; array(`${name}_${index}`); index++)
      list.push(
        volume ? array(`${name}_${index}`)! : gather(array(`${name}_${index}`)!, nodes, size),
      )
    const width = (volume ? count : nodes.length) * size
    const all = new Float32Array(list.length * width)
    list.forEach((item, i) => all.set(item, i * width))
    return all
  }
  const steps = (name: string, size: number) => series(`history_${name}`, 0, size, true)
  const optional = (values: Float32Array) => (values.length ? values : undefined)
  const coreHistory = optional(steps('core_stress', 6))
  const [, minor = 0] = json.formatVersion.split('.').map(Number)
  const deformation = new Float32Array(nodes.length)
  nodes.forEach((node, i) => {
    deformation[i] = Math.hypot(
      ...volumeDisplacement.subarray(node * 3, node * 3 + 3).map((value) => value * scale),
    )
  })
  const result: StressResult = {
    ...scalars,
    ...(solver !== __SOLVER_VERSION__ && { solver }),
    mesh,
    stressComponents: fromVtkStress(array('stress')!),
    coreStressComponents: core ? fromVtkStress(core) : new Float32Array(),
    nodeRegions: points.region as Uint8Array,
    nodePositions: mesh.linePositions.slice(),
    volumeDisplacement,
    volumePermanentDisplacement,
    surfaceNodes: nodes,
    openFaces: Uint32Array.from(scalars.openFaces),
    volumePlasticStrain,
    deformationGradients: array('deformation_gradient') ?? new Float32Array(),
    coreDeformationGradients: array('core_deformation_gradient') ?? new Float32Array(),
    history: history && {
      scalars: Float64Array.from(history.scalars),
      items: history.items,
      supports: history.supports,
      displacement: steps('displacement', 3),
      stress: steps('von_mises', 1),
      stressComponents: fromVtkStress(steps('stress', 6)),
      coreStressComponents: coreHistory && fromVtkStress(coreHistory),
      plasticStrain: optional(steps('plastic_strain', 1)),
      ...(minor < 5 && { surface: true }),
    },
    fields: {
      displacement: gather(volumeDisplacement, nodes, 3),
      deformation,
      stress: gather(array('surface_von_mises')!, nodes, 1),
      plasticStrain: gather(volumePlasticStrain, nodes, 1),
      permanentDisplacement:
        volumePermanentDisplacement && gather(volumePermanentDisplacement, nodes, 3),
    },
  }
  const modes = (name: string) => series(name, 1, 3)
  const factors = json.buckling && Float64Array.from(json.buckling.factors)
  const buckling: BucklingData | null = factors && { factors, modes: modes('buckling_mode') }
  const frequencies = json.modal && Float64Array.from(json.modal.frequencies)
  const modal: ModalData | null = frequencies
    ? { frequencies, modes: modes('vibration_mode') }
    : null
  return { result, buckling, modal }
}
