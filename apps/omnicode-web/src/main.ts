import { createApp, defineComponent, h } from 'vue';
import { Button } from '@hilbras/app-ui';
import '@hilbras/app-ui/style.css';

export const WebApp = defineComponent({
  render: () => h('main', { class: 'omnicode-web' }, [h(Button, () => 'OmniCode')]),
});

export function createWebApp() {
  return createApp(WebApp);
}

if (typeof document !== 'undefined') {
  const root = document.querySelector('#root');
  if (root === null) throw new Error('#root not found');
  createWebApp().mount(root);
}
