import { computed, markRaw, ref, watch } from 'vue'
import type { createCore, GeneratedMesh } from '@/engine/core'
import type { usePart } from './use-part'
import type { usePrint } from './use-print'
import type { useSupports } from './use-supports'

const MESH_STAGES = [
  'size field',
  'feature nodes',
  'surface remeshing',
  'boundary recovery',
  'refinement',
  'quality',
  'feature separation',
  'tags and checks',
]
const MAX_MESH_PASSES = 1

export function meshFraction(stage: string, pass: number) {
  const index = MESH_STAGES.indexOf(stage.toLowerCase())
  if (index < 0) return 0
  return Math.min(
    1,
    (index + Math.max(0, Math.min(pass, MAX_MESH_PASSES))) /
      (MESH_STAGES.length - 1 + MAX_MESH_PASSES),
  )
}

/** The volume mesh, its generation and its invalidation by changes of the setup. */
export function useMesh(
  core: ReturnType<typeof createCore>,
  { part }: ReturnType<typeof usePart>,
  {
    fileWallThickness,
    fileLineWidth,
    infill,
    followCurvature,
    fileMeshSize,
  }: ReturnType<typeof usePrint>,
  { constraints }: ReturnType<typeof useSupports>,
) {
  const { meshPart } = core
  const volumeMesh = ref<GeneratedMesh | null>(null)
  const meshing = ref(false)
  const meshStage = ref('')
  const meshPass = ref(0)
  const meshProgress = ref(0)
  const meshError = ref('')
  const showMeshLines = ref(true)
  const showInitialShape = ref(true)
  const showForces = ref(true)
  const showResultMeshLines = ref(false)
  const meshWarnings = computed(() => volumeMesh.value?.warnings ?? [])
  const refinedFrom = ref<number | null>(null)
  const workerHasResult = ref(false)
  /** The id of the last mesh run. A run with an other id is stale. */
  const meshRun = { id: 0 }

  watch(
    () => constraints.value && `${constraints.value.points}|${constraints.value.zones}`,
    () => clearVolumeMesh(),
    { flush: 'sync' },
  )

  function clearVolumeMesh() {
    meshRun.id++
    volumeMesh.value = null
    meshing.value = false
    meshStage.value = ''
    meshPass.value = 0
    meshProgress.value = 0
    meshError.value = ''
    refinedFrom.value = null
  }

  async function generateMesh(onProgress?: ((stage: string, pass: number) => void) | PointerEvent) {
    if (!part.value || meshing.value) return
    const reportProgress = typeof onProgress === 'function' ? onProgress : undefined
    const id = ++meshRun.id
    const previous = volumeMesh.value
    volumeMesh.value = null
    meshError.value = ''
    meshStage.value = ''
    meshPass.value = 0
    meshProgress.value = 0
    meshing.value = true
    try {
      const mesh = await meshPart(
        (stage, pass) => {
          if (id !== meshRun.id) return
          meshStage.value = stage
          meshPass.value = pass
          meshProgress.value = Math.max(meshProgress.value, meshFraction(stage, pass))
          reportProgress?.(stage, pass)
        },
        fileWallThickness.value,
        infill.value / 100,
        constraints.value,
        followCurvature.value,
        fileMeshSize.value,
        fileLineWidth.value,
      )
      if (id !== meshRun.id) return
      volumeMesh.value = markRaw(mesh)
      workerHasResult.value = false
      meshProgress.value = 1
      refinedFrom.value = null
    } catch (e) {
      if (id !== meshRun.id) return
      if (e instanceof Error && e.name === 'AbortError') volumeMesh.value = previous
      else meshError.value = `The mesh cannot be made: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === meshRun.id) meshing.value = false
    }
  }

  watch(
    [fileWallThickness, fileLineWidth],
    () => {
      if (infill.value < 100) clearVolumeMesh()
    },
    { flush: 'sync' },
  )

  watch([followCurvature, fileMeshSize], clearVolumeMesh, { flush: 'sync' })

  watch(
    infill,
    (value, previous) => {
      if (value >= 100 !== previous >= 100) clearVolumeMesh()
    },
    { flush: 'sync' },
  )

  return {
    volumeMesh,
    meshing,
    meshStage,
    meshPass,
    meshProgress,
    meshError,
    showMeshLines,
    showInitialShape,
    showForces,
    showResultMeshLines,
    meshWarnings,
    refinedFrom,
    workerHasResult,
    meshRun,
    clearVolumeMesh,
    generateMesh,
  }
}
