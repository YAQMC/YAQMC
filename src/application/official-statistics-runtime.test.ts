import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  AccountListeningStatistics,
  AccountListeningStatisticsDetail,
  AccountSnapshot,
  HostBridge,
} from '@yaqmc/client';

const runtimeMocks = vi.hoisted(() => ({
  invoke: vi.fn(),
}));

const accountMocks = vi.hoisted(() => ({
  snapshot: null as AccountSnapshot | null,
}));

vi.mock('./account-runtime', () => ({
  useAccountStore: (selector: (state: unknown) => unknown) =>
    selector({ snapshot: accountMocks.snapshot }),
}));

vi.mock('./yaqmc-runtime', async () => {
  const { YaqmcClient } = await import('@yaqmc/client');
  const bridge = {
    kind: 'electron' as const,
    windowRole: 'main' as const,
    window: {
      minimize: async () => undefined,
      toggleMaximize: async () => undefined,
      close: async () => undefined,
      setFullscreen: async () => undefined,
    },
    shell: { openExternal: async () => undefined },
    dialog: { pickSave: async () => null, pickFile: async () => null },
    invoke: runtimeMocks.invoke,
    listen: () => () => undefined,
  };
  const client = new YaqmcClient(bridge as HostBridge);
  client.markReady();
  return { getYaqmcClient: () => client };
});

import { useOfficialStatisticsRuntime } from './official-statistics-runtime';

function authenticatedSnapshot(profileId = 'default', revision = 1): AccountSnapshot {
  return {
    providerId: 'qqmusic',
    profileId,
    state: 'authenticated',
    profile: { avatarUrl: null, nickname: 'Listener', maskedIdentity: '10******01' },
    entitlement: {
      tier: 'green-diamond',
      membership: 'active',
      expiresAtMs: null,
      permittedQualities: ['high'],
      observedMaximumQuality: 'high',
      restrictions: [],
    },
    revision,
    capabilities: {
      qrLogin: true,
      favoriteRead: true,
      favoriteWrite: true,
      playlistRead: true,
      playlistWrite: true,
      recentHistoryRead: true,
    },
  };
}

function overview(): AccountListeningStatistics {
  return {
    profile: {
      rows: [
        {
          title: '触动回忆的挚爱',
          cards: [
            {
              id: '1:0:17',
              cmd: 17,
              title: '2025年曾经挚爱收藏',
              subtitle: '2025年12月的红心收藏',
              cover: { src: '', alt: '', dominantColor: '#53606f' },
              year: 2025,
              trackCount: 6,
              expandable: true,
              tjReport: 'card-a',
              type: 3,
              url: '',
              singerId: 0,
              ext: { userMusicProfileSvr_year: '2025' },
            },
            {
              id: '1:1:17',
              cmd: 17,
              title: '2024年曾经挚爱收藏',
              subtitle: '2024年12月的红心收藏',
              cover: { src: '', alt: '', dominantColor: '#53606f' },
              year: 2024,
              trackCount: 15,
              expandable: true,
              tjReport: 'card-b',
              type: 3,
              url: '',
              singerId: 0,
              ext: { userMusicProfileSvr_year: '2024' },
            },
          ],
        },
      ],
    },
    musicGene: {
      currentMonth: 12,
      monthlyPlayCounts: [{ month: 12, playCount: 51 }],
      listeningReportShowType: 10,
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
      mbti: { id: '', label: '', englishLabel: '', keyword: '', slogan: '', pic: '', showType: 0 },
      realMbti: null,
      timePreference: {
        id: '',
        label: '',
        englishLabel: '',
        keyword: '',
        slogan: '',
        pic: '',
        showType: 0,
      },
      characterColor: {
        id: '',
        label: '',
        englishLabel: '',
        keyword: '',
        slogan: '',
        pic: '',
        showType: 0,
      },
      genres: [],
      singers: [],
      statuses: [],
      statusIndexShowType: 0,
      grooving: { label: '', keyword: '', slogan: '', level: 0, pic: '', showType: 0 },
      slowDegree: null,
      description: 'description',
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
  };
}

function detail(title: string): AccountListeningStatisticsDetail {
  return {
    title,
    subtitle: '',
    cover: { src: '', alt: '', dominantColor: '#53606f' },
    tracks: [],
    tjReport: '',
    isShowAutoplay: false,
    autoplayAbtId: '',
    stat: { cacheStatus: 0, cacheUpdateTime: 0, now: 0, sameSingerId: 0 },
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((accept, deny) => {
    resolve = accept;
    reject = deny;
  });
  return { promise, resolve, reject };
}

describe('useOfficialStatisticsRuntime', () => {
  beforeEach(() => {
    runtimeMocks.invoke.mockReset();
    accountMocks.snapshot = authenticatedSnapshot();
  });

  it('loads lazily once and keeps the overview when the tab is toggled', async () => {
    runtimeMocks.invoke.mockResolvedValue(overview());
    const { result, rerender } = renderHook(
      ({ enabled }) => useOfficialStatisticsRuntime(enabled),
      { initialProps: { enabled: false } },
    );

    expect(runtimeMocks.invoke).not.toHaveBeenCalled();
    rerender({ enabled: true });
    await waitFor(() => expect(result.current.resource.status).toBe('ready'));
    expect(runtimeMocks.invoke).toHaveBeenCalledWith('qqmusic_account_listening_statistics');

    runtimeMocks.invoke.mockClear();
    rerender({ enabled: false });
    rerender({ enabled: true });
    await act(async () => Promise.resolve());
    expect(runtimeMocks.invoke).not.toHaveBeenCalled();
    expect(result.current.resource.status).toBe('ready');
  });

  it('tracks same-cmd cards separately and keeps detail failures local to the card', async () => {
    runtimeMocks.invoke.mockImplementation((method: string, params?: { tjReport?: string }) => {
      if (method === 'qqmusic_account_listening_statistics') {
        return Promise.resolve(overview());
      }
      if (method === 'qqmusic_account_listening_statistics_detail') {
        if (params?.tjReport === 'card-a') return Promise.resolve(detail('2025 card'));
        return Promise.reject(new Error('card-b failed'));
      }
      throw new Error(`unexpected ${method}`);
    });
    const { result, rerender } = renderHook(
      ({ enabled }) => useOfficialStatisticsRuntime(enabled),
      { initialProps: { enabled: true } },
    );
    await waitFor(() => expect(result.current.resource.status).toBe('ready'));

    const cardA = { cmd: 17, tjReport: 'card-a', ext: { userMusicProfileSvr_year: '2025' } };
    const cardB = { cmd: 17, tjReport: 'card-b', ext: { userMusicProfileSvr_year: '2024' } };
    await act(async () => {
      await result.current.loadDetail('1:0:17', cardA);
      await result.current.loadDetail('1:1:17', cardB);
    });

    expect(result.current.details['1:0:17']).toMatchObject({
      status: 'ready',
      data: { title: '2025 card' },
    });
    expect(result.current.details['1:1:17']).toMatchObject({
      status: 'error',
      error: 'card-b failed',
    });
    expect(result.current.resource.status).toBe('ready');

    runtimeMocks.invoke.mockImplementation((method: string) => {
      if (method === 'qqmusic_account_listening_statistics_detail') {
        return Promise.resolve(detail('2024 card'));
      }
      throw new Error(`unexpected ${method}`);
    });
    await act(async () => {
      await result.current.loadDetail('1:1:17', cardB);
    });
    expect(result.current.details['1:1:17']).toMatchObject({
      status: 'ready',
      data: { title: '2024 card' },
    });
    expect(rerender).toBeTypeOf('function');
  });

  it('clears cached details on refresh and ignores an older account response', async () => {
    const firstAccount = deferred<AccountListeningStatistics>();
    runtimeMocks.invoke.mockImplementation((method: string) => {
      if (method === 'qqmusic_account_listening_statistics') {
        return firstAccount.promise;
      }
      throw new Error(`unexpected ${method}`);
    });
    accountMocks.snapshot = authenticatedSnapshot('profile-a', 1);
    const { result, rerender } = renderHook(
      ({ enabled }) => useOfficialStatisticsRuntime(enabled),
      { initialProps: { enabled: true } },
    );
    await act(async () => Promise.resolve());
    expect(result.current.resource.status).toBe('loading');

    const secondAccountData = overview();
    runtimeMocks.invoke.mockResolvedValue(secondAccountData);
    accountMocks.snapshot = authenticatedSnapshot('profile-b', 2);
    rerender({ enabled: true });
    await waitFor(() => expect(result.current.resource.status).toBe('ready'));

    firstAccount.resolve(overview());
    await act(async () => Promise.resolve());
    expect(result.current.resource.data).toBe(secondAccountData);

    runtimeMocks.invoke.mockClear().mockResolvedValue(secondAccountData);
    await act(async () => {
      await result.current.loadDetail('1:0:17', {
        cmd: 17,
        tjReport: 'card-a',
        ext: { userMusicProfileSvr_year: '2025' },
      });
      await result.current.refresh();
    });
    expect(result.current.details).toEqual({});
    expect(runtimeMocks.invoke).toHaveBeenCalledWith('qqmusic_account_listening_statistics');
  });
});
