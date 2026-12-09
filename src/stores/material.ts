export interface MaterialValues {
  E: number
  nu: number
  /** Young's modulus across the layers. */
  Ez: number
  /** Poisson's ratio nu_zx: the contraction in the layer plane for a load across the layers. */
  nuZ: number
  /** Shear modulus of the planes that contain the print direction. */
  Gxz: number
  density: number
  yield: number
  hardening: number
  strengthXY: number
  strengthZ: number
  shearZ: number
  infillExponent: number
  infillModulusExponent: number
}
export type MaterialKey = keyof MaterialValues

export const INFILL_EXPONENT = 1.89
export const INFILL_MODULUS_EXPONENT = 1.37
export const valuesOf = (
  value: Omit<MaterialValues, 'infillExponent' | 'infillModulusExponent'>,
): MaterialValues => ({
  ...value,
  infillExponent: INFILL_EXPONENT,
  infillModulusExponent: INFILL_MODULUS_EXPONENT,
})

/** Study files without `shearZ` get the preset value, else the lowest published ratio to `strengthZ`. */
export const storedMaterial = (
  preset: string,
  values: Omit<MaterialValues, 'shearZ'> & { shearZ?: number },
): MaterialValues => ({
  ...values,
  shearZ:
    values.shearZ ??
    FILAMENTS.find((item) => item.id === preset)?.shearZ ??
    0.64 * values.strengthZ,
})

export const FILAMENTS = [
  {
    id: 'PLA',
    color: '#2f9e8f',
    note: 'Stiff and easy to print. It gets soft above 55 °C.',
    E: 2900,
    nu: 0.36,
    Ez: 2500,
    nuZ: 0.36,
    Gxz: 920,
    density: 1240,
    yield: 45,
    hardening: 20,
    plasticitySource: 'docs/reference/materials/pla.md section 6',
    strengthXY: 45,
    strengthZ: 26,
    shearZ: 14,
    source: 'docs/reference/materials/pla.md section 6',
  },
  {
    id: 'PETG',
    color: '#5aa9e6',
    note: 'Tougher than PLA. Good layer adhesion.',
    E: 1600,
    nu: 0.38,
    Ez: 1400,
    nuZ: 0.38,
    Gxz: 500,
    density: 1270,
    yield: 35,
    hardening: 20,
    plasticitySource: 'docs/reference/materials/petg.md section 6',
    strengthXY: 38,
    strengthZ: 25,
    shearZ: 14,
    source: 'docs/reference/materials/petg.md section 6',
  },
  {
    id: 'ABS',
    color: '#e0e3e6',
    note: 'Resists heat up to 90 °C. Can warp during the print.',
    E: 1900,
    nu: 0.35,
    Ez: 1600,
    nuZ: 0.32,
    Gxz: 600,
    density: 1040,
    yield: 29,
    hardening: 50,
    plasticitySource: 'docs/reference/materials/abs.md section 6',
    strengthXY: 31,
    strengthZ: 21,
    shearZ: 18,
    source: 'docs/reference/materials/abs.md section 6',
  },
  {
    id: 'Nylon',
    color: '#efe6cf',
    note: 'Tough and flexible. Absorbs water from the air.',
    E: 1200,
    nu: 0.4,
    Ez: 950,
    nuZ: 0.4,
    Gxz: 340,
    density: 1040,
    yield: 40,
    hardening: 150,
    plasticitySource: 'docs/reference/materials/nylon.md section 6',
    strengthXY: 42,
    strengthZ: 22,
    shearZ: 13,
    source: 'docs/reference/materials/nylon.md section 6',
  },
  {
    id: 'PC',
    color: '#cfe3f2',
    note: 'Very strong and resists heat. Difficult to print.',
    E: 2000,
    nu: 0.37,
    Ez: 1600,
    nuZ: 0.33,
    Gxz: 600,
    density: 1200,
    yield: 45,
    hardening: 200,
    plasticitySource: 'docs/reference/materials/pc.md section 6',
    strengthXY: 52,
    strengthZ: 30,
    shearZ: 16,
    source: 'docs/reference/materials/pc.md section 6',
  },
  {
    id: 'TPU',
    color: '#f05d8a',
    note: 'Rubber-like. Deforms a lot before it breaks.',
    E: 30,
    nu: 0.49,
    Ez: 24,
    nuZ: 0.39,
    Gxz: 10,
    density: 1220,
    yield: 6.75,
    hardening: 5,
    plasticitySource: 'docs/reference/materials/tpu.md section 6, low-strain approximation',
    strengthXY: 25,
    strengthZ: 9,
    shearZ: 5,
    source: 'docs/reference/materials/tpu.md section 6',
  },
]

export const infillStrength = (infill: number, exponent: number) =>
  Math.min(1, 1.32 * infill ** exponent)
