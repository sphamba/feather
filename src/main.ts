import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import { askConfirm } from './ui/dialog'
import { openStudyId } from './study/storage'
import { useProjectStore } from './stores/project'
import './styles.css'

let startupFailed = false

const reportStartupError = (error: unknown) => {
  startupFailed = true
  console.error('FEAther startup failed', error)
  const message = error instanceof Error ? error.message : String(error)
  window.dispatchEvent(new CustomEvent('feather-startup-error', { detail: message }))
}

try {
  const app = createApp(App).use(createPinia())
  const restored = useProjectStore().restoreStudy()
  void (
    openStudyId()
      ? Promise.all([
          restored,
          import('./components/view/ViewPort.vue'),
          import('./components/app/StepSection.vue'),
        ])
      : Promise.resolve()
  )
    .then(() => {
      app.config.errorHandler = reportStartupError
      app.mount('#app')
      app.config.errorHandler = undefined
      if (!startupFailed) document.getElementById('app-loading')?.remove()
    })
    .catch(reportStartupError)
} catch (error) {
  reportStartupError(error)
}

if (import.meta.env.PROD && 'serviceWorker' in navigator) {
  const sw = navigator.serviceWorker
  let updating = false
  sw.addEventListener('controllerchange', () => {
    if (updating || !crossOriginIsolated) location.reload()
  })
  const offerUpdate = async (worker: ServiceWorker) => {
    updating = await askConfirm({
      title: 'Update available',
      text: 'A new version of FEAther is available. When you reload, FEAther keeps the current study, but a mesh or solve that runs now stops.',
      confirm: 'Reload',
      cancel: 'Later',
    })
    if (updating) worker.postMessage('skipWaiting', { transfer: [] })
  }
  sw.register(`${import.meta.env.BASE_URL}sw.js`).then((reg) => {
    if (reg.active && !sw.controller && !crossOriginIsolated) location.reload()
    if (reg.waiting && sw.controller) void offerUpdate(reg.waiting)
    reg.addEventListener('updatefound', () => {
      const worker = reg.installing
      worker?.addEventListener('statechange', () => {
        if (worker.state === 'installed' && sw.controller) void offerUpdate(worker)
      })
    })
  }, console.error)
}
