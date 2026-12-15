import { CHANNEL_HOST_COMMAND } from '@yaqmc/client';
import type { LyricsSurfaces } from './lyrics-surfaces';

export type ParsedHostCommand =
  { kind: 'surfaceAutoHide'; hidden: boolean } | { kind: 'raise' } | { kind: 'quit' };

export type SurfaceAutoHideTarget = Pick<LyricsSurfaces, 'setFullscreen'>;

export type SurfaceAutoHideClient = {
  on(event: string, listener: (...args: unknown[]) => void): unknown;
  off?(event: string, listener: (...args: unknown[]) => void): unknown;
  removeListener?(event: string, listener: (...args: unknown[]) => void): unknown;
};

/**
 * Accepted `host://command` payloads:
 * `{ surfaceAutoHide: boolean }` (plan §22.2)
 * `{ command: "raise" | "quit" }` (protocol fixtures)
 *
 * Also unwraps a Core event frame `{ channel: "host://command", payload }`.
 */
export function parseHostCommandPayload(payload: unknown): ParsedHostCommand | undefined {
  if (!payload || typeof payload !== 'object') {
    return undefined;
  }
  const record = payload as Record<string, unknown>;
  if (record.channel === CHANNEL_HOST_COMMAND && 'payload' in record) {
    return parseHostCommandPayload(record.payload);
  }
  if (typeof record.surfaceAutoHide === 'boolean') {
    return { kind: 'surfaceAutoHide', hidden: record.surfaceAutoHide };
  }
  if (record.command === 'raise') {
    return { kind: 'raise' };
  }
  if (record.command === 'quit') {
    return { kind: 'quit' };
  }
  return undefined;
}

export function handleSurfaceHostCommand(surfaces: SurfaceAutoHideTarget, payload: unknown): void {
  const parsed = parseHostCommandPayload(payload);
  if (parsed?.kind !== 'surfaceAutoHide') {
    return;
  }
  surfaces.setFullscreen(parsed.hidden);
}

/** Listener that can be attached as `client.on('host://command', listener)`. */
export function surfaceAutoHideListener(
  surfaces: SurfaceAutoHideTarget,
): (payload: unknown) => void {
  return (payload) => handleSurfaceHostCommand(surfaces, payload);
}

/**
 * Subscribe to CoreClient `host://command` and to `event` frames with that
 * channel (current CoreClient demuxes as `event`, not per-channel names).
 * Returns an unsubscribe function. Index subscribes after core ready.
 */
export function subscribeSurfaceAutoHide(
  client: SurfaceAutoHideClient,
  surfaces: SurfaceAutoHideTarget,
): () => void {
  const onCommand = surfaceAutoHideListener(surfaces);
  const onEvent = (frame: unknown) => {
    if (!frame || typeof frame !== 'object') {
      return;
    }
    const record = frame as { channel?: unknown; payload?: unknown };
    if (record.channel === CHANNEL_HOST_COMMAND) {
      onCommand(record.payload);
    }
  };
  client.on(CHANNEL_HOST_COMMAND, onCommand);
  client.on('event', onEvent);
  return () => {
    detach(client, CHANNEL_HOST_COMMAND, onCommand);
    detach(client, 'event', onEvent);
  };
}

function detach(
  client: SurfaceAutoHideClient,
  event: string,
  listener: (...args: unknown[]) => void,
): void {
  if (typeof client.off === 'function') {
    client.off(event, listener);
    return;
  }
  client.removeListener?.(event, listener);
}
