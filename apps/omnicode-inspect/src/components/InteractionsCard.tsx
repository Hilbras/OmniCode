/**
 * Pending interactions card (approvals / questions) of one session — fetched
 * on demand over the public REST surface (`/api/v1/sessions/{id}/approvals`
 * and `.../questions`): the engine's interaction kernel is a process-global
 * singleton with no debug channel, and the session `interactions` push
 * stream went away with `/api/v2/ws`, so the card refreshes only when Load
 * is clicked.
 */

import { useEffect, useRef, useState } from 'react';

import { useConnection } from '../connection';
import {
  answerQuestion,
  decideApproval,
  dismissQuestion,
  listPendingApprovals,
  listPendingQuestions,
  type QuestionAnswerWire,
  type QuestionItemWire,
  type QuestionWire,
} from '../interactions/api';
import { ActionButton, Badge, ErrorLine, JsonView } from '../ui';

interface PendingInteraction {
  readonly id: string;
  /** Known kinds: 'approval' | 'question'. */
  readonly kind: string;
  readonly payload: Record<string, unknown>;
}

export function InteractionsCard({ sessionId }: { sessionId: string }) {
  const { config, baseUrl } = useConnection();
  const [pending, setPending] = useState<readonly PendingInteraction[]>([]);
  const [error, setError] = useState<unknown>(null);
  const api = { baseUrl, token: config.token, sessionId };

  // A response for a session that is no longer rendered must never populate
  // this card. The session pane also remounts the card per session; this guard
  // covers direct prop changes.
  const sessionRef = useRef(sessionId);
  sessionRef.current = sessionId;
  const requestSeq = useRef(0);
  useEffect(() => {
    requestSeq.current += 1;
    setPending([]);
    setError(null);
  }, [sessionId]);

  const isCurrentSession = (): boolean => sessionRef.current === sessionId;

  const reload = async () => {
    const requestedSession = sessionId;
    const seq = ++requestSeq.current;
    const stale = (): boolean => requestedSession !== sessionRef.current || seq !== requestSeq.current;
    try {
      setError(null);
      const [approvals, questions] = await Promise.all([
        listPendingApprovals(api),
        listPendingQuestions(api),
      ]);
      if (stale()) return;
      setPending([
        ...approvals.map((p) => ({
          id: p.approval_id,
          kind: 'approval',
          payload: {
            toolName: p.tool_name,
            action: p.action,
            display: p.tool_input_display,
          },
        })),
        ...questions.map((p) => ({
          id: p.question_id,
          kind: 'question',
          payload: p as unknown as Record<string, unknown>,
        })),
      ]);
    } catch (error) {
      if (stale()) return;
      setError(error);
    }
  };

  const decide = async (id: string, decision: 'approved' | 'rejected') => {
    if (!isCurrentSession()) return;
    try {
      await decideApproval(api, id, decision);
      if (isCurrentSession()) await reload();
    } catch (error) {
      if (isCurrentSession()) setError(error);
    }
  };
  const answer = async (id: string, answers: Readonly<Record<string, QuestionAnswerWire>>) => {
    if (!isCurrentSession()) return;
    try {
      await answerQuestion(api, id, answers, 'click');
      if (isCurrentSession()) await reload();
    } catch (error) {
      if (isCurrentSession()) setError(error);
    }
  };
  const dismiss = async (id: string) => {
    if (!isCurrentSession()) return;
    try {
      await dismissQuestion(api, id);
      if (isCurrentSession()) await reload();
    } catch (error) {
      if (isCurrentSession()) setError(error);
    }
  };

  return (
    <div className="mb-3 rounded-lg border border-amber-900/50 bg-amber-950/20">
      <div className="flex items-center justify-between border-b border-amber-900/40 px-3 py-2">
        <span className="text-[12px] font-medium text-amber-200">
          Pending interactions {pending.length > 0 ? `(${pending.length})` : ''}
        </span>
        <ActionButton onClick={() => void reload()}>Load</ActionButton>
      </div>
      <div className="px-3 py-2">
        {error !== null ? (
          <div className="mb-2">
            <ErrorLine error={error} />
          </div>
        ) : null}
        {pending.length === 0 ? (
          <div className="text-[11px] text-neutral-600 italic">
            nothing pending (click Load to check)
          </div>
        ) : (
          pending.map((item) => (
            <div
              key={item.id}
              className="mb-2 rounded border border-neutral-800 bg-neutral-950/60 p-2"
            >
              <div className="mb-1 flex items-center gap-2">
                <Badge tone="amber">{item.kind}</Badge>
                <span className="font-mono text-[10px] text-neutral-500">{item.id}</span>
              </div>
              {item.kind === 'approval' ? (
                <>
                  <div className="mb-1.5 text-[11px] text-neutral-300">
                    <span className="text-neutral-500">tool </span>
                    {payloadField(item.payload, 'toolName', '?')}
                    <span className="text-neutral-500"> · </span>
                    {payloadField(item.payload, 'action', '')}
                  </div>
                  <JsonView data={item.payload['display'] ?? item.payload} />
                  <div className="mt-2 flex gap-1.5">
                    <ActionButton onClick={() => void decide(item.id, 'approved')}>
                      Approve
                    </ActionButton>
                    <ActionButton danger onClick={() => void decide(item.id, 'rejected')}>
                      Reject
                    </ActionButton>
                  </div>
                </>
              ) : item.kind === 'question' ? (
                <QuestionView
                  wire={item.payload as unknown as QuestionWire}
                  onAnswer={(answers) => void answer(item.id, answers)}
                  onDismiss={() => void dismiss(item.id)}
                />
              ) : (
                <JsonView data={item.payload} />
              )}
            </div>
          ))
        )}
      </div>
    </div>
  );
}

interface QuestionDraft {
  readonly single?: string;
  readonly multi?: readonly string[];
  readonly other?: string;
  readonly skipped?: boolean;
}

type QuestionDrafts = Readonly<Record<string, QuestionDraft>>;

/** One question's answer, or null while the draft is still incomplete. */
function draftAnswer(
  question: QuestionItemWire,
  draft: QuestionDraft | undefined,
): QuestionAnswerWire | null {
  if (draft?.skipped === true) return { kind: 'skipped' };
  const other = draft?.other?.trim() ?? '';
  if (question.multi_select === true) {
    const selected = draft?.multi ?? [];
    if (selected.length > 0 && other !== '') {
      return { kind: 'multi_with_other', option_ids: selected, other_text: other };
    }
    if (other !== '') return { kind: 'other', text: other };
    if (selected.length > 0) return { kind: 'multi', option_ids: selected };
    return null;
  }
  if (other !== '') return { kind: 'other', text: other };
  if (draft?.single !== undefined) return { kind: 'single', option_id: draft.single };
  return null;
}

/** Build the complete answer record for a multi-question request. */
function completeAnswers(
  questions: readonly QuestionItemWire[],
  drafts: QuestionDrafts,
): { answers: Record<string, QuestionAnswerWire>; missing: readonly string[] } {
  const answers: Record<string, QuestionAnswerWire> = {};
  const missing: string[] = [];
  for (const question of questions) {
    const answer = draftAnswer(question, drafts[question.id]);
    if (answer === null) missing.push(question.id);
    else answers[question.id] = answer;
  }
  return { answers, missing };
}

function QuestionView({
  wire,
  onAnswer,
  onDismiss,
}: {
  wire: QuestionWire;
  onAnswer: (answers: Readonly<Record<string, QuestionAnswerWire>>) => void;
  onDismiss: () => void;
}) {
  const [drafts, setDrafts] = useState<QuestionDrafts>({});
  // A one-question, single-select request keeps its old click-to-answer
  // behavior; everything else collects a draft and submits one record.
  const singleImmediate = wire.questions.length === 1 && wire.questions[0]?.multi_select !== true;

  const setDraft = (questionId: string, update: (current: QuestionDraft | undefined) => QuestionDraft) => {
    setDrafts((current) => ({ ...current, [questionId]: update(current[questionId]) }));
  };

  const chooseSingle = (question: QuestionItemWire, optionId: string) => {
    if (singleImmediate) {
      onAnswer({ [question.id]: { kind: 'single', option_id: optionId } });
      return;
    }
    setDraft(question.id, () => ({ single: optionId }));
  };

  const toggleMulti = (question: QuestionItemWire, optionId: string) => {
    setDraft(question.id, (current) => {
      const selected = current?.multi ?? [];
      return {
        ...current,
        skipped: false,
        multi: selected.includes(optionId)
          ? selected.filter((id) => id !== optionId)
          : [...selected, optionId],
      };
    });
  };

  const chooseOther = (question: QuestionItemWire) => {
    const raw = window.prompt(question.other_label ?? question.question);
    if (raw === null) return;
    setDraft(question.id, (current) => ({ ...current, single: undefined, other: raw, skipped: false }));
  };

  const toggleSkip = (question: QuestionItemWire) => {
    setDraft(question.id, (current) => ({ skipped: current?.skipped !== true }));
  };

  const { answers, missing } = completeAnswers(wire.questions, drafts);

  return (
    <>
      {wire.questions.map((q) => {
        const draft = drafts[q.id];
        return (
          <div key={q.id} className="mb-2">
            <div className="mb-1 text-[11px] text-neutral-300">{q.question}</div>
            <div className="flex flex-wrap gap-1.5">
              {q.multi_select === true
                ? q.options.map((opt) => (
                    <label
                      key={opt.id}
                      className="flex items-center gap-1 rounded border border-neutral-700 px-2 py-1 text-[11px] text-neutral-300"
                    >
                      <input
                        type="checkbox"
                        checked={draft?.multi?.includes(opt.id) === true}
                        onChange={() => toggleMulti(q, opt.id)}
                      />
                      {opt.label}
                    </label>
                  ))
                : q.options.map((opt) => (
                    <ActionButton
                      key={opt.id}
                      active={draft?.single === opt.id}
                      onClick={() => chooseSingle(q, opt.id)}
                    >
                      {opt.label}
                    </ActionButton>
                  ))}
              {q.allow_other === false ? null : (
                <ActionButton
                  active={(draft?.other?.trim() ?? '') !== ''}
                  onClick={() => chooseOther(q)}
                >
                  {q.other_label ?? 'Other...'}
                </ActionButton>
              )}
              <ActionButton active={draft?.skipped === true} onClick={() => toggleSkip(q)}>
                {draft?.skipped === true ? 'Skipped' : 'Skip'}
              </ActionButton>
            </div>
          </div>
        );
      })}
      {wire.questions.length === 0 ? <JsonView data={wire} /> : null}
      <div className="mt-1.5 flex items-center gap-1.5">
        <ActionButton disabled={missing.length > 0} onClick={() => onAnswer(answers)}>
          Submit answers
        </ActionButton>
        {missing.length > 0 ? (
          <span className="text-[10px] text-neutral-500">{missing.length} unanswered</span>
        ) : null}
        <ActionButton danger onClick={onDismiss}>
          Dismiss
        </ActionButton>
      </div>
    </>
  );
}

/**
 * Render a wire payload field as display text: strings pass through,
 * numbers/booleans are stringified, anything else (or missing) falls back —
 * never "[object Object]".
 */
function payloadField(payload: Record<string, unknown>, key: string, fallback: string): string {
  const value = payload[key];
  if (typeof value === 'string') return value;
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  return fallback;
}
