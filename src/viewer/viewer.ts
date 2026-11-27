import { bounds, type GeneratedMesh, type PartMesh } from '@/mesh'
import { Camera } from './camera'
import blurFrag from './shaders/blur.frag.glsl?raw'
import compositeFrag from './shaders/composite.frag.glsl?raw'
import edgeFrag from './shaders/edge.frag.glsl?raw'
import edgeVert from './shaders/edge.vert.glsl?raw'
import meshFrag from './shaders/mesh.frag.glsl?raw'
import meshVert from './shaders/mesh.vert.glsl?raw'
import pickFrag from './shaders/pick.frag.glsl?raw'
import lineFrag from './shaders/line.frag.glsl?raw'
import lineVert from './shaders/line.vert.glsl?raw'
import screenVert from './shaders/screen.vert.glsl?raw'
import gtaoFrag from './shaders/gtao.frag.glsl?raw'

const GL = WebGL2RenderingContext
const stacked = window.matchMedia('(max-width: 960px)')

const span = (p: [number, number][]) => Math.hypot(p[0]![0] - p[1]![0], p[0]![1] - p[1]![1])

interface Program {
  program: WebGLProgram
  u: Record<string, WebGLUniformLocation>
}

interface Targets {
  textures: WebGLTexture[]
  renderbuffers: WebGLRenderbuffer[]
  framebuffers: WebGLFramebuffer[]
}

interface GpuMesh {
  vaos: WebGLVertexArrayObject[]
  buffers: WebGLBuffer[]
  indexCount: number
  edgeCount: number
}

interface GpuVolumeMesh {
  vaos: WebGLVertexArrayObject[]
  buffers: WebGLBuffer[]
  indexCount: number
  lineCount: number
}

export class Viewer {
  private gl: WebGL2RenderingContext
  private camera = new Camera()
  private programs: Record<
    'mesh' | 'pick' | 'line' | 'edge' | 'gtao' | 'blur' | 'composite',
    Program
  >
  private screen: WebGLVertexArrayObject
  private targets?: Targets
  private mesh?: GpuMesh
  private volumeMesh?: GpuVolumeMesh
  private showMeshLines = true
  private picking = false
  private hover: number | null = null
  private selected: number[] = []
  private faceState = new Uint8Array()
  private faceCount = 0
  private faceTextureSize: [number, number] = [1, 1]
  private faceTexture?: WebGLTexture
  private box?: [number[], number[]]
  private frame = 0
  private lost = false
  private pointers = new Map<number, [number, number]>()
  private down?: { id: number; x: number; y: number; dragged: boolean; multiple: boolean }
  private observer: ResizeObserver
  private events = new AbortController()

  constructor(
    private canvas: HTMLCanvasElement,
    private onSelect: (id: number | null, toggle: boolean) => void,
  ) {
    const gl = canvas.getContext('webgl2', {
      antialias: false,
      premultipliedAlpha: true,
      alpha: true,
    })
    if (!gl) throw new Error('WebGL2 is not available. The 3D view cannot show the part.')
    this.gl = gl
    this.programs = {
      mesh: this.program(meshVert, meshFrag),
      pick: this.program(meshVert, pickFrag),
      line: this.program(lineVert, lineFrag),
      edge: this.program(edgeVert, edgeFrag),
      gtao: this.program(screenVert, gtaoFrag),
      blur: this.program(screenVert, blurFrag),
      composite: this.program(screenVert, compositeFrag),
    }
    this.screen = gl.createVertexArray()

    this.observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry!.contentRect
      canvas.width = Math.max(1, Math.round(width * devicePixelRatio))
      canvas.height = Math.max(1, Math.round(height * devicePixelRatio))
      this.camera.aspect = canvas.width / canvas.height
      this.resize()
    })
    this.observer.observe(canvas)
    this.listen()
  }

  setMesh(mesh: PartMesh) {
    const gl = this.gl
    this.freeVolumeMesh()
    this.freeMesh()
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
    const vaos = [gl.createVertexArray(), gl.createVertexArray()]
    gl.bindVertexArray(vaos[0]!)
    attribute(0, mesh.positions, 3)
    attribute(1, mesh.normals, 3)
    attribute(2, mesh.faceIds, 1)
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.indices)
    gl.bindVertexArray(vaos[1]!)
    buffer(GL.ARRAY_BUFFER, mesh.edgePositions)
    for (const location of [0, 1]) {
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, 3, GL.FLOAT, false, 24, location * 12)
      gl.vertexAttribDivisor(location, 1)
    }
    gl.bindVertexArray(null)
    this.mesh = {
      vaos,
      buffers,
      indexCount: mesh.indices.length,
      edgeCount: mesh.edgePositions.length / 6,
    }
    this.faceCount = mesh.faceCount
    const maxSize = gl.getParameter(GL.MAX_TEXTURE_SIZE) as number
    const width = Math.max(1, Math.min(mesh.faceCount, maxSize))
    const height = Math.max(1, Math.ceil(mesh.faceCount / width))
    this.faceState = new Uint8Array(width * height)
    this.faceTextureSize = [width, height]
    this.faceTexture = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.faceTexture)
    gl.texStorage2D(GL.TEXTURE_2D, 1, GL.R8UI, width, height)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.NEAREST)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.NEAREST)
    this.hover = null
    this.selected = []
    this.updateFaceState()
    this.box = bounds(mesh.positions)
    this.fit()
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
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.indices)
    gl.bindVertexArray(vaos[1]!)
    buffer(GL.ARRAY_BUFFER, mesh.linePositions)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 3, GL.FLOAT, false, 0, 0)
    buffer(GL.ELEMENT_ARRAY_BUFFER, mesh.lineIndices)
    gl.bindVertexArray(null)
    this.volumeMesh = {
      vaos,
      buffers,
      indexCount: mesh.indices.length,
      lineCount: mesh.lineIndices.length,
    }
    this.request()
  }

  setShowMeshLines(show: boolean) {
    if (this.showMeshLines === show) return
    this.showMeshLines = show
    this.request()
  }

  setPicking(picking: boolean) {
    if (this.picking === picking) return
    this.picking = picking
    this.hover = null
    this.updateFaceState()
  }

  setSelection(ids: number[]) {
    this.selected = [...ids]
    this.updateFaceState()
  }

  dispose() {
    cancelAnimationFrame(this.frame)
    this.observer.disconnect()
    this.events.abort()
    this.gl.getExtension('WEBGL_lose_context')?.loseContext()
  }

  private fit() {
    if (!this.box) return
    this.camera.fit(...this.box)
    this.request()
  }

  private request() {
    if (this.frame || this.lost) return
    this.frame = requestAnimationFrame(() => {
      this.frame = 0
      this.draw()
    })
  }

  private program(vertex: string, fragment: string): Program {
    const gl = this.gl
    const program = gl.createProgram()
    for (const [type, source] of [
      [GL.VERTEX_SHADER, vertex],
      [GL.FRAGMENT_SHADER, fragment],
    ] as const) {
      const shader = gl.createShader(type)!
      gl.shaderSource(shader, source)
      gl.compileShader(shader)
      if (!gl.getShaderParameter(shader, GL.COMPILE_STATUS))
        throw new Error(gl.getShaderInfoLog(shader) ?? 'Shader compile error')
      gl.attachShader(program, shader)
    }
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, GL.LINK_STATUS))
      throw new Error(gl.getProgramInfoLog(program) ?? 'Program link error')
    const u: Record<string, WebGLUniformLocation> = {}
    for (let i = 0; i < gl.getProgramParameter(program, GL.ACTIVE_UNIFORMS); i++) {
      const name = gl.getActiveUniform(program, i)!.name
      u[name] = gl.getUniformLocation(program, name)!
    }
    return { program, u }
  }

  private resize() {
    const gl = this.gl
    const { width: w, height: h } = this.canvas
    this.targets?.textures.forEach((t) => gl.deleteTexture(t))
    this.targets?.renderbuffers.forEach((r) => gl.deleteRenderbuffer(r))
    this.targets?.framebuffers.forEach((f) => gl.deleteFramebuffer(f))
    const texture = (format: number, width: number, height: number, filter: number) => {
      const t = gl.createTexture()
      gl.bindTexture(GL.TEXTURE_2D, t)
      gl.texStorage2D(GL.TEXTURE_2D, 1, format, width, height)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, filter)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, filter)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_S, GL.CLAMP_TO_EDGE)
      gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_T, GL.CLAMP_TO_EDGE)
      return t
    }
    const framebuffer = (colors: WebGLTexture[], depth?: WebGLTexture) => {
      const f = gl.createFramebuffer()
      gl.bindFramebuffer(GL.FRAMEBUFFER, f)
      colors.forEach((t, i) =>
        gl.framebufferTexture2D(GL.FRAMEBUFFER, GL.COLOR_ATTACHMENT0 + i, GL.TEXTURE_2D, t, 0),
      )
      if (depth)
        gl.framebufferTexture2D(GL.FRAMEBUFFER, GL.DEPTH_ATTACHMENT, GL.TEXTURE_2D, depth, 0)
      return f
    }
    const samples = Math.min(4, gl.getParameter(GL.MAX_SAMPLES) as number)
    const renderbuffers = [GL.RGBA8, GL.DEPTH_COMPONENT24].map((format) => {
      const r = gl.createRenderbuffer()
      gl.bindRenderbuffer(GL.RENDERBUFFER, r)
      gl.renderbufferStorageMultisample(GL.RENDERBUFFER, samples, format, w, h)
      return r
    })
    const msaa = gl.createFramebuffer()
    gl.bindFramebuffer(GL.FRAMEBUFFER, msaa)
    gl.framebufferRenderbuffer(
      GL.FRAMEBUFFER,
      GL.COLOR_ATTACHMENT0,
      GL.RENDERBUFFER,
      renderbuffers[0]!,
    )
    gl.framebufferRenderbuffer(
      GL.FRAMEBUFFER,
      GL.DEPTH_ATTACHMENT,
      GL.RENDERBUFFER,
      renderbuffers[1]!,
    )
    const [hw, hh] = [Math.max(1, w >> 1), Math.max(1, h >> 1)]
    const textures = [
      texture(GL.RGBA8, w, h, GL.NEAREST),
      texture(GL.RGBA8, w, h, GL.NEAREST),
      texture(GL.DEPTH_COMPONENT24, w, h, GL.NEAREST),
      texture(GL.R8, hw, hh, GL.LINEAR),
      texture(GL.R8, hw, hh, GL.LINEAR),
      texture(GL.R32UI, w, h, GL.NEAREST),
    ]
    const [color, normal, depth, ao0, ao1, id] = textures as [WebGLTexture, ...WebGLTexture[]]
    const framebuffers = [
      framebuffer([color, normal!], depth),
      framebuffer([ao0!]),
      framebuffer([ao1!]),
      msaa,
      framebuffer([id!], depth),
    ]
    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    this.targets = { textures, renderbuffers, framebuffers }
    this.request()
  }

  private updateFaceState() {
    if (!this.faceTexture) return
    this.faceState.fill(0)
    if (this.picking) {
      for (const id of this.selected) if (id >= 0 && id < this.faceCount) this.faceState[id] = 2
      if (this.hover !== null && this.faceState[this.hover] === 0) this.faceState[this.hover] = 1
    }
    const gl = this.gl
    gl.bindTexture(GL.TEXTURE_2D, this.faceTexture)
    gl.pixelStorei(GL.UNPACK_ALIGNMENT, 1)
    gl.texSubImage2D(
      GL.TEXTURE_2D,
      0,
      0,
      0,
      ...this.faceTextureSize,
      GL.RED_INTEGER,
      GL.UNSIGNED_BYTE,
      this.faceState,
    )
    gl.pixelStorei(GL.UNPACK_ALIGNMENT, 4)
    this.request()
  }

  private draw() {
    const { gl, targets, mesh, volumeMesh, programs: p } = this
    if (!targets) return
    const { width: w, height: h } = this.canvas
    const [hw, hh] = [Math.max(1, w >> 1), Math.max(1, h >> 1)]
    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    gl.viewport(0, 0, w, h)
    gl.clearColor(0, 0, 0, 0)
    if (!mesh) return gl.clear(GL.COLOR_BUFFER_BIT)

    const [color, normal, depth, ao0, ao1] = targets.textures
    const [main, aoFbo0, aoFbo1, msaa] = targets.framebuffers
    const view = this.camera.view()
    const [proj, invProj] = this.camera.projection()
    const radius = this.camera.radius * 0.15
    const lineWidth = (stacked.matches ? 2 : 4) * devicePixelRatio
    const surface = this.picking ? undefined : volumeMesh
    const indexCount = surface?.indexCount ?? mesh.indexCount
    const use = (program: Program, textures: Record<string, WebGLTexture>) => {
      gl.useProgram(program.program)
      Object.entries(textures).forEach(([name, t], i) => {
        gl.activeTexture(GL.TEXTURE0 + i)
        gl.bindTexture(GL.TEXTURE_2D, t)
        gl.uniform1i(program.u[name]!, i)
      })
      return program.u
    }

    gl.enable(GL.DEPTH_TEST)
    let u = use(p.mesh, { uFaceState: this.faceTexture! })
    gl.uniformMatrix4fv(u.uView!, false, view)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniform3f(u.uUp!, view[8]!, view[9]!, view[10]!)
    gl.bindVertexArray(surface?.vaos[0] ?? mesh.vaos[0]!)
    gl.bindFramebuffer(GL.FRAMEBUFFER, main!)
    gl.drawBuffers([GL.NONE, GL.COLOR_ATTACHMENT1])
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT)
    gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)

    gl.bindFramebuffer(GL.FRAMEBUFFER, msaa!)
    gl.clear(GL.COLOR_BUFFER_BIT | GL.DEPTH_BUFFER_BIT)
    gl.enable(GL.POLYGON_OFFSET_FILL)
    gl.polygonOffset(lineWidth / 2, 1)
    gl.drawElements(GL.TRIANGLES, indexCount, GL.UNSIGNED_INT, 0)
    gl.disable(GL.POLYGON_OFFSET_FILL)

    gl.depthMask(false)
    if (this.showMeshLines && surface?.lineCount) {
      gl.enable(GL.BLEND)
      gl.blendFunc(GL.SRC_ALPHA, GL.ONE_MINUS_SRC_ALPHA)
      gl.lineWidth(1)
      u = use(p.line, {})
      gl.uniformMatrix4fv(u.uView!, false, view)
      gl.uniformMatrix4fv(u.uProj!, false, proj)
      gl.bindVertexArray(surface.vaos[1]!)
      gl.drawElements(GL.LINES, surface.lineCount, GL.UNSIGNED_INT, 0)
      gl.disable(GL.BLEND)
    }
    gl.enable(GL.BLEND)
    gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
    u = use(p.edge, {})
    gl.uniformMatrix4fv(u.uView!, false, view)
    gl.uniformMatrix4fv(u.uProj!, false, proj)
    gl.uniform2f(u.uViewport!, w, h)
    gl.uniform1f(u.uWidth!, lineWidth)
    gl.bindVertexArray(mesh.vaos[1]!)
    gl.drawArraysInstanced(GL.TRIANGLES, 0, 6, mesh.edgeCount)
    gl.disable(GL.BLEND)
    gl.depthMask(true)
    gl.disable(GL.DEPTH_TEST)

    gl.bindFramebuffer(GL.DRAW_FRAMEBUFFER, main!)
    gl.drawBuffers([GL.COLOR_ATTACHMENT0, GL.NONE])
    gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, GL.COLOR_BUFFER_BIT, GL.NEAREST)

    gl.bindVertexArray(this.screen)
    gl.viewport(0, 0, hw, hh)
    gl.bindFramebuffer(GL.FRAMEBUFFER, aoFbo0!)
    u = use(p.gtao, { uDepth: depth!, uNormal: normal! })
    gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
    gl.uniform1f(u.uRadius!, radius)
    gl.drawArrays(GL.TRIANGLES, 0, 3)

    for (const [fbo, source, dir] of [
      [aoFbo1!, ao0!, [1, 0]],
      [aoFbo0!, ao1!, [0, 1]],
    ] as const) {
      gl.bindFramebuffer(GL.FRAMEBUFFER, fbo)
      u = use(p.blur, { uAo: source, uDepth: depth!, uNormal: normal! })
      gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
      gl.uniform2f(u.uDir!, dir[0], dir[1])
      gl.uniform1f(u.uRadius!, radius)
      gl.drawArrays(GL.TRIANGLES, 0, 3)
    }

    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    gl.viewport(0, 0, w, h)
    use(p.composite, { uColor: color!, uAo: ao0! })
    gl.drawArrays(GL.TRIANGLES, 0, 3)
  }

  private freeMesh() {
    this.mesh?.vaos.forEach((v) => this.gl.deleteVertexArray(v))
    this.mesh?.buffers.forEach((b) => this.gl.deleteBuffer(b))
    this.gl.deleteTexture(this.faceTexture ?? null)
    this.faceTexture = undefined
    this.mesh = undefined
  }

  private freeVolumeMesh() {
    this.volumeMesh?.vaos.forEach((v) => this.gl.deleteVertexArray(v))
    this.volumeMesh?.buffers.forEach((b) => this.gl.deleteBuffer(b))
    this.volumeMesh = undefined
  }

  private ndc(x: number, y: number) {
    const r = this.canvas.getBoundingClientRect()
    return [((x - r.left) / r.width) * 2 - 1, 1 - ((y - r.top) / r.height) * 2] as const
  }

  private pick(x: number, y: number): number | null {
    const { gl, targets, mesh } = this
    if (!targets || !mesh) return null
    const { width: w, height: h } = this.canvas
    const [nx, ny] = this.ndc(x, y)
    const px = Math.floor(((nx + 1) * w) / 2)
    const py = Math.floor(((ny + 1) * h) / 2)
    if (px < 0 || py < 0 || px >= w || py >= h) return null

    gl.bindFramebuffer(GL.FRAMEBUFFER, targets.framebuffers[4]!)
    gl.viewport(0, 0, w, h)
    gl.enable(GL.DEPTH_TEST)
    gl.clearBufferuiv(GL.COLOR, 0, new Uint32Array(4))
    gl.clear(GL.DEPTH_BUFFER_BIT)
    const u = this.programs.pick.u
    gl.useProgram(this.programs.pick.program)
    gl.uniformMatrix4fv(u.uView!, false, this.camera.view())
    gl.uniformMatrix4fv(u.uProj!, false, this.camera.projection()[0])
    gl.bindVertexArray(mesh.vaos[0]!)
    gl.drawElements(GL.TRIANGLES, mesh.indexCount, GL.UNSIGNED_INT, 0)
    const pixel = new Uint32Array(4)
    gl.readPixels(px, py, 1, 1, GL.RGBA_INTEGER, GL.UNSIGNED_INT, pixel)
    gl.bindFramebuffer(GL.FRAMEBUFFER, null)
    gl.disable(GL.DEPTH_TEST)
    return pixel[0] ? pixel[0]! - 1 : null
  }

  private setHover(id: number | null) {
    if (this.hover === id) return
    this.hover = id
    this.updateFaceState()
  }

  private listen() {
    const c = this.canvas
    const signal = this.events.signal
    const on: HTMLCanvasElement['addEventListener'] = (
      type: string,
      fn: EventListenerOrEventListenerObject,
      extra?: AddEventListenerOptions | boolean,
    ) => c.addEventListener(type, fn, { signal, ...(extra as object) })

    on('webglcontextlost', () => {
      this.lost = true
      cancelAnimationFrame(this.frame)
    })
    on('contextmenu', (e) => e.preventDefault())
    on('dblclick', () => {
      this.setHover(null)
      this.fit()
    })
    on(
      'wheel',
      (e) => {
        e.preventDefault()
        this.setHover(null)
        this.camera.zoom(
          Math.exp(e.deltaY * (e.deltaMode ? 0.05 : 0.0015)),
          ...this.ndc(e.clientX, e.clientY),
        )
        this.request()
      },
      { passive: false },
    )
    on('pointerdown', (e) => {
      c.setPointerCapture(e.pointerId)
      if (e.button === 0) {
        if (this.down) this.down.multiple = true
        else
          this.down = {
            id: e.pointerId,
            x: e.clientX,
            y: e.clientY,
            dragged: false,
            multiple: false,
          }
      }
      this.setHover(null)
      this.pointers.set(e.pointerId, [e.clientX, e.clientY])
    })
    on('pointerup', (e) => {
      const down = this.down
      if (down?.id === e.pointerId) {
        this.down = undefined
        if (
          e.button === 0 &&
          this.picking &&
          !down.dragged &&
          !down.multiple &&
          this.pointers.size === 1
        )
          this.onSelect(this.pick(e.clientX, e.clientY), e.shiftKey)
      }
      this.pointers.delete(e.pointerId)
    })
    const cancel = (e: PointerEvent) => {
      if (this.down?.id === e.pointerId) this.down = undefined
      this.pointers.delete(e.pointerId)
    }
    on('pointercancel', cancel)
    on('lostpointercapture', cancel)
    on('pointerleave', () => {
      if (!this.pointers.size) this.setHover(null)
    })
    on('pointermove', (e) => {
      const last = this.pointers.get(e.pointerId)
      if (!last) {
        if (this.picking && !this.pointers.size) this.setHover(this.pick(e.clientX, e.clientY))
        return
      }
      if (
        this.down?.id === e.pointerId &&
        Math.hypot(e.clientX - this.down.x, e.clientY - this.down.y) > 4
      )
        this.down.dragged = true
      const before = [...this.pointers.values()]
      this.pointers.set(e.pointerId, [e.clientX, e.clientY])
      if (before.length === 1) {
        const [dx, dy] = [e.clientX - last[0], e.clientY - last[1]]
        if (e.buttons & 2 || e.shiftKey) {
          const r = c.getBoundingClientRect()
          this.camera.pan((dx / r.width) * 2, (-dy / r.height) * 2)
        } else this.camera.orbit(dx, dy)
      } else if (before.length === 2) {
        const after = [...this.pointers.values()]
        const mid = (p: [number, number][]) =>
          this.ndc((p[0]![0] + p[1]![0]) / 2, (p[0]![1] + p[1]![1]) / 2)
        const [m0, m1] = [mid(before), mid(after)]
        this.camera.pan(m1[0] - m0[0], m1[1] - m0[1])
        this.camera.zoom(span(before) / Math.max(span(after), 1), ...m1)
      }
      this.request()
    })
  }
}
