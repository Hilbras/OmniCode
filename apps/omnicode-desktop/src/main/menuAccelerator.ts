export const MENU_SHORTCUT_ACTION_IDS = [
  'openSettings',
  'newSession',
  'closeSessionView',
  'openFolder',
  'toggleTerminal',
] as const;

export type MenuShortcutActionId = (typeof MENU_SHORTCUT_ACTION_IDS)[number];

export type MenuShortcutBindings = Partial<Record<MenuShortcutActionId, string | null>>;

const MENU_SHORTCUT_ACTION_ID_SET: ReadonlySet<string> = new Set(MENU_SHORTCUT_ACTION_IDS);

const MODIFIER_BY_TOKEN: Readonly<Record<string, 'ctrl' | 'alt' | 'shift' | 'mod'>> = {
  ctrl: 'ctrl',
  alt: 'alt',
  shift: 'shift',
  mod: 'mod',
};

const NAMED_KEYS: Readonly<Record<string, string>> = {
  space: 'Space',
  tab: 'Tab',
  enter: 'Enter',
  escape: 'Escape',
  backspace: 'Backspace',
  delete: 'Delete',
  insert: 'Insert',
  home: 'Home',
  end: 'End',
  pageup: 'PageUp',
  pagedown: 'PageDown',
  arrowup: 'Up',
  arrowdown: 'Down',
  arrowleft: 'Left',
  arrowright: 'Right',
};

const PUNCTUATION_KEYS: ReadonlySet<string> = new Set([
  ',',
  '.',
  '/',
  '\\',
  ';',
  "'",
  '[',
  ']',
  '-',
  '=',
  '`',
]);

function keyCode(token: string): string | undefined {
  const named = NAMED_KEYS[token];
  if (named !== undefined) return named;
  if (/^[a-z]$/.test(token)) return token.toUpperCase();
  if (/^[0-9]$/.test(token)) return token;
  return PUNCTUATION_KEYS.has(token) ? token : undefined;
}

export function toElectronAccelerator(binding: string): string | undefined {
  const modifiers = { ctrl: false, alt: false, shift: false, mod: false };
  let key: string | undefined;

  for (const raw of binding.split('+')) {
    const token = raw.toLowerCase();
    if (token === '') return undefined;

    const modifier = MODIFIER_BY_TOKEN[token];
    if (modifier !== undefined) {
      if (modifiers[modifier]) return undefined;
      modifiers[modifier] = true;
      continue;
    }

    if (key !== undefined) return undefined;
    key = keyCode(token);
    if (key === undefined) return undefined;
  }

  if (key === undefined) return undefined;

  const parts: string[] = [];
  if (modifiers.ctrl) parts.push('Ctrl');
  if (modifiers.alt) parts.push('Alt');
  if (modifiers.shift) parts.push('Shift');
  if (modifiers.mod) parts.push('CmdOrCtrl');
  parts.push(key);
  return parts.join('+');
}

export function resolveMenuAccelerator(
  binding: string | null | undefined,
  fallback: string,
): string | undefined {
  if (binding === undefined) return fallback;
  if (binding === null) return undefined;
  return toElectronAccelerator(binding);
}

function isMenuShortcutActionId(value: string): value is MenuShortcutActionId {
  return MENU_SHORTCUT_ACTION_ID_SET.has(value);
}

export function parseMenuShortcutBindings(raw: unknown): MenuShortcutBindings | null {
  if (raw === null || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const parsed: MenuShortcutBindings = {};
  for (const [actionId, value] of Object.entries(raw)) {
    if (!isMenuShortcutActionId(actionId)) return null;
    if (value !== null && typeof value !== 'string') return null;
    parsed[actionId] = value;
  }
  return parsed;
}
