/** The texts have inline TeX between `$` signs. */
export const LABELS: Record<string, [string, string]> = {
  end_displacement: ['End displacement', 'mm'],
  stress: ['Stress', 'MPa'],
  tip_deflection: ['Tip deflection $\\delta$', 'mm'],
  bending_deflection: ['Bending deflection $\\Delta$', 'mm'],
  twist: ['Twist $\\theta$', 'rad'],
  shear_stress: ['Shear stress $\\tau_{\\max}$', 'MPa'],
  inner_displacement: ['Inner radial displacement', 'mm'],
  hoop_stress: ['Hoop stress $\\sigma_\\theta$ at the inner radius', 'MPa'],
  end_displacement_at_50_mpa: ['End displacement at $1.25\\sigma_y$', 'mm'],
  limit_moment: ['Limit moment', 'N·mm'],
  limit_pressure: ['Limit pressure', 'MPa'],
  inner_displacement_at_0_9_limit: ['Inner displacement at $0.9\\,p_{\\text{lim}}$', 'mm'],
  tip_x: ['Tip position $x$', 'mm'],
  tip_z: ['Tip position $z$', 'mm'],
  stretch: ['Stretch at the full force', ''],
  shear_strain: ['Shear strain at the full force', ''],
  critical_load: ['Critical load', 'N'],
  frequency_1: ['First bending frequency $f_1$', 'Hz'],
  frequency_2: ['Second bending frequency $f_2$', 'Hz'],
  force: ['Force', 'N'],
  reaction_force: ['Reaction force $R$', 'N'],
  moment: ['Moment', 'N·mm'],
  end_rotation: ['End rotation', 'rad'],
  pressure: ['Pressure', 'MPa'],
  shear_force: ['Shear force', 'N'],
  coupling_shear_strain: ['Shear strain $\\gamma_{xz}$', ''],
  lateral_strain: ['Lateral strain $\\varepsilon_{yy}$', ''],
  axial_strain: ['Axial strain $\\varepsilon_{xx}$', ''],
  curvature: ['Curvature $\\kappa$', '1/mm'],
  contact_force: ['Contact force $R$', 'N'],
  upper_limit: ['Upper limit load $q_0$', 'N/mm'],
  lower_limit: ['Lower limit load $q_0$', 'N/mm'],
  apex_deflection: ['Apex deflection at the full load', 'mm'],
  q0: ['Load amplitude $q_0$', 'N/mm'],
}

export const label = (name: string) => {
  const [text, unit] = LABELS[name] ?? [name.replace(/_/g, ' '), '']
  return unit ? `${text} (${unit})` : text
}

/** The inline TeX of a parameter name, for example `nu_xy` gives `$\nu_{xy}$`. */
export const parameterText = (name: string) =>
  `$${name
    .replace(/^phi$/, 'varphi')
    .replace(/^[a-z]{2,}/, '\\$&')
    .replace(/^(\D+)(\d)$/, '$1_$2')
    .replace(/_(\w+)/, '_{$1}')}$`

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
    | 'vibration'
    | 'contact'
    | 'arch'
  description: string
  /** Display TeX, one formula for each line. */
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
      'A bar with a square section $a$. One end is on a sliding support. A force $P$ pulls the other end.',
    formula: ['\\delta = \\frac{PL}{EA}', '\\sigma = \\frac{P}{A}'],
    notes: [HOMOGENEOUS],
  },
  'LE-2': {
    shape: 'cantilever',
    description:
      'A cantilever with a square section $a$ and $L/a = 10$. The root is clamped. A shear force $P$ is on the tip face.',
    formula: [
      '\\delta = \\frac{PL^3}{3EI} + \\frac{PL}{\\kappa GA}, \\quad \\kappa = \\frac{5}{6}',
      '\\Delta = \\frac{P (L - m) d^2}{2EI}, \\quad m = 0.5L, \\quad d = 0.2L',
    ],
    notes: [
      '$\\delta$ is the mean deflection of the tip face. The clamped solid is stiffer than the shear term of $\\delta$. Each family converges to a value 0.7 % below $\\delta$. Thus $\\delta$ has no expected rate.',
      '$\\Delta$ is the deflection of the centroid line at $m$ from the chord between $m - d$ and $m + d$. It uses no displacement gradient. The 3 points are nodes of the hand-built meshes, and there $\\Delta$ is exact to the solver tolerance from $n = 2$. Thus $\\Delta$ has no expected rate.',
    ],
  },
  'LE-3': {
    shape: 'torsion',
    description:
      'A square shaft with the side $a$. One end is clamped. A moment $T$ is on the other end face.',
    formula: ['\\theta = \\frac{TL}{0.1406\\, G a^4}', '\\tau_{\\max} = \\frac{T}{0.208\\, a^3}'],
    notes: [
      'The reference is the Saint-Venant solution. $\\theta$ is the twist of a band at mid-length. $\\tau_{\\max}$ is at the middle of a side.',
    ],
  },
  'LE-4': {
    shape: 'sphere',
    description:
      'A thick hollow sphere with $b/a = 2$ and an internal pressure $p$. The model is 1/8 of the sphere with 3 symmetry planes.',
    formula: [
      'u(r) = \\frac{p a^3}{E (b^3 - a^3)} \\left( (1 - 2\\nu) r + \\frac{(1 + \\nu) b^3}{2r^2} \\right)',
      '\\sigma_\\theta(r) = \\frac{p a^3}{b^3 - a^3} \\left( 1 + \\frac{b^3}{2r^3} \\right)',
    ],
    notes: ['The reference is the Lamé solution at $r = a$.'],
  },
  'OR-1': {
    shape: 'bar',
    description:
      'The bar of LE-1 with the layered PLA material. The print direction $d$ is in the x-z plane at $\\varphi = 30^\\circ$ from the bar axis. The root face slides on $x = 0$. 2 root points stop the rigid body motion. A force $P$ pulls the other end.',
    formula: [
      '\\frac{1}{E_\\varphi} = \\frac{\\cos^4\\varphi}{E_z} + \\left( \\frac{1}{G_{xz}} - \\frac{2\\nu_z}{E_z} \\right) \\sin^2\\varphi \\cos^2\\varphi + \\frac{\\sin^4\\varphi}{E_{xy}}',
      '\\delta = \\frac{PL}{E_\\varphi A}, \\quad \\sigma = \\frac{P}{A}',
      '\\gamma_{xz} = \\sigma \\sin\\varphi \\cos\\varphi \\left( \\frac{2\\cos^2\\varphi\\, (1 + \\nu_z)}{E_z} - 2\\sin^2\\varphi \\left( \\frac{1}{E_{xy}} + \\frac{\\nu_z}{E_z} \\right) - \\frac{\\cos^2\\varphi - \\sin^2\\varphi}{G_{xz}} \\right)',
      '\\varepsilon_{yy} = -\\sigma \\left( \\frac{\\nu_z \\cos^2\\varphi}{E_z} + \\frac{\\nu_{xy} \\sin^2\\varphi}{E_{xy}} \\right)',
    ],
    notes: [
      HOMOGENEOUS,
      'The supports hold no strain. Thus the ends are free and the bar shears in the x-z plane. The reference is the compliance of the material, turned by $\\varphi$. $\\gamma_{xz}$ and $\\varepsilon_{yy}$ are at a point in the bar.',
    ],
  },
  'OR-2': {
    shape: 'torsion',
    description:
      'The shaft of LE-3 with the layered PLA material. The print direction $d$ is along $z$, across the shaft axis. One end is clamped. A moment $T$ is on the other end face.',
    formula: [
      '\\theta = \\frac{TL}{k_1 G_{xz} a^4}, \\quad \\tau_{xz} = \\frac{T}{k_2 a^3}',
      'k_1 = \\frac{1}{3} \\left( 1 - \\frac{192}{\\pi^5 r} \\sum \\frac{\\tanh(n\\pi r/2)}{n^5} \\right), \\quad n = 1, 3, 5, \\dots',
      'r = \\sqrt{\\frac{G_{xy}}{G_{xz}}}, \\quad G_{xy} = \\frac{E_{xy}}{2 (1 + \\nu_{xy})}',
    ],
    notes: [
      "The reference is the Saint-Venant solution of an orthotropic rectangular shaft. The scale $z' = rz$ gives the isotropic stress function equation with $G_{xz}$ on the rectangle $a \\times ra$. $\\theta$ is the twist of a band at mid-length. $\\tau_{xz}$ is at the middle of the side $y = a$.",
    ],
  },
  'WI-1': {
    shape: 'bar',
    description:
      'A bar with a square section $a$ and the app wall model: walls of thickness $t$ and an infill core with the density $r$. The walls are prisms of the filament material. The core has the infill modulus $E_c$. The root face slides on $x = 0$. 2 root points stop the rigid body motion. A force $P$ and a moment $M$ are on the other end face.',
    formula: [
      'c = a - 2t, \\quad E_c = E r^m',
      '\\varepsilon_{xx} = \\frac{P}{E (a^2 - c^2) + E_c c^2}',
      '\\kappa = \\frac{12 M}{E (a^4 - c^4) + E_c c^4}',
    ],
    notes: [
      'The walls and the core have the same $\\nu$. Thus plane sections stay plane, and the composite section gives the exact strain and curvature away from the ends. The values are on the centroid line between $x = 3L/8$ and $x = 5L/8$.',
      'The mesh is the app layer mesh: a wall layer of thickness $t$ and a core inside the infill solid of the app. The core tets get the infill material. At $n = 1$ and $n = 2$ the errors are below $10^{-3}$. At $n = 4$ and $n = 8$ they are approximately $10^{-2}$ for $\\varepsilon_{xx}$ and $2 \\times 10^{-3}$ to $5 \\times 10^{-3}$ for $\\kappa$. The error does not decrease with $h$. Thus the values have no expected rate.',
    ],
  },
  'PL-1': {
    shape: 'bar',
    description:
      'The bar of LE-1, loaded past yield. The material has the linear hardening $H = E/10$.',
    formula: [
      '\\sigma \\le \\sigma_y: \\quad \\delta = \\frac{\\sigma L}{E}',
      '\\sigma > \\sigma_y: \\quad \\delta = \\frac{\\sigma_y L}{E} + \\frac{(\\sigma - \\sigma_y) L}{E_t}, \\quad E_t = \\frac{EH}{E + H}',
    ],
    notes: [
      'The end displacement is at $\\sigma = 1.5\\sigma_y$ and at $\\sigma = 1.25\\sigma_y$.',
      'The solution is homogeneous. The errors are at the Newton tolerance of the plastic solve ($10^{-5}$).',
    ],
  },
  'PL-2': {
    shape: 'bending',
    description:
      'The bar of LE-2 in pure bending, loaded to collapse. The root is on a sliding support. The end traction is the plastic stress block $\\sigma_{xx} = \\pm 1.2\\sigma_y$, tension below the centroid. $H = 0$.',
    formula: ['M_p = \\frac{\\sigma_y a^3}{4}'],
    notes: [
      LIMIT,
      'The last step that converges ends at 0.8313 of the total load, which is $0.9975\\, M_p$. The end rotation is the slope of $u_x$ on the end face.',
    ],
  },
  'PL-3': {
    shape: 'sphere',
    description:
      'The sphere of LE-4, loaded to collapse. $H = 0$. The total load is $(0.9/0.7)\\, p_{\\text{lim}}$.',
    formula: [
      'p = 2\\sigma_y \\ln(c/a) + \\frac{2\\sigma_y}{3} \\left( 1 - \\frac{c^3}{b^3} \\right), \\quad c \\text{ is the plastic front}',
      'p_{\\text{lim}} = 2\\sigma_y \\ln(b/a)',
    ],
    notes: ['The reference is the Hill solution.', LIMIT],
  },
  'LR-1': {
    shape: 'elastica',
    description:
      'A slender cantilever with $L/a = 20$. The root slides on $x = 0$. A moment on the tip face bends the beam into a quarter circle. The moment turns with the face.',
    formula: [
      '\\text{Curvature } \\frac{1}{R} = \\frac{M}{EI}',
      '\\text{Tip: } x = R \\sin(L/R) - L, \\quad z = R \\left( 1 - \\cos(L/R) \\right)',
      '\\text{Quarter circle at } M = \\frac{\\pi EI}{2L}',
    ],
    notes: [
      'The tip position is relative to the root. The solid in bending shortens its centroid line by approximately $(a/R)^2/8$. Thus tip $x$ has an error floor of approximately $3 \\times 10^{-3}$ and tip $z$ of approximately $2 \\times 10^{-4}$. These values have no expected rate.',
    ],
  },
  'LS-1': {
    shape: 'stretch',
    description:
      'A cube block in uniaxial stretch to $\\lambda = 2$. Sliding supports are on 3 faces. The force at $\\lambda = 2$ is the load.',
    formula: [
      '\\text{Compressible neo-Hookean material}',
      '\\text{The lateral stretch comes from a scalar equation, then the force}',
    ],
    notes: [HOMOGENEOUS],
  },
  'LS-2': {
    shape: 'shear',
    description:
      'A cube block in simple shear to $\\gamma = 1$. The bottom face is clamped. The top face and the 2 z faces slide. Each $\\gamma$ of the curve has its own solve.',
    formula: ['\\sigma_{12} = \\mu\\gamma \\text{ for an isochoric shear}'],
    notes: [HOMOGENEOUS],
  },
  'BK-1': {
    shape: 'column',
    description:
      'A column with a rectangle section $b \\times 1.5b$ and $L/b = 20$. The base is clamped. An axial force is on the free end.',
    formula: [
      'P_E = \\frac{\\pi^2 EI}{4L^2}',
      'P = \\frac{P_E}{1 + P_E / (\\kappa GA)}, \\quad \\kappa = \\frac{5}{6}',
    ],
    notes: [
      'The value is the first eigenvalue of the linear buckling analysis. The clamped 3D column and the shear model differ by approximately $3 \\times 10^{-3}$. Thus the critical load has no expected rate.',
    ],
  },
  'MD-1': {
    shape: 'vibration',
    description:
      'A cantilever with a rectangle section $b \\times 1.5b$ and $L/b = 20$. The root is clamped. The part has no load. The check gives the lowest 3 natural frequencies.',
    formula: [
      'f_n = \\frac{\\beta_n^2}{2\\pi L^2} \\sqrt{\\frac{EI}{\\rho A}}, \\quad 1 + \\cos\\beta_n \\cosh\\beta_n = 0',
      '\\beta_1 = 1.8751, \\quad \\beta_2 = 4.6941',
    ],
    notes: [
      '$f_1$ and $f_2$ are the first and the third mode. They bend about the weak axis. The second mode bends about the strong axis.',
      'The Euler-Bernoulli beam has no shear deformation and no rotary inertia. At $L/b = 20$ they decrease $f_1$ by approximately 0.15 % and $f_2$ by approximately 1 %. Each family converges to these values below the reference. Thus the frequencies have no expected rate. The limit is 1 % for $f_1$ and $f_2$ on the first level.',
    ],
  },
  'CT-1': {
    shape: 'contact',
    description:
      '2 bars with a square section $a$ on the x axis, with a gap $g$ between them. The far end faces slide on $x = 0$ and $x = 2L + g$. The faces on $y = 0$ and $z = 0$ slide. A force $P$ on the end face of the first bar closes the gap. The app frictionless contact is between the 2 end faces at the gap.',
    formula: [
      'R = \\frac{1}{2} \\left( P - \\frac{gEA}{L} \\right)',
      '\\delta = \\frac{(P - R) L}{EA}, \\quad \\sigma = -\\frac{R}{A}',
    ],
    notes: [
      'The stress in each bar is homogeneous. $\\delta$ is the mean x displacement of the loaded face. $R$ is the sum of the forces of the active contact pairs. $\\sigma$ is $\\sigma_{xx}$ at the middle of the second bar, on the side face $z = 0$.',
      'On the TET10 and PENTA15 meshes the 2 contact faces have the same mesh, and the values are exact. The PYRA13 end faces are QUAD8 faces, and so are some Mix end faces from $n = 2$. For a uniform pressure on a QUAD8 face, the consistent nodal forces at the corners are negative. A contact pair cannot pull, so the corner pairs open, and the stress near the contact faces is not homogeneous. Thus these 2 families have an error of order $h$. On the Production meshes the 2 contact faces have different meshes. Thus the node-to-surface contact is not exact, but its error stays below $10^{-4}$.',
    ],
  },
  'DC-1': {
    shape: 'cantilever',
    description:
      'The LE-2 cantilever. A displacement item with Free other directions sets the deflection $\\delta$ of the tip face. $\\delta$ is the beam deflection under the force $P$.',
    formula: [
      'R = \\frac{\\delta}{\\frac{L^3}{3EI} + \\frac{L}{\\kappa GA}} = P, \\quad \\kappa = \\frac{5}{6}',
    ],
    notes: [
      '$R$ is the reaction force of the item along z. The set tip face cannot rotate and the clamped root is stiffer than the shear term of the beam formula. Thus $R$ is 0.7 % to 2.5 % above $P$ and has no expected rate. The limit is the LE-2 limit 5 %.',
    ],
  },
  'AL-1': {
    shape: 'arch',
    description:
      'A shallow arch with the shape $w_0 = \\frac{e}{2}(1 - \\cos kx)$, $k = 2\\pi/L$, and a rectangle section $b \\times h$. The 2 end faces are clamped. The load $q_0 \\cos kx$ for each length is on the top face. It pushes the middle down and the ends up. $e = 5r$, with the radius of gyration $r = h/\\sqrt{12}$. The solve follows the load path with arc-length control.',
    formula: [
      'Q = \\frac{2 q_0}{E I k^4 r}, \\quad \\bar e = \\frac{e}{r}, \\quad \\bar\\eta = \\frac{\\eta}{r}',
      'Q = \\bar e - \\bar\\eta + \\frac{\\bar\\eta (\\bar e^2 - \\bar\\eta^2)}{16}',
      '\\text{Limit points at } \\bar\\eta = \\pm\\sqrt{(\\bar e^2 - 16)/3}, \\quad \\text{apex deflection } e - \\eta',
    ],
    notes: [
      'The load has the shape of the first symmetric mode of the clamped arch. Thus the shallow-arch equation has an exact solution with this mode only. The method is the method of Fung and Kaplan (NACA TN 2840, 1952) for hinged arches. At $\\bar e = 5$ the antisymmetric buckling load is not reached. At the full load $Q = 2\\bar e$, the apex deflection is $2e$.',
      'The shallow beam has no shear deformation, and its sections are normal to the axis. The 3D solid has shear, and its end faces and mesh planes are vertical. Thus the 3D arch is softer. Each family gives limit loads 2 % to 2.3 % below the reference on the second level, and the error does not go down with the mesh size. The load steps also set the resolution of the limit loads to approximately 0.5 %. Thus the limit loads have no expected rate. The apex deflection error goes down with the mesh size. The limits are 5 % for the limit loads and 2 % for the apex deflection.',
    ],
  },
}
