import { bindPlaybackOrigin } from './player-store';
import { useEffect } from 'react';
import type { ContinuationSnapshot } from '@yaqmc/client';
import type { PlaybackSourceSelection, Song } from '../domain/music';
import i18n from '../i18n';
import { pushPluginNotice } from './plugin-notifications';
import { getHostBridge, getYaqmcClient } from './yaqmc-runtime';
import { setPlayerCommandAdapter, type PlayerCommand } from './player-command-adapter';
import {
  usePlayerStore,
  type AuthoritativePlayerSnapshot,
  type PlaybackFailure,
  type PlaybackOrder,
  type PlaybackState,
  type QueueEntry,
  type RepeatMode,
} from './player-store';

interface NativePlayerSnapshot {
  queue: Song[];
  queueEntries: QueueEntry[];
  currentIndex: number | null;
  currentQueueEntryId: string | null;
  positionMs: number;
  isPlaying: boolean;
  volume: number;
  isMuted: boolean;
  repeat: RepeatMode;
  playbackOrder: PlaybackOrder;
  shuffle: boolean;
  shuffleTraversal: string[];
  shuffleCursor: number;
  playbackHistory: string[];
  historyCursor: number;
  upcomingQueueEntryIds: string[];
  playbackState: PlaybackState;
  playbackDurationMs: number | null;
  playbackError?: PlaybackFailure | null;
  sourceSelection?: PlaybackSourceSelection | null;
  sessionId?: number;
  snapshotRevision?: number;
  sourceGeneration?: number;
  lastSeekRevision?: number;
  sampledAtMs?: number;
}

export const isNativeRuntime = getHostBridge().kind !== 'fake';

function toAuthoritativeSnapshot(snapshot: NativePlayerSnapshot): AuthoritativePlayerSnapshot {
  return {
    ...snapshot,
    currentIndex: snapshot.currentIndex ?? -1,
    sourceSelection: snapshot.sourceSelection ?? null,
    playbackError: snapshot.playbackError ?? null,
  };
}

async function invokePlayerCommand(command: PlayerCommand): Promise<void> {
  const client = getYaqmcClient();
  switch (command.type) {
    case 'hydrateQueue':
      await client.player.hydrateQueue(command.tracks);
      return;
    case 'playTracks': {
      const snapshot = await client.player.playTracks({
        tracks: command.tracks,
        startAtId: command.startAtId ?? null,
        shuffle: command.shuffle ?? null,
      });
      bindPlaybackOrigin(command.tracks, snapshot.queueEntries);
      return;
    }
    case 'startContinuation':
      await client.continuation.start({
        providerId: command.providerId,
        kind: command.kind,
        tracks: command.tracks,
        startAtId: command.startAtId ?? null,
        seedTrackIds: command.seedTrackIds ?? [],
      });
      return;
    case 'playFromQueue':
      await client.player.playFromQueue(command.index);
      return;
    case 'playQueueEntry':
      await client.player.playQueueEntry(command.entryId);
      return;
    case 'playNextQueueEntry':
      await client.player.playNextQueueEntry(command.entryId);
      return;
    case 'togglePlayback':
      await client.player.toggle();
      return;
    case 'next':
      await client.player.next();
      return;
    case 'previous':
      await client.player.previous();
      return;
    case 'seek':
      await client.player.seek(command.positionMs);
      return;
    case 'setVolume':
      await client.player.setVolume(command.volume);
      return;
    case 'toggleMuted':
      await client.player.toggleMuted();
      return;
    case 'toggleShuffle':
      await client.player.toggleShuffle();
      return;
    case 'setShuffle':
      await client.player.setShuffle(command.enabled);
      return;
    case 'setQuality': {
      const state = usePlayerStore.getState();
      const reference = state.queue[state.currentIndex]?.provider;
      if (!reference?.trackId.trim()) {
        throw new Error('The current track has no music provider reference.');
      }
      await client.invoke('provider_set_current_quality', {
        providerId: reference.providerId,
        profileId: reference.profileId,
        quality: command.quality,
      });
      return;
    }
    case 'cycleRepeat':
      await client.player.cycleRepeat();
      return;
    case 'setRepeat':
      await client.player.setRepeat(command.mode);
      return;
    case 'setPrimaryPlaybackMode':
      await client.player.setPrimaryPlaybackMode(command.mode);
      return;
    case 'addToQueue':
      await client.player.addToQueue(command.song);
      return;
    case 'addTracksToQueue':
      await client.player.addTracksToQueue(command.tracks);
      return;
    case 'removeFromQueue':
      await client.player.removeFromQueue(command.index);
      return;
    case 'removeQueueEntry':
      await client.player.removeQueueEntry(command.entryId);
      return;
    case 'reorderQueueEntry':
      await client.player.reorderQueueEntry(command.entryId, command.targetIndex);
  }
}

export function useNativePlayerRuntime(): void {
  useEffect(() => {
    if (!isNativeRuntime) return;
    let active = true;
    let receivedSnapshotEvent = false;
    let continuationNotificationRevision = 0;
    const client = getYaqmcClient();

    setPlayerCommandAdapter(invokePlayerCommand);

    const unlisten = client.on('player://snapshot', (payload) => {
      if (active) {
        receivedSnapshotEvent = true;
        usePlayerStore.getState().applyExternalSnapshot(toAuthoritativeSnapshot(payload));
      }
    });
    const unlistenApi = client.on('api://event', (event) => {
      if (!active || event.type !== 'continuation.changed') return;
      const snapshot = event.data as Partial<ContinuationSnapshot>;
      const revision = snapshot.notificationRevision ?? 0;
      if (
        revision <= continuationNotificationRevision ||
        snapshot.terminalReason !== 'provider-error'
      ) {
        return;
      }
      continuationNotificationRevision = revision;
      pushPluginNotice({
        pluginId: 'app.continuation',
        pluginName: 'YAQMC',
        level: 'warning',
        message: i18n.t('player:continuationStopped'),
      });
    });

    void client.player
      .snapshot()
      .then((snapshot) => {
        if (active && !receivedSnapshotEvent)
          usePlayerStore.getState().applyExternalSnapshot(toAuthoritativeSnapshot(snapshot));
      })
      .catch(() => undefined);

    return () => {
      active = false;
      unlisten();
      unlistenApi();
      setPlayerCommandAdapter(null);
    };
  }, []);
}
