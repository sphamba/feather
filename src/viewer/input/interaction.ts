import { bounds, faceAreas } from '@/model/mesh'
import {
  interpolateRotation,
  partToUsage,
  usageBounds,
  type Rotation,
  type Vector3,
} from '@/model/orientation'
import type { Load, Support, Unit } from '@/stores/project'
import { tweenView, viewOf } from '@/viewer/camera'
import { ViewerGeometry } from '@/viewer/render/geometry'
import { entityPoints, highlightCenter } from './picking'
import type { EntitySelection } from '@/viewer/scene'

const span = (p: [number, number][]) => Math.hypot(p[0]![0] - p[1]![0], p[0]![1] - p[1]![1])

export abstract class ViewerInteraction extends ViewerGeometry {
  protected anchors: number[][] = []
  private pointers = new Map<number, [number, number]>()
  private down?: { id: number; x: number; y: number; dragged: boolean; multiple: boolean }
  private pointerType = 'mouse'
  private lastTap?: { time: number; x: number; y: number }
  protected events = new AbortController()

  /**
   * Turns the camera the least so that the target normal is at most 45° from the view direction
   * (no turn below 50° when the anchor shows), with the same distance. Then pans the anchor to the
   * center of `free`, a rectangle of the canvas in pixels.
   */
  turnTo({ type, ids }: EntitySelection, free?: { x: number; y: number; w: number; h: number }) {
    const mesh = this.partMesh
    const box = this.partBox
    const point =
      mesh &&
      highlightCenter(
        mesh,
        ids.map((id) => ({ type, id })),
      )
    if (!mesh || !box || !point) return
    const center = partToUsage(point, this.rotation)
    const areas = type === 'face' ? faceAreas(mesh) : []
    const normal =
      type === 'face'
        ? partToUsage(
            [0, 1, 2].map((axis) =>
              ids.reduce((sum, id) => sum + (areas[id]?.vector[axis] ?? 0), 0),
            ) as Vector3,
            this.rotation,
          )
        : center.map((value, axis) => value - (box[0][axis]! + box[1][axis]!) / 2)
    const length = Math.hypot(...normal)
    if (!length) return
    const camera = this.camera
    const { yaw, pitch } = camera
    const { clientWidth: w, clientHeight: h } = this.canvas
    const area = free ?? { x: 0, y: 0, w, h }
    const shown = camera.project(center, w, h)
    const inside =
      shown.visible &&
      shown.x >= area.x &&
      shown.x <= area.x + area.w &&
      shown.y >= area.y &&
      shown.y <= area.y + area.h
    const back = [Math.cos(pitch) * Math.cos(yaw), Math.cos(pitch) * Math.sin(yaw), Math.sin(pitch)]
    const n = normal.map((value) => value / length)
    const cos = back.reduce((sum, value, axis) => sum + value * n[axis]!, 0)
    const angle = Math.acos(Math.max(-1, Math.min(1, cos)))
    const DEG = Math.PI / 180
    if (shown.visible && angle <= 50 * DEG && inside) return
    let [newYaw, newPitch] = [yaw, pitch]
    if (!shown.visible || angle > 50 * DEG) {
      const side = n.map((value, axis) => value - cos * back[axis]!)
      const size = Math.hypot(...side)
      const toward =
        size > 1e-6 ? side.map((value) => value / size) : [-Math.sin(yaw), Math.cos(yaw), 0]
      const phi = Math.max(0, angle - 45 * DEG)
      const view = back.map((value, axis) => Math.cos(phi) * value + Math.sin(phi) * toward[axis]!)
      const turn = Math.atan2(view[1]!, view[0]!) - yaw
      if (Math.hypot(view[0]!, view[1]!) > 1e-6)
        newYaw = yaw + Math.atan2(Math.sin(turn), Math.cos(turn))
      newPitch = Math.max(
        -89 * DEG,
        Math.min(89 * DEG, Math.asin(Math.max(-1, Math.min(1, view[2]!)))),
      )
    }
    this.animate(() => {
      Object.assign(camera, { yaw: newYaw, pitch: newPitch, target: center })
      camera.pan(((area.x + area.w / 2) * 2) / w - 1, 1 - ((area.y + area.h / 2) * 2) / h)
    }, 400)
  }

  /** Applies the final view and part rotation at once, then draws a short tween to them from the shown state. */
  private animate(apply: () => void, duration = 250) {
    const view = viewOf(this.camera)
    const [rotation, offset] = this.shownModel()
    const [lo, hi] = this.partMesh
      ? bounds(this.partMesh.positions)
      : [
          [0, 0, 0],
          [0, 0, 0],
        ]
    const pivot = lo.map((value, axis) => (value + hi[axis]!) / 2) as Vector3
    const center = partToUsage(pivot, rotation).map((value, axis) => value + offset[axis]!)
    apply()
    const to = viewOf(this.camera)
    this.turn = { start: performance.now(), duration, view: [view, to], rotation, pivot, center }
    this.request()
  }

  private turnProgress() {
    if (!this.turn || this.reducedMotion.matches) return 1
    const t = Math.min(1, (performance.now() - this.turn.start) / this.turn.duration)
    return t * t * (3 - 2 * t)
  }

  /** The shown part rotation and usage offset: the part turns about its box center, which moves on a line. */
  private shownModel(k = this.turnProgress()): [Rotation, number[]] {
    const turn = this.turn
    if (!turn || k >= 1) return [this.rotation, [0, 0, 0]]
    const rotation = interpolateRotation(turn.rotation, this.rotation, k)
    const end = partToUsage(turn.pivot, this.rotation)
    const now = partToUsage(turn.pivot, rotation)
    return [
      rotation,
      turn.center.map((value, axis) => value + (end[axis]! - value) * k - now[axis]!),
    ]
  }

  protected stepTurn() {
    const k = this.turnProgress()
    const model = this.shownModel(k)
    if (!this.turn) return model
    if (this.turn.view) {
      Object.assign(this.camera, tweenView(...this.turn.view, k))
      this.symbolsStale = true
    }
    if (k < 1) this.request()
    else {
      if (this.turn.view) this.updateArrows()
      this.turn = undefined
    }
    return model
  }

  showWeakPoint(point: [number, number, number]) {
    this.camera.focus(partToUsage(point, this.rotation))
    this.request()
  }

  setAnchor(point: number[] | null, target?: EntitySelection, pointId?: number) {
    this.anchors =
      target && this.partMesh
        ? entityPoints(this.partMesh, target, point, pointId)
        : point
          ? [point]
          : []
    if (!this.anchors.length) this.options.onAnchorMove?.([])
    this.request()
  }

  /** With `animate`, the part and the camera fit turn to the new rotation in a short tween. */
  setRotation(rotation: Rotation, animate = false) {
    if (this.options.plate) return
    const changed = this.rotation.some((value, axis) => value !== rotation[axis])
    if (changed) {
      const update = () => {
        this.rotation = [...rotation] as Rotation
        if (this.partMesh) this.partBox = usageBounds(this.partMesh.positions, this.rotation)
        this.setBox(false, true)
      }
      if (animate) this.animate(update)
      else {
        this.turn = undefined
        update()
      }
      this.surfaceCenter = undefined
      if (this.slice) {
        this.slice.rotation = [...rotation] as Rotation
        this.sliceStale = true
        this.capStale = true
        this.clip.fill(0)
        this.updateClip()
      }
    }
    this.updateArrows(false, changed)
  }

  setSupportsAndLoads(
    supports: Support[],
    loads: Load[],
    rotation: Rotation,
    unit: Unit,
    animate = false,
  ) {
    this.supports = supports
    this.loads = loads
    this.labelAnchors = undefined
    this.hiddenAt = -Infinity
    this.unit = unit
    this.appliedZones = undefined
    this.setRotation(rotation, animate)
    this.updateEntityState()
    this.updateLoadRegion()
    this.request()
  }

  private centerAt(x: number, y: number) {
    this.setHover(null)
    const point = this.surfacePoint(x, y)
    this.animate(() => {
      if (!point) return this.fit(!this.options.plate)
      this.camera.target = this.options.plate ? point : partToUsage(point as Vector3, this.rotation)
    })
  }

  protected listen() {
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
    this.reducedMotion.addEventListener(
      'change',
      () => {
        this.modeStarted = performance.now()
        this.request()
      },
      { signal },
    )
    on('contextmenu', (e) => e.preventDefault())
    on('dblclick', (e) => {
      if (this.pointerType === 'mouse') this.centerAt(e.clientX, e.clientY)
    })
    on(
      'wheel',
      (e) => {
        e.preventDefault()
        this.setHover(null)
        if (this.turn) this.turn.view = undefined
        this.camera.zoom(
          Math.exp(e.deltaY * (e.deltaMode ? 0.05 : 0.0015)),
          ...this.ndc(e.clientX, e.clientY),
        )
        this.zoomed()
        this.request()
      },
      { passive: false },
    )
    on('pointerdown', (e) => {
      c.setPointerCapture(e.pointerId)
      if (this.turn) this.turn.view = undefined
      this.pointerType = e.pointerType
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
        const tap = e.button === 0 && !down.dragged && !down.multiple && this.pointers.size === 1
        if (tap && this.picking) {
          const r = c.getBoundingClientRect()
          this.onSelect(this.pick(e.clientX, e.clientY), e.shiftKey, {
            point: this.surfacePoint(e.clientX, e.clientY),
            screen: [e.clientX - r.left, e.clientY - r.top],
          })
        }
        if (tap && e.pointerType !== 'mouse') {
          const last = this.lastTap
          const double =
            last &&
            e.timeStamp - last.time < 500 &&
            Math.hypot(e.clientX - last.x, e.clientY - last.y) < 30
          this.lastTap = double ? undefined : { time: e.timeStamp, x: e.clientX, y: e.clientY }
          if (double) this.centerAt(e.clientX, e.clientY)
        }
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
        if (!this.pointers.size && this.picking) {
          this.hoverAt = [e.clientX, e.clientY]
          this.hoverFrame ||= requestAnimationFrame(() => {
            this.hoverFrame = 0
            const target = this.pick(...this.hoverAt)
            const point = target && !this.options.plate ? this.surfacePoint(...this.hoverAt) : null
            this.setHover(target, point)
          })
        }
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
        this.zoomed()
      }
      this.request()
    })
  }
}
