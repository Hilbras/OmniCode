// @vitest-environment jsdom
//
// Pending-interactions card behavior:
//  - a multi-question request resolves once, with every answer;
//  - a multi-select question submits every selected option;
//  - a single-question request keeps answering on the option click;
//  - a response that lands after the session changed is ignored.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { createInspectClient } from '../../src/channel/client';
import { InteractionsCard } from '../../src/components/InteractionsCard';
import { ConnectionContext, type ConnectionValue } from '../../src/connection';

interface FetchCall {
  readonly url: string;
  readonly method: string;
  readonly body?: unknown;
}

interface Deferred<T> {
  readonly promise: Promise<T>;
  readonly resolve: (value: T) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function envelope(data: unknown): Response {
  return new Response(JSON.stringify({ code: 0, msg: '', data }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
}

function questionWire(
  questionId: string,
  questions: readonly {
    id: string;
    question: string;
    multi_select?: boolean;
    options: readonly { id: string; label: string }[];
  }[],
  sessionId = 'sess-1',
): Record<string, unknown> {
  return {
    question_id: questionId,
    session_id: sessionId,
    questions,
    created_at: '2026-11-25T00:00:00.000Z',
  };
}

const TWO_QUESTIONS = questionWire('q-two', [
  {
    id: 'pick-one',
    question: 'Which target?',
    options: [
      { id: 'alpha', label: 'Alpha' },
      { id: 'beta', label: 'Beta' },
    ],
  },
  {
    id: 'pick-two',
    question: 'Which mode?',
    options: [
      { id: 'fast', label: 'Fast' },
      { id: 'safe', label: 'Safe' },
    ],
  },
]);

const MULTI_SELECT = questionWire('q-multi', [
  {
    id: 'pick-many',
    question: 'Which checks?',
    multi_select: true,
    options: [
      { id: 'lint', label: 'Lint' },
      { id: 'types', label: 'Types' },
      { id: 'tests', label: 'Tests' },
    ],
  },
]);

const SINGLE_QUESTION = questionWire('q-single', [
  {
    id: 'pick-yes',
    question: 'Proceed?',
    options: [
      { id: 'yes', label: 'Yes' },
      { id: 'no', label: 'No' },
    ],
  },
]);

const STALE_QUESTION = questionWire(
  'q-stale',
  [
    {
      id: 'pick-stale',
      question: 'STALE_SESSION_A_QUESTION',
      options: [
        { id: 'one', label: 'One' },
        { id: 'two', label: 'Two' },
      ],
    },
  ],
  'sess-a',
);

const CURRENT_QUESTION = questionWire(
  'q-current',
  [
    {
      id: 'pick-current',
      question: 'CURRENT_SESSION_B_QUESTION',
      options: [
        { id: 'one', label: 'One' },
        { id: 'two', label: 'Two' },
      ],
    },
  ],
  'sess-b',
);

function connectionValue(): ConnectionValue {
  return {
    config: { url: 'http://daemon.test', token: '' },
    baseUrl: 'http://daemon.test',
    klient: createInspectClient({ url: 'http://daemon.test' }),
    connect: () => {},
    disconnect: () => {},
  };
}

function pathOf(input: string | URL | Request): string {
  const url = input instanceof Request ? input.url : input instanceof URL ? input.href : input;
  return new URL(url).pathname;
}

function submitCalls(calls: readonly FetchCall[]): FetchCall[] {
  return calls.filter((call) => call.method === 'POST' && call.url.includes('/questions/'));
}

describe('InteractionsCard', () => {
  let container: HTMLDivElement;
  let root: Root;
  let calls: FetchCall[];
  let questionsFor: (path: string) => Response | Promise<Response>;
  let questionAnswers: Map<string, Response | Promise<Response>>;

  function render(sessionId: string): void {
    act(() => {
      root.render(
        <ConnectionContext.Provider value={connectionValue()}>
          <InteractionsCard sessionId={sessionId} />
        </ConnectionContext.Provider>,
      );
    });
  }

  function button(label: string): HTMLButtonElement {
    const found = [...container.querySelectorAll('button')].find(
      (item) => item.textContent === label,
    );
    if (found === undefined) throw new Error(`no button labelled ${label}`);
    return found;
  }

  async function click(target: HTMLButtonElement | HTMLInputElement): Promise<void> {
    await act(async () => {
      target.click();
    });
  }

  beforeEach(() => {
    calls = [];
    questionAnswers = new Map();
    questionsFor = () => envelope({ items: [] });
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: string | URL | Request, init?: RequestInit) => {
        const path = pathOf(input);
        const method = init?.method ?? 'GET';
        calls.push({
          url: path,
          method,
          body: init?.body === undefined ? undefined : JSON.parse(init.body as string),
        });
        if (method === 'POST') {
          const direct = questionAnswers.get(path);
          return direct ?? envelope({ resolved: true, resolved_at: '2026-11-25T00:00:00.000Z' });
        }
        if (path.endsWith('/questions')) return questionsFor(path);
        return envelope({ items: [] });
      }),
    );
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
    vi.unstubAllGlobals();
  });

  it('resolves a multi-question request once with every answer', async () => {
    questionsFor = () => envelope({ items: [TWO_QUESTIONS] });
    render('sess-1');
    await click(button('Load'));

    expect(container.textContent).toContain('Which target?');
    expect(container.textContent).toContain('Which mode?');

    await click(button('Alpha'));
    expect(container.textContent).toContain('Which mode?');
    expect(submitCalls(calls)).toHaveLength(0);

    await click(button('Safe'));
    expect(submitCalls(calls)).toHaveLength(0);

    await click(button('Submit answers'));

    const posts = submitCalls(calls);
    expect(posts).toHaveLength(1);
    expect(posts[0]?.url).toBe('/api/v1/sessions/sess-1/questions/q-two');
    expect((posts[0]?.body as { answers: unknown }).answers).toEqual({
      'pick-one': { kind: 'single', option_id: 'alpha' },
      'pick-two': { kind: 'single', option_id: 'safe' },
    });
  });

  it('submits every selected option of a multi-select question', async () => {
    questionsFor = () => envelope({ items: [MULTI_SELECT] });
    render('sess-1');
    await click(button('Load'));

    const lint = container.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(lint).not.toBeNull();
    if (lint === null) return;
    await click(lint);
    const types = [...container.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')][1];
    expect(types).toBeDefined();
    if (types === undefined) return;
    await click(types);
    expect(submitCalls(calls)).toHaveLength(0);

    await click(button('Submit answers'));

    const posts = submitCalls(calls);
    expect(posts).toHaveLength(1);
    expect((posts[0]?.body as { answers: unknown }).answers).toEqual({
      'pick-many': { kind: 'multi', option_ids: ['lint', 'types'] },
    });
  });

  it('keeps answering a single-question request on the option click', async () => {
    questionsFor = () => envelope({ items: [SINGLE_QUESTION] });
    render('sess-1');
    await click(button('Load'));

    await click(button('Yes'));

    const posts = submitCalls(calls);
    expect(posts).toHaveLength(1);
    expect((posts[0]?.body as { answers: unknown }).answers).toEqual({
      'pick-yes': { kind: 'single', option_id: 'yes' },
    });
  });

  it('ignores a response that lands after the session changed', async () => {
    const stale = deferred<Response>();
    questionsFor = () => stale.promise;
    render('sess-a');
    await click(button('Load'));

    act(() => {
      root.render(
        <ConnectionContext.Provider value={connectionValue()}>
          <InteractionsCard sessionId="sess-b" />
        </ConnectionContext.Provider>,
      );
    });

    await act(async () => {
      stale.resolve(envelope({ items: [STALE_QUESTION] }));
      await Promise.resolve();
    });

    expect(container.textContent).not.toContain('STALE_SESSION_A_QUESTION');
    expect(container.textContent).toContain('nothing pending');
  });

  it('clears the previous session list on a session change', async () => {
    questionsFor = () => envelope({ items: [STALE_QUESTION] });
    render('sess-a');
    await click(button('Load'));
    expect(container.textContent).toContain('STALE_SESSION_A_QUESTION');

    questionsFor = () => envelope({ items: [CURRENT_QUESTION] });
    act(() => {
      root.render(
        <ConnectionContext.Provider value={connectionValue()}>
          <InteractionsCard sessionId="sess-b" />
        </ConnectionContext.Provider>,
      );
    });

    expect(container.textContent).not.toContain('STALE_SESSION_A_QUESTION');
    expect(container.textContent).toContain('nothing pending');
  });
});
