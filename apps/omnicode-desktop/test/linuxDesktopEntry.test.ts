import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('electron', () => ({
  app: { isPackaged: true, getAppPath: () => '/app' },
}));

import { installLinuxDesktopEntry, LINUX_DESKTOP_NAME } from '../src/main/linuxDesktopEntry';

const ENTRY = `${LINUX_DESKTOP_NAME}.desktop`;

let dataHome = '';
let systemRoot = '';

function applicationsDir(root: string): string {
  return join(root, 'applications');
}

beforeAll(() => {
  Object.defineProperty(process, 'resourcesPath', { value: '/res', configurable: true });
});

beforeEach(() => {
  dataHome = mkdtempSync(join(tmpdir(), 'omnicode-entry-home-'));
  systemRoot = mkdtempSync(join(tmpdir(), 'omnicode-entry-system-'));
  vi.stubEnv('XDG_DATA_HOME', dataHome);
  vi.stubEnv('XDG_DATA_DIRS', systemRoot);
});

afterEach(() => {
  vi.unstubAllEnvs();
  rmSync(dataHome, { recursive: true, force: true });
  rmSync(systemRoot, { recursive: true, force: true });
});

afterAll(() => {
  Reflect.deleteProperty(process, 'resourcesPath');
});

describe('installLinuxDesktopEntry', () => {
  it('creates a per-user entry when no system entry exists', () => {
    installLinuxDesktopEntry();

    const file = join(applicationsDir(dataHome), ENTRY);
    const content = readFileSync(file, 'utf8');
    expect(content).toContain(`Exec="${process.execPath}"`);
    expect(content).toContain('Icon=/res/icon.png');
    expect(content).toContain(`StartupWMClass=${LINUX_DESKTOP_NAME}`);
    expect(content).toContain('X-OmniCode-Desktop=1');
  });

  it('removes its own entry when a system entry exists so the installed app wins', () => {
    const userFile = join(applicationsDir(dataHome), ENTRY);
    mkdirSync(applicationsDir(dataHome), { recursive: true });
    writeFileSync(userFile, '[Desktop Entry]\nX-OmniCode-Desktop=1\n');
    mkdirSync(applicationsDir(systemRoot), { recursive: true });
    writeFileSync(join(applicationsDir(systemRoot), ENTRY), '[Desktop Entry]\n');

    installLinuxDesktopEntry();

    expect(existsSync(userFile)).toBe(false);
  });

  it('leaves an entry it does not own untouched', () => {
    const userFile = join(applicationsDir(dataHome), ENTRY);
    mkdirSync(applicationsDir(dataHome), { recursive: true });
    writeFileSync(userFile, '[Desktop Entry]\nExec=/custom/omnicode\n');
    mkdirSync(applicationsDir(systemRoot), { recursive: true });
    writeFileSync(join(applicationsDir(systemRoot), ENTRY), '[Desktop Entry]\n');

    installLinuxDesktopEntry();

    expect(readFileSync(userFile, 'utf8')).toContain('Exec=/custom/omnicode');
  });
});
