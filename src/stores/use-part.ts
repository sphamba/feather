import { computed, markRaw, ref, shallowRef } from 'vue'
import type { createCore, PartMesh } from '@/engine/core'
import { surfaceVolume } from '@/model/mesh'
import { identityRotation, turnRotation, usageBounds, type Rotation } from '@/model/orientation'
import { UNITS } from '@/viewer/overlay/symbols'
import type { useSupports } from './use-supports'

export type Unit = keyof typeof UNITS
/** The solid volumes (part unit³) and the infill (0 to 1) of the part before the shape optimization, the target and the reached volume fractions. */
export interface Optimization {
  wallVolume: number
  coreVolume: number
  infill: number
  target: number
  reached: number
}

export function usePart() {
  const part = ref<{
    name: string
    triangles: number
    size: number[]
    mesh: PartMesh
    bytes: Uint8Array
  } | null>(null)
  const error = ref('')
  const geometryEdited = ref(false)
  /** Set if the geometry is the result of a shape optimization. */
  const optimized = ref<Optimization | null>(null)
  const smallFacesT = ref(0.1)
  const showSmallFaces = ref(false)
  const simplifyOpen = ref(false)
  const faceSizes = shallowRef<Float64Array | null>(null)
  const smallFaces = computed(() => {
    const size = smallFacesT.value ** 2 * Math.hypot(...(part.value?.size ?? []))
    return [...(faceSizes.value ?? [])].flatMap((value, id) => (value < size ? [id] : []))
  })
  const simplifying = ref(false)
  const simplifyError = ref('')
  const uploadingMesh = ref(false)
  const unit = ref<Unit>('mm')
  const rotation = ref<Rotation>(identityRotation())

  const sizeMm = computed(() => {
    if (!part.value) return null
    const [lo, hi] = usageBounds(part.value.mesh.positions, rotation.value)
    return lo.map((value, axis) => (hi[axis]! - value) * UNITS[unit.value])
  })
  const partVolume = computed(
    () => (part.value ? surfaceVolume(part.value.mesh) : 0) * UNITS[unit.value] ** 3,
  )

  function turn(axis: 0 | 1 | 2, degrees: number) {
    rotation.value = turnRotation(rotation.value, axis, degrees)
  }

  return {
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
  }
}

/** Face size display and geometry edits of the part. */
export function useGeometry(
  core: ReturnType<typeof createCore>,
  {
    part,
    geometryEdited,
    optimized,
    showSmallFaces,
    faceSizes,
    simplifying,
    simplifyError,
  }: ReturnType<typeof usePart>,
  { supports, loads, points, selection, openId, pick, closePick }: ReturnType<typeof useSupports>,
  clearVolumeMesh: () => void,
) {
  const {
    deleteFaces: deletePartFaces,
    faceSizes: partFaceSizes,
    restoreGeometry: restorePartGeometry,
  } = core
  let simplifyId = 0

  async function setSmallFaces(on: boolean) {
    if (showSmallFaces.value === on) return
    showSmallFaces.value = on
    if (!on || !part.value) return
    closePick()
    if (faceSizes.value) return
    const mesh = part.value.mesh
    try {
      const sizes = await partFaceSizes()
      if (part.value?.mesh === mesh) faceSizes.value = sizes
    } catch (e) {
      if (!(e instanceof Error && e.name === 'AbortError'))
        simplifyError.value = `The face sizes cannot be found: ${e instanceof Error ? e.message : e}.`
    }
  }

  /** Clears the mesh, the supports, the loads and the selection only after a valid change. */
  async function editGeometry(edit: () => Promise<PartMesh>) {
    if (!part.value) return false
    const id = ++simplifyId
    simplifying.value = true
    simplifyError.value = ''
    try {
      const mesh = await edit()
      if (id !== simplifyId || !part.value) return false
      clearVolumeMesh()
      supports.value = []
      loads.value = []
      points.value = []
      selection.value = { type: 'face', ids: [] }
      openId.value = null
      pick.value = null
      part.value.mesh = markRaw(mesh)
      faceSizes.value = null
      showSmallFaces.value = false
      return true
    } catch (e) {
      if (id === simplifyId && !(e instanceof Error && e.name === 'AbortError'))
        simplifyError.value = `The geometry cannot be changed: ${e instanceof Error ? e.message : e}.`
      return false
    } finally {
      if (id === simplifyId) simplifying.value = false
    }
  }

  async function deleteFaces(ids: number[]) {
    if (await editGeometry(() => deletePartFaces(ids))) geometryEdited.value = true
  }

  async function restoreGeometry() {
    if (await editGeometry(restorePartGeometry)) {
      geometryEdited.value = false
      optimized.value = null
    }
  }

  /** Stops a running geometry edit and hides the face sizes. */
  function cancelGeometryEdit() {
    simplifyId++
    simplifying.value = false
    faceSizes.value = null
    showSmallFaces.value = false
  }

  return { setSmallFaces, deleteFaces, restoreGeometry, cancelGeometryEdit }
}
