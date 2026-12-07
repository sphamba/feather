import { afterEach, expect, it, vi } from 'vitest'
import { createApp, h, nextTick, type App } from 'vue'
import { CASES } from './cases'
import { errorText, valueText } from './data'
import MathText from './MathText.vue'
import { plain, texHtml } from './tex'

vi.mock('mathjax/tex-svg.js', () => ({}))

const apps: App[] = []
afterEach(() => {
  for (const app of apps) app.unmount()
  apps.length = 0
})

it('writes an error as TeX with 2 significant digits', () => {
  expect(errorText(1.234e-3, 1e-8)).toBe('$1.2 \\times 10^{-3}$')
  expect(errorText(1e-12, 1e-8)).toBe('Exact')
  expect(errorText(null, 1e-8)).toBe('Not run')
})

it('writes the group separator of a number as a thin space in TeX and in the fallback', () => {
  expect(valueText(12345)).toBe('$12\\,345$')
  expect(texHtml('12\\,345')).toBe('12\u202f345')
})

it('gives an escaped HTML fallback with sup and sub', () => {
  expect(texHtml('1.2 \\times 10^{-3}')).toBe('1.2 × 10<sup>−3</sup>')
  expect(texHtml('\\sigma_\\theta < \\text{<b>&}')).toBe('σ<sub>θ</sub> &lt; &lt;b&gt;&amp;')
  expect(texHtml('\\frac{PL}{EA} = \\frac{5}{6}')).toBe('(PL)/(EA) = 5/6')
})

it('gives plain text for the chart labels', () => {
  expect(plain('Shear stress $\\tau_{\\max}$')).toBe('Shear stress τ_max')
  expect(plain('$1.2 \\times 10^{-3}$')).toBe('1.2 × 10⁻³')
})

it('shows a case formula as display math with the fallback until MathJax is ready', async () => {
  const formula = CASES['LE-4']!.formula[1]!
  const root = document.createElement('div')
  const app = createApp({ render: () => h(MathText, { text: formula, display: true }) })
  apps.push(app)
  app.mount(root)
  await nextTick()
  const math = root.querySelector('.math.display')!
  expect(math.innerHTML).toBe(texHtml(formula))
  expect(math.innerHTML).toContain('σ<sub>θ</sub>')
  expect(root.querySelector('code')).toBeNull()
})

it('shows text and inline math in one line', () => {
  const root = document.createElement('div')
  const app = createApp({ render: () => h(MathText, { text: 'At $r = a$.' }) })
  apps.push(app)
  app.mount(root)
  expect(root.innerHTML).toBe('At <span class="math" role="img" aria-label="r = a">r = a</span>.')
})
