import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAccountRuntimeForTest } from '../application/account-runtime';
import { initialPlayerState, usePlayerStore } from '../application/player-store';
import { ProviderContext } from '../application/provider-context';
import i18n from '../i18n';
import { allSongs } from '../providers/fake/fixtures';
import type { MusicProvider, ShareMusicProvider } from '../providers/music-provider';
import { SongActionsMenu } from './SongActionsMenu';

const mocks = vi.hoisted(() => ({
  writeText: vi.fn(async () => undefined),
  pushNotice: vi.fn(),
}));

vi.mock('../application/yaqmc-runtime', async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const bridge = (actual.getHostBridge as () => object)();
  return {
    ...actual,
    getHostBridge: () => ({ ...bridge, clipboard: { writeText: mocks.writeText } }),
  };
});

vi.mock('../application/plugin-notifications', () => ({
  pushPluginNotice: mocks.pushNotice,
}));

function shareProvider() {
  const getSongShareTarget = vi.fn(async (songId: string) => ({
    providerId: 'qqmusic',
    profileId: 'default',
    entityKind: 'song' as const,
    entityId: songId,
    title: 'Quiet Light',
    artists: ['Mira Vale'],
    album: 'Neon Hours',
    canonicalHttpsUrl: `https://y.qq.com/n/ryqq/songDetail/${songId}`,
  }));
  return {
    provider: {
      id: 'qqmusic',
      displayName: 'QQ Music',
      getSongShareTarget,
    } as unknown as MusicProvider & ShareMusicProvider,
    getSongShareTarget,
  };
}

function openMenu(label = 'More actions'): string[] {
  fireEvent.click(screen.getByRole('button', { name: label }));
  return screen.getAllByRole('menuitem').map((item) => item.textContent?.trim() ?? '');
}

describe('SongActionsMenu', () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    await i18n.changeLanguage('en-US');
    resetAccountRuntimeForTest();
    usePlayerStore.setState(initialPlayerState);
  });

  it('keeps one canonical item order for every song surface', () => {
    const song = allSongs[0]!;
    const { provider } = shareProvider();

    render(
      <ProviderContext.Provider value={provider}>
        <SongActionsMenu track={song} label="More actions" />
      </ProviderContext.Provider>,
    );

    expect(openMenu()).toEqual([
      'Add to queue',
      'Add to playlist',
      'Song comments',
      'Copy public song link',
      'Copy YAQMC link',
      'Copy song and artist',
    ]);
  });

  it('splices context actions around the shared items', () => {
    const song = allSongs[0]!;
    const { provider } = shareProvider();

    render(
      <ProviderContext.Provider value={provider}>
        <SongActionsMenu
          track={song}
          label="More actions"
          includeQueueAction={false}
          leadingItems={[{ id: 'play-next', label: 'Play next', action: () => undefined }]}
          trailingItems={[{ id: 'remove', label: 'Remove from queue', action: () => undefined }]}
        />
      </ProviderContext.Provider>,
    );

    expect(openMenu()).toEqual([
      'Play next',
      'Add to playlist',
      'Song comments',
      'Copy public song link',
      'Copy YAQMC link',
      'Copy song and artist',
      'Remove from queue',
    ]);
  });

  it('copies every share variant through the native clipboard', async () => {
    const song = allSongs[0]!;
    const { provider, getSongShareTarget } = shareProvider();

    render(
      <ProviderContext.Provider value={provider}>
        <SongActionsMenu track={song} label="More actions" />
      </ProviderContext.Provider>,
    );

    for (const name of ['Copy public song link', 'Copy YAQMC link', 'Copy song and artist']) {
      openMenu();
      fireEvent.click(screen.getByRole('menuitem', { name }));
    }

    await waitFor(() => expect(mocks.writeText).toHaveBeenCalledTimes(3));
    expect(mocks.writeText).toHaveBeenCalledWith(`https://y.qq.com/n/ryqq/songDetail/${song.id}`);
    expect(mocks.writeText).toHaveBeenCalledWith(
      `yaqmc://catalog/qqmusic/song?id=${encodeURIComponent(song.id)}&profileId=default`,
    );
    expect(mocks.writeText).toHaveBeenCalledWith(`${song.title} — ${song.artists[0]!.name}`);
    expect(getSongShareTarget).toHaveBeenCalledOnce();
  });
});
