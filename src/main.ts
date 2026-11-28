import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import './styles.css'

let startupFailed = false

const reportStartupError = (error: unknown) => {
  startupFailed = true
  console.error('Feather startup failed', error)
  const message = error instanceof Error ? error.message : String(error)
  window.dispatchEvent(new CustomEvent('feather-startup-error', { detail: message }))
}

try {
  const app = createApp(App).use(createPinia())
  app.config.errorHandler = reportStartupError
  app.mount('#app')
  app.config.errorHandler = undefined
  if (!startupFailed) document.getElementById('app-loading')?.remove()
} catch (error) {
  reportStartupError(error)
}
