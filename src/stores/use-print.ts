import { computed, reactive, ref, watch } from 'vue'
import { meanNormal } from '@/mesh'
import {
  identityRotation,
  multiply,
  partToUsage,
  rotationBetween,
  turnRotation,
  usageToPart,
  type Rotation,
} from '@/orientation'
import { UNITS } from '@/viewer/symbols'
import {
  FILAMENTS,
  infillStrength,
  valuesOf,
  type MaterialKey,
  type MaterialValues,
} from './material'
import type { usePart } from './use-part'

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
  const infill = ref(100)
  const coreStrength = computed(() => infillStrength(infill.value / 100, active.infillExponent))
  const walls = ref(3)
  const followCurvature = ref(false)
  const lineWidth = ref(0.4)
  const wallThickness = computed(() => walls.value * lineWidth.value)
  const fileWallThickness = computed(() => wallThickness.value / UNITS[unit.value])

  function turnPrint(axis: 0 | 1 | 2, degrees: number) {
    printRotation.value = turnRotation(printRotation.value, axis, degrees)
  }

  function setPrintFace(face: number) {
    if (!part.value) return
    const { normal, flat } = meanNormal(part.value.mesh, face)
    if (!flat) return
    const currentNormal = partToUsage(normal, printRotation.value)
    const correction = rotationBetween(currentNormal, [0, 0, -1])
    printRotation.value = multiply(correction, printRotation.value)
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
    lineWidth,
    wallThickness,
    fileWallThickness,
    turnPrint,
    setPrintFace,
  }
}
