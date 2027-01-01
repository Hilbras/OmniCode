// Approval dialog state machine (spec 0026b R9): four choices in the TUI's
// order (Reject is the default), keys 1–4 / Enter / Esc, and "reject with
// feedback" collects a reason before answering.

import type { ApprovalView } from '../../api/generated';

export type ApprovalChoice = 'allow' | 'allow_session' | 'deny' | 'deny_feedback';

export interface ApprovalOption {
  choice: ApprovalChoice;
  label: string;
  needsFeedback: boolean;
}

/** Same order and copy as the TUI approval panel. */
export const APPROVAL_OPTIONS: readonly ApprovalOption[] = [
  { choice: 'allow', label: 'Approve once', needsFeedback: false },
  { choice: 'allow_session', label: 'Approve for this session', needsFeedback: false },
  { choice: 'deny', label: 'Reject', needsFeedback: false },
  { choice: 'deny_feedback', label: 'Reject with feedback', needsFeedback: true },
];

/** Title used by the dialog, mirroring the TUI copy. */
export function approvalTitle(toolName: string): string {
  switch (toolName) {
    case 'Bash':
      return 'Run this command?';
    case 'Write':
      return 'Write this file?';
    case 'Edit':
      return 'Apply these edits?';
    case 'ApplyPatch':
      return 'Apply this patch?';
    case 'TaskStop':
      return 'Stop this task?';
    case 'ExitPlanMode':
      return 'Ready to build with this plan?';
    default:
      return `Approve ${toolName}?`;
  }
}

/** Pretty-printed arguments (the dialog previews these). */
export function previewText(request: ApprovalView): string {
  if (request.action.trim()) return request.action;
  const args = request.args;
  if (typeof args === 'string') return args;
  try {
    return JSON.stringify(args, null, 2);
  } catch {
    return String(args);
  }
}

export interface ApprovalState {
  request: ApprovalView;
  /** Index into APPROVAL_OPTIONS; `deny` is the default selection. */
  selected: number;
  feedback: string;
  /** True while the feedback textarea is open. */
  collecting: boolean;
}

export function openApproval(request: ApprovalView): ApprovalState {
  return {
    request,
    selected: APPROVAL_OPTIONS.findIndex((option) => option.choice === 'deny'),
    feedback: '',
    collecting: false,
  };
}

export interface ApprovalAnswer {
  decision: 'allow' | 'allow_session' | 'deny';
  reason?: string;
}

/** The answer the chosen option produces, or `null` when feedback is needed. */
export function answerFor(state: ApprovalState): ApprovalAnswer | null {
  const option = APPROVAL_OPTIONS[state.selected];
  if (!option) return null;
  switch (option.choice) {
    case 'allow':
      return { decision: 'allow' };
    case 'allow_session':
      return { decision: 'allow_session' };
    case 'deny':
      return { decision: 'deny' };
    case 'deny_feedback':
      return state.feedback.trim() ? { decision: 'deny', reason: state.feedback.trim() } : null;
  }
}

export type ApprovalKeyResult =
  | { kind: 'handled' }
  | { kind: 'answer'; answer: ApprovalAnswer }
  | { kind: 'cancel' }
  | { kind: 'ignored' };

/**
 * One key press. Returns `answer` when a decision is ready, `cancel` when the
 * user dismissed the dialog (Esc outside feedback mode, which the caller maps
 * to a plain deny).
 */
export function handleApprovalKey(state: ApprovalState, key: string): ApprovalKeyResult {
  if (state.collecting) {
    return key === 'Escape' ? { kind: 'handled' } : { kind: 'ignored' };
  }
  switch (key) {
    case '1':
    case '2':
    case '3':
    case '4': {
      const index = Number(key) - 1;
      state.selected = index;
      const option = APPROVAL_OPTIONS[index];
      if (!option) return { kind: 'ignored' };
      if (option.needsFeedback) {
        state.collecting = true;
        return { kind: 'handled' };
      }
      return { kind: 'answer', answer: answerFor(state) ?? { decision: 'deny' } };
    }
    case 'ArrowDown':
      state.selected = (state.selected + 1) % APPROVAL_OPTIONS.length;
      return { kind: 'handled' };
    case 'ArrowUp':
      state.selected = (state.selected + APPROVAL_OPTIONS.length - 1) % APPROVAL_OPTIONS.length;
      return { kind: 'handled' };
    case 'Enter': {
      const option = APPROVAL_OPTIONS[state.selected];
      if (!option) return { kind: 'ignored' };
      if (option.needsFeedback) {
        state.collecting = true;
        return { kind: 'handled' };
      }
      return { kind: 'answer', answer: answerFor(state) ?? { decision: 'deny' } };
    }
    case 'Escape':
      return { kind: 'cancel' };
    default:
      return { kind: 'ignored' };
  }
}

/** Submit the collected feedback (Enter in feedback mode). */
export function submitFeedback(state: ApprovalState): ApprovalAnswer | null {
  if (!state.collecting) return null;
  const answer = answerFor({ ...state, selected: APPROVAL_OPTIONS.length - 1 });
  return answer;
}
