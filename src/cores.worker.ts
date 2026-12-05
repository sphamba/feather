let elements = 0
let connectivity = new Int32Array()
let x = new Float64Array()
let y = new Float64Array()
const stiffness = Float64Array.from({ length: 144 }, (_, i) => 1 / (i + 1))
const local = new Float64Array(12)
const force = new Float64Array(12)

/** Gathers 4 nodes, applies a 12 by 12 matrix 4 times in cache, and scatters the result. */
function pass() {
  for (let e = 0; e < elements; e++) {
    for (let a = 0; a < 4; a++) {
      const n = connectivity[e * 4 + a]! * 3
      for (let d = 0; d < 3; d++) local[a * 3 + d] = x[n + d]!
    }
    for (let repeat = 0; repeat < 4; repeat++)
      for (let i = 0; i < 12; i++) {
        let sum = 0
        for (let j = 0; j < 12; j++) sum += stiffness[i * 12 + j]! * local[j]!
        force[i] = sum
      }
    for (let a = 0; a < 4; a++) {
      const n = connectivity[e * 4 + a]! * 3
      for (let d = 0; d < 3; d++) y[n + d]! += force[a * 3 + d]!
    }
  }
}

self.addEventListener(
  'message',
  ({ data }: MessageEvent<{ elements: number } | { ms: number }>) => {
    if ('elements' in data) {
      elements = data.elements
      const nodes = 3 * elements
      connectivity = Int32Array.from(
        { length: 4 * elements },
        (_, i) => (Math.floor(0.75 * i) + Math.floor(Math.random() * 64)) % nodes,
      )
      x = new Float64Array(3 * nodes).fill(1)
      y = new Float64Array(3 * nodes)
      pass()
      self.postMessage(0, { transfer: [] })
      return
    }
    const start = performance.now()
    let count = 0
    while (performance.now() - start < data.ms) {
      pass()
      count += elements
    }
    self.postMessage(count / (performance.now() - start), { transfer: [] })
  },
)
