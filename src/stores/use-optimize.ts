import { computed, markRaw, ref, shallowRef, watch, type Ref } from 'vue'
import type { createCore } from '@/engine/core'
import { askConfirm } from '@/ui/dialog'
import { usageBounds, usageToPart, type Vector3 } from '@/model/orientation'
import { closeFold } from '@/study/storage'
import { UNITS } from '@/viewer/overlay/symbols'
import { fmt } from '@/ui/format'
import type { SupportTarget } from './logic/supports'
import type { useMesh } from './use-mesh'
import type { useGeometry, usePart } from './use-part'
import type { usePrint } from './use-print'
import type { useResults } from './use-results'
import type { useSolve } from './use-solve'
import type { useSupports } from './use-supports'

export type SymmetryAxis = 'none' | 'x' | 'y' | 'z'
export interface Feature {
  type: SupportTarget['type']
  id: number
}

const sameFeature = (a: Feature) => (b: Feature) => a.type === b.type && a.id === b.id
const featureIds = (features: Feature[], type: Feature['type']) =>
  Uint32Array.from(features.filter((item) => item.type === type).map((item) => item.id))

/** The shape optimization of the solved part, and the return to the original part. */
export function useOptimize(
  core: ReturnType<typeof createCore>,
  step: Ref<number>,
  { part, optimized, geometryEdited, unit, rotation }: ReturnType<typeof usePart>,
  { active, infill, meshSize, fileWallThickness, fileLineWidth }: ReturnType<typeof usePrint>,
  { supports, loads, canSolve, constraints, rebasePoints }: ReturnType<typeof useSupports>,
  { meshing, workerHasResult, clearVolumeMesh }: ReturnType<typeof useMesh>,
  { result, outdated }: ReturnType<typeof useResults>,
  {
    solve,
    bucklingCheck,
    modalCheck,
    settingsChanged,
    runSolve,
    clearResultAndStudy,
  }: ReturnType<typeof useSolve>,
  { restoreGeometry }: ReturnType<typeof useGeometry>,
) {
  const optimizeOpen = ref(false)
  /** The Results step always opens with the Optimize subsection closed. */
  watch(step, () => {
    optimizeOpen.value = false
    closeFold('optimize')
  })
  /** The volume to keep, in percent of the solved part. */
  const optimizeVolume = ref(70)
  const frozen = ref<Feature[]>([])
  const symmetry = ref<SymmetryAxis>('none')
  /** The element size of the design mesh in mm, `null` for the default. */
  const detailSize = ref<number | null>(null)
  const allowRegrow = ref(true)
  /** The core can only use the original part as the design domain if the ids of the part are those of the original part. */
  const canRegrow = computed(() => !!optimized.value && !geometryEdited.value)
  const optimizing = ref(false)
  /** The raw surface of the running optimization, 9 values per triangle in the part unit. */
  const optimizePreview = shallowRef<Float32Array | null>(null)
  let run = 0

  watch(part, () => (frozen.value = []))

  /** The features of the supports and the loads. The core always keeps their material. */
  const lockedFeatures = computed(() => {
    const vertexCount = part.value ? part.value.mesh.vertexPositions.length / 3 : 0
    const features: Feature[] = []
    for (const item of [...supports.value, ...loads.value]) {
      const targets = [
        item.target,
        ...('bFaces' in item && item.bFaces ? [{ type: 'face' as const, ids: item.bFaces }] : []),
      ]
      for (const { type, ids } of targets)
        for (const id of ids) {
          const feature = { type, id }
          if ((type !== 'vertex' || id < vertexCount) && !features.some(sameFeature(feature)))
            features.push(feature)
        }
    }
    return features
  })

  function toggleFrozen(feature: Feature) {
    if (lockedFeatures.value.some(sameFeature(feature))) return
    frozen.value = frozen.value.some(sameFeature(feature))
      ? frozen.value.filter((item) => !sameFeature(feature)(item))
      : [...frozen.value, feature]
  }

  /** The symmetry plane through the centre of the box of the part, in the part unit, and its corners for the view. */
  const symmetryPlane = computed(() => {
    if (symmetry.value === 'none' || !part.value) return null
    const axis = 'xyz'.indexOf(symmetry.value)
    const [lo, hi] = usageBounds(part.value.mesh.positions, rotation.value)
    const center = lo.map((value, i) => (value + hi[i]!) / 2) as Vector3
    const pad = 0.05 * Math.hypot(...hi.map((value, i) => value - lo[i]!))
    const normal: Vector3 = [0, 0, 0]
    normal[axis] = 1
    const [a, b] = [0, 1, 2].filter((i) => i !== axis) as [number, number]
    const corners = [
      [0, 0],
      [1, 0],
      [1, 1],
      [0, 1],
    ].flatMap(([s, t]) => {
      const corner = [...center] as Vector3
      corner[a] = s ? hi[a]! + pad : lo[a]! - pad
      corner[b] = t ? hi[b]! + pad : lo[b]! - pad
      return usageToPart(corner, rotation.value)
    })
    return {
      plane: [...usageToPart(center, rotation.value), ...usageToPart(normal, rotation.value)],
      corners,
    }
  })

  /** The default detail size in mm, by the rule of the core. `null` when the design mesh is the simulation mesh (no wall layers). */
  const defaultDetailSize = computed(() => {
    const mesh = result.value?.mesh
    if (!part.value || !mesh || !(mesh.prismCount + mesh.pyramidCount > 0)) return null
    const scale = UNITS[unit.value]
    const size = meshSize.value ?? (part.value.mesh.defaultMeshSize ?? 0) * scale
    const minRadius =
      (2 * fileWallThickness.value + (fileLineWidth.value || fileWallThickness.value)) * scale
    const coarsest = (Math.cbrt(mesh.wallVolume + mesh.coreVolume) / 10) * scale
    return Math.min(size, Math.max(2 * minRadius, coarsest))
  })

  const canOptimize = computed(
    () =>
      !!result.value &&
      canSolve.value &&
      !settingsChanged.value &&
      !meshing.value &&
      !solve.running &&
      !bucklingCheck.running &&
      !modalCheck.running,
  )

  async function optimize() {
    if (!canOptimize.value) return
    if (!workerHasResult.value) {
      step.value = 3
      await runSolve(false, true)
      if (workerHasResult.value) await optimize()
      return
    }
    const id = ++run
    const before = result.value!.mesh
    const target = optimizeVolume.value / 100
    step.value = 3
    outdated.value = true
    optimizing.value = true
    Object.assign(solve, { running: true, progress: 0, stage: 'Optimize', error: '' })
    let optimizedPart: Awaited<ReturnType<typeof core.optimizePart>>
    try {
      optimizedPart = await core.optimizePart(
        {
          volumeFraction: target,
          wallThickness: fileWallThickness.value,
          lineWidth: fileLineWidth.value,
          frozenFaces: featureIds(frozen.value, 'face'),
          frozenEdges: featureIds(frozen.value, 'edge'),
          frozenVertices: featureIds(frozen.value, 'vertex'),
          plane: symmetryPlane.value ? Float64Array.from(symmetryPlane.value.plane) : undefined,
          detailSize: detailSize.value === null ? undefined : detailSize.value / UNITS[unit.value],
          regrow: allowRegrow.value && canRegrow.value,
          ...constraints.value!,
        },
        (iteration, volume, preview) => {
          if (id !== run || !solve.running) return
          if (preview) optimizePreview.value = preview
          solve.stage = `Optimize iteration ${iteration}, volume ${fmt(100 * volume)} %`
          solve.progress = Math.max(solve.progress, Math.min(1, (1 - volume) / (1 - target)))
        },
      )
    } catch (e) {
      if (id === run && !(e instanceof Error && e.name === 'AbortError'))
        solve.error = `The optimization failed: ${(e instanceof Error ? e.message : String(e)).replace(/\.$/, '')}.`
      return
    } finally {
      if (id === run) {
        solve.running = false
        outdated.value = false
        optimizing.value = false
        optimizePreview.value = null
      }
    }
    if (!part.value) return
    rebasePoints(optimizedPart.mesh.vertexPositions.length / 3)
    part.value.mesh = markRaw(optimizedPart.mesh)
    const original = optimized.value
    optimized.value = {
      wallVolume: original?.wallVolume ?? before.wallVolume,
      coreVolume: original?.coreVolume ?? before.coreVolume,
      infill: original?.infill ?? infill.value / 100,
      target,
      reached: optimizedPart.fraction,
    }
    clearResultAndStudy()
    clearVolumeMesh()
    await runSolve()
  }

  /** The volumes in cm³ and the masses in g of the original part and of the result, and the infill that gives the original part the same mass. */
  const optimizeResult = computed(() => {
    const value = optimized.value
    const after = result.value?.mesh
    if (!value || !after) return null
    const cm3 = UNITS[unit.value] ** 3 / 1000
    const grams = active.density * 1e-3 * cm3
    const fill = infill.value / 100
    const mass = (wall: number, inner: number, fraction: number) =>
      (wall + fraction * inner) * grams
    return {
      volumeBefore: (value.wallVolume + value.coreVolume) * cm3,
      volumeAfter: (after.wallVolume + after.coreVolume) * cm3,
      massBefore: mass(value.wallVolume, value.coreVolume, value.infill),
      massAfter: mass(after.wallVolume, after.coreVolume, fill),
      target: value.target,
      reached: value.reached,
      sameMassInfill:
        (after.wallVolume + fill * after.coreVolume - value.wallVolume) / value.coreVolume,
    }
  })

  /** Goes back to the imported part, ready to solve. A part simplified before the run also loses its supports and loads. */
  async function restoreOriginal() {
    if (!optimized.value || meshing.value || solve.running) return
    const simplified = geometryEdited.value
    const confirmed = await askConfirm({
      title: 'Restore the original part',
      text: simplified
        ? 'This deletes the optimized shape, its result, the simplification of the part, and the supports and loads.'
        : 'This deletes the optimized shape and its result. The supports and the loads stay. Then run the simulation again.',
      confirm: 'Restore',
      danger: true,
    })
    if (!confirmed || !optimized.value) return
    clearResultAndStudy()
    if (simplified) {
      frozen.value = []
      await restoreGeometry()
      return
    }
    try {
      const mesh = await core.restoreGeometry()
      if (!part.value) return
      rebasePoints(mesh.vertexPositions.length / 3)
      part.value.mesh = markRaw(mesh)
      const counts = {
        face: mesh.faceCount,
        edge: mesh.edgeCount,
        vertex: mesh.vertexPositions.length / 3,
      }
      frozen.value = frozen.value.filter((item) => item.id < counts[item.type])
    } catch (e) {
      if (!(e instanceof Error && e.name === 'AbortError'))
        solve.error = `The original part cannot be restored: ${(e instanceof Error ? e.message : String(e)).replace(/\.$/, '')}.`
      return
    }
    optimized.value = null
    clearVolumeMesh()
    step.value = 3
  }

  return {
    optimizeOpen,
    optimizeVolume,
    frozen,
    symmetry,
    detailSize,
    allowRegrow,
    canRegrow,
    defaultDetailSize,
    optimizing,
    optimizePreview,
    lockedFeatures,
    symmetryPlane,
    canOptimize,
    optimizeResult,
    toggleFrozen,
    optimize,
    optimizedStl: core.stl,
    restoreOriginal,
  }
}
