import { ref, type Ref } from 'vue'

const SYMBOLS: Record<string, string> = {
  beta: 'β',
  gamma: 'γ',
  delta: 'δ',
  Delta: 'Δ',
  varepsilon: 'ε',
  theta: 'θ',
  kappa: 'κ',
  lambda: 'λ',
  mu: 'μ',
  nu: 'ν',
  pi: 'π',
  rho: 'ρ',
  sigma: 'σ',
  tau: 'τ',
  varphi: 'φ',
  times: '×',
  le: '≤',
  pm: '±',
  circ: '∘',
  dots: '…',
  sum: 'Σ',
  sin: 'sin',
  cos: 'cos',
  cosh: 'cosh',
  tanh: 'tanh',
  ln: 'ln',
  max: 'max',
  left: '',
  right: '',
  quad: '\u2003',
  ',': '\u202f',
  ' ': ' ',
}
const ENTITIES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}
const SUPERSCRIPTS = '⁻⁰¹²³⁴⁵⁶⁷⁸⁹'

const paren = (text: string) =>
  /^(\d[\d.]*|(<i>\p{L}<\/i>|\p{L})(<(su[bp])>(<i>\p{L}<\/i>|[^<])*<\/\4>|_\w+)?)$/u.test(text)
    ? text
    : `(${text})`

/** Converts the TeX subset of the report to HTML (`html`) or to plain text. */
function convert(tex: string, html: boolean) {
  const escape = (text: string) => (html ? text.replace(/[&<>"']/g, (c) => ENTITIES[c]!) : text)
  const italic = (text: string) => (html ? `<i>${text}</i>` : text)
  let i = 0
  const raw = () => {
    const start = tex.indexOf('{', i) + 1
    i = tex.indexOf('}', start) + 1
    return escape(tex.slice(start, i - 1))
  }
  const argument = (): string => {
    while (tex[i] === ' ') i++
    return atom()
  }
  const sequence = () => {
    let out = ''
    while (i < tex.length && tex[i] !== '}') out += atom()
    i++
    return out
  }
  const atom = (): string => {
    const c = tex[i++]!
    if (c === '{') return sequence()
    if (c === '-') return '−'
    if (c === "'") return '′'
    if (c === '^' || c === '_') {
      const text = argument()
      if (html) return c === '^' ? `<sup>${text}</sup>` : `<sub>${text}</sub>`
      if (c === '_') return `_${text}`
      return /^[−\d]+$/.test(text)
        ? text.replace(/./g, (d) => SUPERSCRIPTS['−0123456789'.indexOf(d)]!)
        : `^${text}`
    }
    if (/[a-zA-Z]/.test(c)) return italic(c)
    if (c !== '\\') return escape(c)
    const name = /^([a-zA-Z]+|.)/.exec(tex.slice(i))![0]
    i += name.length
    if (name === 'frac') return `${paren(argument())}/${paren(argument())}`
    if (name === 'sqrt') return `√${paren(argument())}`
    if (name === 'text') return raw()
    const symbol = SYMBOLS[name]
    if (symbol && /^[α-ω]$/.test(symbol)) return italic(symbol)
    return symbol ?? escape(name)
  }
  let out = ''
  while (i < tex.length) out += atom()
  return out
}

export const texHtml = (tex: string) => convert(tex, true)
export const texText = (tex: string) => convert(tex, false)
/** Plain text of a text with inline math between `$` signs, for the chart labels. */
export const plain = (text: string) =>
  text.replace(/\$([^$]*)\$/g, (_, tex: string) => texText(tex))

interface MathJax {
  startup: { promise: Promise<void>; adaptor: { outerHTML(node: unknown): string } }
  tex2svgPromise(tex: string, options: { display: boolean }): Promise<unknown>
  svgStylesheet(): HTMLElement
  _: { mathjax: { mathjax: { asyncLoad: (name: string) => unknown } } }
}
const FONTS = import.meta.glob('../../node_modules/@mathjax/mathjax-newcm-font/svg/dynamic/*.js')
let mathjax: Promise<MathJax> | undefined
const load = () =>
  (mathjax ??= (async () => {
    const global = window as unknown as { MathJax: unknown }
    global.MathJax = {
      startup: { typeset: false },
      output: { linebreaks: { inline: false } },
      options: {
        enableMenu: false,
        menuOptions: { settings: { enrich: false, speech: false, braille: false } },
      },
    }
    await import('mathjax/tex-svg.js')
    const api = global.MathJax as MathJax
    await api.startup.promise
    api._.mathjax.mathjax.asyncLoad = (name) =>
      FONTS[
        `../../node_modules/@mathjax/mathjax-newcm-font/svg/dynamic/${name.split('/').pop()}`
      ]!()
    document.head.append(api.svgStylesheet())
    return api
  })())

const cache = new Map<string, Ref<string>>()
/** The MathJax SVG of `tex`, or the HTML fallback until MathJax is ready or if it fails to load. */
export function mathHtml(tex: string, display: boolean) {
  const key = `${display}${tex}`
  let html = cache.get(key)
  if (!html) {
    const entry = ref(texHtml(tex))
    cache.set(key, (html = entry))
    load()
      .then(
        async (api) =>
          (entry.value = api.startup.adaptor.outerHTML(await api.tex2svgPromise(tex, { display }))),
      )
      .catch(() => {})
  }
  return html.value
}
