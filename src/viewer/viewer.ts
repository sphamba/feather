import arrowFrag from './render/shaders/arrow.frag.glsl?raw'
import arrowVert from './render/shaders/arrow.vert.glsl?raw'
import blurFrag from './render/shaders/blur.frag.glsl?raw'
import compositeFrag from './render/shaders/composite.frag.glsl?raw'
import edgeFrag from './render/shaders/edge.frag.glsl?raw'
import edgeVert from './render/shaders/edge.vert.glsl?raw'
import meshFrag from './render/shaders/mesh.frag.glsl?raw'
import meshVert from './render/shaders/mesh.vert.glsl?raw'
import pickFrag from './render/shaders/pick.frag.glsl?raw'
import lineFrag from './render/shaders/line.frag.glsl?raw'
import lineVert from './render/shaders/line.vert.glsl?raw'
import screenVert from './render/shaders/screen.vert.glsl?raw'
import gtaoFrag from './render/shaders/gtao.frag.glsl?raw'
import impostorCommon from './render/shaders/impostor-common.glsl?raw'
import pickImpostorFrag from './render/shaders/pick-impostor.frag.glsl?raw'
import vertexFrag from './render/shaders/vertex.frag.glsl?raw'
import vertexVert from './render/shaders/vertex.vert.glsl?raw'
import { partToUsage } from '@/model/orientation'
import { resultColorMap } from './render/result'
import { ViewerRender } from './render/render'

export { normalizedMode, nodeDisplacement, motionView } from './render/deformation'
export { MESH_UPLOAD_SPINNER_TRIANGLES } from './render/geometry'
export { MAX_LEADERS, highlightCenter } from './input/picking'
export { MARKER_LABEL } from './render/render'
export { modelView, type LabelAnchor } from './scene'
export { layerOrigin, type SliceSettings } from './slice/slicing'

const GL = WebGL2RenderingContext
const impostor = (fragment: string) => `${impostorCommon}\n${fragment}`

export class Viewer extends ViewerRender {
  private observer: ResizeObserver

  constructor(...args: ConstructorParameters<typeof ViewerRender>) {
    super(...args)
    const gl = this.gl
    this.programs = {
      mesh: this.program(meshVert, meshFrag),
      pickFace: this.program(meshVert, pickFrag),
      pickEdge: this.program(edgeVert, impostor(pickImpostorFrag)),
      pickVertex: this.program(vertexVert, impostor(pickImpostorFrag)),
      line: this.program(lineVert, lineFrag),
      edge: this.program(edgeVert, impostor(edgeFrag)),
      vertex: this.program(vertexVert, impostor(vertexFrag)),
      arrow: this.program(arrowVert, arrowFrag),
      gtao: this.program(screenVert, gtaoFrag),
      blur: this.program(screenVert, blurFrag),
      composite: this.program(screenVert, compositeFrag),
    }
    this.screen = gl.createVertexArray()
    this.colorMap = gl.createTexture()
    gl.bindTexture(GL.TEXTURE_2D, this.colorMap)
    gl.texStorage2D(GL.TEXTURE_2D, 1, GL.RGB8, 256, 1)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MIN_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_MAG_FILTER, GL.LINEAR)
    gl.texParameteri(GL.TEXTURE_2D, GL.TEXTURE_WRAP_S, GL.CLAMP_TO_EDGE)
    gl.texSubImage2D(
      GL.TEXTURE_2D,
      0,
      0,
      0,
      256,
      1,
      GL.RGB,
      GL.UNSIGNED_BYTE,
      resultColorMap('stress'),
    )

    // A resize clears the canvas. The draw here comes before the paint, so the view never shows empty.
    this.observer = new ResizeObserver(([entry]) => {
      this.setSize(entry!.contentRect.width, entry!.contentRect.height)
      if (this.lost) return
      cancelAnimationFrame(this.frame)
      this.frame = 0
      this.draw()
    })
    this.observer.observe(this.canvas)
    this.listen()
  }

  /** Frames the part box, without the symbols, from the camera yaw and pitch in degrees. */
  look(yaw: number, pitch: number, zoom = 1) {
    const box = this.partBox
    if (!box) return
    const camera = this.camera
    const before = [camera.yaw, camera.pitch, camera.dist, ...camera.target].join()
    if (this.turn) this.turn.view = undefined
    this.setClip()
    camera.fit(...box, true)
    camera.yaw = (yaw * Math.PI) / 180
    camera.pitch = (pitch * Math.PI) / 180
    camera.dist *= zoom
    if ([camera.yaw, camera.pitch, camera.dist, ...camera.target].join() === before) return
    this.symbolsStale = true
    this.request()
  }

  /** The points, a flat array of part coordinates, on the canvas in CSS pixels. */
  project(points: ArrayLike<number>) {
    const { clientWidth: w, clientHeight: h } = this.canvas
    return Array.from({ length: points.length / 3 }, (_, i) =>
      this.camera.project(
        partToUsage([points[3 * i]!, points[3 * i + 1]!, points[3 * i + 2]!], this.rotation),
        w,
        h,
      ),
    )
  }

  /** The camera yaw and pitch in degrees. */
  angles() {
    return [this.camera.yaw, this.camera.pitch].map((angle) => (angle * 180) / Math.PI) as [
      number,
      number,
    ]
  }

  dispose() {
    cancelAnimationFrame(this.frame)
    clearTimeout(this.hiddenTimer)
    clearTimeout(this.motionTimer)
    clearTimeout(this.symbolTimer)
    this.symbolWorker?.terminate()
    this.observer.disconnect()
    this.events.abort()
    this.gl.getExtension('WEBGL_lose_context')?.loseContext()
  }
}
