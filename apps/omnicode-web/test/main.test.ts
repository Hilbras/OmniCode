import { createSSRApp } from 'vue';
import { renderToString } from '@vue/server-renderer';
import { describe, expect, it } from 'vitest';
import { WebApp } from '../src/main';

describe('web app wiring', () => {
  it('renders the maintained app-ui component through the app entry', async () => {
    const html = await renderToString(createSSRApp(WebApp));

    expect(html).toContain('class="omnicode-web"');
    expect(html).toContain('ui-button');
    expect(html).toContain('OmniCode');
  });
});
