export const [L, B] = [100, 10]

export const BOX = [
  [0, 0],
  [B, 0],
  [B, B],
  [0, B],
]
export const BOX_TRIANGLES = [
  [0, 1, 2],
  [0, 2, 3],
]
export const GROOVE = [
  [0, 0],
  [B, 0],
  [B, B],
  [6, B],
  [6, 7],
  [4, 7],
  [4, B],
  [0, B],
]
export const GROOVE_TRIANGLES = [
  [0, 1, 4],
  [1, 2, 3],
  [1, 3, 4],
  [0, 4, 5],
  [0, 5, 7],
  [5, 6, 7],
]

const facet = (...vertices: string[]) =>
  `facet normal 0 0 0\nouter loop\n${vertices.map((v) => `vertex ${v}\n`).join('')}endloop\nendfacet\n`

/** ASCII STL of the (y, z) section extruded from x = 0 to x = L. */
export function beamStl(section: number[][], triangles: number[][]) {
  const at = (i: number, x: number) => [x, ...section[i]!].join(' ')
  let body = ''
  for (const [a, b, c] of triangles)
    body += facet(at(a!, 0), at(c!, 0), at(b!, 0)) + facet(at(a!, L), at(b!, L), at(c!, L))
  section.forEach((_, i) => {
    const j = (i + 1) % section.length
    body += facet(at(i, 0), at(j, 0), at(j, L)) + facet(at(i, 0), at(j, L), at(i, L))
  })
  return new TextEncoder().encode(`solid beam\n${body}endsolid beam\n`)
}
