/** Groups the digits of a number text in threes with U+202F, on each side of the point that has 4 digits or more. */
export const group = (text: string) =>
  text
    .replace(/\.(\d{4,})/, (_, digits: string) => `.${digits.replace(/\d{3}(?=\d)/g, '$&\u202f')}`)
    .replace(
      /^(\D*)(\d{4,})/,
      (_, sign: string, digits: string) => sign + digits.replace(/\B(?=(\d{3})+$)/g, '\u202f'),
    )
export const fmt = (n: number) =>
  group(n.toLocaleString('en', { maximumFractionDigits: 1, useGrouping: false }))
export const fmt1 = (n: number) => group(n.toFixed(1))
const PLURALS: Record<string, string> = {
  vertex: 'vertices',
  tetrahedron: 'tetrahedra',
  pass: 'passes',
}
export const plural = (n: number, word: string) =>
  `${fmt(n)} ${n === 1 ? word : (PLURALS[word] ?? `${word}s`)}`
