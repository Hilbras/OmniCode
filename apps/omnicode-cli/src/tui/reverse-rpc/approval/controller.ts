import { isDeepStrictEqual } from 'node:util';

import type { ApprovalResponse } from '@hilbras/omnicode-api';

import { ReverseRpcController } from '#/tui/reverse-rpc/base-controller';
import type { ApprovalPanelData } from '#/tui/reverse-rpc/types';

export class ApprovalController extends ReverseRpcController<
  ApprovalPanelData,
  ApprovalResponse
> {
  protected createCancelResponse(reason: string): ApprovalResponse {
    return { decision: 'cancelled', feedback: reason };
  }

  protected override autoResolveFor(
    resolvedPayload: ApprovalPanelData,
    response: ApprovalResponse,
    queuedPayload: ApprovalPanelData,
  ): ApprovalResponse | undefined {
    if (response.decision !== 'approved') return undefined;
    if (response.scope !== 'session') return undefined;
    // The action text is not a safe key on its own: Bash's action is only the
    // first 50 characters of the command, so distinct commands can collide.
    // A session approval applies only to the same tool and the same rendered
    // arguments.
    if (resolvedPayload.tool_name !== queuedPayload.tool_name) return undefined;
    if (!isDeepStrictEqual(resolvedPayload.display, queuedPayload.display)) return undefined;
    if (resolvedPayload.action !== queuedPayload.action) return undefined;
    // Inherit the session-scoped approval. Drop `feedback` and
    // `selectedLabel` — those described the user's interaction with the
    // first request only and would be misleading on auto-resolved ones.
    return { decision: 'approved', scope: 'session' };
  }
}
