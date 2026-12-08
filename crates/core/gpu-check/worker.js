import init, { initGpu, load_stl } from '../pkg-gpu/feather_core.js'

// Material, gravity, scale, supports, loads, then large strain and plasticity.
const cube = [
  [2000, 0.3, 0, 20, 100],
  [0, 0, 0],
  10,
  [0],
  [],
  [],
  [],
  [],
  [1],
  [0],
  [1, 0, 0, -1200],
]
cube.push(undefined, undefined, undefined, false, true, true, undefined, undefined, undefined)
cube.push(undefined, undefined, undefined)

async function run() {
  await init()
  const adapter = await initGpu()
  let part = load_stl(
    new Uint8Array(await (await fetch('../tests/data/cube_ascii.stl')).arrayBuffer()),
  )
  const lines = [adapter]
  for (const tangent of ['cpu', 'f32', 'mixed']) {
    const output = await part.solveAsync(...cube, tangent)
    part = output.takePart()
    const solution = output.takeSolution()
    lines.push(
      `${tangent} iterations ${solution.iterations} deformation ${solution.maxDeformation}`,
    )
    solution.free()
    output.free()
  }
  return lines.join('\n')
}

run().then(
  (text) => postMessage(`RESULT OK\n${text}`),
  (error) => postMessage(`RESULT FAIL ${error}`),
)
