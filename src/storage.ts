import { DEFAULT_GPU, type GpuSettings } from './gpu'

export interface StudySummary {
  meta: string
  supports: string
  loads: string
  cause: string
  failed: boolean
  safety: number | null
}

export interface StudyRecord {
  id: string
  name: string
  date: number
  thumbnail: string
  summary: StudySummary
}

const LEGACY = 'current'
const OPEN = 'feather-open-study'
const CORES = 'feather-cores'
const GPU = 'feather-gpu'

function database() {
  return new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('feather', 2)
    request.addEventListener('upgradeneeded', () => {
      for (const name of ['studies', 'files'])
        if (!request.result.objectStoreNames.contains(name)) request.result.createObjectStore(name)
    })
    request.addEventListener('success', () => resolve(request.result))
    request.addEventListener('error', () => reject(request.error))
  })
}

async function run<T>(
  mode: IDBTransactionMode,
  action: (studies: IDBObjectStore, files: IDBObjectStore) => IDBRequest<T> | void,
) {
  const db = await database()
  try {
    return await new Promise<T | undefined>((resolve, reject) => {
      const transaction = db.transaction(['studies', 'files'], mode)
      const request = action(transaction.objectStore('studies'), transaction.objectStore('files'))
      transaction.addEventListener('complete', () => resolve(request?.result))
      transaction.addEventListener('error', () => reject(transaction.error))
      transaction.addEventListener('abort', () => reject(transaction.error))
    })
  } finally {
    db.close()
  }
}

/** The single record of the first storage version, before the list of studies. */
export const loadLegacyStudy = () => run<Uint8Array>('readonly', (studies) => studies.get(LEGACY))

export const listStudies = async () =>
  ((await run<unknown[]>('readonly', (studies) => studies.getAll())) ?? []).filter(
    (record): record is StudyRecord => typeof (record as StudyRecord).id === 'string',
  )

export const loadStudy = (id: string) => run<Uint8Array>('readonly', (_, files) => files.get(id))

/** Writes the record, and the bytes if given, in one transaction. `legacy` also deletes the old single record. */
export const saveStudy = (record: StudyRecord, bytes?: Uint8Array, legacy = false) =>
  run('readwrite', (studies, files) => {
    studies.put(record, record.id)
    if (bytes) files.put(bytes, record.id)
    if (legacy) studies.delete(LEGACY)
  })

export const removeStudy = (id: string) =>
  run('readwrite', (studies, files) => {
    studies.delete(id)
    files.delete(id)
  })

export const openStudyId = () => localStorage.getItem(OPEN)
export const setOpenStudyId = (id: string | null) =>
  id === null ? localStorage.removeItem(OPEN) : localStorage.setItem(OPEN, id)

export const storedCores = () => Number(localStorage.getItem(CORES)) || undefined
export const setStoredCores = (cores: number) => localStorage.setItem(CORES, String(cores))

export function storedGpu(): GpuSettings {
  try {
    const { enabled, tangent, solver } = JSON.parse(localStorage.getItem(GPU) ?? '{}')
    return {
      enabled: enabled === true,
      tangent: ['cpu', 'f32', 'mixed'].includes(tangent) ? tangent : 'auto',
      solver: ['cpu', 'mixed', 'f32'].includes(solver) ? solver : 'auto',
    }
  } catch {
    return { ...DEFAULT_GPU }
  }
}
export const setStoredGpu = (settings: GpuSettings) =>
  localStorage.setItem(GPU, JSON.stringify(settings))
