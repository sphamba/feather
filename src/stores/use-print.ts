import { computed, reactive, ref, watch } from 'vue'
import { meanNormal, type PartMesh } from '@/model/mesh'
import {
  identityRotation,
  multiply,
  partToUsage,
  rotationBetween,
  turnRotation,
  usageToPart,
  type Rotation,
} from '@/model/orientation'
import { UNITS } from '@/viewer/overlay/symbols'
import {
  FILAMENTS,
  infillStrength,
  valuesOf,
  type MaterialKey,
  type MaterialValues,
} from './logic/material'
import type { usePart } from './use-part'

/** The print rotation that puts `face` on the plate, or null if the face is not flat. */
export function faceOnPlate(mesh: PartMesh, face: number, rotation: Rotation): Rotation | null {
  const { normal, flat } = meanNormal(mesh, face)
  if (!flat) return null
  return multiply(rotationBetween(partToUsage(normal, rotation), [0, 0, -1]), rotation)
}

/** Material and print settings. */
export function usePrint({ part, unit }: ReturnType<typeof usePart>) {
  const filament = ref('PLA')
  const layered = ref(true)
  const active = reactive<MaterialValues>(valuesOf(FILAMENTS[0]!))
  const custom = reactive<MaterialValues>(valuesOf(FILAMENTS[0]!))
  const material = computed<MaterialValues>(() => ({ ...active }))

  function editMaterial(key: MaterialKey, value: number) {
    if (!Number.isFinite(value)) return
    if (filament.value !== 'Custom') {
      Object.assign(custom, active)
      filament.value = 'Custom'
    }
    active[key] = value
    custom[key] = value
  }

  const strengthXY = computed({
    get: () => active.strengthXY,
    set: (value: number) => editMaterial('strengthXY', value),
  })
  const strengthZ = computed({
    get: () => active.strengthZ,
    set: (value: number) => editMaterial('strengthZ', value),
  })
  const shearZ = computed({
    get: () => active.shearZ,
    set: (value: number) => editMaterial('shearZ', value),
  })
  const printRotation = ref<Rotation>(identityRotation())
  const printDirection = computed(() => usageToPart([0, 0, 1], printRotation.value))
  const printFace = ref<number | null>(null)
  const infill = ref(20)
  const coreStrength = computed(() => infillStrength(infill.value / 100, active.infillExponent))
  const walls = ref(3)
  const followCurvature = ref(false)
  /** The global element size in mm. null gives the default. */
  const meshSize = ref<number | null>(null)
  const fileMeshSize = computed(() => (meshSize.value ?? 0) / UNITS[unit.value])
  const lineWidth = ref(0.4)
  const wallThickness = computed(() => walls.value * lineWidth.value)
  const fileWallThickness = computed(() => wallThickness.value / UNITS[unit.value])
  const fileLineWidth = computed(() => lineWidth.value / UNITS[unit.value])

  function turnPrint(axis: 0 | 1 | 2, degrees: number) {
    printRotation.value = turnRotation(printRotation.value, axis, degrees)
  }

  function setPrintFace(face: number) {
    const rotation = part.value && faceOnPlate(part.value.mesh, face, printRotation.value)
    if (!rotation) return
    printRotation.value = rotation
    printFace.value = face
  }

  watch(
    filament,
    (id) => {
      const preset = FILAMENTS.find((item) => item.id === id) ?? FILAMENTS[0]!
      Object.assign(active, id === 'Custom' ? custom : valuesOf(preset))
    },
    { flush: 'sync' },
  )

  return {
    filament,
    layered,
    active,
    custom,
    material,
    editMaterial,
    strengthXY,
    strengthZ,
    shearZ,
    printRotation,
    printDirection,
    printFace,
    infill,
    coreStrength,
    walls,
    followCurvature,
    meshSize,
    fileMeshSize,
    lineWidth,
    wallThickness,
    fileWallThickness,
    fileLineWidth,
    turnPrint,
    setPrintFace,
  }
}
