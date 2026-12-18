import { computed, markRaw, reactive, ref, watch, type Ref } from 'vue'
import type { BucklingData, GeneratedMesh, ModalData } from '@/engine/core'
import { askConfirm } from '@/ui/dialog'
import { usageBounds } from '@/model/orientation'
import type { ResultField } from '@/viewer/render/result'
import { UNITS } from '@/viewer/overlay/symbols'
import { fmt } from '@/ui/format'
import { resultAt, resultStep } from './logic/history'
import {
  failureMode,
  findWeakPoints,
  safetyVerdict,
  updateSafety,
  type Result,
  type StressResult,
} from './logic/safety'
import type { usePart } from './use-part'
import type { usePrint } from './use-print'

export type SliceAxis = 'x' | 'y' | 'z'
export type SliceColor = 'type' | 'print' | 'aspect'

export interface StudyEntry {
  elements: number
  nodes: number
  stress: number
  safetyFactor: number
  at: [number, number, number]
  moved?: boolean
}

/** The result, its safety, its view settings, the buckling and vibration modes and the convergence study. */
export function useResults(
  { part, rotation, unit }: ReturnType<typeof usePart>,
  { active, infill, printDirection }: ReturnType<typeof usePrint>,
  step: Ref<number>,
  volumeMesh: Ref<GeneratedMesh | null>,
) {
  const result = ref<Result | null>(null)
  const buckling = ref<BucklingData | null>(null)
  const bucklingMode = ref<number | null>(null)
  watch(
    buckling,
    (value) => {
      const selected = bucklingMode.value
      if (
        value?.modes.length &&
        selected !== null &&
        Number.isFinite(value.factors[selected]) &&
        value.factors[selected]! > 0
      )
        return
      const index = value?.modes.length
        ? value.factors.findIndex((factor) => Number.isFinite(factor) && factor > 0)
        : -1
      bucklingMode.value = index < 0 ? null : index
    },
    { immediate: true, flush: 'sync' },
  )
  const modal = ref<ModalData | null>(null)
  const modalMode = ref<number | null>(null)
  const modalPlaying = ref(true)
  watch(modal, (value) => (modalMode.value = value?.modes.length ? 0 : null), { flush: 'sync' })
  watch(modalMode, (mode) => mode !== null && (bucklingMode.value = null), { flush: 'sync' })
  watch(bucklingMode, (mode) => mode !== null && (modalMode.value = null), { flush: 'sync' })
  const study = ref<StudyEntry[]>([])
  const studyStarted = computed(() => study.value.length >= 2)
  const outdated = ref(false)
  const targetSafety = ref(2)
  const field = ref<ResultField>('stress')
  const bands = ref(0)
  const weakPointCount = ref(1)
  const weakPointSpacing = computed(() =>
    part.value ? Math.hypot(...part.value.size) * 0.1 : Infinity,
  )
  /** The position on the load history: a step index, with fractions between the steps. */
  const time = ref(0)
  const currentSafety = () =>
    [
      printDirection.value,
      active.strengthXY,
      active.strengthZ,
      active.shearZ,
      infill.value / 100,
      active.infillExponent,
    ] as const
  let solvedSafety = currentSafety()
  const shownResult = computed(() => {
    const value = result.value
    if (!value?.history || time.value === resultStep(value.history, value.loadFraction))
      return value
    return markRaw(updateSafety(resultAt(value, time.value, UNITS[unit.value]), ...solvedSafety))
  })
  const weakPoints = computed(() =>
    shownResult.value
      ? findWeakPoints(shownResult.value, weakPointCount.value, weakPointSpacing.value)
      : [],
  )
  const scale = ref(5)
  const slice = reactive({
    on: false,
    axis: 'x' as SliceAxis,
    offset: 0,
    flip: false,
    colorBy: 'type' as SliceColor,
    whole: false,
  })
  /** The bounding box of the sliced mesh: the volume mesh in the Solve step, else the result. */
  const sliceBox = computed(() => {
    const mesh = step.value === 3 ? volumeMesh.value : result.value?.mesh
    return mesh ? usageBounds(mesh.positions, rotation.value) : null
  })
  const sliceRange = computed<[number, number] | null>(() => {
    const box = sliceBox.value
    if (!box) return null
    const axis = 'xyz'.indexOf(slice.axis)
    return [box[0][axis]!, box[1][axis]!]
  })
  const verdict = computed(() => (result.value ? safetyVerdict(result.value.minSafetyFactor) : ''))
  const failureText = computed(() => {
    if (!result.value) return ''
    const lambda = buckling.value?.factors[0]
    if (lambda !== undefined && lambda > 0 && lambda < result.value.minSafetyFactor)
      return `. At ${fmt(lambda)}× the load, the part buckles first.`
    const mode = `the ${failureMode(
      result.value.weakestCause,
      result.value.detail[result.value.minSafetyFactorNode]!,
    )}`
    return result.value.minSafetyFactor < 1
      ? `: ${mode}.`
      : `. At ${fmt(result.value.minSafetyFactor)}× the load, ${mode} first.`
  })

  /** The result with the failure indices of the current material, print direction and infill. These stay for the load history of this result. */
  function withSafety(value: StressResult) {
    solvedSafety = currentSafety()
    return markRaw(updateSafety(value, ...solvedSafety))
  }

  function studyEntry(solved: Result, previous?: StudyEntry): StudyEntry {
    const moved =
      previous !== undefined &&
      Math.hypot(...solved.minSafetyFactorAt.map((value, axis) => value - previous.at[axis]!)) >
        weakPointSpacing.value
    return {
      elements: solved.mesh.tetCount + solved.mesh.prismCount + solved.mesh.pyramidCount,
      nodes: solved.mesh.nodeCount,
      stress: solved.minSafetyStress,
      safetyFactor: solved.minSafetyFactor,
      at: solved.minSafetyFactorAt,
      moved,
    }
  }

  function confirmResultDelete() {
    return askConfirm({
      title: 'Delete the result',
      text: studyStarted.value
        ? `This change deletes the result and the convergence study (${study.value.length} meshes).`
        : 'This change deletes the result.',
      confirm: 'Delete the result',
      danger: true,
    })
  }

  watch(
    result,
    (value) => {
      if (
        field.value === 'plasticStrain' &&
        !(value && value.maxPlasticStrain > 0 && value.fields.plasticStrain)
      )
        field.value = 'stress'
    },
    { flush: 'sync' },
  )

  let lastBox: [number[], number[]] | null = null
  watch(
    sliceBox,
    (box) => {
      if (!box) return
      const sameBox =
        lastBox &&
        box.every((side, axis) => side.every((bound, end) => bound === lastBox![axis]![end]))
      lastBox = box
      if (sameBox) return
      Object.assign(slice, {
        on: false,
        axis: 'x',
        offset: (box[0][0] + box[1][0]) / 2,
        flip: false,
      })
    },
    { flush: 'sync' },
  )

  watch(
    () => result.value?.history,
    (history) => (time.value = history ? resultStep(history, result.value!.loadFraction) : 0),
    { flush: 'sync' },
  )

  watch(
    () => slice.axis,
    () => {
      const range = sliceRange.value
      if (range) slice.offset = (range[0] + range[1]) / 2
    },
    { flush: 'sync' },
  )

  return {
    result,
    time,
    shownResult,
    buckling,
    bucklingMode,
    modal,
    modalMode,
    modalPlaying,
    study,
    studyStarted,
    outdated,
    targetSafety,
    field,
    bands,
    weakPointCount,
    weakPoints,
    scale,
    slice,
    sliceRange,
    verdict,
    failureText,
    withSafety,
    studyEntry,
    confirmResultDelete,
  }
}
