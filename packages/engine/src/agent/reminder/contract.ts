import { createDecorator } from '@hilbras/omnicode-base/di/instantiation';
import type { IDisposable } from '@hilbras/omnicode-base/di/lifecycle';
import type { ContextMessage } from '#/agent/contextMemory/types';
import type { ContentPart, ToolDescription as Tool } from '#human/llm/message';

export interface ContextInjectionContext<D = unknown> {
  readonly injectedPositions: readonly number[];
  readonly lastInjectedAt: number | null;
  readonly lastInjection?: ContextMessage;
  readonly lastDisclosure?: D;
  readonly isNewTurn: boolean;
}

export interface ContextInjectionMessage {
  readonly role: 'user' | 'system';
  readonly content: readonly ContentPart[];
  readonly tools?: readonly Tool[];
}

export type ContextInjectionContent =
  | string
  | readonly ContentPart[]
  | { readonly message: ContextInjectionMessage };

export interface ContextInjectionResult<D = unknown> {
  readonly content: ContextInjectionContent;
  readonly disclosure?: D;
}

export type ContextInjectionProvider<D = unknown> = (
  context: ContextInjectionContext<D>,
) =>
  | ContextInjectionContent
  | ContextInjectionResult<D>
  | undefined
  | Promise<ContextInjectionContent | ContextInjectionResult<D> | undefined>;

export interface ReminderRegistration extends IDisposable {}

export interface ReminderNotification {
  readonly variant: string;
  readonly ownerPromptId?: string;
}

export interface IAgentReminderService {
  readonly _serviceBrand: undefined;
  register<D = unknown>(
    variant: string,
    provider: ContextInjectionProvider<D>,
  ): ReminderRegistration;
  notify(content: string, notification: ReminderNotification): void;
  reconcileWhenIdle(variant: string): Promise<void>;
}

export const IAgentReminderService = createDecorator<IAgentReminderService>('agentReminderService');
