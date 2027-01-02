import '@fontsource-variable/schibsted-grotesk';
import '@fontsource-variable/jetbrains-mono';
import { createPinia } from 'pinia';
import { createApp } from 'vue';
import App from './App.vue';
import { initLocale } from './i18n';
import { useUiStore } from './stores/ui';
import './style.css';

const pinia = createPinia();
const app = createApp(App).use(pinia);
useUiStore(pinia).initTheme();
initLocale();
app.mount('#app');
