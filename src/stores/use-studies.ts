import { computed, markRaw, ref, toRaw, watch, type ComputedRef, type Ref } from 'vue'
import type { createCore } from '@/engine/core'
import { bounds, storedMesh } from '@/model/mesh'
import {
  listStudies,
  loadLegacyStudy,
  loadStudy,
  openStudyId,
  removeStudy,
  saveStudy,
  setOpenStudyId,
  setStoredEdits,
  storedEdits,
  type StudyRecord,
  type StudySummary,
} from '@/study/storage'
import {
  FORMAT_VERSION,
  readStudy,
  restoreResult,
  writeStudy,
  type OpenedStudy,
} from '@/study/study'
import { autoDeformationScale } from '@/viewer/render/result'
import { UNITS } from '@/viewer/overlay/symbols'
import { fmt, plural } from '@/ui/format'
import { FILAMENTS, storedMaterial } from './logic/material'
import type { useMesh } from './use-mesh'
import type { useGeometry, usePart } from './use-part'
import type { usePrint } from './use-print'
import type { useResults } from './use-results'
import type { useSolve } from './use-solve'
import type { useSupports } from './use-supports'

// crypto.randomUUID exists only in secure contexts (HTTPS or localhost), not on a LAN address over HTTP.
const newId = () =>
  Array.from(crypto.getRandomValues(new Uint32Array(4)), (n) =>
    n.toString(16).padStart(8, '0'),
  ).join('')

/** A message that is a full sentence shows as it is, else after `prefix`. */
const failure = (prefix: string, e: unknown) => {
  const text = e instanceof Error ? e.message : String(e)
  return text.endsWith('.') ? text : `${prefix}: ${text}.`
}

type Deps = ReturnType<typeof usePart> &
  ReturnType<typeof useGeometry> &
  ReturnType<typeof usePrint> &
  ReturnType<typeof useSupports> &
  ReturnType<typeof useMesh> &
  ReturnType<typeof useResults> &
  ReturnType<typeof useSolve> & {
    step: Ref<number>
    canGo: (i: number) => boolean
    totalLoad: ComputedRef<[number, number, number]>
  }

type SetupState = ReturnType<typeof usePart> &
  ReturnType<typeof usePrint> &
  ReturnType<typeof useSupports> &
  Record<
    | 'largeRotation'
    | 'largeStrain'
    | 'arcLength'
    | 'plasticity'
    | 'plasticUnload'
    | 'bucklingEnabled'
    | 'modalEnabled',
    Ref<boolean>
  > &
  Record<'linearTolerance' | 'newtonTolerance', Ref<number | null>> &
  Record<'bucklingModes' | 'modalModes', Ref<number>>

/** The study settings that a new part starts with, and that a study file holds. */
export function studySetup({
  unit,
  geometryEdited,
  optimized,
  smallFacesT,
  rotation,
  printRotation,
  printFace,
  filament,
  active,
  layered,
  infill,
  walls,
  lineWidth,
  followCurvature,
  meshSize,
  points,
  supports,
  loads,
  selfWeight,
  largeRotation,
  largeStrain,
  plasticity,
  arcLength,
  plasticUnload,
  linearTolerance,
  newtonTolerance,
  bucklingEnabled,
  modalEnabled,
  bucklingModes,
  modalModes,
}: SetupState) {
  return {
    part: {
      unit: unit.value,
      simplify: { enabled: geometryEdited.value, t: smallFacesT.value },
      ...(optimized.value && { optimized: { ...optimized.value } }),
    },
    orientation: {
      rotation: rotation.value,
      printRotation: printRotation.value,
      printFace: printFace.value,
    },
    material: { preset: filament.value, values: { ...active }, layered: layered.value },
    print: {
      infill: infill.value,
      walls: walls.value,
      lineWidth: lineWidth.value,
      followCurvature: followCurvature.value,
      ...(meshSize.value !== null && { meshSize: meshSize.value }),
    },
    points: points.value,
    supports: supports.value,
    loads: loads.value,
    solve: {
      selfWeight: selfWeight.value,
      largeRotation: largeRotation.value,
      largeStrain: largeStrain.value,
      plasticity: plasticity.value,
      ...(arcLength.value && { arcLength: true }),
      ...(!plasticUnload.value && { plasticUnload: false }),
      ...(linearTolerance.value !== null && { linearTolerance: linearTolerance.value }),
      ...(newtonTolerance.value !== null && { newtonTolerance: newtonTolerance.value }),
      buckling: bucklingEnabled.value,
      modal: modalEnabled.value,
      bucklingModes: bucklingModes.value,
      modalModes: modalModes.value,
    },
  }
}

/** The study list of the browser, the .fea files and the autosave of the open study. */
export function useStudies(core: ReturnType<typeof createCore>, deps: Deps) {
  const {
    step,
    canGo,
    totalLoad,
    part,
    error,
    geometryEdited,
    optimized,
    smallFacesT,
    simplifying,
    simplifyError,
    unit,
    rotation,
    cancelGeometryEdit,
    filament,
    layered,
    active,
    custom,
    printRotation,
    printFace,
    infill,
    walls,
    lineWidth,
    followCurvature,
    meshSize,
    supports,
    loads,
    points,
    selection,
    openId,
    pick,
    selfWeight,
    supportChecks,
    restoreNextId,
    volumeMesh,
    meshing,
    clearVolumeMesh,
    result,
    buckling,
    modal,
    study,
    outdated,
    field,
    slice,
    scale,
    withSafety,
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
    bucklingCheck,
    modalCheck,
    clearResultAndStudy,
    solvedSetup,
    settingsChanged,
    workerHasResult,
  } = deps
  const { loadStl, restoreMesh } = core
  const studies = ref<StudyRecord[]>([])
  const studiesLoading = ref(true)
  const studyId = ref<string | null>(null)
  /** A message for the user about the format version of the open study, else empty. */
  const studyNote = ref('')
  let importId = 0
  let importing = false
  const reading = ref(0)
  const loading = computed(() => reading.value > 0)
  const setup = () => studySetup(deps)
  const defaultSetup = JSON.stringify(setup())

  const studySummary = computed<StudySummary>(() => {
    const solved =
      (outdated.value || settingsChanged.value) && result.value?.solver === undefined
        ? null
        : result.value
    const blocked = supportChecks.value.findIndex((check) => !check.ok)
    const mode =
      solved?.weakestCause === 'infill'
        ? 'infill fails'
        : solved?.weakestCause === 'layers'
          ? 'layers separate'
          : 'material yields'
    const failed = !!solved && solved.minSafetyFactor < 1
    return {
      meta: `${filament.value} · ${infill.value === 100 ? '' : `${walls.value} walls, `}${infill.value} % infill`,
      supports: plural(supports.value.length, 'support'),
      loads:
        loads.value.length || selfWeight.value
          ? `${fmt(Math.hypot(...totalLoad.value))} N`
          : 'No load',
      cause:
        blocked === 0
          ? 'Add a support to solve'
          : blocked === 1
            ? 'Add a load to solve'
            : blocked > 1
              ? supportChecks.value[blocked]!.text.replace(/\.$/, '')
              : !solved
                ? ''
                : failed
                  ? `The ${mode}`
                  : `${mode[0]!.toUpperCase()}${mode.slice(1)} first`,
      failed,
      safety: solved?.minSafetyFactor ?? null,
    }
  })

  /** Opens a part or a study file. With `id`, it opens that study of the list, else it makes a new study. */
  async function importBytes(name: string, bytes: Uint8Array, opened?: OpenedStudy, id?: string) {
    if (saveTimer !== undefined) await writeNow()
    clearResultAndStudy()
    studyId.value = null
    studyNote.value = opened?.note ?? ''
    const request = ++importId
    importing = true
    openId.value = null
    const retainedBytes = bytes.slice()
    cancelGeometryEdit()
    try {
      const mesh = await loadStl(bytes, opened?.part)
      if (request !== importId) return
      const [lo, hi] = bounds(mesh.positions)
      const size = hi.map((h, i) => h - lo[i]!)
      part.value = {
        name,
        triangles: mesh.indices.length / 3,
        size,
        mesh: markRaw(mesh),
        bytes: markRaw(retainedBytes),
      }
      clearVolumeMesh()
      selection.value = { type: 'face', ids: [] }
      openId.value = null
      pick.value = null
      simplifyError.value = ''
      error.value = ''
      field.value = 'stress'
      slice.on = false
      step.value = 0
      applySetup(opened?.json ?? JSON.parse(defaultSetup))
      scale.value = 5
      if (opened) await applyStudy(opened, request)
      if (request !== importId) return
      studyId.value = id ?? newId()
      const edits = storedEdits(studyId.value)
      if (edits && result.value) applySetup(JSON.parse(edits))
      setOpenStudyId(studyId.value)
    } catch (e) {
      if (request === importId && !(e instanceof Error && e.name === 'AbortError')) {
        error.value = failure('This file cannot be read', e)
        part.value = null
      }
    } finally {
      if (request === importId) {
        importing = false
        autosave(true)
        touched = !id
      }
    }
  }
  async function importFile(file: File) {
    reading.value++
    try {
      const bytes = new Uint8Array(await file.arrayBuffer())
      if (!/\.fea$/i.test(file.name)) return await importBytes(file.name, bytes)
      let opened: OpenedStudy
      try {
        opened = await readStudy(bytes, UNITS)
      } catch (e) {
        error.value = failure('This file cannot be read', e)
        return
      }
      await importBytes(opened.json.part.name, opened.stl, opened)
    } finally {
      reading.value--
    }
  }

  function applySetup(json: ReturnType<typeof setup>) {
    unit.value = json.part.unit
    geometryEdited.value = json.part.simplify.enabled
    optimized.value = json.part.optimized ?? null
    smallFacesT.value = json.part.simplify.t
    rotation.value = json.orientation.rotation
    printRotation.value = json.orientation.printRotation
    printFace.value = json.orientation.printFace
    const values = storedMaterial(json.material.preset, json.material.values)
    const preset = FILAMENTS.find((item) => item.id === json.material.preset)
    const transverse = preset
      ? { Ez: preset.Ez, nuZ: preset.nuZ, Gxz: preset.Gxz }
      : { Ez: values.E, nuZ: values.nu, Gxz: values.E / (2 * (1 + values.nu)) }
    Object.assign(custom, transverse, values)
    filament.value = json.material.preset
    Object.assign(active, transverse, values)
    layered.value = json.material.layered ?? false
    infill.value = json.print.infill
    walls.value = json.print.walls
    lineWidth.value = json.print.lineWidth
    followCurvature.value = json.print.followCurvature
    meshSize.value = json.print.meshSize ?? null
    points.value = json.points
    supports.value = json.supports
    loads.value = json.loads
    selfWeight.value = json.solve.selfWeight
    largeRotation.value = json.solve.largeRotation
    largeStrain.value = json.solve.largeStrain
    plasticity.value = json.solve.plasticity
    arcLength.value = json.solve.arcLength ?? false
    plasticUnload.value = json.solve.plasticUnload ?? true
    linearTolerance.value = json.solve.linearTolerance ?? null
    newtonTolerance.value = json.solve.newtonTolerance ?? null
    bucklingEnabled.value = json.solve.buckling
    modalEnabled.value = json.solve.modal ?? false
    bucklingModes.value = json.solve.bucklingModes ?? 3
    modalModes.value = json.solve.modalModes ?? 3
    restoreNextId()
  }

  /** Applies the settings of the shown result and gives back its mesh. */
  async function restoreSolved() {
    const mesh = result.value?.mesh
    if (!solvedSetup.value || !mesh) return
    openId.value = null
    pick.value = null
    applySetup(JSON.parse(solvedSetup.value))
    if (volumeMesh.value === mesh) return
    clearVolumeMesh()
    volumeMesh.value = mesh
    workerHasResult.value = false
    await restoreMesh(storedMesh(mesh))
  }

  async function applyStudy(opened: OpenedStudy, id: number) {
    const { json } = opened
    study.value = json.convergence
    if (opened.mesh) {
      const mesh = markRaw(await restoreMesh(opened.mesh))
      if (id !== importId) return
      if (json.mesh?.current) volumeMesh.value = mesh
      if (json.results) {
        const restored = restoreResult(opened, mesh)
        result.value = withSafety(restored.result)
        solvedSetup.value = JSON.stringify(setup())
        outdated.value = restored.result.solver !== undefined
        buckling.value = restored.buckling && markRaw(restored.buckling)
        modal.value = restored.modal && markRaw(restored.modal)
        scale.value = autoDeformationScale(
          restored.result.mesh.positions,
          restored.result.fields.displacement,
        )
      }
    }
    const reached = result.value
      ? 4
      : volumeMesh.value
        ? 3
        : supports.value.length + loads.value.length + points.value.length
          ? 2
          : 0
    step.value = [4, 3, 2].find((i) => i <= reached && canGo(i)) ?? reached
  }

  async function exportStudy() {
    if (!part.value) return null
    const saved =
      result.value && solvedSetup.value
        ? (JSON.parse(solvedSetup.value) as ReturnType<typeof setup>)
        : setup()
    const mesh = result.value?.mesh ?? volumeMesh.value
    return writeStudy({
      json: {
        formatVersion: FORMAT_VERSION,
        app: { version: __APP_VERSION__ },
        ...saved,
        part: { name: part.value.name, ...saved.part },
        mesh: mesh && {
          passes: mesh.passes,
          warnings: mesh.warnings,
          wallVolume: mesh.wallVolume,
          coreVolume: mesh.coreVolume,
          current: volumeMesh.value === mesh || settingsChanged.value,
        },
        results: result.value && {
          minSafetyFactor: result.value.minSafetyFactor,
          minSafetyFactorAt: result.value.minSafetyFactorAt,
          weakestCause: result.value.weakestCause,
          maxDeformation: result.value.maxDeformation,
          maxDeformationAt: result.value.maxDeformationAt,
          maxDeformationNode: result.value.maxDeformationNode,
          maxVonMises: result.value.maxVonMises,
          maxVonMisesAt: result.value.maxVonMisesAt,
          loadFraction: result.value.loadFraction,
          reactions: result.value.reactions,
          note: result.value.note,
          solver: result.value.solver ?? __SOLVER_VERSION__,
          warnings: result.value.warnings,
          maxStrain: result.value.maxStrain,
          maxPlasticStrain: result.value.maxPlasticStrain,
          openFaces: result.value.openFaces,
          history: result.value.history && {
            scalars: result.value.history.scalars,
            items: result.value.history.items,
            supports: result.value.history.supports,
          },
        },
        buckling: buckling.value && { factors: buckling.value.factors },
        modal: modal.value && { frequencies: modal.value.frequencies },
        convergence: study.value,
      },
      stl: part.value.bytes,
      part: part.value.mesh,
      scale: UNITS[unit.value],
      mesh,
      result: result.value,
      buckling: buckling.value,
      modal: modal.value,
    })
  }

  /**
   * Moves the record of the first storage version into the list, reads the list and opens the last
   * open study, then starts the autosave. A record that cannot be opened stays in the browser.
   */
  async function restoreStudy() {
    try {
      const legacy = await loadLegacyStudy()
      if (legacy) {
        const opened = await readStudy(legacy, UNITS)
        await importBytes(opened.json.part.name, opened.stl, opened)
        if (error.value) throw new Error(error.value)
        await save(true)
      }
      studies.value = await listStudies()
      const id = openStudyId()
      if (!part.value && id && studies.value.some((record) => record.id === id)) await openStudy(id)
      if (error.value) throw new Error(error.value)
    } catch (e) {
      console.error('The saved study cannot be opened', e)
      error.value = ''
      part.value = null
    } finally {
      autosaving = true
      studiesLoading.value = false
    }
  }

  /** Opens a study of the list. A study that cannot be opened stays in the browser. */
  async function openStudy(id: string) {
    if (id === studyId.value && part.value) return
    reading.value++
    try {
      const bytes = await loadStudy(id)
      if (!bytes) throw new Error('the study file is missing')
      const opened = await readStudy(bytes, UNITS)
      await importBytes(opened.json.part.name, opened.stl, opened, id)
    } catch (e) {
      error.value = failure('This study cannot be opened', e)
    } finally {
      reading.value--
    }
  }

  function closeStudy() {
    clearTimeout(saveTimer)
    saveTimer = undefined
    clearResultAndStudy()
    part.value = null
    studyId.value = null
    setOpenStudyId(null)
  }

  /** Deletes a study from the browser. The delete of the open study closes it. */
  async function deleteStudy(id: string) {
    if (id === studyId.value) closeStudy()
    await removeStudy(id)
    setStoredEdits(id, null)
    studies.value = studies.value.filter((record) => record.id !== id)
    if (saveStatus.value === 'failed') void writeNow()
  }

  /** The bytes of a study file in the list, with the last changes of the open study. */
  async function studyFile(id: string) {
    if (id === studyId.value && saveTimer !== undefined) await writeNow()
    return loadStudy(id)
  }

  async function duplicateStudy(id: string) {
    const record = studies.value.find((item) => item.id === id)
    const bytes = await studyFile(id)
    if (!record || !bytes) return
    const copy = {
      ...toRaw(record),
      id: newId(),
      name: `${record.name} copy`,
      date: Date.now(),
    }
    await saveStudy(copy, bytes)
    studies.value = [copy, ...studies.value]
  }

  async function renameStudy(id: string, name: string) {
    const record = studies.value.find((item) => item.id === id)
    if (!record || !name.trim() || name.trim() === record.name) return
    const renamed = { ...toRaw(record), name: name.trim() }
    await saveStudy(renamed)
    studies.value = studies.value.map((item) => (item.id === id ? renamed : item))
  }

  let capture = () => ''
  /** Sets the function that returns the thumbnail image of the open study. */
  function setThumbnailCapture(take: () => string) {
    capture = take
  }

  /** Writes the open study to its record. `legacy` also deletes the record of the first storage version. */
  async function save(legacy = false) {
    const id = studyId.value
    if (!id || !part.value) return
    const thumbnail = capture()
    const current = studySummary.value
    const edits = settingsChanged.value ? JSON.stringify(setup()) : null
    const changed = touched
    touched = false
    const bytes = await exportStudy()
    const previous = toRaw(studies.value.find((record) => record.id === id))
    // The last save without edits has the summary of the .fea content. A setting change during a solve keeps the summary of the result before it.
    const summary = edits && previous ? previous.summary : current
    if (!bytes || !part.value || id !== studyId.value) return
    const record: StudyRecord = {
      id,
      name: previous?.name ?? part.value.name.replace(/\.stl$/i, ''),
      date: changed || !previous ? Date.now() : previous.date,
      thumbnail: thumbnail || previous?.thumbnail || '',
      summary,
    }
    setStoredEdits(id, edits)
    await saveStudy(record, bytes, legacy)
    savedAt.value = Date.now()
    savedSize.value = bytes.length
    studies.value = [record, ...studies.value.filter((item) => item.id !== id)]
  }

  let autosaving = false
  let saveTimer: ReturnType<typeof setTimeout> | undefined
  let saveNow = false
  let touched = false
  const saveState = ref<'saving' | 'saved' | 'failed'>('saved')
  const saveStatus = computed(() => (studyId.value && part.value ? saveState.value : 'idle'))
  const saveError = ref('')
  const savedAt = ref(0)
  const savedSize = ref(0)
  const retryAt = ref(0)
  let failures = 0
  const busy = computed(
    () =>
      meshing.value ||
      solve.running ||
      bucklingCheck.running ||
      modalCheck.running ||
      simplifying.value,
  )
  async function writeNow() {
    clearTimeout(saveTimer)
    saveTimer = undefined
    saveNow = false
    retryAt.value = 0
    if (busy.value || importing) return
    try {
      await save()
      failures = 0
      if (saveTimer === undefined) saveState.value = 'saved'
    } catch (e) {
      console.error('The study cannot be saved', e)
      saveError.value = e instanceof Error ? e.message : String(e)
      saveState.value = 'failed'
      if (saveTimer !== undefined) return
      const delay = Math.min(2 ** failures++, 60) * 1000
      retryAt.value = Date.now() + delay
      saveTimer = setTimeout(writeNow, delay)
    }
  }
  /** Saves the open study 1 s after the last change, or at once. */
  function autosave(now = false) {
    if (!autosaving || (saveNow && !now)) return
    touched = true
    saveNow = now
    saveState.value = 'saving'
    clearTimeout(saveTimer)
    saveTimer = setTimeout(writeNow, now ? 0 : 1000)
  }
  watch(
    [
      unit,
      geometryEdited,
      smallFacesT,
      rotation,
      printRotation,
      printFace,
      filament,
      active,
      layered,
      infill,
      walls,
      lineWidth,
      followCurvature,
      meshSize,
      points,
      supports,
      loads,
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
      study,
    ],
    () => autosave(),
    { deep: true },
  )
  watch(busy, (running) => running || autosave(true))

  return {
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
  }
}
