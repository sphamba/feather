export type Tangent = 'cpu' | 'f32' | 'mixed'
export type Solver = 'cpu' | 'mixed' | 'f32'
export interface GpuPlan {
  tangent: Tangent
  solver: Solver
}
export interface GpuReport extends GpuPlan {
  fallback: string | null
}
export interface GpuSettings {
  enabled: boolean
  tangent: Tangent | 'auto'
  solver: Solver | 'auto'
}
export interface GpuCase {
  dofs: number
  largeDeformation: boolean
  plasticity: boolean
  /** Contact pairs, which tie the two sides. */
  couplings: boolean
  pressure: boolean
  threads: number
}

/** The measured break-even points in Chrome, for each solver and for 1 or more threads. */
export const GPU_MIN_DOFS = {
  f32: { one: 3_500, many: 5_000 },
  mixed: { one: 10_000, many: 20_000 },
}

const CPU_PLAN: GpuPlan = { tangent: 'cpu', solver: 'cpu' }

export const DEFAULT_GPU: GpuSettings = { enabled: false, tangent: 'auto', solver: 'auto' }

export const nonlinear = (c: GpuCase) => c.largeDeformation || c.plasticity

/** The core uses `mixed` for linear solves, small deformation, contact pairs and follower loads. */
const ruleSolver = (c: GpuCase): 'f32' | 'mixed' =>
  !c.largeDeformation || c.couplings || c.pressure ? 'mixed' : 'f32'

export const minDofs = (c: GpuCase) => GPU_MIN_DOFS[ruleSolver(c)][c.threads > 1 ? 'many' : 'one']

/** The parts that the rule puts on the GPU. */
export function gpuRule(c: GpuCase): GpuPlan {
  if (c.dofs < minDofs(c)) return CPU_PLAN
  return { tangent: nonlinear(c) ? 'f32' : 'cpu', solver: ruleSolver(c) }
}

export function gpuPlan(settings: GpuSettings, c: GpuCase): GpuPlan {
  if (!settings.enabled) return CPU_PLAN
  const rule = gpuRule(c)
  return {
    tangent: !nonlinear(c) ? 'cpu' : settings.tangent === 'auto' ? rule.tangent : settings.tangent,
    solver:
      settings.solver === 'auto'
        ? rule.solver
        : settings.solver === 'f32'
          ? ruleSolver(c)
          : settings.solver,
  }
}

const digits = (n: number) => String(n).replace(/\B(?=(\d{3})+$)/g, '\u202f')

const list = (items: string[]) =>
  items.length < 2
    ? items.join('')
    : `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`

const sentence = (items: string[], one: string, many: string, rest: string) => {
  const text = `${list(items)} ${items.length === 1 && !items[0]!.endsWith('s') ? one : many} ${rest}.`
  return text[0]!.toUpperCase() + text.slice(1)
}

/** What runs on the GPU for the plan, in one or two sentences. */
export function gpuText(settings: GpuSettings, c: GpuCase): string {
  const plan = gpuPlan(settings, c)
  if (plan.tangent === 'cpu' && plan.solver === 'cpu') {
    return settings.solver === 'auto' || (nonlinear(c) && settings.tangent === 'auto')
      ? `This case is too small for the GPU (${digits(c.dofs)} of ${digits(minDofs(c))} degrees of freedom). All parts run on the CPU.`
      : 'The overrides keep all parts on the CPU.'
  }
  const gpu: string[] = []
  const cpu: string[] = [nonlinear(c) ? 'the residual' : 'the stiffness matrix']
  if (plan.tangent === 'f32') gpu.push('the element tangents')
  if (plan.tangent === 'mixed') {
    gpu.push('the element matrices')
    cpu.push('the material tangent')
  }
  if (plan.tangent === 'cpu' && nonlinear(c)) cpu.push('the element tangents')
  if (plan.solver === 'f32') gpu.push('the linear solve')
  if (plan.solver === 'mixed') {
    gpu.push('the multigrid preconditioner')
    cpu.push('the outer iterations of the linear solve')
  }
  if (plan.solver === 'cpu') cpu.push('the linear solve')
  return `${sentence(gpu, 'runs', 'run', 'on the GPU in single precision')} ${sentence(cpu, 'stays', 'stay', 'on the CPU in double precision')}`
}
