import { z } from 'zod';

import { okEnvelope } from '../envelope';
import { defineRoute } from '../middleware/defineRoute';

interface ClientConfigRouteHost {
  get(
    path: string,
    options: { preHandler: unknown[]; schema?: Record<string, unknown> },
    handler: (
      req: { id: string; params: unknown },
      reply: { send(payload: unknown): unknown },
    ) => Promise<void> | void,
  ): unknown;
}

const paramsSchema = z.object({ name: z.string().min(1) });

const responseSchema = z.object({
  name: z.string(),
  config: z.unknown().nullable(),
});

export function registerKapClientConfigRoutes(app: ClientConfigRouteHost): void {
  const route = defineRoute(
    {
      method: 'GET',
      path: '/client-configs/{name}',
      params: paramsSchema,
      success: { data: responseSchema },
      description: 'Read a client config value (KAP dialect)',
      tags: ['config'],
    },
    async (req, reply) => {
      reply.send(okEnvelope({ name: req.params.name, config: null }, req.id));
    },
  );
  app.get(route.path, route.options, route.handler as Parameters<ClientConfigRouteHost['get']>[2]);
}
