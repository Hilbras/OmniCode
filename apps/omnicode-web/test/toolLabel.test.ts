import { describe, expect, it } from 'vitest';

import type { Translator } from '../src/vendor/app-core/src/contracts';
import { toolLabel } from '../src/vendor/app-core/src/lib/toolText';
import enTools from '../src/vendor/app-i18n/src/locales/en/tools';

const keyTranslator = ((key: string) => key) as unknown as Translator;
const englishTranslator = ((key: string) => {
  const path = key.split('.').slice(1);
  let value: unknown = enTools;
  for (const part of path) {
    if (value === null || typeof value !== 'object') return key;
    value = (value as Record<string, unknown>)[part];
  }
  return typeof value === 'string' ? value : key;
}) as unknown as Translator;

describe('toolLabel', () => {
  it('uses the present-form label while a tool is running', () => {
    expect(toolLabel(keyTranslator, 'bash', '{"command":"ls"}', 'running')).toBe('tools.label.bash');
    expect(toolLabel(keyTranslator, 'write', '{"path":"a.ts"}', 'running')).toBe('tools.label.write');
  });

  it('uses the past-form label once the tool finished', () => {
    expect(toolLabel(keyTranslator, 'bash', '{"command":"ls"}', 'ok')).toBe('tools.label.bash_done');
    expect(toolLabel(keyTranslator, 'write', '{"path":"a.ts"}', 'ok')).toBe('tools.label.write_done');
    expect(toolLabel(keyTranslator, 'edit', '{"path":"a.ts"}', 'ok')).toBe('tools.label.edit_done');
    expect(toolLabel(keyTranslator, 'grep', '{"pattern":"x"}', 'ok')).toBe('tools.label.grep_done');
    expect(toolLabel(keyTranslator, 'glob', '{"pattern":"*.ts"}', 'ok')).toBe('tools.label.glob_done');
  });

  it('keeps labels without a verb unchanged', () => {
    expect(toolLabel(keyTranslator, 'read', '{"path":"a.ts"}', 'ok')).toBe('tools.label.read');
    expect(toolLabel(keyTranslator, 'todo', '{"todos":[]}', 'ok')).toBe('tools.label.todo');
    expect(toolLabel(keyTranslator, 'unmapped_tool', '{}', 'ok')).toBe('unmapped_tool');
  });

  it('reads the finished wording from the English locale', () => {
    expect(toolLabel(englishTranslator, 'bash', '{"command":"ls"}', 'ok')).toBe('Ran');
    expect(toolLabel(englishTranslator, 'write', '{"path":"a.ts"}', 'ok')).toBe('Wrote');
    expect(toolLabel(englishTranslator, 'edit', '{"path":"a.ts"}', 'ok')).toBe('Edited');
    expect(toolLabel(englishTranslator, 'croncreate', '{"recurring":false}', 'ok')).toBe(
      'Scheduled One-Shot Job',
    );
  });
});
