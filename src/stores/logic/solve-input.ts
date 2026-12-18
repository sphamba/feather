import type { PartMesh, SolveInput } from '@/engine/core'
import { usageToPart, type Rotation } from '@/model/orientation'
import { surfaceNormal } from '@/viewer/overlay/load-region'
import { loadResultant, UNITS } from '@/viewer/overlay/symbols'
import type { MaterialValues } from './material'
import type { Load, Support, SupportKind, SupportTarget } from './supports'
import type { Unit } from '@/stores/use-part'

export function makeSolveInput(
  supports: Support[],
  loads: Load[],
  rotation: Rotation,
  unit: Unit,
  values: MaterialValues,
  printDirection: number[] | null,
  selfWeight: boolean,
  wallThickness: number,
  infill: number,
  largeRotation: boolean,
  largeStrain: boolean,
  plasticity: boolean,
  arcLength: boolean,
  plasticUnload: boolean,
  baseVertices = Infinity,
  points: number[] = [],
  mesh: PartMesh | null = null,
): SolveInput & { loadItems: number[]; supportIds: number[] } {
  const isPoint = (type: SupportTarget['type'], id: number) =>
    type === 'vertex' && id >= baseVertices
  const rawPointAt = (id: number) =>
    points.slice((id - baseVertices) * 3, (id - baseVertices) * 3 + 3)
  const pointAt = (id: number) => rawPointAt(id).map((v) => v * UNITS[unit])
  const supportsOf = (kind: SupportKind, type: SupportTarget['type']) =>
    supports.filter((support) => support.kind === kind && support.target.type === type)
  const supportIds = (kind: SupportKind, type: SupportTarget['type']) =>
    supportsOf(kind, type).flatMap((support) => support.target.ids)
  const reacting = supports.filter((support) => support.kind !== 'contact')
  const itemsOf = (kind: SupportKind, type: SupportTarget['type'], keep = (_id: number) => true) =>
    supportsOf(kind, type).flatMap((support) =>
      support.target.ids.filter(keep).map(() => reacting.indexOf(support)),
    )
  const radiusOf = (support: Support) => (support.radius ?? 0) * UNITS[unit]
  const surfacePoints = (kind: SupportKind) =>
    new Float64Array(
      supportsOf(kind, 'vertex').flatMap((support) =>
        support.target.ids.flatMap((id) => [
          ...pointAt(id),
          ...(mesh ? surfaceNormal(mesh, rawPointAt(id)) : [0, 0, 1]),
          radiusOf(support),
        ]),
      ),
    )
  const fixedRadii = [
    ...supportsOf('fixed', 'edge').flatMap((s) => s.target.ids.map(() => radiusOf(s))),
    ...[false, true].flatMap((points) =>
      supportsOf('fixed', 'vertex').flatMap((s) =>
        s.target.ids.filter((id) => isPoint('vertex', id) === points).map(() => radiusOf(s)),
      ),
    ),
  ]
  const loadIds: number[] = []
  const loadOffsets: number[] = []
  const loadValues: number[] = []
  const loadItems: number[] = []
  const pushLoad = (item: number, ids: number[], values: number[]) => {
    loadItems.push(item)
    loadOffsets.push(loadIds.length)
    loadIds.push(...ids)
    loadValues.push(...values)
  }
  const displacements: number[] = []
  for (const load of loads) {
    const { type, ids } = load.target
    if (load.kind === 'displacement') {
      const own = ids.filter((id) => !isPoint(type, id))
      const list = (of: SupportTarget['type']) => (type === of ? [own.length, ...own] : [0])
      const picked = ids.filter((id) => isPoint(type, id))
      displacements.push(
        ...list('face'),
        ...list('edge'),
        ...list('vertex'),
        picked.length,
        ...picked.flatMap(pointAt),
        (load.radius ?? 0) * UNITS[unit],
        ...usageToPart(load.vector, rotation),
        +(load.others === 'fixed'),
      )
      continue
    }
    if (load.kind === 'pressure') {
      const pressure =
        load.value * (load.unit === 'kPa' ? 0.001 : 1) * (load.sense === 'push' ? -1 : 1)
      pushLoad(load.id, ids, [0, pressure, 0, 0])
      continue
    }
    const resultant = loadResultant(load, null, rotation, unit)
    if (type === 'face') {
      pushLoad(load.id, ids, [1, ...resultant])
      continue
    }
    const radius = (load.radius ?? 0) * UNITS[unit]
    const share = (count: number) => resultant.map((value) => (value * count) / ids.length)
    const own = ids.filter((id) => !isPoint(type, id))
    if (own.length) pushLoad(load.id, own, [type === 'edge' ? 2 : 3, ...share(own.length), radius])
    for (const id of ids.filter((id) => isPoint(type, id)))
      pushLoad(load.id, [], [4, ...share(1), radius, ...pointAt(id)])
  }
  const fixedVertices = supportIds('fixed', 'vertex')
  return {
    material: new Float64Array([
      values.E,
      values.nu,
      values.density * 1e-12,
      values.yield,
      values.hardening,
      values.infillExponent,
      values.infillModulusExponent,
    ]),
    gravity: new Float64Array(selfWeight ? usageToPart([0, 0, -9810], rotation) : [0, 0, 0]),
    scale: UNITS[unit],
    fixedFaces: new Uint32Array(supportIds('fixed', 'face')),
    fixedEdges: new Uint32Array(supportIds('fixed', 'edge')),
    fixedVertices: new Uint32Array(fixedVertices.filter((id) => !isPoint('vertex', id))),
    fixedPoints: new Float64Array(
      fixedVertices.filter((id) => isPoint('vertex', id)).flatMap(pointAt),
    ),
    restsOnFaces: new Uint32Array(supportIds('rests', 'face')),
    liftFaces: new Uint32Array(supportIds('lift', 'face')),
    fixedRadii: new Float64Array(fixedRadii.some((radius) => radius > 0) ? fixedRadii : []),
    restPoints: surfacePoints('rests'),
    liftPoints: surfacePoints('lift'),
    supportItems: new Uint32Array([
      ...itemsOf('fixed', 'face'),
      ...itemsOf('fixed', 'edge'),
      ...itemsOf('fixed', 'vertex', (id) => !isPoint('vertex', id)),
      ...itemsOf('fixed', 'vertex', (id) => isPoint('vertex', id)),
      ...itemsOf('rests', 'face'),
      ...itemsOf('lift', 'face'),
      ...itemsOf('rests', 'vertex'),
      ...itemsOf('lift', 'vertex'),
    ]),
    supportIds: reacting.map((support) => support.id),
    contacts: new Uint32Array(
      supports
        .filter((support) => support.kind === 'contact')
        .flatMap(({ target, bFaces = [] }) => [
          ['face', 'edge', 'vertex'].indexOf(target.type),
          target.ids.length,
          ...target.ids,
          bFaces.length,
          ...bFaces,
        ]),
    ),
    loadIds: new Uint32Array(loadIds),
    loadOffsets: new Uint32Array(loadOffsets),
    loadValues: new Float64Array(loadValues),
    loadItems,
    ...(displacements.length && { displacements: new Float64Array(displacements) }),
    wallThickness,
    infill,
    largeRotation: largeRotation || largeStrain || arcLength,
    largeStrain,
    plasticity,
    ...(arcLength && { arcLength }),
    ...(!plasticUnload && { plasticUnload }),
    ...(printDirection && {
      layered: new Float64Array([values.Ez, values.nuZ, values.Gxz, ...printDirection]),
    }),
  }
}
