import { bounds, type GeneratedMesh, type PartMesh } from '@/model/mesh'
import { usageBounds } from '@/model/orientation'
import { fmt } from '@/stores/project'
import { ViewerPicking } from '@/viewer/input/picking'

const GL = WebGL2RenderingContext
/**
 * Boundary triangles above which `setVolumeMesh` can stall a frame. The upload also holds every
 * node and tet edge of the mesh, so at this size it is some tens of MB and takes more than one
 * 60 Hz frame.
 */
export const MESH_UPLOAD_SPINNER_TRIANGLES = 100_000

function plateOutline(half: number, radius: number, z: number) {
  const points: number[][] = []
  for (const [x = 0, y = 0, start = 0] of [
    [half - radius, -half + radius, -90],
    [half - radius, half - radius, 0],
    [-half + radius, half - radius, 90],
    [-half + radius, -half + radius, 180],
  ])
    for (let i = 0; i <= 8; i++) {
      const angle = ((start + (i * 90) / 8) * Math.PI) / 180
      points.push([x + radius * Math.cos(angle), y + radius * Math.sin(angle), z])
    }
  return points
}

function plateGeometry(size: number) {
  const positions: number[] = []
  const normals: number[] = []
  const indices: number[] = []
  const triangle = (a: number[], b: number[], c: number[]) => {
    const u = b.map((value, axis) => value - a[axis]!)
    const v = c.map((value, axis) => value - a[axis]!)
    const cross = [
      u[1]! * v[2]! - u[2]! * v[1]!,
      u[2]! * v[0]! - u[0]! * v[2]!,
      u[0]! * v[1]! - u[1]! * v[0]!,
    ]
    const length = Math.hypot(...cross) || 1
    for (const point of [a, b, c]) {
      indices.push(positions.length / 3)
      positions.push(...point)
      normals.push(...cross.map((value) => value / length))
    }
  }
  const bevel = size * 0.003
  const thickness = size * 0.01
  const top = plateOutline(size / 2 - bevel, size * 0.03 - bevel, 0)
  const outer = plateOutline(size / 2, size * 0.03, -bevel)
  const bottom = outer.map(([x, y]) => [x!, y!, -thickness])
  for (let i = 0; i < top.length; i++) {
    const next = (i + 1) % top.length
    triangle([0, 0, 0], top[i]!, top[next]!)
    triangle(top[i]!, outer[i]!, outer[next]!)
    triangle(top[i]!, outer[next]!, top[next]!)
    triangle(outer[i]!, bottom[i]!, bottom[next]!)
    triangle(outer[i]!, bottom[next]!, outer[next]!)
    triangle([0, 0, -thickness], bottom[next]!, bottom[i]!)
  }
  return {
    positions: new Float32Array(positions),
    normals: new Float32Array(normals),
    indices: new Uint32Array(indices),
  }
}

export abstract class ViewerGeometry extends ViewerPicking {
  private points: number[] = []
  private sourceMesh?: PartMesh
  private vertexBuffer?: WebGLBuffer

  setMesh(mesh: PartMesh, preserveCamera = false) {
    const gl = this.gl
    this.freeVolumeMesh()
    this.freeMesh()
    this.sourceMesh = mesh
    const buffers: WebGLBuffer[] = []
    const buffer = (target: number, data: Float32Array | Uint32Array) => {
      const b = gl.createBuffer()
      gl.bindBuffer(target, b)
      gl.bufferData(target, data, GL.STATIC_DRAW)
      buffers.push(b)
    }
    const attribute = (location: number, data: Float32Array | Uint32Array, size: number) => {
      buffer(GL.ARRAY_BUFFER, data)
      gl.enableVertexAttribArray(location)
      if (data instanceof Uint32Array)
        gl.vertexAttribIPointer(location, size, GL.UNSIGNED_INT, 0, 0)
      else gl.vertexAttribPointer(location, size, GL.FLOAT, false, 0, 0)
    }
    const vaos = [gl.createVertexArray(), gl.createVertexArray(), gl.createVertexArray()]
    gl.bindVertexArray(vaos[0]!)
    const positions = new Float32Array(mesh.indices.length * 3)
    const normals = new Float32Array(mesh.indices.length * 3)
    const faceIds = new Uint32Array(mesh.indices.length)
    const triangleIds = new Uint32Array(mesh.indices.length)
    const indices = new Uint32Array(mesh.indices.length)
    for (let corner = 0; corner < mesh.indices.length; corner++) {
      const source = mesh.indices[corner]!
      positions.set(mesh.positions.subarray(source * 3, source * 3 + 3), corner * 3)
      normals.set(mesh.normals.subarray(source * 3, source * 3 + 3), corner * 3)
      faceIds[corner] = mesh.faceIds[source]!
      triangleIds[corner] = Math.floor(corner / 3)
      indices[corner] = corner
    }
    attribute(0, positions, 3)
    attribute(1, normals, 3)
    attribute(2, faceIds, 1)
    attribute(5, triangleIds, 1)
    buffer(GL.ELEMENT_ARRAY_BUFFER, indices)
    gl.bindVertexArray(vaos[1]!)
    buffer(GL.ARRAY_BUFFER, mesh.edgePositions)
    for (const location of [0, 1]) {
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
      gl.vertexAttribDivisor(location, 1)
    }
    buffer(GL.ARRAY_BUFFER, mesh.edgeIds)
    gl.enableVertexAttribArray(2)
    gl.vertexAttribIPointer(2, 1, GL.UNSIGNED_INT, 8, 0)
    gl.vertexAttribDivisor(2, 1)
    gl.bindVertexArray(vaos[2]!)
    attribute(0, mesh.vertexPositions, 3)
    this.vertexBuffer = buffers[buffers.length - 1]
    gl.vertexAttribDivisor(0, 1)
    gl.bindVertexArray(null)
    this.mesh = {
      vaos,
      buffers,
      indexCount: mesh.indices.length,
      edgeCount: mesh.edgePositions.length / 6,
      vertexCount: 0,
    }
    this.uploadVertices()
    this.hover = null
    this.hoverPoint = this.updateMarker(this.hoverPoint, null)
    this.options?.onHover?.(null)
    this.highlight = []
    this.highlightText = ''
    this.options.onHighlightMove?.(null)
    this.selected = { type: 'face', ids: [] }
    this.updateEntityState()
    this.updateLoadRegion()
    this.partBox = this.options.plate
      ? bounds(mesh.positions)
      : usageBounds(mesh.positions, this.rotation)
    this.updateLayerOrigin()
    this.glyphBox = undefined
    this.setBox(preserveCamera)
    this.updateArrows(false, !preserveCamera)
    this.request()
  }

  /** Shows the plain surface `positions`, 9 values per triangle, in place of the part. The camera does not move. */
  setPreview(positions: Float32Array) {
    const count = positions.length / 3
    const normals = new Float32Array(positions.length)
    for (let i = 0; i < positions.length; i += 9) {
      const u = [0, 1, 2].map((axis) => positions[i + 3 + axis]! - positions[i + axis]!)
      const v = [0, 1, 2].map((axis) => positions[i + 6 + axis]! - positions[i + axis]!)
      const normal = [0, 1, 2].map(
        (axis) => u[(axis + 1) % 3]! * v[(axis + 2) % 3]! - u[(axis + 2) % 3]! * v[(axis + 1) % 3]!,
      )
      for (let k = 0; k < 9; k++) normals[i + k] = normal[k % 3]!
    }
    this.setMesh(
      {
        positions,
        normals,
        indices: Uint32Array.from({ length: count }, (_, i) => i),
        faceIds: new Uint32Array(count),
        edgePositions: new Float32Array(),
        edgeIds: new Uint32Array(),
        triangleFace: new Uint32Array(count / 3).fill(0xffffffff),
        vertexPositions: new Float32Array(),
        faceCount: 0,
        edgeCount: 0,
      },
      true,
    )
  }

  setPlate(size: number, sizeMm: number) {
    const gl = this.gl
    if (this.plate) {
      gl.deleteVertexArray(this.plate.vao)
      gl.deleteVertexArray(this.plate.linesVao)
      this.plate.buffers.forEach((buffer) => gl.deleteBuffer(buffer))
    }
    gl.deleteTexture(this.plateLabel ?? null)
    const data = plateGeometry(size)
    const buffers: WebGLBuffer[] = []
    const buffer = (target: number, values: Float32Array | Uint32Array) => {
      const handle = gl.createBuffer()
      buffers.push(handle)
      gl.bindBuffer(target, handle)
      gl.bufferData(target, values, GL.STATIC_DRAW)
    }
    const attribute = (location: number, values: Float32Array | Uint32Array, size: number) => {
      buffer(GL.ARRAY_BUFFER, values)
      gl.enableVertexAttribArray(location)
      if (values instanceof Uint32Array)
        gl.vertexAttribIPointer(location, size, GL.UNSIGNED_INT, 0, 0)
      else gl.vertexAttribPointer(location, size, GL.FLOAT, false, 0, 0)
    }
    const vao = gl.createVertexArray()
    gl.bindVertexArray(vao)
    attribute(0, data.positions, 3)
    attribute(1, data.normals, 3)
    attribute(2, new Uint32Array(data.positions.length / 3), 1)
    buffer(GL.ELEMENT_ARRAY_BUFFER, data.indices)

    const a = size * 0.46
    const z = size * 0.0002
    const lines: number[] = []
    const segment = (x0: number, y0: number, x1: number, y1: number) =>
      lines.push(x0, y0, z, x1, y1, z)
    segment(-a, -a, a, -a)
    segment(a, -a, a, a)
    segment(a, a, -a, a)
    segment(-a, a, -a, -a)
    for (let i = 1; i < 10; i++) {
      const at = -a + (i * 2 * a) / 10
      segment(at, -a, at, a)
      segment(-a, at, a, at)
    }
    const gridCount = lines.length / 3
    const cross = size * 0.05
    segment(-cross, 0, cross, 0)
    segment(0, -cross, 0, cross)
    const linesVao = gl.createVertexArray()
    gl.bindVertexArray(linesVao)
    attribute(0, new Float32Array(lines), 3)
    gl.bindVertexArray(null)
    this.plate = {
      vao,
      buffers,
      indexCount: data.indices.length,
      linesVao,
      gridCount,
      size,
    }
    this.plateBox = [
      [-size / 2, -size / 2, -size * 0.01],
      [size / 2, size / 2, 0],
    ]

    const label = document.createElement('canvas')
    label.width = 512
    label.height = 96
    const context = label.getContext('2d')!
    context.fillStyle = 'white'
    context.font = '600 48px sans-serif'
    context.textBaseline = 'middle'
    context.fillText(`${fmt(sizeMm / 10)} × ${fmt(sizeMm / 10)} cm`, 12, 48)
    this.plateLabel = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.plateLabel)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_S, GL.CLAMP_TO_EDGE)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_T, GL.CLAMP_TO_EDGE)
    gl.pixelStorei(GL.UNPACK_FLIP_Y_WEBGL, 1)
    gl.texImage2D(GL.TEXTURE_2D, 0, GL.RGBA, GL.RGBA, GL.UNSIGNED_BYTE, label)
    gl.pixelStorei(GL.UNPACK_FLIP_Y_WEBGL, 0)
    this.setBox()
  }

  setVolumeMesh(mesh: GeneratedMesh | null) {
    const gl = this.gl
    this.freeVolumeMesh()
    if (!mesh) {
      this.request()
      return
    }
    const buffers: WebGLBuffer[] = []
    const buffer = (target: number, data: Float32Array | Uint32Array) => {
      const b = gl.createBuffer()
      gl.bindBuffer(target, b)
      gl.bufferData(target, data, GL.STATIC_DRAW)
      buffers.push(b)
    }
    const vaos = [gl.createVertexArray(), gl.createVertexArray()]
    gl.bindVertexArray(vaos[0]!)
    buffer(GL.ARRAY_BUFFER, mesh.positions)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
    buffer(GL.ARRAY_BUFFER, mesh.normals)
    gl.enableVertexAttribArray(1)
    gl.vertexAttribPointer(1, 3, GL.FLOAT, false, 0, 0)
    const faceIds = new Uint32Array(mesh.positions.length / 3)
    for (let i = 0; i < mesh.indices.length; i++)
      faceIds[mesh.indices[i]!] = mesh.boundaryFaceIds[Math.floor(i / 3)]!
    buffer(GL.ARRAY_BUFFER, faceIds)
    gl.enableVertexAttribArray(2)
    gl.vertexAttribIPointer(2, 1, GL.UNSIGNED_INT, 0, 0)
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.indices)
    gl.bindVertexArray(vaos[1]!)
    buffer(GL.ARRAY_BUFFER, mesh.linePositions)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
    buffer(GL.ARRAY_BUFFER, new Float32Array(mesh.linePositions.length))
    gl.enableVertexAttribArray(3)
    gl.vertexAttribPointer(3, 3, GL.FLOAT, false, 0, 0)
    const lineDisplacement = buffers[buffers.length - 1]!
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.lineIndices)
    gl.bindVertexArray(null)
    this.volumeMesh = {
      vaos,
      buffers,
      resultBuffers: [],
      lineDisplacement,
      surfaceNodes: mesh.surfaceNodes,
      nodeCount: mesh.linePositions.length / 3,
      indexCount: mesh.indices.length,
      lineCount: mesh.lineIndices.length,
    }
    this.request()
  }

  setPoints(points: number[]) {
    this.points = [...points]
    if (!this.sourceMesh) return
    this.uploadVertices()
    this.updateEntityState()
    this.updateLoadRegion()
    this.updateArrows()
    this.request()
  }

  private uploadVertices() {
    const gl = this.gl
    const mesh = this.sourceMesh!
    const vertexPositions = new Float32Array(mesh.vertexPositions.length + this.points.length)
    vertexPositions.set(mesh.vertexPositions)
    vertexPositions.set(this.points, mesh.vertexPositions.length)
    this.partMesh = { ...mesh, vertexPositions }
    this.labelAnchors = undefined
    this.surfaceCenter = undefined
    this.hiddenAt = -Infinity
    gl.bindBuffer(GL.ARRAY_BUFFER, this.vertexBuffer!)
    gl.bufferData(GL.ARRAY_BUFFER, vertexPositions, GL.STATIC_DRAW)
    const vertex = vertexPositions.length / 3
    this.mesh!.vertexCount = vertex
    this.stateCount = { face: mesh.faceCount, edge: mesh.edgeCount, vertex }
    this.stateOffset = { face: 0, edge: mesh.faceCount, vertex: mesh.faceCount + mesh.edgeCount }
    const count = mesh.faceCount + mesh.edgeCount + vertex
    const maxSize = gl.getParameter(GL.MAX_TEXTURE_SIZE) as number
    const width = Math.max(1, Math.min(count, maxSize))
    const height = Math.max(1, Math.ceil(count / width))
    this.entityState = new Uint8Array(width * height)
    this.entityTextureSize = [width, height]
    gl.deleteTexture(this.entityTexture ?? null)
    this.entityTexture = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.entityTexture)
    gl.texStorage2D(GL.TEXTURE_2D, 1, GL.R8UI, width, height)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.NEAREST)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.NEAREST)
  }

  private freeMesh() {
    this.freeArrows()
    this.freeGlyphs()
    this.partMesh = undefined
    this.sourceMesh = undefined
    this.vertexBuffer = undefined
    this.mesh?.vaos.forEach((v) => this.gl.deleteVertexArray(v))
    this.mesh?.buffers.forEach((b) => this.gl.deleteBuffer(b))
    this.gl.deleteTexture(this.entityTexture ?? null)
    this.entityTexture = undefined
    this.gl.deleteTexture(this.loadMaskTexture ?? null)
    this.loadMaskTexture = undefined
    this.gl.deleteTexture(this.loadSegmentsTexture ?? null)
    this.loadSegmentsTexture = undefined
    this.loadSegmentCount = 0
    this.appliedZones = undefined
    this.mesh = undefined
  }

  private freeVolumeMesh() {
    this.resultFields = null
    this.resultMarkers.forEach((marker) => this.freeMarker(marker))
    this.resultMarkers = []
    this.labelAnchors = undefined
    this.volumeMesh?.vaos.forEach((v) => this.gl.deleteVertexArray(v))
    this.volumeMesh?.buffers.forEach((b) => this.gl.deleteBuffer(b))
    this.volumeMesh?.resultBuffers.forEach((b) => this.gl.deleteBuffer(b))
    this.volumeMesh = undefined
  }
}
