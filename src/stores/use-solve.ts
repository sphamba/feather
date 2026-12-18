import { computed, markRaw, reactive, ref, watch, type Ref } from 'vue'
import { coreCount, type createCore, type GeneratedMesh } from '@/engine/core'
import { gpuPlan, type GpuCase, type GpuReport } from '@/engine/gpu'
import { storedMesh } from '@/model/mesh'
import { partToUsage, type Vector3 } from '@/model/orientation'
import { setStoredGpu, storedGpu } from '@/study/storage'
import { autoDeformationScale } from '@/viewer/render/result'
import { solutionHistory } from './logic/history'
import type { StressResult } from './logic/safety'
import { makeSolveInput } from './logic/solve-input'
import { meshFraction, type useMesh } from './use-mesh'
import type { usePart } from './use-part'
import type { usePrint } from './use-print'
import type { useResults } from './use-results'
import { studySetup } from './use-studies'
import type { useSupports } from './use-supports'

const gpuError = (e: unknown) =>
  `The GPU did not start (${(e instanceof Error ? e.message : String(e)).replace(/\.$/, '')}).`

/** The solve settings, the GPU settings, the solve, the mesh refinement and the buckling and vibration checks. */
export function useSolve(
  core: ReturnType<typeof createCore>,
  step: Ref<number>,
  partState: ReturnType<typeof usePart>,
  print: ReturnType<typeof usePrint>,
  items: ReturnType<typeof useSupports>,
  {
    volumeMesh,
    meshing,
    meshStage,
    meshPass,
    meshProgress,
    meshError,
    refinedFrom,
    workerHasResult,
    meshRun,
    generateMesh,
  }: ReturnType<typeof useMesh>,
  {
    result,
    buckling,
    bucklingMode,
    modal,
    modalMode,
    study,
    outdated,
    scale,
    withSafety,
    studyEntry,
  }: ReturnType<typeof useResults>,
) {
  const { part, rotation, unit } = partState
  const {
    material,
    layered,
    printDirection,
    infill,
    wallThickness,
    fileWallThickness,
    fileLineWidth,
    followCurvature,
    fileMeshSize,
  } = print
  const { supports, loads, points, selfWeight, canSolve, constraints } = items
  const {
    cancelBuckling,
    cancelSolve,
    checkBuckling: checkBucklingPart,
    checkModal: checkModalPart,
    initGpu,
    refinePart,
    restoreMesh,
    solvePart,
  } = core
  const largeRotation = ref(false)
  const largeStrain = ref(false)
  const arcLength = ref(false)
  const plasticity = ref(false)
  const plasticUnload = ref(true)
  /** Overrides of the default stop criteria of the static solve. null gives the default. */
  const linearTolerance = ref<number | null>(null)
  const newtonTolerance = ref<number | null>(null)
  const bucklingEnabled = ref(false)
  const modalEnabled = ref(false)
  const bucklingModes = ref(3)
  const modalModes = ref(3)
  const settings = () =>
    JSON.stringify(
      studySetup({
        ...partState,
        ...print,
        ...items,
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
      }),
    )
  /** The settings of the shown result, as JSON. */
  const solvedSetup = ref<string | null>(null)
  const settingsChanged = computed(
    () => result.value !== null && solvedSetup.value !== null && settings() !== solvedSetup.value,
  )
  let solveId = 0
  const solve = reactive({
    running: false,
    progress: 0,
    stage: '',
    error: '',
    gpu: null as GpuReport | null,
  })
  const gpu = reactive({
    ...storedGpu(),
    error: 'gpu' in navigator ? '' : 'This browser has no WebGPU.',
  })
  watch(() => ({ enabled: gpu.enabled, tangent: gpu.tangent, solver: gpu.solver }), setStoredGpu)
  const gpuCase = computed<Omit<GpuCase, 'threads'> | null>(
    () =>
      volumeMesh.value && {
        dofs: volumeMesh.value.nodeCount * 3,
        largeDeformation: largeRotation.value || largeStrain.value || arcLength.value,
        plasticity: plasticity.value,
        couplings: supports.value.some((support) => support.kind === 'contact'),
        pressure: loads.value.some((load) => load.kind === 'pressure'),
      },
  )

  async function setGpu(enabled: boolean) {
    if (enabled)
      try {
        await initGpu()
      } catch (e) {
        gpu.error = gpuError(e)
        return
      }
    gpu.enabled = enabled
  }
  /** A mode check after the solve. Each new check or clear makes older replies stale. */
  function modeCheck<T>(
    name: string,
    value: Ref<T | null>,
    mode: Ref<number | null>,
    count: Ref<number>,
    run: typeof checkBucklingPart | typeof checkModalPart,
  ) {
    let id = 0
    const state = reactive({ running: false, progress: 0, stage: '', error: '' })
    function clear() {
      id++
      value.value = null
      mode.value = null
      if (state.running) {
        workerHasResult.value = false
        cancelBuckling()
      }
      Object.assign(state, { running: false, progress: 0, stage: '', error: '' })
    }
    async function check() {
      if (!canCheckBuckling.value) return
      const current = ++id
      value.value = null
      Object.assign(state, { running: true, progress: 0, stage: '', error: '' })
      try {
        const checked = await run(count.value, (stage, _iteration, _residual, p) => {
          if (current !== id) return
          state.stage = stage
          state.progress = Math.max(state.progress, p)
        })
        if (current !== id) return
        value.value = markRaw(checked) as T
        Object.assign(state, { progress: 1, stage: 'Done' })
      } catch (e) {
        if (current === id && !(e instanceof Error && e.name === 'AbortError'))
          state.error = `The ${name} check failed: ${(e instanceof Error ? e.message : String(e)).replace(/\.$/, '')}.`
      } finally {
        if (current === id) state.running = false
      }
    }
    return { state, clear, check }
  }
  const bucklingRun = modeCheck(
    'buckling',
    buckling,
    bucklingMode,
    bucklingModes,
    checkBucklingPart,
  )
  const modalRun = modeCheck('vibration', modal, modalMode, modalModes, checkModalPart)
  const bucklingCheck = bucklingRun.state
  const modalCheck = modalRun.state
  const checkBuckling = bucklingRun.check
  const checkModal = modalRun.check
  const canCheckBuckling = computed(
    () =>
      result.value !== null &&
      workerHasResult.value &&
      !outdated.value &&
      !settingsChanged.value &&
      !meshing.value &&
      !bucklingCheck.running &&
      !modalCheck.running,
  )

  function clearBuckling() {
    bucklingRun.clear()
    modalRun.clear()
  }

  function clearResultAndStudy() {
    result.value = null
    clearBuckling()
    study.value = []
    outdated.value = false
    refinedFrom.value = null
    solveId++
    if (solve.running) {
      workerHasResult.value = false
      cancelSolve()
      Object.assign(solve, { running: false, progress: 0, stage: '', error: '' })
    }
  }

  /** With `keepResult`, only gives the solve state to the core again, for example after an open. */
  async function runSolve(addToStudy = false, keepResult = false) {
    if (
      !canSolve.value ||
      solve.running ||
      meshing.value ||
      bucklingCheck.running ||
      modalCheck.running
    )
      return
    const id = ++solveId
    const solveSetup = settings()
    Object.assign(solve, {
      running: true,
      progress: 0,
      stage: volumeMesh.value ? 'Solve' : 'Generate mesh',
      error: '',
      gpu: null,
    })
    outdated.value = result.value !== null
    try {
      if (!volumeMesh.value) {
        await generateMesh()
        if (id !== solveId) return
        if (!volumeMesh.value) {
          solve.error = meshError.value || 'The mesh cannot be made.'
          return
        }
      }
      solve.stage = 'Solve'
      const mesh = volumeMesh.value!
      const displacementIds = loads.value.flatMap((l) => (l.kind === 'displacement' ? [l.id] : []))
      const solveRotation = rotation.value
      const input = makeSolveInput(
        supports.value,
        loads.value,
        rotation.value,
        unit.value,
        material.value,
        layered.value ? printDirection.value : null,
        selfWeight.value,
        wallThickness.value,
        infill.value / 100,
        largeRotation.value,
        largeStrain.value,
        plasticity.value,
        arcLength.value,
        plasticUnload.value,
        part.value!.mesh.vertexPositions.length / 3,
        points.value,
        part.value!.mesh,
      )
      Object.assign(input, {
        linearTolerance: linearTolerance.value ?? 0,
        newtonTolerance: newtonTolerance.value ?? 0,
      })
      const plan = gpuPlan(
        { ...gpu, enabled: gpu.enabled && !gpu.error },
        { ...gpuCase.value!, threads: globalThis.crossOriginIsolated ? coreCount() : 1 },
      )
      if (plan.tangent !== 'cpu' || plan.solver !== 'cpu')
        try {
          await initGpu()
          Object.assign(input, plan)
        } catch (e) {
          gpu.error = gpuError(e)
        }
      if (id !== solveId) return
      const solution = await solvePart(input, (stage, iteration, _residual, p) => {
        if (id !== solveId) return
        solve.stage =
          stage === 'Solve' || (iteration > 0 && !stage.includes('Newton'))
            ? `${stage} iteration ${iteration}`
            : stage
        solve.progress = Math.max(solve.progress, p)
      })
      if (id !== solveId) return
      solve.gpu = solution.gpu ?? null
      if (keepResult) {
        workerHasResult.value = true
        return
      }
      const displacement = new Float32Array(solution.displacement.length)
      for (let i = 0; i < displacement.length; i++)
        displacement[i] = solution.displacement[i]! / input.scale
      const volumeDisplacement = new Float32Array(solution.volumeDisplacement.length)
      for (let i = 0; i < volumeDisplacement.length; i++)
        volumeDisplacement[i] = solution.volumeDisplacement[i]! / input.scale
      const permanentDisplacement = solution.permanentDisplacement
        ? Float32Array.from(solution.permanentDisplacement, (value) => value / input.scale)
        : undefined
      const volumePermanentDisplacement = solution.volumePermanentDisplacement
        ? Float32Array.from(solution.volumePermanentDisplacement, (value) => value / input.scale)
        : undefined
      const at = (point: [number, number, number]) =>
        point.map((value) => value / input.scale) as [number, number, number]
      const nodePositions = mesh.linePositions.slice()
      const maxDeformationAt = at(solution.maxDeformationAt)
      let maxDeformationNode = 0
      let closest = Infinity
      for (let node = 0; node < mesh.nodeCount; node++) {
        const distance = maxDeformationAt.reduce(
          (sum, value, axis) => sum + (value - nodePositions[node * 3 + axis]!) ** 2,
          0,
        )
        if (distance < closest) {
          closest = distance
          maxDeformationNode = node
        }
      }
      const reactions = [
        ...displacementIds.map((item, i) => [item, solution.reactions, i] as const),
        ...input.supportIds.map((item, i) => [item, solution.supportReactions, i] as const),
      ].flatMap(([item, values, i]) =>
        values && 3 * i + 3 <= values.length
          ? [
              {
                id: item,
                force: partToUsage(
                  Array.from(values.subarray(3 * i, 3 * i + 3)) as Vector3,
                  solveRotation,
                ),
              },
            ]
          : [],
      )
      const solved: StressResult = {
        mesh,
        stressComponents: solution.stressComponents,
        coreStressComponents: solution.coreStressComponents,
        nodeRegions: solution.nodeRegions,
        nodePositions,
        volumeDisplacement,
        volumePermanentDisplacement,
        surfaceNodes: solution.surfaceNodes,
        maxDeformation: solution.maxDeformation,
        maxDeformationAt,
        maxDeformationNode,
        maxVonMises: solution.maxVonMises,
        maxVonMisesAt: at(solution.maxVonMisesAt),
        loadFraction: solution.loadFraction,
        ...(reactions.length && { reactions }),
        maxStrain: solution.maxStrain,
        maxPlasticStrain: solution.maxPlasticStrain,
        note: solution.note,
        warnings: solution.warnings,
        openFaces: solution.openFaces,
        volumePlasticStrain: solution.volumePlasticStrain,
        deformationGradients: solution.deformationGradients,
        coreDeformationGradients: solution.coreDeformationGradients,
        history: solutionHistory(
          solution,
          loads.value,
          input.loadItems,
          solveRotation,
          input.supportIds,
        ),
        fields: {
          displacement,
          deformation: solution.deformation,
          stress: solution.stress,
          plasticStrain: solution.plasticStrain,
          permanentDisplacement,
        },
      }
      const nextResult = withSafety(solved)
      const previous = addToStudy ? study.value[study.value.length - 1] : undefined
      const entry = studyEntry(nextResult, previous)
      study.value = addToStudy ? [...study.value, entry] : [entry]
      clearBuckling()
      result.value = nextResult
      solvedSetup.value = solveSetup
      scale.value = autoDeformationScale(mesh.positions, displacement)
      workerHasResult.value = true
      Object.assign(solve, { progress: 1, stage: 'Done' })
      outdated.value = false
      if (bucklingEnabled.value) await checkBuckling()
      if (modalEnabled.value) await checkModal()
      step.value = 4
    } catch (e) {
      if (id === solveId && !(e instanceof Error && e.name === 'AbortError'))
        solve.error = `The solve failed: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === solveId) {
        solve.running = false
        outdated.value = false
      }
    }
  }

  async function setSolveMode(
    mode: 'largeRotation' | 'largeStrain' | 'arcLength' | 'plasticity' | 'buckling' | 'modal',
    value: boolean,
  ) {
    const target = {
      largeRotation,
      largeStrain,
      arcLength,
      plasticity,
      buckling: bucklingEnabled,
      modal: modalEnabled,
    }[mode]
    if (value === target.value) return
    target.value = value
  }

  async function runLargeRotationSolve() {
    largeRotation.value = true
    step.value = 3
    await runSolve()
    return true
  }

  async function refine() {
    if (
      !canSolve.value ||
      !result.value ||
      !volumeMesh.value ||
      settingsChanged.value ||
      meshing.value ||
      solve.running ||
      bucklingCheck.running ||
      modalCheck.running
    )
      return
    if (!workerHasResult.value) {
      step.value = 3
      await runSolve(false, true)
      if (workerHasResult.value) await refine()
      return
    }
    const id = ++meshRun.id
    const oldNodeCount = volumeMesh.value.nodeCount
    step.value = 3
    outdated.value = true
    meshError.value = ''
    meshStage.value = ''
    meshPass.value = 0
    meshProgress.value = 0
    meshing.value = true
    Object.assign(solve, { running: true, progress: 0, stage: 'Generate mesh', error: '' })
    let mesh: GeneratedMesh
    try {
      mesh = await refinePart(
        (stage, pass) => {
          if (id !== meshRun.id) return
          meshStage.value = stage
          meshPass.value = pass
          meshProgress.value = Math.max(meshProgress.value, meshFraction(stage, pass))
        },
        fileWallThickness.value,
        infill.value / 100,
        constraints.value,
        followCurvature.value,
        fileMeshSize.value,
        fileLineWidth.value,
      )
      if (id !== meshRun.id) return
      meshProgress.value = 1
    } catch (e) {
      if (id === meshRun.id) {
        if (!(e instanceof Error && e.name === 'AbortError'))
          meshError.value = `The mesh cannot be made: ${e instanceof Error ? e.message : e}.`
        solve.stage = ''
        outdated.value = false
      }
      return
    } finally {
      if (id === meshRun.id) meshing.value = false
      solve.running = false
    }
    volumeMesh.value = markRaw(mesh)
    await runSolve(true)
    if (solve.stage === 'Done') refinedFrom.value = oldNodeCount
    else if (result.value) {
      volumeMesh.value = result.value.mesh
      workerHasResult.value = false
      await restoreMesh(storedMesh(volumeMesh.value))
    }
  }

  const stopBuckling = bucklingRun.clear
  const stopModal = modalRun.clear

  function stopSolve() {
    workerHasResult.value = false
    cancelSolve()
    if (!solve.running) return
    solveId++
    Object.assign(solve, { running: false, progress: 0, stage: '', error: '' })
    outdated.value = false
  }

  return {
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
    solvedSetup,
    settingsChanged,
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
  }
}
