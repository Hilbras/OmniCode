import { describe, expect, it } from 'vitest';

import {
  SRC_ROOT,
  checkSource,
  checkTree,
  loadBaseline,
  partitionViolations,
} from '../../scripts/check-import-boundaries.mjs';

const at = (domain: string, file: string): string => `${SRC_ROOT}/${domain}/${file}`;
const atHuman = (sub: string, file: string): string => `${SRC_ROOT}/human/${sub}/${file}`;
const atAdapter = (sub: string, file: string): string => `${SRC_ROOT}/llm-adapter/${sub}/${file}`;
const atFeature = (feature: string, file: string): string =>
  `${SRC_ROOT}/features/${feature}/${file}`;

const KOSONG_IMPORT = ['#', 'kosong', 'contract', 'message'].join('/');
const KOSONG_SELF_IMPORT = ['@hilbras/omnicode-core', 'kosong', 'contract', 'message'].join('/');

describe('check-import-boundaries', () => {
  it('flags a literal #/kosong/ import (the deleted kernel)', () => {
    const violations = checkSource(
      `import { Foo } from '${KOSONG_IMPORT}';`,
      at('agent', 'loop.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/kosong kernel is deleted/);
  });

  it('flags a package-self kosong subpath import', () => {
    const violations = checkSource(
      `import { Foo } from '${KOSONG_SELF_IMPORT}';`,
      at('agent', 'loop.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/kosong kernel is deleted/);
  });

  it('flags human importing llm-adapter', () => {
    const violations = checkSource(
      `import { Foo } from '#/llm-adapter/contract/message';`,
      atHuman('llm', 'message.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/human must not import outside its kernel/);
  });

  it('flags human importing a v2 domain', () => {
    const violations = checkSource(
      `import { IConfigService } from '#/app/config/config';`,
      atHuman('llm', 'message.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/human must not import outside its kernel/);
  });

  it('flags human escaping into v2 via a relative path', () => {
    const violations = checkSource(
      `import { Foo } from '../../llm-adapter/contract/message';`,
      atHuman('llm', 'message.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/human must not import outside its kernel/);
  });

  it('allows intra-human imports through its own alias', () => {
    const violations = checkSource(
      `import { createMessageAccumulator } from '#/llm/message';`,
      atHuman('llm/requester', 'machine.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('allows human to import external SDK packages', () => {
    const violations = checkSource(
      `import OpenAI from 'openai';`,
      atHuman('llm/requester/bases/openai', 'requester.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('flags a non-adapter v2 file importing a human implementation module', () => {
    const violations = checkSource(
      `import { createOpenAIRequester } from '#human/llm/requester/bases/openai/requester';`,
      at('agent', 'loop.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/only llm-adapter, agent\/loop\/machine and session\/agentLifecycle may import the human implementation/);
  });

  it('allows a non-adapter v2 file importing human vocabulary', () => {
    const violations = checkSource(
      `import type { Message } from '#human/llm/message';\nimport { emptyUsage } from '#human/llm/usage';`,
      at('agent', 'loop.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('allows llm-adapter to import the human implementation', () => {
    const violations = checkSource(
      `import { createOpenAIRequester } from '#human/llm/requester/bases/openai/requester';\nimport { omnicodeProvider } from '#human/llm-omnicode/provider';`,
      atAdapter('protocol', 'protocolAdapterRegistry.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('flags a package-self human implementation import outside llm-adapter', () => {
    const violations = checkSource(
      `import { createOpenAIRequester } from '@hilbras/omnicode-engine/human/llm/requester/bases/openai/requester';`,
      at('agent', 'loop.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/only llm-adapter, agent\/loop\/machine and session\/agentLifecycle may import the human implementation/);
  });

  it('flags a trait importing a protocol format module', () => {
    const violations = checkSource(
      `import { CONTEXT_MANAGEMENT_BETA } from '#/llm/requester/bases/anthropic/format';`,
      atHuman('llm-omnicode', 'trait.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/format and trait never import each other/);
  });

  it('flags a trait importing a protocol lower module via a relative path', () => {
    const violations = checkSource(
      `import type { OpenAIWireToolCall } from '../openai/lower';`,
      atHuman('llm/requester/bases/anthropic', 'trait.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/format and trait never import each other/);
  });

  it('flags a format module importing a trait', () => {
    const violations = checkSource(
      `import type { OpenAITrait } from './trait';`,
      atHuman('llm/requester/bases/openai', 'format.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/format and trait never import each other/);
  });

  it('allows a trait importing the protocol contract', () => {
    const violations = checkSource(
      `import type { OpenAIWireToolCall } from '#/llm/requester/bases/openai/contract';`,
      atHuman('llm-omnicode', 'trait.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('flags llm-adapter importing a protocol format module', () => {
    const violations = checkSource(
      `import { convertOpenAIError } from '#human/llm/requester/bases/openai/format';`,
      atAdapter('protocol', 'protocolAdapterRegistry.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/internal to the requester pipeline/);
  });

  it('flags human code outside bases importing a protocol lower module', () => {
    const violations = checkSource(
      `import { lowerMessage } from '#/llm/requester/bases/openai/lower';`,
      atHuman('llm-omnicode', 'provider.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/internal to the requester pipeline/);
  });

  it('allows a sibling base importing another base format module', () => {
    const violations = checkSource(
      `import { convertOpenAIError } from '../openai/format';`,
      atHuman('llm/requester/bases/openai-responses', 'format.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('allows a test importing a protocol format module', () => {
    const violations = checkSource(
      `import { createOpenAIFormat } from '#/llm/requester/bases/openai/format';`,
      atHuman('test/llm', 'usage.test.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('allows arbitrary cross-domain imports outside kosong', () => {
    const violations = checkSource(
      `import { IAgentLoopService } from '#/agent/loop/loop';`,
      at('log', 'log.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('allows sibling-package imports outside kosong', () => {
    const violations = checkSource(
      `import { something } from '@hilbras/omnicode-kaos';`,
      at('log', 'log.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('flags a feature importing a sibling feature through the alias', () => {
    const violations = checkSource(
      `import { COMPUTER_USE_FLAG_ID } from '#/features/computerUse/computerUse';`,
      atFeature('goal', 'goalService.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.rule).toBe('feature-dependency');
    expect(violations[0]?.message).toMatch(/'goal' may not import 'computerUse'/);
  });

  it('flags a feature importing a sibling feature through a relative path', () => {
    const violations = checkSource(
      `import { hasPinnedPermissionMode } from '../../tower/tower';`,
      atFeature('swarm/session', 'sessionSwarmService.ts'),
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.rule).toBe('feature-dependency');
    expect(violations[0]?.message).toMatch(/'swarm' may not import 'tower'/);
  });

  it('allows a feature importing its own modules', () => {
    const violations = checkSource(
      `import { GoalInjection } from '#/features/goal/injection/goalInjection';`,
      atFeature('goal', 'goalService.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('allows a feature importing the top-level feature seam', () => {
    const violations = checkSource(
      `import { Feature } from '#/features/feature';`,
      atFeature('todo', 'todoFeature.ts'),
    );
    expect(violations).toHaveLength(0);
  });

  it('allows a declared sibling-feature dependency', () => {
    const violations = checkSource(
      `import { COMPUTER_USE_FLAG_ID } from '#/features/computerUse/computerUse';`,
      atFeature('goal', 'goalService.ts'),
      { goal: { computerUse: 'test rationale' } },
    );
    expect(violations).toHaveLength(0);
  });

  it('flags an undeclared sibling-feature dependency even when another target is declared', () => {
    const violations = checkSource(
      `import { hasPinnedPermissionMode } from '#/features/tower/tower';`,
      atFeature('goal', 'goalService.ts'),
      { goal: { computerUse: 'test rationale' } },
    );
    expect(violations).toHaveLength(1);
    expect(violations[0]?.message).toMatch(/'goal' may not import 'tower'/);
  });

  it('matches the whole engine tree against the shrink-only import-boundary baseline', () => {
    const { files, violations } = checkTree();
    const { unexpected, stale } = partitionViolations(violations, loadBaseline());

    expect(files).toBeGreaterThan(0);
    expect(unexpected.map((v) => `${v.file}:${v.line} [${v.rule}] ${v.specifier}`)).toEqual([]);
    expect(stale.map((entry) => `${entry.file} [${entry.rule}] ${entry.specifier}`)).toEqual([]);
  });
});
