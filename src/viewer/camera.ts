const DEG = Math.PI / 180
const TAN = Math.tan((35 * DEG) / 2)

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))
const boxRadius = (lo: number[], hi: number[]) =>
  Math.max(Math.hypot(...hi.map((h, i) => h - lo[i]!)) / 2, 1e-6)

export interface View {
  yaw: number
  pitch: number
  dist: number
  target: number[]
  center: number[]
}

export const viewOf = ({ yaw, pitch, dist, target, center }: View): View => ({
  yaw,
  pitch,
  dist,
  target: [...target],
  center: [...center],
})

/** The view at the fraction `k` from `from` to `to`, with the shortest yaw path. */
export function tweenView(from: View, to: View, k: number): View {
  if (k >= 1) return viewOf(to)
  const lerp = (a: number, b: number) => a + (b - a) * k
  const turn = to.yaw - from.yaw
  return {
    yaw: from.yaw + Math.atan2(Math.sin(turn), Math.cos(turn)) * k,
    pitch: lerp(from.pitch, to.pitch),
    dist: lerp(from.dist, to.dist),
    target: from.target.map((value, axis) => lerp(value, to.target[axis]!)),
    center: from.center.map((value, axis) => lerp(value, to.center[axis]!)),
  }
}

export class Camera {
  target = [0, 0, 0]
  center = [0, 0, 0]
  yaw = -45 * DEG
  pitch = 30 * DEG
  dist = 1
  radius = 1
  /** The radius of the framed box, which can be larger than the part `radius`. */
  frameRadius = 1
  aspect = 1
  /** The box that the near and far planes always include. */
  clip?: [number[], number[]]

  /** The part box `lo`, `hi` sets the radius. The view frames `frame`, the part box by default. */
  fit(
    lo: number[],
    hi: number[],
    preserveRotation = false,
    frame: [number[], number[]] = [lo, hi],
  ) {
    this.target = frame[0].map((l, i) => (l + frame[1][i]!) / 2)
    this.center = this.target
    this.radius = boxRadius(lo, hi)
    this.frameRadius = boxRadius(...frame)
    if (!preserveRotation) {
      this.yaw = -45 * DEG
      this.pitch = 30 * DEG
    }
    const t = TAN * Math.min(1, this.aspect)
    this.dist = this.frameRadius * Math.sqrt(1 + 1 / (t * t))
  }

  orbit(dx: number, dy: number) {
    this.yaw -= dx * 0.008
    this.pitch = clamp(this.pitch + dy * 0.008, -89 * DEG, 89 * DEG)
  }

  pan(nx: number, ny: number) {
    this.move(nx, ny, -1)
  }

  zoom(k: number, nx: number, ny: number) {
    const dist = clamp(this.dist * k, this.radius * 0.01, this.frameRadius * 100)
    this.move(nx, ny, 1 - dist / this.dist)
    this.dist = dist
  }

  focus(point: number[]) {
    const { right, up, back } = this.basis()
    const delta = point.map((value, axis) => value - this.target[axis]!)
    const dot = (vector: number[]) =>
      vector.reduce((sum, value, axis) => sum + value * delta[axis]!, 0)
    const depth = this.dist - dot(back)
    const visible =
      depth > 0 &&
      Math.abs(dot(right)) <= depth * TAN * this.aspect &&
      Math.abs(dot(up)) <= depth * TAN
    const eye = this.target.map((value, axis) => value + back[axis]! * this.dist)
    this.target = [...point]
    if (visible) return

    const offset = eye.map((value, axis) => value - point[axis]!)
    const length = Math.max(Math.hypot(...offset), 1e-12)
    this.yaw = Math.atan2(offset[1]!, offset[0]!)
    this.pitch = Math.asin(clamp(offset[2]! / length, -1, 1))
    const t = TAN * Math.min(1, this.aspect)
    this.dist = this.radius * Math.sqrt(1 + 1 / (t * t))
  }

  project(point: number[], width: number, height: number) {
    const { right, up, back } = this.basis()
    const eye = this.target.map((value, axis) => value + back[axis]! * this.dist)
    const delta = point.map((value, axis) => value - eye[axis]!)
    const dot = (vector: number[]) =>
      vector.reduce((sum, value, axis) => sum + value * delta[axis]!, 0)
    const z = dot(back)
    const w = Math.max(-z, 1e-12)
    const nx = dot(right) / (w * TAN * this.aspect)
    const ny = dot(up) / (w * TAN)
    return {
      x: ((nx + 1) * width) / 2,
      y: ((1 - ny) * height) / 2,
      visible: z < 0 && Math.abs(nx) <= 1 && Math.abs(ny) <= 1,
    }
  }

  view() {
    const { right: r, up: u, back: b } = this.basis()
    const eye = this.target.map((t, i) => t + b[i]! * this.dist)
    const d = (a: number[]) => -a.reduce((s, v, i) => s + v * eye[i]!, 0)
    // prettier-ignore
    return new Float32Array([
      r[0]!, u[0]!, b[0]!, 0,
      r[1]!, u[1]!, b[1]!, 0,
      r[2]!, u[2]!, b[2]!, 0,
      d(r), d(u), d(b), 1,
    ])
  }

  projection(): [Float32Array, Float32Array] {
    const { back } = this.basis()
    const center = this.clip?.[0].map((l, i) => (l + this.clip![1][i]!) / 2) ?? this.center
    const radius = this.clip ? boxRadius(...this.clip) : this.radius
    const depth = center.reduce((s, c, i) => s + (this.target[i]! - c) * back[i]!, this.dist)
    const n = Math.max(depth - radius * 1.05, radius * 0.02)
    const f = Math.max(depth + radius * 1.05, n * 2)
    const y = 1 / TAN
    const x = y / this.aspect
    const c = (f + n) / (n - f)
    const d = (2 * f * n) / (n - f)
    return [
      new Float32Array([x, 0, 0, 0, 0, y, 0, 0, 0, 0, c, -1, 0, 0, d, 0]),
      new Float32Array([1 / x, 0, 0, 0, 0, 1 / y, 0, 0, 0, 0, 0, 1 / d, 0, 0, -1, c / d]),
    ]
  }

  private move(nx: number, ny: number, s: number) {
    const { right, up } = this.basis()
    const tx = nx * TAN * this.aspect * this.dist * s
    const ty = ny * TAN * this.dist * s
    this.target = this.target.map((t, i) => t + right[i]! * tx + up[i]! * ty)
  }

  private basis() {
    const [cy, sy, cp, sp] = [
      Math.cos(this.yaw),
      Math.sin(this.yaw),
      Math.cos(this.pitch),
      Math.sin(this.pitch),
    ]
    return { right: [-sy, cy, 0], up: [-sp * cy, -sp * sy, cp], back: [cp * cy, cp * sy, sp] }
  }
}
