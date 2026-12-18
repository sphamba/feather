import { shallowRef, type ObjectDirective } from 'vue'
import type { Unit } from '@/stores/use-part'
import type { Program } from '@/viewer/scene'
import { UNITS } from './symbols'

/** The diameter in mm of the size circle in the view, or null for no circle. */
export const sizeCircle = shallowRef<number | null>(null)
export const SIZE_CIRCLE_MS = 2000
const SEGMENTS = 128
const COLOR = [0.86, 0.1, 0.1]
const HIDDEN_ALPHA = 0.4
/** The arrow program draws a visible width of 0.3 × this width, thus about 2 px. */
const LINE_WIDTH = 7

type SizeInput = HTMLInputElement & { sizeMm?: number | null }
let owner: SizeInput | null = null
let timer = 0

const current = (el: SizeInput) =>
  el.type === 'number' && Number.isFinite(el.valueAsNumber) ? el.valueAsNumber : el.sizeMm

function show(el: SizeInput, hold = false) {
  clearTimeout(timer)
  owner = el
  sizeCircle.value = current(el) ?? null
  if (!hold) timer = window.setTimeout(() => hide(el), SIZE_CIRCLE_MS)
}

function hide(el: SizeInput) {
  if (owner !== el) return
  clearTimeout(timer)
  owner = null
  sizeCircle.value = null
}

/** Shows the size circle with the value (mm) while the control has the focus or changes, for at most 2 s after the last change. */
export const vSizeCircle: ObjectDirective<SizeInput, number | null | undefined> = {
  mounted(el, { value }) {
    el.sizeMm = value
    el.addEventListener('focus', () => show(el))
    el.addEventListener('input', () => show(el))
    el.addEventListener('blur', () => hide(el))
    el.addEventListener('pointerdown', () => {
      show(el, true)
      addEventListener('pointerup', () => owner === el && show(el), { once: true })
    })
  },
  updated(el, { value }) {
    el.sizeMm = value
    if (owner === el) sizeCircle.value = current(el) ?? null
  },
  beforeUnmount: hide,
}

/** The centre of `box` and the radius in box units of the circle with the diameter `mm`. */
export function circleOf(box: [number[], number[]], mm: number, unit: Unit) {
  return {
    center: box[0].map((value, axis) => (value + box[1][axis]!) / 2),
    radius: mm / UNITS[unit] / 2,
  }
}

/** The 2 ends of each segment of the circle in the plane of `right` and `up`, 6 values per segment. */
export function circleSegments(
  center: number[],
  radius: number,
  right: number[],
  up: number[],
  count = SEGMENTS,
) {
  const out = new Float32Array(count * 6)
  for (let i = 0; i < count * 2; i++) {
    const angle = (2 * Math.PI * (((i + 1) >> 1) % count)) / count
    for (let axis = 0; axis < 3; axis++)
      out[i * 3 + axis] =
        center[axis]! + radius * (Math.cos(angle) * right[axis]! + Math.sin(angle) * up[axis]!)
  }
  return out
}

type CircleGpu = { vao: WebGLVertexArrayObject; buffer: WebGLBuffer }
const gpu = new WeakMap<WebGL2RenderingContext, CircleGpu>()

/** Draws the circle with the arrow program on the bound framebuffer: full color in front of the part, faint where the part hides it. */
export function drawSizeCircle(
  gl: WebGL2RenderingContext,
  { program, u }: Program,
  segments: Float32Array,
  view: Float32Array,
  proj: Float32Array,
) {
  let state = gpu.get(gl)
  if (!state) {
    state = { vao: gl.createVertexArray(), buffer: gl.createBuffer() }
    gl.bindVertexArray(state.vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, state.buffer)
    for (const location of [0, 1]) {
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, 3, gl.FLOAT, false, 24, location * 12)
      gl.vertexAttribDivisor(location, 1)
    }
    gpu.set(gl, state)
  }
  gl.bindVertexArray(state.vao)
  gl.bindBuffer(gl.ARRAY_BUFFER, state.buffer)
  gl.bufferData(gl.ARRAY_BUFFER, segments, gl.DYNAMIC_DRAW)
  gl.useProgram(program)
  gl.uniformMatrix4fv(u.uView!, false, view)
  gl.uniformMatrix4fv(u.uProj!, false, proj)
  gl.uniform2f(u.uViewport!, gl.drawingBufferWidth, gl.drawingBufferHeight)
  gl.uniform1f(u.uWidth!, LINE_WIDTH * devicePixelRatio)
  gl.uniform1f(u.uHeadSize!, 0)
  gl.uniform1f(u.uHeadFraction!, 1)
  gl.uniform1i(u.uDouble!, 0)
  for (const [func, alpha] of [
    [gl.GREATER, HIDDEN_ALPHA],
    [gl.LEQUAL, 1],
  ] as const) {
    gl.depthFunc(func)
    gl.uniform4f(u.uColor!, COLOR[0]! * alpha, COLOR[1]! * alpha, COLOR[2]! * alpha, alpha)
    gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, segments.length / 6)
  }
  gl.depthFunc(gl.LEQUAL)
}
