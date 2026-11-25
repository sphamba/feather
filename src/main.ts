import init from '@wasm'
import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import router from './router'

await init()

createApp(App).use(createPinia()).use(router).mount('#app')
