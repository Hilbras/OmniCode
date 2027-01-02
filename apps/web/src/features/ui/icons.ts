// Small inline SVG icon set (WEB-05): avoids an icon font/CDN dependency.

export type IconName =
  | 'chat'
  | 'terminal'
  | 'tasks'
  | 'clock'
  | 'files'
  | 'diff'
  | 'history'
  | 'search'
  | 'usage'
  | 'mcp'
  | 'skill'
  | 'plugin'
  | 'memory'
  | 'message'
  | 'target'
  | 'bug'
  | 'globe'
  | 'settings'
  | 'plus'
  | 'x'
  | 'chevron-down'
  | 'chevron-right'
  | 'chevron-left'
  | 'chevron-up'
  | 'pin'
  | 'archive'
  | 'folder'
  | 'copy'
  | 'trash'
  | 'edit'
  | 'check'
  | 'alert'
  | 'refresh'
  | 'send'
  | 'stop'
  | 'paperclip'
  | 'sparkles'
  | 'menu'
  | 'sun'
  | 'moon'
  | 'panel-right'
  | 'panel-bottom'
  | 'user'
  | 'download'
  | 'play'
  | 'pause'
  | 'more'
  | 'external'
  | 'command'
  | 'lock'
  | 'info'
  | 'code'
  | 'bot'
  | 'wrench'
  | 'layers'
  | 'book'
  | 'undo'
  | 'fork'
  | 'circle'
  | 'dot';

const PATHS: Record<IconName, string> = {
  chat: 'M4 5h16v10H9l-5 4V5Z',
  terminal: 'M4 5h16v14H4z M8 9l3 3-3 3 M13 15h4',
  tasks: 'M5 6h14 M5 12h14 M5 18h14',
  clock: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Z M12 7v5l3 2',
  files: 'M4 6h6l2 2h8v10H4V6Z',
  diff: 'M6 4v16 M18 4v16 M9 8h6 M9 12h6 M9 16h4',
  history: 'M4 12a8 8 0 1 0 2.3-5.7 M4 4v4h4 M12 8v4l3 2',
  search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14Z M20 20l-4-4',
  usage: 'M5 19V9 M10 19V5 M15 19v-7 M20 19V8',
  mcp: 'M9 4v4 M15 4v4 M6 8h12v5a6 6 0 0 1-12 0V8Z',
  skill: 'M12 3l2.5 6H21l-5 3.8 2 6.2-6-3.8L6 19l2-6.2L3 9h6.5L12 3Z',
  plugin: 'M9 3v5 M15 3v5 M7 8h10v4a5 5 0 0 1-10 0V8Z M12 17v4',
  memory: 'M12 4a5 5 0 0 0-5 5v6a3 3 0 0 0 6 0V9H8 M12 4a5 5 0 0 1 5 5v6a3 3 0 0 1-6 0',
  message: 'M4 5h16v11H9l-5 4V5Z',
  target: 'M12 3v4 M12 17v4 M3 12h4 M17 12h4 M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10Z',
  bug: 'M8 8h8v7a4 4 0 0 1-8 0V8Z M9 4l1 3 M15 4l-1 3 M4 11h4 M16 11h4 M4 17h4 M16 17h4',
  globe: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Z M3 12h18 M12 3c3 3 3 15 0 18 M12 3c-3 3-3 15 0 18',
  settings:
    'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Z M4 12h2 M18 12h2 M12 4v2 M12 18v2 M6 6l1.5 1.5 M16.5 16.5L18 18 M18 6l-1.5 1.5 M7.5 16.5L6 18',
  plus: 'M12 5v14 M5 12h14',
  x: 'M6 6l12 12 M18 6L6 18',
  'chevron-down': 'M6 9l6 6 6-6',
  'chevron-right': 'M9 6l6 6-6 6',
  'chevron-left': 'M15 6l-6 6 6 6',
  'chevron-up': 'M6 15l6-6 6 6',
  pin: 'M9 4h6l1 6 3 2H5l3-2 1-6Z M12 12v8',
  archive: 'M4 5h16v4H4z M6 9v10h12V9 M10 13h4',
  folder: 'M4 6h6l2 2h8v10H4V6Z',
  copy: 'M8 8h10v12H8z M6 16H4V4h12v2',
  trash: 'M5 7h14 M9 7V4h6v3 M7 7l1 13h8l1-13',
  edit: 'M4 20h4L19 9l-4-4L4 16v4Z M13 7l4 4',
  check: 'M5 12l4 4L19 6',
  alert: 'M12 4l9 16H3L12 4Z M12 10v4 M12 17h.01',
  refresh: 'M20 11a8 8 0 0 0-14-5L4 8 M4 4v4h4 M4 13a8 8 0 0 0 14 5l2-2 M20 20v-4h-4',
  send: 'M4 12l16-8-6 16-3-6-7-2Z',
  stop: 'M6 6h12v12H6z',
  paperclip: 'M8 12l6-6a3 3 0 0 1 4 4l-8 8a5 5 0 0 1-7-7l8-8',
  sparkles:
    'M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8L12 3Z M19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8L19 16Z',
  menu: 'M4 7h16 M4 12h16 M4 17h16',
  sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8Z M12 2v2 M12 20v2 M2 12h2 M20 12h2 M5 5l1.5 1.5 M17.5 17.5L19 19 M19 5l-1.5 1.5 M6.5 17.5L5 19',
  moon: 'M20 14a8 8 0 1 1-10-10 7 7 0 0 0 10 10Z',
  'panel-right': 'M4 5h16v14H4z M15 5v14',
  'panel-bottom': 'M4 5h16v14H4z M4 15h16',
  user: 'M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8Z M4 21a8 8 0 0 1 16 0',
  download: 'M12 4v11 M7 11l5 5 5-5 M5 20h14',
  play: 'M7 5l12 7-12 7V5Z',
  pause: 'M7 5h4v14H7z M13 5h4v14h-4z',
  more: 'M5 12h.01 M12 12h.01 M19 12h.01',
  external: 'M14 4h6v6 M20 4l-9 9 M18 14v6H4V6h6',
  command: 'M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6Z',
  lock: 'M6 11h12v9H6z M8 11V8a4 4 0 0 1 8 0v3',
  info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Z M12 11v5 M12 8h.01',
  code: 'M8 8l-4 4 4 4 M16 8l4 4-4 4 M13 5l-2 14',
  bot: 'M6 8h12v10H6z M9 12h.01 M15 12h.01 M12 4v4 M4 11v4 M20 11v4',
  wrench: 'M14 6a4 4 0 0 0-5 5L4 16l4 4 5-5a4 4 0 0 0 5-5l-3 3-3-3 2-4Z',
  layers: 'M12 3l9 5-9 5-9-5 9-5Z M3 13l9 5 9-5 M3 17l9 5 9-5',
  book: 'M4 5h7a2 2 0 0 1 2 2v12a2 2 0 0 0-2-2H4V5Z M20 5h-7a2 2 0 0 0-2 2v12a2 2 0 0 1 2-2h7V5Z',
  undo: 'M9 7L4 12l5 5 M4 12h10a6 6 0 0 1 0 12h-2',
  fork: 'M6 4v6a4 4 0 0 0 4 4h8 M15 11l3 3-3 3 M6 16v4',
  circle: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16Z',
  dot: 'M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4Z',
};

export function iconPath(name: IconName): string {
  return PATHS[name] ?? PATHS.circle;
}
