import { FAKE_HOST_CAPABILITIES } from '../bridge';
import type {
  HostBridge,
  HostDialogBridge,
  HostShellBridge,
  HostWindowBridge,
  WindowRole,
} from '../bridge';
import { CHANNEL_PLAYER_SNAPSHOT, type ChannelName, type ChannelPayload } from '../protocol/events';
import {
  DEFAULT_PROFILE_ID,
  type AccountListeningStatistics,
  type AccountListeningStatisticsDetail,
  type ContinuationSnapshot,
  type HomeFeed,
  type PlayerSnapshot,
  type PlayTracksRequest,
  type Song,
} from '../protocol/dto';
import type { MethodName, MethodParams, MethodResult } from '../protocol/methods';

export interface FakeCatalog {
  getHome(refresh?: boolean): Promise<HomeFeed>;
}

const emptyTrait = () => ({
  id: '',
  label: '',
  englishLabel: '',
  keyword: '',
  slogan: '',
  pic: '',
  showType: 0,
});

const emptyListeningStatistics = (): AccountListeningStatistics => ({
  profile: { rows: [] },
  musicGene: {
    currentMonth: 0,
    monthlyPlayCounts: [],
    listeningReportShowType: 0,
    ages: [],
    bpm: {
      label: '',
      keyword: '',
      slogan: '',
      minScore: 0,
      maxScore: 0,
      pic: '',
      showType: 0,
      cardBpmActExt: [],
    },
    mbti: emptyTrait(),
    realMbti: null,
    timePreference: emptyTrait(),
    characterColor: emptyTrait(),
    genres: [],
    singers: [],
    statuses: [],
    statusIndexShowType: 0,
    grooving: { label: '', keyword: '', slogan: '', level: 0, pic: '', showType: 0 },
    slowDegree: null,
    description: '',
    sortArray: [],
    userInfoCard: {
      headUrl: '',
      nickName: '',
      signature: '',
      encryptionAccount: '',
      preferences: { jumpUrl: '', preferencesJumpUrl: '' },
    },
    bootstrapping: { title: '', jumpTitle: '', scheme: '', logoName: '' },
    deepseekInterpretation: {
      blockPage: 0,
      cards: null,
      ifBlock: false,
      reportFiled: '',
      tags: null,
    },
    musicTastes: [],
  },
  power: null,
});

const emptyListeningStatisticsDetail = (): AccountListeningStatisticsDetail => ({
  title: '',
  subtitle: '',
  cover: { src: '', alt: '', dominantColor: '#6b4f46' },
  tracks: [],
  tjReport: '',
  isShowAutoplay: false,
  autoplayAbtId: '',
  stat: { cacheStatus: 0, cacheUpdateTime: 0, now: 0, sameSingerId: 0 },
});

const emptySnapshot = (): PlayerSnapshot => ({
  queue: [],
  queueEntries: [],
  currentIndex: null,
  currentQueueEntryId: null,
  positionMs: 0,
  isPlaying: false,
  volume: 0.72,
  isMuted: false,
  repeat: 'off',
  playbackOrder: 'sequential',
  shuffle: false,
  shuffleTraversal: [],
  shuffleCursor: 0,
  playbackHistory: [],
  historyCursor: 0,
  upcomingQueueEntryIds: [],
  playbackState: 'paused',
  playbackDurationMs: 0,
});

function noopWindow(): HostWindowBridge {
  return {
    minimize: async () => undefined,
    toggleMaximize: async () => undefined,
    close: async () => undefined,
    setFullscreen: async () => undefined,
  };
}

function noopShell(): HostShellBridge {
  return {
    openExternal: async () => undefined,
  };
}

function unusedDialog(): HostDialogBridge {
  return {
    pickSave: async () => null,
    pickFile: async () => null,
  };
}

export function createFakeBridge(options?: {
  catalog?: FakeCatalog;
  windowRole?: WindowRole;
}): HostBridge {
  let snapshot = emptySnapshot();
  let continuation: ContinuationSnapshot = {
    active: false,
    sessionId: null,
    providerId: null,
    profileId: null,
    kind: null,
    accountGeneration: null,
    cursor: null,
    seenCount: 0,
    consecutiveEmptyBatches: 0,
    requestState: 'idle',
    terminalReason: null,
    lastErrorCode: null,
    notificationRevision: 0,
  };
  const listeners = new Map<ChannelName, Set<(payload: never) => void>>();

  function emit<C extends ChannelName>(channel: C, payload: ChannelPayload[C]): void {
    for (const handler of listeners.get(channel) ?? []) {
      (handler as (payload: ChannelPayload[C]) => void)(payload);
    }
  }

  function publish(): PlayerSnapshot {
    emit(CHANNEL_PLAYER_SNAPSHOT, snapshot);
    return snapshot;
  }

  function hydrate(tracks: Song[]): PlayerSnapshot {
    snapshot = {
      ...snapshot,
      queue: tracks,
      queueEntries: tracks.map((track, index) => ({ id: `entry-${index}`, track })),
      currentIndex: tracks.length > 0 ? 0 : null,
      currentQueueEntryId: tracks.length > 0 ? 'entry-0' : null,
      upcomingQueueEntryIds: tracks.map((_, index) => `entry-${index}`),
      playbackDurationMs: tracks[0]?.durationMs ?? 0,
      playbackState: 'paused',
      isPlaying: false,
      positionMs: 0,
    };
    return publish();
  }

  async function invoke<M extends MethodName>(
    method: M,
    ...params: MethodParams[M] extends void ? [] : [MethodParams[M]]
  ): Promise<MethodResult[M]> {
    const args = params[0];
    switch (method) {
      case 'player_snapshot':
        return snapshot as MethodResult[M];
      case 'player_hydrate_queue':
        return hydrate((args as MethodParams['player_hydrate_queue']).tracks) as MethodResult[M];
      case 'player_play_tracks': {
        const request = (args as MethodParams['player_play_tracks']).request as PlayTracksRequest;
        hydrate(request.tracks);
        snapshot = { ...snapshot, isPlaying: true, playbackState: 'playing' };
        return publish() as MethodResult[M];
      }
      case 'continuation_snapshot':
        return continuation as MethodResult[M];
      case 'continuation_start': {
        const request = (args as MethodParams['continuation_start']).request;
        hydrate(request.tracks);
        const currentIndex = request.startAtId
          ? request.tracks.findIndex((track) => track.id === request.startAtId)
          : 0;
        snapshot = {
          ...snapshot,
          currentIndex: currentIndex >= 0 ? currentIndex : 0,
          currentQueueEntryId: `entry-${currentIndex >= 0 ? currentIndex : 0}`,
          isPlaying: true,
          playbackState: 'playing',
        };
        continuation = {
          ...continuation,
          active: true,
          sessionId: (continuation.sessionId ?? 0) + 1,
          providerId: request.providerId,
          profileId: request.profileId ?? DEFAULT_PROFILE_ID,
          kind: request.kind,
          accountGeneration: 0,
          cursor: request.kind === 'guess' ? String(request.tracks.length) : '2',
          seenCount: request.tracks.length,
          terminalReason: null,
          lastErrorCode: null,
        };
        publish();
        return continuation as MethodResult[M];
      }
      case 'continuation_end':
        continuation = {
          ...continuation,
          active: false,
          requestState: 'idle',
          terminalReason: 'explicit',
        };
        return continuation as MethodResult[M];
      case 'player_play':
      case 'player_toggle':
        snapshot = {
          ...snapshot,
          isPlaying: method === 'player_play' ? true : !snapshot.isPlaying,
          playbackState: method === 'player_play' || !snapshot.isPlaying ? 'playing' : 'paused',
        };
        return publish() as MethodResult[M];
      case 'player_pause':
        snapshot = { ...snapshot, isPlaying: false, playbackState: 'paused' };
        return publish() as MethodResult[M];
      case 'player_seek':
        snapshot = {
          ...snapshot,
          positionMs: (args as MethodParams['player_seek']).positionMs,
        };
        return publish() as MethodResult[M];
      case 'player_set_volume':
        snapshot = { ...snapshot, volume: (args as MethodParams['player_set_volume']).volume };
        return publish() as MethodResult[M];
      case 'qqmusic_home': {
        if (!options?.catalog) {
          throw new Error('Fake catalog is not attached');
        }
        const refresh = (args as MethodParams['qqmusic_home']).refresh;
        return (await options.catalog.getHome(refresh)) as MethodResult[M];
      }
      case 'core_ping':
        return { ok: true } as MethodResult[M];
      case 'statistics_snapshot': {
        const range = (args as MethodParams['statistics_snapshot']).range;
        return {
          range,
          fromMs: 0,
          toMs: 0,
          qualifiedListeningMs: 0,
          qualifiedPlayCount: 0,
          completedCount: 0,
          skippedCount: 0,
          skipRate: 0,
          recordCount: 0,
          databaseBytes: 0,
          topSongs: [],
          topArtists: [],
          topAlbums: [],
          daily: [],
          qualities: [],
          providers: [],
        } as MethodResult[M];
      }
      case 'statistics_clear':
        return { deletedSessions: 0, revision: 0 } as MethodResult[M];
      case 'qqmusic_account_listening_statistics':
        return emptyListeningStatistics() as MethodResult[M];
      case 'qqmusic_account_listening_statistics_detail':
        return emptyListeningStatisticsDetail() as MethodResult[M];
      default:
        throw new Error(`${method} is not implemented on the fake bridge`);
    }
  }

  return {
    kind: 'fake',
    capabilities: FAKE_HOST_CAPABILITIES,
    windowRole: options?.windowRole ?? 'main',
    window: noopWindow(),
    shell: noopShell(),
    dialog: unusedDialog(),
    invoke,
    listen: (channel, handler) => {
      const bucket = listeners.get(channel) ?? new Set();
      bucket.add(handler as (payload: never) => void);
      listeners.set(channel, bucket);
      return () => bucket.delete(handler as (payload: never) => void);
    },
  };
}
