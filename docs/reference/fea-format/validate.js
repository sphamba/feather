// SPDX-License-Identifier: MIT
// @ts-check
/**
 * Validator of FEAther study files (.fea), format version 1.11.0 and older versions that it can migrate.
 * See README.md in this directory. No dependency: the caller unzips the file.
 */

export const FORMAT_VERSION = '1.11.0'
/** @param {unknown} version @returns {number[]} the major and the minor number, or none */
const numbers = (version) =>
  (typeof version === 'string' && /^(\d+)\.(\d+)\.\d+$/.exec(version)?.slice(1).map(Number)) || []
const [MAJOR = 0, MINOR = 0] = numbers(FORMAT_VERSION)

/**
 * The steps that change a study.json to the subsequent format version, by the version that they read.
 * Each step sets `formatVersion`.
 * @type {Record<string, (json: any) => any>}
 */
export const MIGRATIONS = {}

/**
 * Changes study.json to the current major version with the steps of MIGRATIONS.
 * Throws an error with a message for the user if FEAther cannot read the version.
 * `note` is not empty if the study comes from a newer minor version.
 * @param {any} json
 * @returns {{ json: any, note: string }}
 */
export function migrate(json) {
  for (let step; (step = MIGRATIONS[json?.formatVersion]);) json = step(json)
  const version = json?.formatVersion
  const [major, minor = 0] = numbers(version)
  if (major === undefined)
    throw new Error('study.json: the text has no formatVersion, it is not a FEAther study')
  if (major > MAJOR)
    throw new Error(
      `This study was saved by a newer version of FEAther (format ${version}). Open it in the newest version of the app.`,
    )
  if (major < MAJOR) throw new Error(`study.json: FEAther cannot read format version ${version}`)
  return {
    json,
    note:
      minor > MINOR
        ? `This study was saved by a newer version of FEAther (format ${version}). FEAther ignores the data that it does not know.`
        : '',
  }
}

const TYPES = {
  Int8: Int8Array,
  UInt8: Uint8Array,
  Int16: Int16Array,
  UInt16: Uint16Array,
  Int32: Int32Array,
  UInt32: Uint32Array,
  Int64: BigInt64Array,
  UInt64: BigUint64Array,
  Float32: Float32Array,
  Float64: Float64Array,
}

/**
 * @typedef {Float32Array | Float64Array | Uint8Array | Uint32Array | Int32Array} VtkData
 * @typedef {{ type: string, components: number, data: VtkData }} VtkArray
 * @typedef {{ type: string, piece: Record<string, string>, arrays: Record<string, Record<string, VtkArray>> }} VtkFile
 * @typedef {{ errors: string[], warnings: string[], files: Record<string, VtkFile> }} Report
 * @typedef {Record<string, any>} Schema
 * @typedef {[string, number, string]} ArraySpec type names, components, `required`, `results` or `optional`
 */

/** @param {string} text */
const attributes = (text) =>
  Object.fromEntries(
    [...text.matchAll(/([\w:]+)="([^"]*)"/g)].map(([, key, value]) => [key, value]),
  )

/** @param {string} text */
const base64 = (text) => Uint8Array.from(atob(text), (char) => char.charCodeAt(0))

/** @param {Uint8Array} bytes */
async function inflate(bytes) {
  const stream = /** @type {ReadableStream} */ (
    new Response(/** @type {Uint8Array<ArrayBuffer>} */ (bytes)).body
  ).pipeThrough(new DecompressionStream('deflate'))
  return new Uint8Array(await new Response(stream).arrayBuffer())
}

/**
 * Reads a VTK XML file with inline binary arrays, one zlib block each, UInt64 headers.
 * Throws an error with a message if the file uses another encoding.
 * @param {string} text
 * @returns {Promise<VtkFile>}
 */
export async function readVtk(text) {
  const root = /<VTKFile([^>]*)>/.exec(text)
  if (!root) throw new Error('the file is not VTK XML')
  const file = attributes(root[1] ?? '')
  for (const [key, value] of Object.entries({
    byte_order: 'LittleEndian',
    header_type: 'UInt64',
    compressor: 'vtkZLibDataCompressor',
  }))
    if (file[key] !== value) throw new Error(`${key} is not ${value}`)
  /** @type {Record<string, Record<string, VtkArray>>} */
  const arrays = {}
  for (const [, section, body] of text.matchAll(/<(\w+)[^>]*>\s*(<DataArray[\s\S]*?)<\/\1>/g)) {
    const out = (arrays[section ?? ''] ??= {})
    for (const [, head, content] of (body ?? '').matchAll(
      /<DataArray([^>]*)>([^<]*)<\/DataArray>/g,
    )) {
      const { type = '', Name: name = '', format, NumberOfComponents } = attributes(head ?? '')
      const where = `${section} ${name}`
      const Type = TYPES[/** @type {keyof typeof TYPES} */ (type)]
      if (!Type) throw new Error(`${where} has the unknown type ${type}`)
      if (format !== 'binary') throw new Error(`${where} is not in binary format`)
      const raw = (content ?? '').trim()
      const header = new BigUint64Array(base64(raw.slice(0, 44)).buffer)
      if (header.length !== 4 || header[0] !== 1n)
        throw new Error(`${where} does not have exactly one zlib block`)
      const bytes = await inflate(base64(raw.slice(44))).catch(() => {
        throw new Error(`${where} has data that is not zlib`)
      })
      const components = Number(NumberOfComponents ?? 1)
      if (
        BigInt(bytes.length) !== header[1] ||
        bytes.length % (Type.BYTES_PER_ELEMENT * components)
      )
        throw new Error(`${where} has a size that does not agree with its header`)
      out[name] = {
        type,
        components,
        data: /** @type {VtkData} */ (
          new Type(bytes.buffer, 0, bytes.length / Type.BYTES_PER_ELEMENT)
        ),
      }
    }
  }
  const piece = attributes(/<Piece([^>]*)>/.exec(text)?.[1] ?? '')
  return { type: file.type ?? '', piece, arrays }
}

/**
 * Walks a JSON value with the JSON Schema keywords that study.schema.json uses.
 * A property that the schema does not define gives a warning.
 * @param {unknown} value
 * @param {Schema} schema
 * @param {Schema} root
 * @param {string} path
 * @returns {{ errors: string[], warnings: string[] }}
 */
export function walk(value, schema, root, path = '') {
  /** @type {string[]} */
  const errors = []
  /** @type {string[]} */
  const warnings = []
  const fail = (/** @type {string} */ text) => errors.push(`${path || '/'}: ${text}`)
  const add = (/** @type {ReturnType<typeof walk>} */ out) => {
    errors.push(...out.errors)
    warnings.push(...out.warnings)
  }
  if (schema.$ref) schema = root.$defs[schema.$ref.replace('#/$defs/', '')]
  if (schema.anyOf) {
    const outs = schema.anyOf.map((/** @type {Schema} */ s) => walk(value, s, root, path))
    const best = outs.find((/** @type {{ errors: string[] }} */ out) => !out.errors.length)
    if (best) return best
    return outs.reduce(
      (/** @type {{ errors: string[] }} */ a, /** @type {{ errors: string[] }} */ b) =>
        b.errors.length < a.errors.length ? b : a,
    )
  }
  const types = [schema.type ?? []].flat()
  const kind =
    value === null
      ? 'null'
      : Array.isArray(value)
        ? 'array'
        : Number.isInteger(value)
          ? 'integer'
          : typeof value
  if (types.length && !types.includes(kind) && !(kind === 'integer' && types.includes('number')))
    return { errors: [`${path || '/'}: the value is not of type ${types.join(' or ')}`], warnings }
  if ('const' in schema && value !== schema.const)
    fail(`the value is not ${JSON.stringify(schema.const)}`)
  if (schema.enum && !schema.enum.includes(value))
    fail(`the value is not one of ${schema.enum.map(String).join(', ')}`)
  if (typeof value === 'number') {
    if (value < (schema.minimum ?? -Infinity)) fail(`the value is less than ${schema.minimum}`)
    if (value > (schema.maximum ?? Infinity)) fail(`the value is more than ${schema.maximum}`)
    if (value <= (schema.exclusiveMinimum ?? -Infinity))
      fail(`the value is not more than ${schema.exclusiveMinimum}`)
  }
  if (Array.isArray(value)) {
    if (value.length < (schema.minItems ?? 0))
      fail(`the array has fewer than ${schema.minItems} items`)
    if (value.length > (schema.maxItems ?? Infinity))
      fail(`the array has more than ${schema.maxItems} items`)
    if (schema.items)
      value.forEach((item, i) => add(walk(item, schema.items, root, `${path}/${i}`)))
  }
  if (kind === 'object' && schema.properties) {
    const object = /** @type {Record<string, unknown>} */ (value)
    for (const key of schema.required ?? [])
      if (!(key in object)) fail(`the required property ${key} is missing`)
    for (const [key, item] of Object.entries(object))
      if (schema.properties[key]) add(walk(item, schema.properties[key], root, `${path}/${key}`))
      else warnings.push(`${path}/${key}: FEAther does not use this property`)
  }
  return { errors, warnings }
}

/** @type {Record<string, Record<string, ArraySpec>>} */
const PART_ARRAYS = {
  Points: { Points: ['Float64 Float32', 3, 'required'] },
  ...Object.fromEntries(
    ['Verts', 'Lines', 'Polys'].map((section) => [
      section,
      { connectivity: ['Int32', 1, 'required'], offsets: ['Int32', 1, 'required'] },
    ]),
  ),
  CellData: {
    vertex_id: ['Int32', 1, 'required'],
    edge_id: ['Int32', 1, 'required'],
    face_id: ['Int32', 1, 'required'],
  },
}

/** @type {Record<string, Record<string, ArraySpec>>} */
const RESULT_ARRAYS = {
  Points: { Points: ['Float64 Float32', 3, 'required'] },
  Cells: {
    connectivity: ['Int32', 1, 'required'],
    offsets: ['Int32', 1, 'required'],
    types: ['UInt8', 1, 'required'],
  },
  CellData: { region: ['UInt8', 1, 'required'] },
  PointData: {
    node_tag: ['UInt32', 2, 'required'],
    displacement: ['Float32', 3, 'results'],
    von_mises: ['Float32', 1, 'optional'],
    stress: ['Float32', 6, 'results'],
    region: ['UInt8', 1, 'results'],
    surface_von_mises: ['Float32', 1, 'results'],
    plastic_strain: ['Float32', 1, 'optional'],
    permanent_displacement: ['Float32', 3, 'optional'],
    core_stress: ['Float32', 6, 'optional'],
    deformation_gradient: ['Float32', 9, 'optional'],
    core_deformation_gradient: ['Float32', 9, 'optional'],
  },
  FieldData: {
    boundary_faces: ['UInt32', 6, 'required'],
    boundary_face_id: ['UInt32', 1, 'required'],
    boundary_quads: ['UInt32', 8, 'optional'],
    boundary_quad_id: ['UInt32', 1, 'optional'],
  },
}

/**
 * The components of each node field of a load step, in the arrays `history_<field>_<step>`.
 * @type {Record<string, number>}
 */
const HISTORY_ARRAYS = {
  displacement: 3,
  von_mises: 1,
  stress: 6,
  core_stress: 6,
  plastic_strain: 1,
}

const CELL_NODES = { 24: 10, 26: 15, 27: 13 }

/** @param {VtkFile} file @param {string} section @param {string} name */
const data = (file, section, name) => /** @type {VtkData} */ (file.arrays[section]?.[name]?.data)

/**
 * Validates the entries of an unzipped study file against the specification.
 * `files` holds the VTK files that the validator read.
 * @param {Record<string, Uint8Array>} entries
 * @param {Schema} schema the content of study.schema.json
 * @returns {Promise<Report>}
 */
export async function validateStudy(entries, schema) {
  /** @type {Report} */
  const report = { errors: [], warnings: [], files: {} }
  const { errors, warnings, files } = report
  const used = ['study.json', 'part.stl', 'part.vtp', 'results.vtu']
  for (const name of Object.keys(entries))
    if (!used.includes(name)) warnings.push(`${name}: FEAther does not use this entry`)
  for (const name of used.slice(0, 3)) if (!entries[name]) errors.push(`the study has no ${name}`)
  if (!entries['study.json']) return report

  /** @type {any} */
  let json
  try {
    json = JSON.parse(new TextDecoder().decode(entries['study.json']))
  } catch {
    errors.push('study.json: the text is not valid JSON')
    return report
  }
  try {
    const migrated = migrate(json)
    json = migrated.json
    if (migrated.note) warnings.push(migrated.note)
  } catch (e) {
    errors.push(e instanceof Error ? e.message : String(e))
    return report
  }
  const checked = walk(json, schema, schema)
  errors.push(...checked.errors.map((text) => `study.json ${text}`))
  warnings.push(...checked.warnings.map((text) => `study.json ${text}`))
  if (json.results && !json.mesh) errors.push('study.json /results: a result needs a mesh')
  if (json.points?.length % 3) errors.push('study.json /points: the length is not a multiple of 3')
  if (json.mesh && !entries['results.vtu']) errors.push('the study has no results.vtu')
  if (!json.mesh && entries['results.vtu'])
    warnings.push('results.vtu: the study has no mesh, FEAther does not use this entry')
  if (errors.length) return report

  /**
   * @param {string} name
   * @param {string} type
   * @param {Record<string, Record<string, ArraySpec>>} spec
   * @param {(level: string) => boolean} needed
   */
  async function read(name, type, spec, needed) {
    /** @type {VtkFile} */
    let file
    try {
      file = await readVtk(new TextDecoder().decode(entries[name]))
    } catch (e) {
      errors.push(`${name}: ${e instanceof Error ? e.message : e}`)
      return null
    }
    if (file.type !== type) errors.push(`${name}: the VTK file type is not ${type}`)
    for (const [section, arrays] of Object.entries(file.arrays))
      for (const [array, { type: arrayType, components }] of Object.entries(arrays)) {
        const history = /^history_(\w+)_(0|[1-9]\d*)$/.exec(array)?.[1]
        const known =
          spec[section]?.[array] ??
          (section !== 'PointData'
            ? null
            : /^(buckling|vibration)_mode_[1-9]\d*$/.test(array)
              ? /** @type {ArraySpec} */ (['Float32', 3, 'optional'])
              : history && Object.prototype.hasOwnProperty.call(HISTORY_ARRAYS, history)
                ? /** @type {ArraySpec} */ (['Float32', HISTORY_ARRAYS[history], 'optional'])
                : null)
        if (!known) warnings.push(`${name} ${section} ${array}: FEAther does not use this array`)
        else if (!known[0].split(' ').includes(arrayType) || known[1] !== components)
          errors.push(
            `${name} ${section} ${array}: the array is not ${known[0].replace(' ', ' or ')} with ${known[1]} components`,
          )
      }
    for (const [section, arrays] of Object.entries(spec))
      for (const [array, [, , level]] of Object.entries(arrays))
        if (needed(level) && !file.arrays[section]?.[array])
          errors.push(`${name}: the array ${section} ${array} is missing`)
    return errors.length ? null : (files[name] = file)
  }
  /** @param {string} where @param {ArrayLike<number>} values @param {(value: number, i: number) => boolean} ok @param {string} text */
  const every = (where, values, ok, text) => {
    for (let i = 0; i < values.length; i++)
      if (!ok(/** @type {number} */ (values[i]), i)) {
        errors.push(`${where}: item ${i} ${text}`)
        return
      }
  }
  /** Checks the offsets and connectivity, and returns the number of nodes of each cell. */
  const cells = (
    /** @type {string} */ where,
    /** @type {VtkFile} */ file,
    /** @type {string} */ section,
    /** @type {number} */ points,
  ) => {
    const offsets = data(file, section, 'offsets')
    const connectivity = data(file, section, 'connectivity')
    const sizes = Array.from(
      offsets,
      (end, i) => end - (i ? /** @type {number} */ (offsets[i - 1]) : 0),
    )
    every(
      `${where} ${section} offsets`,
      sizes,
      (size) => size > 0 || (where === 'part.vtp' && section !== 'Polys' && size === 0),
      'is not more than the item before',
    )
    if ((offsets[offsets.length - 1] ?? 0) !== connectivity.length)
      errors.push(`${where} ${section}: the last offset is not the connectivity length`)
    every(
      `${where} ${section} connectivity`,
      connectivity,
      (node) => node >= 0 && node < points,
      'is not a point index',
    )
    return sizes
  }
  const pointCount = (/** @type {string} */ where, /** @type {VtkFile} */ file) => {
    const points = data(file, 'Points', 'Points')
    every(`${where} Points`, points, Number.isFinite, 'is not a finite number')
    if (Number(file.piece.NumberOfPoints) !== points.length / 3)
      errors.push(`${where}: NumberOfPoints is not the number of points`)
    return points.length / 3
  }

  const part = await read('part.vtp', 'PolyData', PART_ARRAYS, (level) => level === 'required')
  if (!part) return report
  const partPoints = pointCount('part.vtp', part)
  const [verts, lines, polys] = ['Verts', 'Lines', 'Polys'].map((s) =>
    cells('part.vtp', part, s, partPoints),
  )
  const counts = [verts, lines, polys].map((sizes) => /** @type {number[]} */ (sizes).length)
  const [corners = 0, edges = 0, triangles = 0] = counts
  every(
    'part.vtp Verts',
    /** @type {number[]} */ (verts),
    (size) => size <= 1,
    'has more than one point',
  )
  every(
    'part.vtp Lines',
    /** @type {number[]} */ (lines),
    (size) => size === 0 || size >= 2,
    'has one point',
  )
  every(
    'part.vtp Polys',
    /** @type {number[]} */ (polys),
    (size) => size === 3,
    'is not a triangle',
  )
  const ids = ['vertex_id', 'edge_id', 'face_id'].map((array) => data(part, 'CellData', array))
  const total = corners + edges + triangles
  ids.forEach((values, kind) => {
    const start = counts.slice(0, kind).reduce((sum, count) => sum + count, 0)
    const where = `part.vtp CellData ${['vertex_id', 'edge_id', 'face_id'][kind]}`
    if (values.length !== total) errors.push(`${where}: the length is not the number of cells`)
    else
      every(
        where,
        values,
        (id, cell) => {
          const own = cell >= start && cell < start + /** @type {number} */ (counts[kind])
          return !own ? id === -1 : kind === 2 ? id >= 0 : id === cell - start
        },
        kind === 2 ? 'is not a valid face id' : 'is not the index of the cell or -1',
      )
  })
  const faces = new Set(ids[2]?.subarray(corners + edges))
  /** @type {Record<'face' | 'edge' | 'vertex', (id: number) => boolean>} */
  const exists = {
    face: (id) => faces.has(id),
    edge: (id) => id < edges,
    vertex: (id) => id < corners + json.points.length / 3,
  }
  const items = [
    ...json.supports.map((/** @type {any} */ item, /** @type {number} */ i) => [
      `/supports/${i}`,
      item,
    ]),
    ...json.loads.map((/** @type {any} */ item, /** @type {number} */ i) => [`/loads/${i}`, item]),
  ]
  const itemIds = new Set()
  for (const [path, item] of items) {
    if (itemIds.has(item.id))
      errors.push(`study.json ${path}/id: another support or load has the same id`)
    itemIds.add(item.id)
    every(
      `study.json ${path}/target/ids`,
      item.target.ids,
      exists[/** @type {'face'} */ (item.target.type)],
      `is not a ${item.target.type} of part.vtp`,
    )
    if (item.kind !== 'contact') continue
    if (!item.bFaces?.length) errors.push(`study.json ${path}/bFaces: a contact needs side B faces`)
    else every(`study.json ${path}/bFaces`, item.bFaces, exists.face, 'is not a face of part.vtp')
  }
  if (json.orientation.printFace !== null && !faces.has(json.orientation.printFace))
    errors.push('study.json /orientation/printFace: the value is not a face of part.vtp')
  if (json.results)
    every(
      'study.json /results/openFaces',
      json.results.openFaces,
      exists.face,
      'is not a face of part.vtp',
    )
  if (!json.mesh || errors.length) return report

  const results = await read(
    'results.vtu',
    'UnstructuredGrid',
    RESULT_ARRAYS,
    (level) => level === 'required' || (level === 'results' && !!json.results),
  )
  if (!results) return report
  const nodes = pointCount('results.vtu', results)
  const sizes = cells('results.vtu', results, 'Cells', nodes)
  const types = data(results, 'Cells', 'types')
  const regions = data(results, 'CellData', 'region')
  if (
    types.length !== sizes.length ||
    regions.length !== sizes.length ||
    Number(results.piece.NumberOfCells) !== sizes.length
  )
    errors.push(
      'results.vtu: the types, the cell regions, the offsets and NumberOfCells do not agree',
    )
  every(
    'results.vtu Cells types',
    types,
    (type, i) => CELL_NODES[/** @type {24} */ (type)] === sizes[i],
    'is not a cell type with the number of nodes of the cell',
  )
  every('results.vtu CellData region', regions, (region) => region <= 1, 'is not 0 or 1')
  for (const [name, { data: values, components }] of Object.entries(results.arrays.PointData ?? {}))
    if (values.length !== nodes * components)
      errors.push(`results.vtu PointData ${name}: the number of tuples is not the number of points`)
  const nodeRegions = results.arrays.PointData?.region?.data
  if (nodeRegions)
    every('results.vtu PointData region', nodeRegions, (region) => region <= 1, 'is not 0 or 1')
  const tags = data(results, 'PointData', 'node_tag')
  /** @type {((id: number) => boolean)[]} */
  const tagged = [
    (id) => id === 0xffffffff,
    (id) => id < corners,
    exists.edge,
    exists.face,
    (id) => id === 0xffffffff,
  ]
  every(
    'results.vtu PointData node_tag',
    Array.from({ length: tags.length / 2 }, (_, i) => i),
    (i) =>
      tagged[/** @type {number} */ (tags[i * 2])]?.(/** @type {number} */ (tags[i * 2 + 1])) ??
      false,
    'does not have a valid kind and id',
  )
  for (const [faces, ids, size] of /** @type {const} */ ([
    ['boundary_faces', 'boundary_face_id', 6],
    ['boundary_quads', 'boundary_quad_id', 8],
  ])) {
    const boundary = data(results, 'FieldData', faces) ?? []
    const boundaryIds = data(results, 'FieldData', ids) ?? []
    if (boundary.length !== boundaryIds.length * size)
      errors.push(
        `results.vtu FieldData: ${faces} and ${ids} do not have the same number of tuples`,
      )
    every(
      `results.vtu FieldData ${faces}`,
      boundary,
      (node) => node < nodes,
      'is not a point index',
    )
    every(`results.vtu FieldData ${ids}`, boundaryIds, exists.face, 'is not a face of part.vtp')
  }
  if (json.results && json.results.maxDeformationNode >= nodes)
    errors.push('study.json /results/maxDeformationNode: the value is not a point of results.vtu')
  return report
}
