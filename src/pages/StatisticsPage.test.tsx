import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AccountListeningStatistics, StatisticsSnapshot } from '@yaqmc/client';
import { NavigationProvider } from '../application/navigation-context';
import i18n from '../i18n';

const statisticsMocks = vi.hoisted(() => ({
  useRuntime: vi.fn(),
  refresh: vi.fn(),
  exportData: vi.fn(),
  clear: vi.fn(),
}));

const officialMocks = vi.hoisted(() => ({
  useRuntime: vi.fn(),
  refresh: vi.fn(),
  loadDetail: vi.fn(),
}));

const accountMocks = vi.hoisted(() => ({
  state: 'authenticated' as 'authenticated' | 'guest',
  openDialog: vi.fn(),
}));

vi.mock('../application/statistics-runtime', () => ({
  useStatisticsRuntime: statisticsMocks.useRuntime,
}));

vi.mock('../application/official-statistics-runtime', () => ({
  useOfficialStatisticsRuntime: officialMocks.useRuntime,
}));

vi.mock('../application/account-runtime', () => ({
  useAccountStore: (selector: (state: unknown) => unknown) =>
    selector({
      snapshot: { state: accountMocks.state },
      openDialog: accountMocks.openDialog,
    }),
}));

import { StatisticsPage } from './StatisticsPage';

const populated: StatisticsSnapshot = {
  range: '30-days',
  fromMs: 0,
  toMs: 1,
  qualifiedListeningMs: 7_200_000,
  qualifiedPlayCount: 12,
  completedCount: 8,
  skippedCount: 3,
  skipRate: 0.2,
  recordCount: 15,
  databaseBytes: 2_048,
  topSongs: [
    {
      providerId: 'qqmusic',
      profileId: 'default',
      id: 'song-1',
      title: 'Signal',
      subtitle: 'Album A',
      listenedMs: 3_600_000,
      playCount: 4,
    },
  ],
  topArtists: [],
  topAlbums: [],
  daily: [{ dayStartMs: 1_700_000_000_000, listenedMs: 3_600_000, playCount: 4 }],
  qualities: [{ key: 'lossless', listenedMs: 3_600_000, playCount: 4 }],
  providers: [{ key: 'qqmusic', listenedMs: 3_600_000, playCount: 4 }],
};

const officialStatistics: AccountListeningStatistics = {
  profile: {
    rows: [
      {
        title: '偏爱歌曲排行榜',
        cards: [
          {
            id: '0:0:4',
            cmd: 4,
            title: '你的听歌周榜',
            subtitle: '你的听歌周榜',
            cover: { src: '', alt: '', dominantColor: '#53606f' },
            year: 0,
            trackCount: 10,
            expandable: true,
            tjReport: 'profile-track',
            type: 3,
            url: '',
            singerId: 0,
            ext: null,
          },
        ],
      },
    ],
  },
  musicGene: {
    currentMonth: 12,
    monthlyPlayCounts: [
      { month: 11, playCount: 145 },
      { month: 12, playCount: 51 },
    ],
    listeningReportShowType: 10,
    ages: [
      {
        label: '15岁',
        keyword: '音乐年龄',
        slogan: '耳机放着中学生广播体操',
        changeAge: 0,
        changeAgeTag: '岁月静好',
        pic: '',
        showType: 30,
      },
    ],
    bpm: {
      label: 'BPM 3档',
      keyword: '耳感 BPM',
      slogan: '',
      minScore: 88,
      maxScore: 114,
      pic: '',
      showType: 51,
      cardBpmActExt: [],
    },
    mbti: {
      id: '6000',
      label: 'INTJ',
      englishLabel: '',
      keyword: '我的人格',
      slogan: '神秘的「理性能力者」',
      pic: '',
      showType: 54,
    },
    realMbti: null,
    timePreference: {
      id: '3',
      label: '日暮耳机党',
      englishLabel: '',
      keyword: '时段口味',
      slogan: '',
      pic: '',
      showType: 70,
    },
    characterColor: {
      id: '6023',
      label: '水墨蓝',
      englishLabel: '',
      keyword: '性格色彩',
      slogan: '',
      pic: '',
      showType: 80,
    },
    genres: [
      {
        id: '7',
        label: '流行',
        englishLabel: 'Pop',
        keyword: '新鲜发现',
        slogan: '',
        pic: '',
        showType: 41,
      },
    ],
    singers: [
      {
        id: '5021',
        label: '卫兰',
        englishLabel: '',
        keyword: '新鲜发现',
        slogan: '',
        pic: '',
        showType: 21,
      },
    ],
    statuses: [
      {
        key: 'loneliness',
        label: '孤独值',
        value: 63,
        change: 27,
        pic: '',
        showType: 90,
        statusTimes: '[]',
      },
    ],
    statusIndexShowType: 90,
    grooving: { label: '1级', keyword: '律动感', slogan: '', level: 0, pic: '', showType: 53 },
    slowDegree: null,
    description: '你最近会在音乐中为自己注入满满斗志与能量。',
    sortArray: [90, 54, 30, 70, 80, 51, 53, 41],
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
  power: {
    todayListenTimeSeconds: 5400,
    level: {
      level: 7,
      value: 30335,
      name: 'S7',
      icon: '',
      currentValue: 22000,
      nextValue: 35779,
      reachMaxLevel: false,
      isHugeVip: false,
      nextLevelNums: 0,
      nextLevelIcon: '',
    },
    medalNum: 34,
    nick: 'Listener',
    headPic: '',
    equityText: '已享',
    equities: [{ eType: 12, name: '专属头像', icon: '', scheme: 'https://y.qq.com/equity' }],
    isHugeVip: false,
    friendRank: {
      myRankNo: 2,
      myPlayTimeSeconds: 3600,
      myLikeNum: 0,
      hasMore: false,
      rankno: 120261215,
      entries: [
        {
          uin: '10002',
          nick: 'Alice',
          pic: '',
          playTimeSeconds: 4273,
          rankNo: 1,
          likeNum: 2,
          likeStatus: 1,
          powerName: 'S14',
          powerIcon: '',
        },
      ],
    },
  },
};

function renderPage(onNavigate = vi.fn()) {
  return {
    onNavigate,
    ...render(
      <NavigationProvider onNavigate={onNavigate}>
        <StatisticsPage />
      </NavigationProvider>,
    ),
  };
}

describe('StatisticsPage', () => {
  beforeEach(async () => {
    await i18n.changeLanguage('en-US');
    statisticsMocks.refresh.mockReset().mockResolvedValue(populated);
    statisticsMocks.exportData.mockReset().mockResolvedValue(null);
    statisticsMocks.clear.mockReset().mockResolvedValue({ deletedSessions: 2, revision: 3 });
    statisticsMocks.useRuntime.mockReset().mockImplementation(() => ({
      resource: { status: 'ready', data: populated, error: null },
      refresh: statisticsMocks.refresh,
      exportData: statisticsMocks.exportData,
      clear: statisticsMocks.clear,
    }));
    officialMocks.refresh.mockReset().mockResolvedValue(officialStatistics);
    officialMocks.loadDetail.mockReset().mockResolvedValue(null);
    officialMocks.useRuntime.mockReset().mockImplementation(() => ({
      resource: { status: 'ready', data: officialStatistics, error: null },
      details: {},
      refresh: officialMocks.refresh,
      loadDetail: officialMocks.loadDetail,
    }));
    accountMocks.state = 'authenticated';
    accountMocks.openDialog.mockReset();
  });

  it('renders metrics and accessible range tabs with keyboard activation', () => {
    const { onNavigate } = renderPage();
    expect(screen.getByRole('tablist', { name: 'Statistics range' })).toBeInTheDocument();
    const thirtyDays = screen.getByRole('tab', { name: '30 days' });
    expect(thirtyDays).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByText('12')).toBeInTheDocument();
    expect(screen.getByText('20%')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Signal/ }));
    expect(onNavigate).toHaveBeenCalledWith({ page: 'song', id: 'song-1' });

    thirtyDays.focus();
    fireEvent.keyDown(thirtyDays, { key: 'ArrowRight' });
    expect(screen.getByRole('tab', { name: '1 year' })).toHaveFocus();
    expect(statisticsMocks.useRuntime).toHaveBeenLastCalledWith('365-days');
  });

  it('exports through the runtime and requires a second action before clearing', async () => {
    statisticsMocks.exportData.mockResolvedValue({
      path: 'D:\\YAQMC-statistics.json',
      bytes: 120,
      sessionCount: 5,
    });
    renderPage();

    fireEvent.click(screen.getByRole('button', { name: 'Export JSON' }));
    await waitFor(() => expect(statisticsMocks.exportData).toHaveBeenCalledWith('json'));
    expect(await screen.findByRole('status')).toHaveTextContent('Exported 5 listening sessions.');

    fireEvent.click(screen.getByRole('button', { name: 'Clear statistics' }));
    expect(statisticsMocks.clear).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Confirm clear' }));
    await waitFor(() => expect(statisticsMocks.clear).toHaveBeenCalledOnce());
    expect(await screen.findByRole('status')).toHaveTextContent('Cleared 2 listening sessions.');
  });

  it('shows a stable empty state without ranking placeholders', () => {
    statisticsMocks.useRuntime.mockReturnValue({
      resource: {
        status: 'ready',
        data: { ...populated, recordCount: 0, topSongs: [], daily: [] },
        error: null,
      },
      refresh: statisticsMocks.refresh,
      exportData: statisticsMocks.exportData,
      clear: statisticsMocks.clear,
    });
    renderPage();
    expect(screen.getByRole('heading', { name: 'No listening statistics yet' })).toBeVisible();
    expect(screen.queryByRole('heading', { name: 'Top songs' })).not.toBeInTheDocument();
  });

  it('switches to the official listening profile and requests the selected card', async () => {
    renderPage();
    expect(officialMocks.useRuntime).toHaveBeenLastCalledWith(false);

    fireEvent.click(screen.getByRole('tab', { name: 'Official listening profile' }));
    expect(officialMocks.useRuntime).toHaveBeenLastCalledWith(true);
    expect(screen.getByRole('heading', { name: 'Music gene' })).toBeVisible();
    expect(screen.getByText('你最近会在音乐中为自己注入满满斗志与能量。')).toBeVisible();
    expect(screen.getByRole('heading', { name: '偏爱歌曲排行榜' })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'Listening time & sound power' })).toBeVisible();
    expect(screen.getByText('S7')).toBeVisible();
    expect(screen.getByText('Alice')).toBeVisible();
    expect(screen.getByText('S14')).toBeVisible();
    expect(screen.getByText('Ranked #2 · 1 hr today')).toBeVisible();
    expect(
      screen.getByRole('progressbar', { name: 'Sound power level progress: S7' }),
    ).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Open “你的听歌周榜”' }));
    await waitFor(() =>
      expect(officialMocks.loadDetail).toHaveBeenCalledWith('0:0:4', {
        cmd: 4,
        tjReport: 'profile-track',
        ext: null,
      }),
    );
    expect(screen.getByRole('dialog', { name: '你的听歌周榜' })).toBeVisible();
  });

  it('folds zero-minute friends while keeping the current user visible', () => {
    const power = officialStatistics.power;
    if (!power) throw new Error('officialStatistics fixture is missing power data');
    const leader = power.friendRank.entries[0];
    if (!leader) throw new Error('officialStatistics fixture is missing friend rank data');
    const rankedStatistics: AccountListeningStatistics = {
      ...officialStatistics,
      power: {
        ...power,
        friendRank: {
          ...power.friendRank,
          myRankNo: 2,
          myPlayTimeSeconds: 0,
          entries: [
            leader,
            { ...leader, uin: '10001', nick: 'Current Listener', playTimeSeconds: 0, rankNo: 2 },
            { ...leader, uin: '10003', nick: 'Zero Listener', playTimeSeconds: 0, rankNo: 3 },
          ],
        },
      },
    };
    officialMocks.useRuntime.mockImplementation(() => ({
      resource: { status: 'ready', data: rankedStatistics, error: null },
      details: {},
      refresh: officialMocks.refresh,
      loadDetail: officialMocks.loadDetail,
    }));

    renderPage();
    fireEvent.click(screen.getByRole('tab', { name: 'Official listening profile' }));

    expect(screen.getByText('Current Listener')).toBeVisible();
    expect(screen.queryByText('Zero Listener')).not.toBeInTheDocument();
    const toggle = screen.getByRole('button', { name: 'Show 1 more (0 min today)' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');

    fireEvent.click(toggle);

    expect(screen.getByText('Zero Listener')).toBeVisible();
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(toggle).toHaveTextContent('Hide 0-minute friends');
  });

  it('prompts signed-out listeners to open the QQ Music login dialog', () => {
    accountMocks.state = 'guest';
    renderPage();
    fireEvent.click(screen.getByRole('tab', { name: 'Official listening profile' }));
    expect(
      screen.getByRole('heading', { name: 'Sign in to view your official listening profile' }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Sign in to QQ Music' }));
    expect(accountMocks.openDialog).toHaveBeenCalledOnce();
  });
});
