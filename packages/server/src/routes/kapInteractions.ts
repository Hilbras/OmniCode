
import {
  interactions,
  INTERACTION_TAG_SESSION_ID,
  resumeSessionById,
  type ApprovalResponse,
  type Interaction,
  type Scope,
} from '@hilbras/omnicode-core';
import { z } from 'zod';

import { errEnvelope, okEnvelope } from '../envelope';
import { requestLog } from '../lib/requestLog';
import { defineRoute } from '../middleware/defineRoute';
import { ErrorCode } from '../protocol/error-codes';
import { questionResponseSchema } from '../protocol/question';
import { toWireQuestion } from '../protocol/question-wire';
import { toInProcessResponse } from './questions';

interface KapInteractionRouteHost {
  post(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; body: unknown; params: unknown },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
}

const paramsSchema = z.object({
  session_id: z.string().min(1),
  interaction_id: z.string().min(1),
});

const bodySchema = z.union([
  z.object({
    kind: z.literal('approval'),
    decision: z.enum(['approved', 'rejected', 'cancelled']),
    scope: z.enum(['session', 'always']).optional(),
    feedback: z.string().optional(),
    selected_label: z.string().optional(),
  }),
  z.object({
    kind: z.literal('question'),
    answers: z.record(z.string().min(1), z.unknown()).optional(),
    method: z.enum(['enter', 'space', 'number_key', 'click']).optional(),
    note: z.string().optional(),
    dismissed: z.boolean().optional(),
  }),
]);

const outcomeSchema = z.object({
  outcome: z.enum(['approved', 'rejected', 'cancelled', 'answered', 'dismissed']),
  ended_at: z.string(),
});

function pendingInteraction(sessionId: string, interactionId: string): Interaction | undefined {
  return interactions.findOne({
    id: interactionId,
    resolved: false,
    tags: { [INTERACTION_TAG_SESSION_ID]: sessionId },
  });
}

export function registerKapInteractionRoutes(app: KapInteractionRouteHost, core: Scope): void {
  const route = defineRoute(
    {
      method: 'POST',
      path: '/sessions/{session_id}/interactions/{interaction_id}',
      params: paramsSchema,
      body: bodySchema,
      success: { data: outcomeSchema },
      errors: {
        [ErrorCode.VALIDATION_FAILED]: {},
        [ErrorCode.SESSION_NOT_FOUND]: {},
        [ErrorCode.APPROVAL_NOT_FOUND]: {},
        [ErrorCode.APPROVAL_ALREADY_RESOLVED]: {},
      },
      description: 'Respond to a pending approval or question (KAP dialect)',
      tags: ['interactions'],
    },
    async (req, reply) => {
      const { session_id, interaction_id } = req.params;
      const handle = await resumeSessionById(core.accessor, session_id);
      if (handle === undefined) {
        reply.send(
          errEnvelope(ErrorCode.SESSION_NOT_FOUND, `session ${session_id} does not exist`, req.id),
        );
        return;
      }
      const pending = pendingInteraction(session_id, interaction_id);
      if (pending === undefined) {
        const resolved = interactions.findOne({
          id: interaction_id,
          resolved: true,
          tags: { [INTERACTION_TAG_SESSION_ID]: session_id },
        });
        if (resolved !== undefined) {
          reply.send({
            code: ErrorCode.APPROVAL_ALREADY_RESOLVED,
            msg: `interaction ${interaction_id} already resolved`,
            data: { resolved: false },
            request_id: req.id,
          });
          return;
        }
        reply.send(
          errEnvelope(
            ErrorCode.APPROVAL_NOT_FOUND,
            `interaction ${interaction_id} not found`,
            req.id,
          ),
        );
        return;
      }
      const body = req.body;
      const endedAt = new Date().toISOString();
      if (body.kind === 'approval') {
        if (pending.kind !== 'approval') {
          reply.send(
            errEnvelope(ErrorCode.VALIDATION_FAILED, 'interaction is not an approval', req.id),
          );
          return;
        }
        const response: ApprovalResponse = {
          decision: body.decision,
          ...(body.scope === undefined ? {} : { scope: body.scope }),
          ...(body.feedback === undefined ? {} : { feedback: body.feedback }),
          ...(body.selected_label === undefined ? {} : { selectedLabel: body.selected_label }),
        };
        interactions.respond(interaction_id, response);
        requestLog(req)?.info(
          { session_id, interaction_id, decision: body.decision },
          'interaction approval decided',
        );
        reply.send(okEnvelope({ outcome: body.decision, ended_at: endedAt }, req.id));
        return;
      }
      if (pending.kind !== 'question') {
        reply.send(
          errEnvelope(ErrorCode.VALIDATION_FAILED, 'interaction is not a question', req.id),
        );
        return;
      }
      if (body.dismissed === true) {
        interactions.respond(interaction_id, null);
        requestLog(req)?.info({ session_id, interaction_id }, 'interaction question dismissed');
        reply.send(okEnvelope({ outcome: 'dismissed', ended_at: endedAt }, req.id));
        return;
      }
      const answerBody = questionResponseSchema.safeParse({
        answers: body.answers,
        method: body.method,
        note: body.note,
      });
      if (!answerBody.success) {
        reply.send(errEnvelope(ErrorCode.VALIDATION_FAILED, 'answers are required', req.id));
        return;
      }
      const request = toWireQuestion(pending, session_id);
      const result = toInProcessResponse(answerBody.data, request);
      interactions.respond(interaction_id, result);
      requestLog(req)?.info({ session_id, interaction_id }, 'interaction question answered');
      reply.send(okEnvelope({ outcome: 'answered', ended_at: endedAt }, req.id));
    },
  );
  app.post(route.path, route.options, route.handler as Parameters<KapInteractionRouteHost['post']>[2]);
}
