import { defineStore } from 'pinia'
import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { createCore } from '@/engine/core'
import { faceAreas } from '@/model/mesh'
import { partToUsage } from '@/model/orientation'
import { UNITS } from '@/viewer/overlay/symbols'
import { fmt, plural } from '@/ui/format'
import { useMesh } from './use-mesh'
import { useOptimize } from './use-optimize'
import { useGeometry, usePart } from './use-part'
import { usePrint } from './use-print'
import { useResults } from './use-results'
import { useSolve } from './use-solve'
import { useStudies } from './use-studies'
import { useSupports } from './use-supports'

export { usageToPart } from '@/model/orientation'
export {
  LAYER_HEIGHT,
  loadArrows,
  loadResultant,
  supportGlyphs,
  UNITS,
} from '@/viewer/overlay/symbols'
export * from './logic/advice'
export * from '@/ui/format'
export * from './logic/material'
export * from './logic/safety'
export * from './logic/supports'
export type { Feature, SymmetryAxis } from './use-optimize'
export type { Optimization, Unit } from './use-part'
export type { SliceAxis, SliceColor, StudyEntry } from './use-results'

export const STEPS = ['Part', 'Material & print', 'Supports & loads', 'Solve', 'Results']

export const useProjectStore = defineStore('project', () => {
  const core = createCore()
  onScopeDispose(core.dispose)
  const step = ref(0)

  const partState = usePart()
  const {
    part,
    error,
    geometryEdited,
    optimized,
    smallFacesT,
    showSmallFaces,
    simplifyOpen,
    faceSizes,
    smallFaces,
    simplifying,
    simplifyError,
    uploadingMesh,
    unit,
    rotation,
    sizeMm,
    partVolume,
    turn,
  } = partState
  const print = usePrint(partState)
  const {
    filament,
    layered,
    active,
    material,
    editMaterial,
    strengthXY,
    strengthZ,
    shearZ,
    printRotation,
    printDirection,
    infill,
    coreStrength,
    walls,
    followCurvature,
    meshSize,
    lineWidth,
    wallThickness,
    turnPrint,
    setPrintFace,
  } = print
  const items = useSupports(step, partState)
  const {
    supports,
    loads,
    selection,
    openId,
    hoverId,
    pick,
    points,
    selfWeight,
    resultant,
    freeMode,
    supportChecks,
    itemErrors,
    canSolve,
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
  } = items
  const mesh = useMesh(core, partState, print, items)
  const {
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
    clearVolumeMesh,
    generateMesh,
  } = mesh
  const results = useResults(partState, print, step, volumeMesh)
  const {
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
    confirmResultDelete,
  } = results
  const solver = useSolve(core, step, partState, print, items, mesh, results)
  const {
    largeRotation,
    largeStrain,
    arcLength,
    plasticity,
    plasticUnload,
    linearTolerance,
    newtonTolerance,
    bucklingEnabled,
    modalEnabled,
    bucklingModes,
    modalModes,
    solve,
    gpu,
    gpuCase,
    setGpu,
    bucklingCheck,
    modalCheck,
    canCheckBuckling,
    settingsChanged,
    solvedSetup,
    clearResultAndStudy,
    runSolve,
    setSolveMode,
    runLargeRotationSolve,
    refine,
    checkBuckling,
    checkModal,
    stopBuckling,
    stopModal,
    stopSolve,
  } = solver
  const geometry = useGeometry(core, partState, items, clearVolumeMesh)
  const { setSmallFaces } = geometry
  /** With a result, a geometry edit deletes the result and the study after a confirm. */
  async function afterResultDelete(edit: () => Promise<void>) {
    if (!(await confirmResultDelete())) return
    clearResultAndStudy()
    await edit()
  }
  const deleteFaces = (ids: number[]) =>
    result.value ? afterResultDelete(() => geometry.deleteFaces(ids)) : geometry.deleteFaces(ids)
  const restoreGeometry = () =>
    result.value ? afterResultDelete(geometry.restoreGeometry) : geometry.restoreGeometry()
  const resultOutdated = computed(() => outdated.value || settingsChanged.value)
  const {
    optimizeOpen,
    optimizeVolume,
    detailSize,
    allowRegrow,
    canRegrow,
    defaultDetailSize,
    frozen,
    symmetry,
    optimizing,
    optimizePreview,
    lockedFeatures,
    symmetryPlane,
    canOptimize,
    optimizeResult,
    toggleFrozen,
    optimize,
    optimizedStl,
    restoreOriginal,
  } = useOptimize(core, step, partState, print, items, mesh, results, solver, geometry)
  /** In the open Optimize subsection, a click on the part adds or removes a frozen feature. */
  const select: typeof items.select = (target, toggle, hit) =>
    step.value === 4 && optimizeOpen.value
      ? target && toggleFrozen(target)
      : items.select(target, toggle, hit)

  /** The infill solid edges for the Material step. Each new request makes older replies stale. */
  const infillEdges = shallowRef<Float32Array>(new Float32Array())
  const infillBusy = ref(false)
  let infillRun = 0
  watch(
    [
      () => step.value === 1 && infill.value < 100 && part.value?.mesh,
      print.fileWallThickness,
      () => lineWidth.value / UNITS[unit.value],
    ],
    async ([solid, thickness, width], previous) => {
      const id = ++infillRun
      if (solid !== previous?.[0]) infillEdges.value = new Float32Array()
      infillBusy.value = !!solid
      if (!solid) return
      const edges = await core.infillEdges(thickness, width).catch(() => new Float32Array())
      if (id !== infillRun) return
      infillEdges.value = edges
      infillBusy.value = false
    },
    { immediate: true },
  )

  const partWeight = computed(() => {
    const fraction = infill.value / 100
    const mesh = volumeMesh.value ?? result.value?.mesh
    const area = part.value
      ? faceAreas(part.value.mesh).reduce((sum, face) => sum + face.area, 0) *
        UNITS[unit.value] ** 2
      : 0
    const volume = mesh
      ? (mesh.wallVolume + fraction * mesh.coreVolume) * UNITS[unit.value] ** 3
      : fraction * partVolume.value + (1 - fraction) * wallThickness.value * area
    return active.density * volume * 1e-9 * 9.81
  })
  const totalLoad = computed<[number, number, number]>(() => {
    const total: [number, number, number] = [0, 0, 0]
    for (const load of loads.value) {
      const force = resultant(load)
      const usage = partToUsage(force, rotation.value)
      for (let i = 0; i < 3; i++) total[i] = total[i]! + usage[i]!
    }
    if (selfWeight.value) total[2] -= partWeight.value
    return total
  })

  const canGo = (i: number) =>
    i === 0 ||
    (!!part.value &&
      (i < 3 || supportChecks.value.every((check) => check.ok)) &&
      (i < 4 || !!result.value))

  function stepState(i: number): 'done' | 'failed' | 'outdated' | 'not-done' {
    if (i < 2) return i < step.value ? 'done' : 'not-done'
    if (i === 2) {
      if (canGo(3)) return 'done'
      const [, , rigid, fixedFace, ...items] = supportChecks.value
      if (
        (supports.value.length > 0 && rigid?.ok === false) ||
        fixedFace?.ok === false ||
        items.some((check) => !check.ok)
      )
        return 'failed'
    }
    if (i === 3) {
      if (meshing.value || solve.running) return 'not-done'
      if (solve.error) return 'failed'
      if (settingsChanged.value) return 'outdated'
      return result.value ? 'done' : 'not-done'
    }
    if (i === 4) {
      if (solve.error) return 'failed'
      if (resultOutdated.value) return 'outdated'
      return result.value ? 'done' : 'not-done'
    }
    return 'not-done'
  }

  const summaries = computed(() => [
    part.value ? `${part.value.name}, ${sizeMm.value!.map(fmt).join(' × ')} mm` : '',
    `${filament.value}, ${infill.value} %, ${fmt(wallThickness.value)} mm walls`,
    [
      plural(supports.value.length, 'support'),
      plural(loads.value.filter((l) => l.kind !== 'displacement').length, 'load'),
      ...[loads.value.filter((l) => l.kind === 'displacement').length]
        .filter(Boolean)
        .map((count) => plural(count, 'displacement')),
    ].join(', '),
    meshing.value
      ? `Generating mesh, ${Math.round(meshProgress.value * 100)} %`
      : solve.running
        ? `${optimizing.value ? 'Optimizing' : 'Solving'}, ${Math.round(solve.progress * 100)} %`
        : '',
    result.value
      ? resultOutdated.value
        ? 'Outdated'
        : `${fmt(result.value.maxDeformation)} mm max deformation, ${fmt(result.value.maxVonMises)} MPa max stress`
      : '',
  ])

  function goTo(target: number) {
    step.value = target
  }

  watch(
    step,
    (current) => {
      if (current !== 2) closePick()
    },
    { flush: 'sync' },
  )

  watch(supportChecks, (current) => {
    if (step.value > 2 && current.some((check) => !check.ok)) step.value = 2
  })

  const {
    studies,
    studiesLoading,
    studyId,
    studyNote,
    loading,
    importBytes,
    importFile,
    exportStudy,
    restoreStudy,
    openStudy,
    deleteStudy,
    studyFile,
    duplicateStudy,
    renameStudy,
    setThumbnailCapture,
    restoreSolved,
    saveStatus,
    saveError,
    savedAt,
    savedSize,
    retryAt,
  } = useStudies(core, {
    ...partState,
    ...geometry,
    ...print,
    ...items,
    ...mesh,
    ...results,
    ...solver,
    step,
    canGo,
    totalLoad,
  })

  return {
    step,
    part,
    error,
    geometryEdited,
    optimized,
    smallFacesT,
    showSmallFaces,
    simplifyOpen,
    faceSizes,
    smallFaces,
    simplifying,
    simplifyError,
    uploadingMesh,
    unit,
    rotation,
    filament,
    layered,
    material,
    editMaterial,
    printRotation,
    printDirection,
    infill,
    walls,
    followCurvature,
    meshSize,
    lineWidth,
    infillEdges,
    infillBusy,
    strengthXY,
    strengthZ,
    shearZ,
    coreStrength,
    verdict,
    failureText,
    supports,
    loads,
    selection,
    openId,
    hoverId,
    pick,
    points,
    addPoint,
    selfWeight,
    largeRotation,
    largeStrain,
    arcLength,
    plasticity,
    plasticUnload,
    linearTolerance,
    newtonTolerance,
    bucklingEnabled,
    modalEnabled,
    bucklingModes,
    modalModes,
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
    solve,
    gpu,
    gpuCase,
    setGpu,
    result,
    time,
    shownResult,
    buckling,
    bucklingMode,
    modal,
    modalMode,
    modalPlaying,
    bucklingCheck,
    modalCheck,
    canCheckBuckling,
    study,
    studyStarted,
    outdated: resultOutdated,
    settingsChanged,
    solvedSetup,
    restoreSolved,
    saveStatus,
    saveError,
    savedAt,
    savedSize,
    retryAt,
    targetSafety,
    refinedFrom,
    field,
    bands,
    weakPointCount,
    weakPoints,
    scale,
    slice,
    sliceRange,
    sizeMm,
    wallThickness,
    partWeight,
    supportChecks,
    itemErrors,
    freeMode,
    canSolve,
    canGo,
    stepState,
    goTo,
    summaries,
    resultant,
    totalLoad,
    importBytes,
    importFile,
    loading,
    exportStudy,
    restoreStudy,
    studiesLoading,
    studies,
    studyId,
    studyNote,
    openStudy,
    deleteStudy,
    studyFile,
    duplicateStudy,
    renameStudy,
    setThumbnailCapture,
    setSmallFaces,
    deleteFaces,
    restoreGeometry,
    generateMesh,
    turn,
    turnPrint,
    setPrintFace,
    select,
    setTarget,
    openItem,
    closePick,
    addSupport,
    addLoad,
    removeSupport,
    removeLoad,
    updateSupport,
    updateLoad,
    runSolve,
    setSolveMode,
    runLargeRotationSolve,
    refine,
    optimizeOpen,
    optimizeVolume,
    detailSize,
    allowRegrow,
    canRegrow,
    defaultDetailSize,
    frozen,
    symmetry,
    optimizing,
    optimizePreview,
    lockedFeatures,
    symmetryPlane,
    canOptimize,
    optimizeResult,
    toggleFrozen,
    optimize,
    optimizedStl,
    restoreOriginal,
    checkBuckling,
    checkModal,
    stopBuckling,
    stopModal,
    stopSolve,
  }
})
