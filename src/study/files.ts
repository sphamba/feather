import { onMounted, onUnmounted, ref } from 'vue'
import type { useProjectStore } from '@/stores/project'
import exampleUrl from '../../assets/simple_bracket.fea?url'
import bracketUrl from '../../assets/bracket.stl?url'

type Project = ReturnType<typeof useProjectStore>

export function useOnline() {
  const online = ref(navigator.onLine)
  const update = () => (online.value = navigator.onLine)
  onMounted(() => {
    addEventListener('online', update)
    addEventListener('offline', update)
  })
  onUnmounted(() => {
    removeEventListener('online', update)
    removeEventListener('offline', update)
  })
  return online
}

export async function openExample(p: Project, url = exampleUrl, name = 'simple_bracket.fea') {
  const res = await fetch(url)
  await p.importFile(new File([await res.arrayBuffer()], name))
}

export const openBracket = (p: Project) => openExample(p, bracketUrl, 'bracket.stl')

export function pickFile(p: Project, e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (file) void p.importFile(file)
}

export function download(name: string, data: BlobPart, type: string, extension: string) {
  const link = document.createElement('a')
  link.href = URL.createObjectURL(new Blob([data], { type }))
  link.download = `${name.replace(/\.stl$/i, '')}.${extension}`
  link.click()
  setTimeout(() => URL.revokeObjectURL(link.href))
}

export function sizeText(bytes: number) {
  const i = Math.min(3, Math.floor(Math.log10(Math.max(bytes, 1)) / 3))
  return `${(bytes / 1000 ** i).toLocaleString('en', { maximumFractionDigits: 1 })} ${['B', 'KB', 'MB', 'GB'][i]}`
}

/** The browser storage of the app and the quota of the browser, approximate, or '' when the browser does not give them. */
export async function storageUse() {
  const estimate = await navigator.storage?.estimate?.().catch(() => undefined)
  return estimate?.quota ? `${sizeText(estimate.usage ?? 0)} of ${sizeText(estimate.quota)}` : ''
}

export async function downloadStudy(p: Project) {
  const bytes = await p.exportStudy()
  if (bytes)
    download(
      p.studies.find((study) => study.id === p.studyId)?.name ?? p.part!.name,
      bytes as Uint8Array<ArrayBuffer>,
      'application/zip',
      'fea',
    )
}
