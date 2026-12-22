import { createPinia } from 'pinia';
import { createApp } from 'vue';
import App from './App.vue';
import { createBackend, inTauri } from './backend';
import { provideBackend } from './backend/instance';
import { i18n } from './i18n';
import { platform } from './lib/platform';
import './styles/base.css';

if (inTauri) document.documentElement.classList.add('is-tauri');
// Only Windows draws Mica behind the window: elsewhere the page paints its own background.
if (platform === 'windows') document.documentElement.classList.add('is-windows');

provideBackend(await createBackend());

createApp(App).use(createPinia()).use(i18n).mount('#app');
