const ICON_PATHS = ['/brand/omnicode.svg', '/brand/omnicode.png'] as const;

export function installBrandFavicon(): void {
  if (typeof document === 'undefined') return;
  try {
    for (const link of document.querySelectorAll<HTMLLinkElement>('link[rel~="icon"]')) {
      link.remove();
    }
    const stamp = Date.now().toString(36);
    for (const path of ICON_PATHS) {
      const link = document.createElement('link');
      link.rel = 'icon';
      link.type = path.endsWith('.svg') ? 'image/svg+xml' : 'image/png';
      link.href = `${path}?v=${stamp}`;
      if (path.endsWith('.svg')) link.sizes = 'any';
      document.head.appendChild(link);
    }
    console.info('[favicon] using', ICON_PATHS.join(' , '), 'v=' + stamp);
  } catch {
  }
}
