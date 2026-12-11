import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAccountRuntimeForTest, useAccountStore } from '../application/account-runtime';
import { initialPlayerState, usePlayerStore } from '../application/player-store';
import { ProviderContext } from '../application/provider-context';
import type { AccountSnapshot, FavoriteMutationResult, Song } from '../domain/music';
import i18n from '../i18n';
import { allSongs } from '../providers/fake/fixtures';
import { qqMusicProvider } from '../providers/qqmusic/qq-music-provider';
import { FavoriteButton } from './FavoriteButton';

function qqTrack(): Song {
  return {
    ...allSongs[0]!,
    id: 'qqmusic:track:SANITIZED_TRACK_A',
    isFavorite: false,
    provider: {
      providerId: 'qqmusic',
      profileId: 'default',
      trackId: 'SANITIZED_TRACK_A',
      numericId: 1001,
    },
  };
}

function authenticatedSnapshot(favoriteWrite = true): AccountSnapshot {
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
      favoriteWrite,
      playlistRead: true,
      playlistWrite: false,
      recentHistoryRead: true,
    },
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((nextResolve) => {
    resolve = nextResolve;
  });
  return { promise, resolve };
}

describe('FavoriteButton', () => {
  beforeEach(async () => {
    vi.restoreAllMocks();
    await i18n.changeLanguage('en-US');
    resetAccountRuntimeForTest();
    usePlayerStore.setState(initialPlayerState);
    useAccountStore.setState({ snapshot: authenticatedSnapshot() });
  });

  it('toggles the favorite without bubbling to the surrounding row', async () => {
    const track = qqTrack();
    const pending = deferred<FavoriteMutationResult>();
    const setFavorite = vi
      .spyOn(qqMusicProvider, 'setFavorite')
      .mockImplementation(() => pending.promise);
    const rowClick = vi.fn();

    render(
      <div onClick={rowClick}>
        <ProviderContext.Provider value={qqMusicProvider}>
          <FavoriteButton track={track} />
        </ProviderContext.Provider>
      </div>,
    );

    fireEvent.click(screen.getByRole('button', { name: `Add ${track.title} to Favorites` }));

    expect(rowClick).not.toHaveBeenCalled();
    await waitFor(() => expect(setFavorite).toHaveBeenCalledOnce());
    expect(setFavorite.mock.calls[0]![0]).toMatchObject({
      trackId: 'qqmusic:track:SANITIZED_TRACK_A',
      favorite: true,
    });
    // 乐观更新期间按钮保持可见状态并临时禁用, 避免连点.
    expect(
      screen.getByRole('button', { name: `Updating favorite for ${track.title}` }),
    ).toBeDisabled();
  });

  it('is disabled when the account cannot write favorites', () => {
    useAccountStore.setState({ snapshot: authenticatedSnapshot(false) });
    const track = qqTrack();

    render(
      <ProviderContext.Provider value={qqMusicProvider}>
        <FavoriteButton track={track} />
      </ProviderContext.Provider>,
    );

    expect(screen.getByRole('button', { name: `Add ${track.title} to Favorites` })).toBeDisabled();
  });

  it('shows the current state as a removal affordance', () => {
    const track = qqTrack();
    useAccountStore.setState({ favoriteByTrackId: { [track.id]: true } });

    render(
      <ProviderContext.Provider value={qqMusicProvider}>
        <FavoriteButton track={track} />
      </ProviderContext.Provider>,
    );

    expect(
      screen.getByRole('button', { name: `Remove ${track.title} from Favorites` }),
    ).toHaveAttribute('data-active', 'true');
  });
});
