import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

import { app } from 'electron';

import { appIconPath } from './appPaths';

export const LINUX_DESKTOP_NAME = 'com.hilbras.omnicode';

const MARKER = 'X-OmniCode-Desktop=1';

function quoteExec(value: string): string {
  return `"${value.replaceAll('\\', '\\\\').replaceAll('"', '\\"')}"`;
}

function applicationsDir(): string {
  const dataHome = process.env['XDG_DATA_HOME'];
  return dataHome === undefined || dataHome === ''
    ? join(homedir(), '.local', 'share', 'applications')
    : join(dataHome, 'applications');
}

// A per-user entry shadows the deb-installed one, so an unpacked build must not
// rewrite it to its own path just because it happened to start once.
function systemEntryExists(): boolean {
  const configured = (process.env['XDG_DATA_DIRS'] ?? '').split(':').filter(Boolean);
  const roots = configured.length > 0 ? configured : ['/usr/local/share', '/usr/share'];
  return roots.some((root) => existsSync(join(root, 'applications', `${LINUX_DESKTOP_NAME}.desktop`)));
}

export function installLinuxDesktopEntry(): void {
  if (process.platform !== 'linux') return;
  try {
    const dir = applicationsDir();
    const file = join(dir, `${LINUX_DESKTOP_NAME}.desktop`);
    if (systemEntryExists()) {
      if (existsSync(file) && readFileSync(file, 'utf8').includes(MARKER)) rmSync(file);
      return;
    }
    mkdirSync(dir, { recursive: true });
    if (existsSync(file) && !readFileSync(file, 'utf8').includes(MARKER)) return;
    const exec = app.isPackaged
      ? quoteExec(process.execPath)
      : `${quoteExec(process.execPath)} ${quoteExec(app.getAppPath())}`;
    const content = [
      '[Desktop Entry]',
      'Type=Application',
      'Name=OmniCode',
      'Comment=OmniCode AI coding workbench',
      `Exec=${exec}`,
      `Icon=${appIconPath()}`,
      'Terminal=false',
      'Categories=Development;',
      `StartupWMClass=${LINUX_DESKTOP_NAME}`,
      MARKER,
      '',
    ].join('\n');
    writeFileSync(file, content, { encoding: 'utf8', mode: 0o644 });
  } catch {}
}
