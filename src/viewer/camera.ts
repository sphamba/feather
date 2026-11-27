const DEG = Math.PI / 180
const TAN = Math.tan((35 * DEG) / 2)

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))

export class Camera {
  target = [0, 0, 0]
  center = [0, 0, 0]
  yaw = -45 * DEG
  pitch = 30 * DEG
  dist = 1
  radius = 1
  aspect = 1

  fit(lo: number[], hi: number[], preserveRotation = false) {
    this.target = lo.map((l, i) => (l + hi[i]!) / 2)
    this.center = this.target
    this.radius = Math.max(Math.hypot(...hi.map((h, i) => h - lo[i]!)) / 2, 1e-6)
    if (!preserveRotation) {
      this.yaw = -45 * DEG
      this.pitch = 30 * DEG
    }
    const t = TAN * Math.min(1, this.aspect)
    this.dist = this.radius * Math.sqrt(1 + 1 / (t * t))
  }

  orbit(dx: number, dy: number) {
    this.yaw -= dx * 0.008
    this.pitch = clamp(this.pitch + dy * 0.008, -89 * DEG, 89 * DEG)
  }

  pan(nx: number, ny: number) {
    this.move(nx, ny, -1)
  }

  zoom(k: number, nx: number, ny: number) {
    const dist = clamp(this.dist * k, this.radius * 0.01, this.radius * 100)
    this.move(nx, ny, 1 - dist / this.dist)
    this.dist = dist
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
    const depth = this.center.reduce((s, c, i) => s + (this.target[i]! - c) * back[i]!, this.dist)
    const n = Math.max(depth - this.radius * 1.05, this.radius * 0.02)
    const f = Math.max(depth + this.radius * 1.05, n * 2)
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
