import arrowFrag from './shaders/arrow.frag.glsl?raw'
import arrowVert from './shaders/arrow.vert.glsl?raw'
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
import impostorCommon from './shaders/impostor-common.glsl?raw'
import pickImpostorFrag from './shaders/pick-impostor.frag.glsl?raw'
import vertexFrag from './shaders/vertex.frag.glsl?raw'
import vertexVert from './shaders/vertex.vert.glsl?raw'
import { resultColorMap } from './result'
import { ViewerRender } from './render'

export { normalizedBucklingMode, nodeDisplacement, motionView } from './deformation'
export { MESH_UPLOAD_SPINNER_TRIANGLES } from './geometry'
export { MAX_LEADERS, highlightCenter } from './picking'
export { MARKER_LABEL } from './render'
export { modelView, type LabelAnchor } from './scene'
export { layerOrigin, type SliceSettings } from './slicing'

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
