import { computed, ref, watch, type Ref } from 'vue'
import { checkRigidBody, type Vector3 } from '@/model/rigid'
import { loadResultant } from '@/viewer/overlay/symbols'
import { usageToPart } from '@/model/orientation'
import {
  displacementConflict,
  isSupport,
  LOAD_KINDS,
  meshConstraints,
  SUPPORT_KINDS,
  validateSupportOrLoad,
  type Load,
  type LoadKind,
  type PickHit,
  type PickState,
  type Support,
  type SupportKind,
  type SupportTarget,
} from './logic/supports'
import type { usePart } from './use-part'

/** Supports, loads, picked points and the selection. */
export function useSupports(
  step: Ref<number>,
  { part, unit, rotation }: ReturnType<typeof usePart>,
) {
  const supports = ref<Support[]>([])
  const loads = ref<Load[]>([])
  const selection = ref<SupportTarget>({ type: 'face', ids: [] })
  const openId = ref<number | null>(null)
  const hoverId = ref<number | null>(null)
  const pick = ref<PickState | null>(null)
  const points = ref<number[]>([])
  const selfWeight = ref(false)
  let nextId = 1

  const resultant = (load: Load) =>
    loadResultant(load, part.value?.mesh ?? null, rotation.value, unit.value)

  const rigidMesh = computed(() =>
    part.value && points.value.length
      ? {
          ...part.value.mesh,
          vertexPositions: new Float32Array([...part.value.mesh.vertexPositions, ...points.value]),
        }
      : part.value?.mesh,
  )

  const rigidSupports = computed(() => [
    ...supports.value,
    ...loads.value.flatMap((load) => {
      if (load.kind !== 'displacement') return []
      const vector = usageToPart(load.vector, rotation.value)
      const length = Math.hypot(...vector)
      return [
        {
          ...load,
          kind: 'fixed' as const,
          ...(load.others === 'free' &&
            length > 0 && { directions: [vector.map((value) => value / length) as Vector3] }),
        },
      ]
    }),
  ])
  const rigidBody = computed(() =>
    rigidMesh.value ? checkRigidBody(rigidMesh.value, rigidSupports.value, rotation.value) : null,
  )
  const freeMode = computed(() =>
    rigidBody.value && !rigidBody.value.held && supports.value.length
      ? { vector: rigidBody.value.eigenvectors[0]!, center: rigidBody.value.center }
      : null,
  )
  const supportChecks = computed(() => {
    const itemChecks = [...supports.value, ...loads.value].map((item) => {
      const problem =
        validateSupportOrLoad(
          item,
          part.value ? part.value.mesh.vertexPositions.length / 3 : Infinity,
        ) || (isSupport(item) ? '' : displacementConflict(item, supports.value, loads.value))
      const name = isSupport(item)
        ? `${SUPPORT_KINDS[item.kind]} support`
        : item.kind === 'displacement'
          ? 'Displacement'
          : `${LOAD_KINDS[item.kind].label} load`
      return {
        ok: !problem,
        text: problem ? `${name}: ${problem}` : `${name} is valid.`,
        id: item.id,
      }
    })
    const rigid = rigidBody.value
    const fixedFaces = new Set(
      supports.value
        .filter((support) => support.kind === 'fixed' && support.target.type === 'face')
        .flatMap((support) => support.target.ids),
    )
    const loadOnFixedFace = loads.value.some(
      (load) =>
        load.kind !== 'displacement' &&
        load.target.type === 'face' &&
        load.target.ids.some((id) => fixedFaces.has(id)),
    )
    return [
      { ok: supports.value.length > 0, text: 'At least one support is set.' },
      {
        ok: loads.value.length > 0 || selfWeight.value,
        text: 'At least one load or displacement is set.',
      },
      {
        ok: rigid?.held ?? false,
        text: rigid?.message ?? 'Add supports to prevent all rigid-body motions.',
      },
      {
        ok: !loadOnFixedFace,
        text: loadOnFixedFace ? 'A load is on a fixed face.' : 'No load is on a fixed face.',
      },
      ...itemChecks,
    ]
  })
  const itemErrors = computed(
    () =>
      new Map(
        supportChecks.value.flatMap((check) =>
          'id' in check && !check.ok ? [[check.id, check.text] as const] : [],
        ),
      ),
  )
  const canSolve = computed(() => !!part.value && supportChecks.value.every((check) => check.ok))
  const constraints = computed(() =>
    part.value
      ? meshConstraints(
          supports.value,
          loads.value,
          part.value.mesh.vertexPositions.length / 3,
          points.value,
          rigidMesh.value,
        )
      : undefined,
  )

  function select(
    target: { type: SupportTarget['type']; id: number } | null,
    toggle = false,
    hit?: PickHit,
  ) {
    if (target === null) return closePick()
    const open = pick.value
    if (open?.sideB) {
      const support = supports.value.find((s) => s.id === openId.value)
      if (target.type !== 'face' || !support) return
      const faces = support.bFaces ?? []
      support.bFaces = faces.includes(target.id)
        ? faces.filter((id) => id !== target.id)
        : [...faces, target.id]
      return
    }
    toggle ||= !!open?.addMore
    const { type, ids: selected } = selection.value
    if (
      open &&
      !toggle &&
      type === target.type &&
      selected.length === 1 &&
      selected[0] === target.id
    )
      return
    const current = type === target.type ? selected : []
    const ids = toggle
      ? current.includes(target.id)
        ? current.filter((id) => id !== target.id)
        : [...current, target.id]
      : [target.id]
    if (open && toggle && step.value === 2) {
      if (ids.length) setTarget({ type: target.type, ids })
      delete open.clicked
      return
    }
    selection.value = { type: target.type, ids }
    if (step.value !== 2 && step.value !== 0) return
    openId.value = null
    pick.value = ids.length
      ? {
          point: hit?.point ?? null,
          pointId: target.id,
          screen: hit?.screen ?? null,
          choice: null,
          addMore: false,
          ...(step.value === 2 &&
            !toggle &&
            target.type !== 'vertex' &&
            hit?.point && {
              clicked: { target: { type: target.type, ids }, point: hit.point, open: true },
            }),
        }
      : null
  }
  function setTarget(target: SupportTarget) {
    selection.value = { type: target.type, ids: [...target.ids] }
    if (openId.value === null) return
    updateSupport(openId.value, { target: { type: target.type, ids: [...target.ids] } })
    updateLoad(openId.value, { target: { type: target.type, ids: [...target.ids] } })
  }
  function addPoint(position: number[]) {
    if (!part.value) return
    const id = (part.value.mesh.vertexPositions.length + points.value.length) / 3
    points.value = [...points.value, ...position]
    setTarget({ type: 'vertex', ids: [id] })
    if (pick.value) pick.value.point = null
  }
  function showItem(id: number) {
    const item = [...supports.value, ...loads.value].find((entry) => entry.id === id)
    if (!item) return
    openId.value = id
    selection.value = { type: item.target.type, ids: [...item.target.ids] }
    pick.value = {
      point: null,
      screen: null,
      addMore: false,
      ...pick.value,
      choice: isSupport(item) ? 'support' : item.kind === 'displacement' ? 'displacement' : 'load',
    }
  }
  function openItem(id: number) {
    pick.value = null
    showItem(id)
  }
  function closePick() {
    pick.value = null
    openId.value = null
    selection.value = { ...selection.value, ids: [] }
  }
  watch(
    [selection, supports, loads],
    () => {
      if (!part.value || !points.value.length) return
      const base = part.value.mesh.vertexPositions.length / 3
      const targets = new Set(
        [selection.value, ...[...supports.value, ...loads.value].map((item) => item.target)].filter(
          (target) => target.type === 'vertex',
        ),
      )
      const used = new Set([...targets].flatMap((target) => target.ids))
      const kept = Array.from({ length: points.value.length / 3 }, (_, i) => base + i).filter(
        (id) => used.has(id),
      )
      if (kept.length * 3 === points.value.length) return
      const remap = new Map(kept.map((id, index) => [id, base + index]))
      points.value = kept.flatMap((id) => points.value.slice((id - base) * 3, (id - base) * 3 + 3))
      for (const target of targets) target.ids = target.ids.map((id) => remap.get(id) ?? id)
    },
    { deep: true },
  )
  /** Moves the ids of the picked points after the `base` vertices of a new geometry. */
  function rebasePoints(base: number) {
    if (!part.value) return
    const old = part.value.mesh.vertexPositions.length / 3
    for (const target of [
      selection.value,
      ...[...supports.value, ...loads.value].map((item) => item.target),
    ])
      if (target.type === 'vertex')
        target.ids = target.ids.map((id) => (id >= old ? id - old + base : id))
  }
  function addSupport(kind: SupportKind, target: SupportTarget) {
    const support: Support = {
      id: nextId++,
      kind,
      target,
      ...(target.type === 'face' || kind === 'contact'
        ? {}
        : { radius: defaultLoadRadius() || undefined }),
    }
    supports.value.push(support)
    showItem(support.id)
  }
  const defaultLoadRadius = () => (part.value ? 0.025 * Math.hypot(...part.value.size) : 0)

  const newLoad = (kind: LoadKind, target: SupportTarget, id: number): Load =>
    kind === 'pressure'
      ? { id, target, kind, value: LOAD_KINDS.pressure.value, unit: 'kPa', sense: 'push' }
      : kind === 'displacement'
        ? {
            id,
            target,
            kind,
            unit: 'mm',
            vector: [0, 0, -LOAD_KINDS.displacement.value],
            others: 'free',
            ...(target.type === 'face' ? {} : { radius: defaultLoadRadius() || undefined }),
          }
        : {
            id,
            target,
            kind,
            unit: 'N',
            vector: [0, 0, -LOAD_KINDS.force.value],
            ...(target.type === 'face' ? {} : { radius: defaultLoadRadius() }),
          }

  function addLoad(kind: LoadKind, target: SupportTarget) {
    const load = newLoad(kind, target, nextId++)
    loads.value.push(load)
    showItem(load.id)
  }
  function removeSupport(id: number) {
    supports.value = supports.value.filter((support) => support.id !== id)
    if (openId.value === id) closePick()
  }
  function removeLoad(id: number) {
    loads.value = loads.value.filter((load) => load.id !== id)
    if (openId.value === id) closePick()
  }
  function updateSupport(id: number, update: Partial<Omit<Support, 'id'>>) {
    const support = supports.value.find((s) => s.id === id)
    if (!support) return
    if (update.target && update.target.type !== 'face' && support.radius === undefined)
      support.radius = defaultLoadRadius() || undefined
    Object.assign(support, update)
  }
  function updateLoad(id: number, update: Partial<Load>) {
    const load = loads.value.find((l) => l.id === id)
    if (!load) return
    if (update.kind && update.kind !== load.kind) {
      loads.value[loads.value.indexOf(load)] = {
        ...newLoad(update.kind, load.target, id),
        ...update,
      } as Load
      return
    }
    if (
      load.kind !== 'pressure' &&
      update.target &&
      update.target.type !== 'face' &&
      load.radius === undefined &&
      !('radius' in update)
    )
      load.radius = defaultLoadRadius()
    Object.assign(load, update, { id })
  }

  /** Sets the next item id after the highest id of the supports and the loads. */
  function restoreNextId() {
    nextId = Math.max(0, ...[...supports.value, ...loads.value].map((item) => item.id)) + 1
  }

  return {
    supports,
    loads,
    selection,
    openId,
    hoverId,
    pick,
    points,
    selfWeight,
    resultant,
    rigidMesh,
    freeMode,
    supportChecks,
    itemErrors,
    canSolve,
    constraints,
    rebasePoints,
    select,
    setTarget,
    addPoint,
    openItem,
    closePick,
    addSupport,
    addLoad,
    removeSupport,
    removeLoad,
    updateSupport,
    updateLoad,
    restoreNextId,
  }
}
