import { computed, markRaw, reactive, ref, watch, type Ref } from 'vue'
import { coreCount, type createCore, type GeneratedMesh } from '@/core'
import { gpuPlan, type GpuCase, type GpuReport } from '@/gpu'
import { storedMesh } from '@/mesh'
import { setStoredGpu, storedGpu } from '@/storage'
import { autoDeformationScale } from '@/viewer/result'
import type { StressResult } from './safety'
import { makeSolveInput } from './solve-input'
import { meshFraction, type useMesh } from './use-mesh'
import type { usePart } from './use-part'
import type { usePrint } from './use-print'
import type { useResults } from './use-results'
import type { useSupports } from './use-supports'

const gpuError = (e: unknown) =>
  `The GPU did not start (${(e instanceof Error ? e.message : String(e)).replace(/\.$/, '')}).`

/** The solve settings, the GPU settings, the solve, the mesh refinement and the buckling check. */
export function useSolve(
  core: ReturnType<typeof createCore>,
  step: Ref<number>,
  { part, rotation, unit }: ReturnType<typeof usePart>,
  {
    material,
    layered,
    printDirection,
    infill,
    wallThickness,
    fileWallThickness,
    followCurvature,
  }: ReturnType<typeof usePrint>,
  { supports, loads, points, selfWeight, canSolve, constraints }: ReturnType<typeof useSupports>,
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
    study,
    outdated,
    scale,
    withSafety,
    studyEntry,
  }: ReturnType<typeof useResults>,
) {
  const {
    cancelBuckling,
    cancelSolve,
    checkBuckling: checkBucklingPart,
    initGpu,
    refinePart,
    restoreMesh,
    solvePart,
  } = core
  const largeRotation = ref(false)
  const largeStrain = ref(false)
  const plasticity = ref(false)
  const bucklingEnabled = ref(false)
  let solveId = 0
  let bucklingId = 0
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
        largeDeformation: largeRotation.value || largeStrain.value,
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
  const bucklingCheck = reactive({ running: false, progress: 0, stage: '', error: '' })
  const canCheckBuckling = computed(
    () =>
      result.value !== null &&
      workerHasResult.value &&
      !outdated.value &&
      !meshing.value &&
      !bucklingCheck.running,
  )

  function clearBuckling() {
    bucklingId++
    buckling.value = null
    bucklingMode.value = null
    if (bucklingCheck.running) {
      workerHasResult.value = false
      cancelBuckling()
    }
    Object.assign(bucklingCheck, { running: false, progress: 0, stage: '', error: '' })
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
    if (!canSolve.value || solve.running || meshing.value || bucklingCheck.running) return
    const id = ++solveId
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
        part.value!.mesh.vertexPositions.length / 3,
        points.value,
        part.value!.mesh,
      )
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
        maxStrain: solution.maxStrain,
        maxPlasticStrain: solution.maxPlasticStrain,
        note: solution.note,
        warnings: solution.warnings,
        openFaces: solution.openFaces,
        volumePlasticStrain: solution.volumePlasticStrain,
        deformationGradients: solution.deformationGradients,
        coreDeformationGradients: solution.coreDeformationGradients,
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
      scale.value = autoDeformationScale(mesh.positions, displacement)
      workerHasResult.value = true
      Object.assign(solve, { progress: 1, stage: 'Done' })
      outdated.value = false
      if (bucklingEnabled.value) await checkBuckling()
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
    mode: 'largeRotation' | 'largeStrain' | 'plasticity' | 'buckling',
    value: boolean,
  ) {
    const target = { largeRotation, largeStrain, plasticity, buckling: bucklingEnabled }[mode]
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
      meshing.value ||
      solve.running ||
      bucklingCheck.running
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

  async function checkBuckling() {
    if (!canCheckBuckling.value) return
    const id = ++bucklingId
    buckling.value = null
    Object.assign(bucklingCheck, { running: true, progress: 0, stage: '', error: '' })
    try {
      const checked = await checkBucklingPart(3, (stage, _iteration, _residual, p) => {
        if (id !== bucklingId) return
        bucklingCheck.stage = stage
        bucklingCheck.progress = Math.max(bucklingCheck.progress, p)
      })
      if (id !== bucklingId) return
      buckling.value = markRaw(checked)
      Object.assign(bucklingCheck, { progress: 1, stage: 'Done' })
    } catch (e) {
      if (id === bucklingId && !(e instanceof Error && e.name === 'AbortError'))
        bucklingCheck.error = `The buckling check failed: ${e instanceof Error ? e.message : e}.`
    } finally {
      if (id === bucklingId) bucklingCheck.running = false
    }
  }

  function stopBuckling() {
    clearBuckling()
  }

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
    plasticity,
    bucklingEnabled,
    solve,
    gpu,
    gpuCase,
    setGpu,
    bucklingCheck,
    canCheckBuckling,
    clearResultAndStudy,
    runSolve,
    setSolveMode,
    runLargeRotationSolve,
    refine,
    checkBuckling,
    stopBuckling,
    stopSolve,
  }
}
