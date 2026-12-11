import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAccountRuntimeForTest, useAccountStore } from '../application/account-runtime';
import { initialPlayerState, usePlayerStore } from '../application/player-store';
import { ProviderContext } from '../application/provider-context';
import type { AccountSnapshot } from '../domain/music';
import i18n from '../i18n';
import { allSongs } from '../providers/fake/fixtures';
import { qqMusicProvider } from '../providers/qqmusic/qq-music-provider';
import { RecommendationSongGrid } from './RecommendationSongGrid';

function authenticatedSnapshot(): AccountSnapshot {
  return {
    state: 'authenticated',
    profileId: 'default',
    profile: { avatarUrl: null, nickname: 'Listener', maskedIdentity: '10******01' },
    entitlement: {
      tier: 'free',
      membership: 'active',
      expiresAtMs: null,
      permittedQualities: ['standard'],
      observedMaximumQuality: 'standard',
      restrictions: [],
    },
    revision: 3,
    capabilities: {
      qrLogin: true,
      favoriteRead: true,
      favoriteWrite: true,
      playlistRead: true,
      playlistWrite: false,
      recentHistoryRead: true,
    },
  };
}

function renderGrid(songs: Parameters<typeof RecommendationSongGrid>[0]['songs']) {
  return render(
    <ProviderContext.Provider value={qqMusicProvider}>
      <RecommendationSongGrid songs={songs} />
    </ProviderContext.Provider>,
  );
}

function favoriteLabel(title: string, isFavorite: boolean): string {
  return `${isFavorite ? 'Remove' : 'Add'} ${title} ${isFavorite ? 'from' : 'to'} Favorites`;
}

describe('RecommendationSongGrid row actions', () => {
  beforeEach(async () => {
    vi.restoreAllMocks();
    await i18n.changeLanguage('en-US');
    resetAccountRuntimeForTest();
    usePlayerStore.setState(initialPlayerState);
  });

  it('starts playback when the row itself is activated', () => {
    const songs = allSongs.slice(0, 2);
    renderGrid(songs);

    fireEvent.click(screen.getAllByRole('row')[0]!);

    expect(usePlayerStore.getState().queue).toEqual(songs);
  });

  it('does not start playback when the row menu is opened', () => {
    const songs = allSongs.slice(0, 2);
    renderGrid(songs);

    fireEvent.click(screen.getByRole('button', { name: `More actions for ${songs[0]!.title}` }));

    expect(screen.getByRole('menu')).toBeInTheDocument();
    expect(usePlayerStore.getState().queue).toEqual([]);
  });

  it('does not start playback when a row menu item is chosen', () => {
    const songs = allSongs.slice(0, 2);
    renderGrid(songs);

    fireEvent.click(screen.getByRole('button', { name: `More actions for ${songs[0]!.title}` }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Add to queue' }));

    expect(usePlayerStore.getState().queue).toEqual([songs[0]]);
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('does not start playback when the heart is clicked', () => {
    useAccountStore.setState({ snapshot: authenticatedSnapshot() });
    // 收藏需要 provider 侧的可写歌曲引用, 因此这里补上 provider 元数据.
    const songs = allSongs.slice(0, 2).map((song, index) => ({
      ...song,
      provider: {
        providerId: 'qqmusic',
        profileId: 'default',
        trackId: `TRACK_${index}`,
        numericId: 1000 + index,
      },
    }));
    renderGrid(songs);

    const song = songs[0]!;
    const heart = screen.getByRole('button', {
      name: favoriteLabel(song.title, Boolean(song.isFavorite)),
    });
    expect(heart).toBeEnabled();

    fireEvent.click(heart);

    expect(usePlayerStore.getState().queue).toEqual([]);
  });
});
