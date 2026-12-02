import type { Scope } from '@hilbras/omnicode-core';
import { WebSocketServer } from 'ws';

import type { CredentialValidator } from '../../../services/auth/credentials';
import type { TranscriptService } from '../../../services/transcript/transcriptService';
import { type IConnectionRegistry } from '../connectionRegistry';
import type { SessionEventBroadcaster } from './sessionEventBroadcaster';
import type { JournalLogger } from './sessionEventJournal';
import { WsConnectionV1 } from './wsConnectionV1';
import {
  extractWsBearerToken,
  isLegacyKapProtocolHeader,
  selectWsBearerProtocol,
} from '../bearerProtocol';
import { KapConnectionV1 } from '../kap/kapConnection';

export const WS_PATH = '/api/v1/ws';

export interface RegisterWsV1Options {
  readonly validateCredential?: CredentialValidator;
  readonly registry: IConnectionRegistry;
  readonly broadcaster: SessionEventBroadcaster;
  readonly logger?: JournalLogger;
  readonly maxBufferSize?: number;
  readonly flushIntervalMs?: number;
  readonly maxBatchSize?: number;
  readonly highWaterMarkBytes?: number;
  readonly heartbeatIntervalMs?: number;
  readonly terminalsEnabled?: boolean;
  readonly terminalPolicy?: 'loopback' | 'any';
  readonly transcriptService?: TranscriptService;
}

export function registerWsV1(core: Scope, opts: RegisterWsV1Options): WebSocketServer {
  const wss = new WebSocketServer({ noServer: true, handleProtocols: selectWsBearerProtocol });
  const { registry, broadcaster } = opts;

  wss.on('connection', (socket, req) => {
    const protocolHeader = req.headers['sec-websocket-protocol'];
    if (isLegacyKapProtocolHeader(typeof protocolHeader === 'string' ? protocolHeader : undefined) &&
        opts.transcriptService !== undefined) {
      const transcriptService = opts.transcriptService;
      void (async () => {
        const token = extractWsBearerToken(typeof protocolHeader === 'string' ? protocolHeader : undefined);
        if (token !== null && opts.validateCredential !== undefined) {
          let ok = false;
          try {
            ok = await opts.validateCredential(token);
          } catch {
            ok = false;
          }
          if (!ok) {
            socket.close(1008, 'unauthorized');
            return;
          }
        }
        new KapConnectionV1({
          socket,
          core,
          transcriptService,
          remoteAddress: req.socket.remoteAddress ?? null,
          userAgent: req.headers['user-agent'] ?? null,
          logger: opts.logger,
        });
      })();
      return;
    }
    const conn = new WsConnectionV1({
      socket,
      core,
      broadcaster,
      connectionRegistry: registry,
      validateCredential: opts.validateCredential,
      remoteAddress: req.socket.remoteAddress ?? null,
      userAgent: req.headers['user-agent'] ?? null,
      logger: opts.logger,
      maxBufferSize: opts.maxBufferSize,
      flushIntervalMs: opts.flushIntervalMs,
      maxBatchSize: opts.maxBatchSize,
      highWaterMarkBytes: opts.highWaterMarkBytes,
      heartbeatIntervalMs: opts.heartbeatIntervalMs,
      terminalsEnabled: opts.terminalsEnabled,
      terminalPolicy: opts.terminalPolicy,
    });
    socket.on('close', () => registry.remove(conn.id));
  });

  return wss;
}
