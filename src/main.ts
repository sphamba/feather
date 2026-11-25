import init from '@wasm'
import { createApp } from 'vue'
import { createPinia } from 'pinia'
import App from './App.vue'
import './styles.css'

await init()

createApp(App).use(createPinia()).mount('#app')
