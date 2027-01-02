// Slash command suggestions for the composer menu (WEB-12).

export const SLASH_COMMANDS: { name: string; usage: string }[] = [
  { name: 'compact', usage: '/compact [instruction]' },
  { name: 'btw', usage: '/btw <question>' },
  { name: 'goal', usage: '/goal [replace] <objective>' },
  { name: 'model', usage: '/model <alias>' },
  { name: 'plan', usage: '/plan' },
  { name: 'permissions', usage: '/permissions manual|auto|yolo' },
  { name: 'new', usage: '/new' },
  { name: 'fork', usage: '/fork' },
  { name: 'undo', usage: '/undo' },
  { name: 'help', usage: '/help' },
];
