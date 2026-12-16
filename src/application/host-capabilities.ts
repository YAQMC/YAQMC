import type { HostCapabilities } from '@yaqmc/client';
import { defaultHostCapabilities } from '@yaqmc/client';
import { getHostBridge } from './yaqmc-runtime';

/** Central capability gate for renderer features owned by a host. */
export function hostCapabilities(): HostCapabilities {
  const bridge = getHostBridge();
  return bridge.capabilities ?? defaultHostCapabilities(bridge.kind);
}

export function hasHostCapability(capability: keyof HostCapabilities): boolean {
  return Boolean(hostCapabilities()[capability]);
}

export function supportsWindowControls(): boolean {
  return hostCapabilities().windowControls;
}

export function supportsLyricsSurfaces(): boolean {
  return hostCapabilities().lyricsSurfaces;
}
