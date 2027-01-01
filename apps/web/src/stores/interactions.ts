// Pending approvals and questions (spec 0026b R9/R10): filled by broadcast
// frames on the socket, cleared by the resolved frames or by the answer.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import {
  isApprovalRequest,
  isApprovalResolved,
  isQuestionRequest,
  isQuestionResolved,
} from '../api/daemon';
import type { ApprovalView, QuestionView } from '../api/generated';

interface InteractionsState {
  approvals: ApprovalView[];
  questions: QuestionView[];
  error?: string;
}

export const useInteractionsStore = defineStore('interactions', {
  state: (): InteractionsState => ({ approvals: [], questions: [] }),
  getters: {
    pendingCount(state): number {
      return state.approvals.length + state.questions.length;
    },
  },
  actions: {
    /** Wire the socket: requests add, resolved frames remove. */
    listen(client: DaemonClient) {
      client.onFrame((frame) => {
        if (isApprovalRequest(frame)) {
          this.upsertApproval(frame.request);
        } else if (isApprovalResolved(frame)) {
          this.approvals = this.approvals.filter((row) => row.id !== frame.id);
        } else if (isQuestionRequest(frame)) {
          this.upsertQuestion(frame.request);
        } else if (isQuestionResolved(frame)) {
          this.questions = this.questions.filter((row) => row.id !== frame.id);
        }
      });
    },
    /** Refresh the HTTP view too, so a late joiner sees pending requests. */
    async refresh(client: DaemonClient) {
      try {
        const approvals = await client.request<{ approvals: ApprovalView[] }>(
          'GET',
          '/api/v1/approvals',
        );
        const questions = await client.request<{ questions: QuestionView[] }>(
          'GET',
          '/api/v1/questions',
        );
        this.approvals = approvals.approvals;
        this.questions = questions.questions;
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    },
    upsertApproval(request: ApprovalView) {
      if (!this.approvals.some((row) => row.id === request.id)) {
        this.approvals = [...this.approvals, request];
      }
    },
    upsertQuestion(request: QuestionView) {
      if (!this.questions.some((row) => row.id === request.id)) {
        this.questions = [...this.questions, request];
      }
    },
    async decide(
      client: DaemonClient,
      id: string,
      decision: 'allow' | 'allow_session' | 'deny',
      reason?: string,
    ) {
      await client.request('POST', `/api/v1/approvals/${encodeURIComponent(id)}`, {
        decision,
        reason: reason ?? null,
      });
      this.approvals = this.approvals.filter((row) => row.id !== id);
    },
    async answer(client: DaemonClient, id: string, answers: Record<string, string>) {
      await client.request('POST', `/api/v1/questions/${encodeURIComponent(id)}`, { answers });
      this.questions = this.questions.filter((row) => row.id !== id);
    },
    async dismiss(client: DaemonClient, id: string) {
      await client.request('POST', `/api/v1/questions/${encodeURIComponent(id)}`, {
        dismissed: true,
      });
      this.questions = this.questions.filter((row) => row.id !== id);
    },
    clear() {
      this.approvals = [];
      this.questions = [];
    },
  },
});
