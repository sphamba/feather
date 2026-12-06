export const LABELS: Record<string, [string, string]> = {
  end_displacement: ['End displacement', 'mm'],
  stress: ['Stress', 'MPa'],
  tip_deflection: ['Tip deflection δ', 'mm'],
  bending_deflection: ['Bending deflection Δ', 'mm'],
  twist: ['Twist θ', 'rad'],
  shear_stress: ['Shear stress τ_max', 'MPa'],
  inner_displacement: ['Inner radial displacement', 'mm'],
  hoop_stress: ['Hoop stress σ_θ at the inner radius', 'MPa'],
  end_displacement_at_50_mpa: ['End displacement at 1.25σ_y', 'mm'],
  limit_moment: ['Limit moment', 'N·mm'],
  limit_pressure: ['Limit pressure', 'MPa'],
  inner_displacement_at_0_9_limit: ['Inner displacement at 0.9 p_lim', 'mm'],
  tip_x: ['Tip position x', 'mm'],
  tip_z: ['Tip position z', 'mm'],
  stretch: ['Stretch at the full force', ''],
  shear_strain: ['Shear strain at the full force', ''],
  critical_load: ['Critical load', 'N'],
  force: ['Force', 'N'],
  moment: ['Moment', 'N·mm'],
  end_rotation: ['End rotation', 'rad'],
  pressure: ['Pressure', 'MPa'],
  shear_force: ['Shear force', 'N'],
  coupling_shear_strain: ['Shear strain γ_xz', ''],
  lateral_strain: ['Lateral strain ε_yy', ''],
}

export const label = (name: string) => {
  const [text, unit] = LABELS[name] ?? [name.replaceAll('_', ' '), '']
  return unit ? `${text} (${unit})` : text
}

export interface CaseText {
  shape:
    | 'bar'
    | 'cantilever'
    | 'torsion'
    | 'sphere'
    | 'bending'
    | 'elastica'
    | 'stretch'
    | 'shear'
    | 'column'
  description: string
  formula: string[]
  notes: string[]
}

const HOMOGENEOUS = 'The solution is homogeneous. Each mesh gives the exact value.'
const LIMIT =
  'The solve stops at the highest load that converges. The step cuts set the resolution of this load to approximately 2 % of the total load. Thus the limit load has no expected rate. A coarse mesh can be too stiff and carry the total load. Then the value is a lower bound of the limit load of that mesh.'

export const CASES: Record<string, CaseText> = {
  'LE-1': {
    shape: 'bar',
    description:
      'A bar with a square section a. One end is on a sliding support. A force P pulls the other end.',
    formula: ['δ = PL / (EA)', 'σ = P / A'],
    notes: [HOMOGENEOUS],
  },
  'LE-2': {
    shape: 'cantilever',
    description:
      'A cantilever with a square section a and L/a = 10. The root is clamped. A shear force P is on the tip face.',
    formula: [
      'δ = PL³ / (3EI) + PL / (κGA), κ = 5/6',
      'Δ = P / (EI) (l²c/2 − l³/6), l = 0.4L, c = 0.7L',
    ],
    notes: [
      'δ is the mean deflection of the tip face. The clamped solid is stiffer than the shear term of δ. Each family converges to a value 0.7 % below δ. Thus δ has no expected rate.',
      'Δ is the deflection of the centroid line at 0.7L from the tangent at 0.3L. Δ is far from the 2 ends and has the expected rate 2.',
    ],
  },
  'LE-3': {
    shape: 'torsion',
    description:
      'A square shaft with the side a. One end is clamped. A moment T is on the other end face.',
    formula: ['θ = TL / (0.1406 G a⁴)', 'τ_max = T / (0.208 a³)'],
    notes: [
      'The reference is the Saint-Venant solution. θ is the twist of a band at mid-length. τ_max is at the middle of a side.',
    ],
  },
  'LE-4': {
    shape: 'sphere',
    description:
      'A thick hollow sphere with b/a = 2 and an internal pressure p. The model is 1/8 of the sphere with 3 symmetry planes.',
    formula: [
      'u(r) = p a³ / (E (b³ − a³)) ((1 − 2ν) r + (1 + ν) b³ / (2r²))',
      'σ_θ(r) = p a³ / (b³ − a³) (1 + b³ / (2r³))',
    ],
    notes: ['The reference is the Lamé solution at r = a.'],
  },
  'OR-1': {
    shape: 'bar',
    description:
      'The bar of LE-1 with the layered PLA material. The print direction d is in the x-z plane at φ = 30° from the bar axis. The root face slides on x = 0. 2 root points stop the rigid body motion. A force P pulls the other end.',
    formula: [
      '1 / E_φ = cos⁴φ / E_z + (1 / G_xz − 2ν_z / E_z) sin²φ cos²φ + sin⁴φ / E_xy',
      'δ = PL / (E_φ A), σ = P / A',
      'γ_xz = σ sinφ cosφ (2cos²φ (1 + ν_z) / E_z − 2sin²φ (1 / E_xy + ν_z / E_z) − (cos²φ − sin²φ) / G_xz)',
      'ε_yy = −σ (ν_z cos²φ / E_z + ν_xy sin²φ / E_xy)',
    ],
    notes: [
      HOMOGENEOUS,
      'The supports hold no strain. Thus the ends are free and the bar shears in the x-z plane. The reference is the compliance of the material, turned by φ. γ_xz and ε_yy are at a point in the bar.',
    ],
  },
  'OR-2': {
    shape: 'torsion',
    description:
      'The shaft of LE-3 with the layered PLA material. The print direction d is along z, across the shaft axis. One end is clamped. A moment T is on the other end face.',
    formula: [
      'θ = TL / (k1 G_xz a⁴), τ_xz = T / (k2 a³)',
      'k1 = (1 − 192 / (π⁵ r) Σ tanh(nπr/2) / n⁵) / 3, n = 1, 3, 5, …',
      'r = √(G_xy / G_xz), G_xy = E_xy / (2 (1 + ν_xy))',
    ],
    notes: [
      'The reference is the Saint-Venant solution of an orthotropic rectangular shaft. The scale z′ = rz gives the isotropic stress function equation with G_xz on the rectangle a × ra. θ is the twist of a band at mid-length. τ_xz is at the middle of the side y = a.',
    ],
  },
  'PL-1': {
    shape: 'bar',
    description:
      'The bar of LE-1, loaded past yield. The material has the linear hardening H = E/10.',
    formula: [
      'σ ≤ σ_y: δ = σL / E',
      'σ > σ_y: δ = σ_y L / E + (σ − σ_y) L / E_t, E_t = EH / (E + H)',
    ],
    notes: [
      'The end displacement is at σ = 1.5σ_y and at σ = 1.25σ_y.',
      'The solution is homogeneous. The errors are at the Newton tolerance of the plastic solve (1e-5).',
    ],
  },
  'PL-2': {
    shape: 'bending',
    description:
      'The bar of LE-2 in pure bending, loaded to collapse. The root is on a sliding support. The end traction is the plastic stress block σ_xx = ±1.2σ_y, tension below the centroid. H = 0.',
    formula: ['M_p = σ_y a³ / 4'],
    notes: [
      LIMIT,
      'The last step that converges ends at 0.8313 of the total load, which is 0.9975 M_p. The end rotation is the slope of u_x on the end face.',
    ],
  },
  'PL-3': {
    shape: 'sphere',
    description:
      'The sphere of LE-4, loaded to collapse. H = 0. The total load is (0.9/0.7) p_lim.',
    formula: [
      'p = 2σ_y ln(c/a) + (2σ_y/3)(1 − c³/b³), c is the plastic front',
      'p_lim = 2σ_y ln(b/a)',
    ],
    notes: ['The reference is the Hill solution.', LIMIT],
  },
  'LR-1': {
    shape: 'elastica',
    description:
      'A slender cantilever with L/a = 20. The root slides on x = 0. A moment on the tip face bends the beam into a quarter circle. The moment turns with the face.',
    formula: [
      'Curvature 1/R = M / (EI)',
      'Tip: x = R sin(L/R) − L, z = R (1 − cos(L/R))',
      'Quarter circle at M = πEI / (2L)',
    ],
    notes: [
      'The tip position is relative to the root. The solid in bending shortens its centroid line by approximately (a/R)²/8. Thus tip x has an error floor of approximately 3e-3 and tip z of approximately 2e-4. These values have no expected rate.',
    ],
  },
  'LS-1': {
    shape: 'stretch',
    description:
      'A cube block in uniaxial stretch to λ = 2. Sliding supports are on 3 faces. The force at λ = 2 is the load.',
    formula: [
      'Compressible neo-Hookean material',
      'The lateral stretch comes from a scalar equation, then the force',
    ],
    notes: [HOMOGENEOUS],
  },
  'LS-2': {
    shape: 'shear',
    description:
      'A cube block in simple shear to γ = 1. The bottom face is clamped. The top face and the 2 z faces slide. Each γ of the curve has its own solve.',
    formula: ['σ₁₂ = μγ for an isochoric shear'],
    notes: [HOMOGENEOUS],
  },
  'BK-1': {
    shape: 'column',
    description:
      'A column with a rectangle section b × 1.5b and L/b = 20. The base is clamped. An axial force is on the free end.',
    formula: ['P_E = π²EI / (4L²)', 'P = P_E / (1 + P_E / (κGA)), κ = 5/6'],
    notes: [
      'The value is the first eigenvalue of the linear buckling analysis. The clamped 3D column and the shear model differ by approximately 3e-3. Thus the critical load has no expected rate.',
    ],
  },
}
