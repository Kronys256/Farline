import { createPinia } from 'pinia';
import { createApp } from 'vue';
import App from './App.vue';
import { createBackend, inTauri } from './backend';
import { provideBackend } from './backend/instance';
import { i18n } from './i18n';
import './styles/base.css';

if (inTauri) document.documentElement.classList.add('is-tauri');

provideBackend(await createBackend());

createApp(App).use(createPinia()).use(i18n).mount('#app');
