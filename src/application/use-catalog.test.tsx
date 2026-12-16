import { act, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { MusicProvider } from '../providers/music-provider';
import { ProviderError } from '../domain/music';
import { homeFeed, librarySnapshot } from '../providers/fake/fixtures';
import { MusicProviderRoot } from './provider-root';
import { resetAccountRuntimeForTest, useAccountStore } from './account-runtime';
import { useCatalog } from './use-catalog';

function CatalogProbe() {
  const catalog = useCatalog();
  return (
    <>
      <span data-testid="catalog-status">{catalog.status}</span>
      <span data-testid="catalog-message">{catalog.message}</span>
      <span data-testid="catalog-refreshing">{String(catalog.refreshing)}</span>
      <button type="button" onClick={catalog.retry}>
        retry catalog
      </button>
      <button type="button" onClick={catalog.refresh}>
        refresh catalog
      </button>
    </>
  );
}

describe('useCatalog', () => {
  afterEach(() => resetAccountRuntimeForTest());

  it('does not invoke account methods while loading the public catalog', async () => {
    const provider = {
      id: 'catalog-with-disabled-account',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi.fn().mockResolvedValue(homeFeed),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
      getAccountSnapshot: vi.fn().mockRejectedValue(new Error('account unavailable')),
    } satisfies MusicProvider & {
      getAccountSnapshot: () => Promise<never>;
    };

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(provider.getHome).toHaveBeenCalledTimes(1);
    expect(provider.getHome).toHaveBeenCalledWith(expect.any(AbortSignal));
    expect(provider.getLibrary).toHaveBeenCalledOnce();
    expect(provider.getAccountSnapshot).not.toHaveBeenCalled();
  });

  it('forces a home refresh when the account snapshot changes', async () => {
    const provider = {
      id: 'catalog-account-refresh',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi.fn().mockResolvedValue(homeFeed),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    expect(provider.getHome).toHaveBeenCalledTimes(1);
    act(() => {
      const current = useAccountStore.getState().snapshot;
      useAccountStore.setState({
        snapshot: {
          ...current,
          state: 'waiting-for-confirmation',
          attemptId: 'login-attempt',
          ownerLeaseId: 'owner',
          expiresAtMs: 1_800_000_000_000,
          pollAfterMs: 1_500,
          profile: null,
          entitlement: null,
          revision: current.revision + 1,
        },
      });
    });
    act(() => {
      const current = useAccountStore.getState().snapshot;
      useAccountStore.setState({
        snapshot: {
          ...current,
          state: 'authenticated',
          profile: { avatarUrl: null, nickname: 'New nickname', maskedIdentity: '10******01' },
          entitlement: {
            tier: 'green-diamond',
            membership: 'active',
            expiresAtMs: 1_800_000_000_000,
            permittedQualities: ['standard'],
            observedMaximumQuality: 'standard',
            restrictions: [],
          },
          revision: current.revision + 1,
        },
      });
    });

    await waitFor(() => expect(provider.getHome).toHaveBeenCalledTimes(2));
    expect(provider.getHome).toHaveBeenLastCalledWith(expect.any(AbortSignal), true);
  });

  it('does not rebuild home when startup session restoration settles', async () => {
    const provider = {
      id: 'catalog-startup-restore',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi.fn().mockResolvedValue(homeFeed),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    expect(provider.getHome).toHaveBeenCalledTimes(1);

    act(() => {
      const current = useAccountStore.getState().snapshot;
      useAccountStore.setState({
        snapshot: {
          ...current,
          state: 'restoring-session',
          profile: null,
          entitlement: null,
          revision: current.revision + 1,
        },
      });
    });
    act(() => {
      const current = useAccountStore.getState().snapshot;
      useAccountStore.setState({
        snapshot: {
          ...current,
          state: 'authenticated',
          profile: { avatarUrl: null, nickname: 'Restored', maskedIdentity: '10******01' },
          entitlement: {
            tier: 'green-diamond',
            membership: 'active',
            expiresAtMs: 1_800_000_000_000,
            permittedQualities: ['standard'],
            observedMaximumQuality: 'standard',
            restrictions: [],
          },
          revision: current.revision + 1,
        },
      });
    });

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(provider.getHome).toHaveBeenCalledTimes(1);
  });

  it('exposes a manual refresh that reuses the coalesced forced refresh', async () => {
    let resolveRefresh: (home: typeof homeFeed) => void = () => undefined;
    const refreshResponse = new Promise<typeof homeFeed>((resolve) => {
      resolveRefresh = resolve;
    });
    const provider = {
      id: 'catalog-manual-refresh',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi
        .fn()
        .mockResolvedValueOnce(homeFeed)
        .mockImplementationOnce(() => refreshResponse),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    expect(provider.getHome).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('catalog-refreshing')).toHaveTextContent('false');

    act(() => screen.getByRole('button', { name: 'refresh catalog' }).click());
    await waitFor(() => expect(provider.getHome).toHaveBeenCalledTimes(2));
    expect(provider.getHome).toHaveBeenLastCalledWith(expect.any(AbortSignal), true);
    expect(screen.getByTestId('catalog-refreshing')).toHaveTextContent('true');

    await act(async () => {
      resolveRefresh(homeFeed);
      await refreshResponse;
    });
    await waitFor(() =>
      expect(screen.getByTestId('catalog-refreshing')).toHaveTextContent('false'),
    );
    expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready');
  });

  it('keeps the home feed when only the account revision changes', async () => {
    const provider = {
      id: 'catalog-revision-only',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi.fn().mockResolvedValue(homeFeed),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    expect(provider.getHome).toHaveBeenCalledTimes(1);
    // 账号定期校验 (每 5 分钟一次) 只会发布新 revision, 内容并没有变: 首页不该因此重建.
    act(() => {
      useAccountStore.setState((current) => ({
        snapshot: { ...current.snapshot, revision: current.snapshot.revision + 1 },
      }));
    });

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(provider.getHome).toHaveBeenCalledTimes(1);
  });

  it('skips the periodic refresh while the window is hidden and refreshes once it is back', async () => {
    const provider = {
      id: 'catalog-hidden-refresh',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi.fn().mockResolvedValue(homeFeed),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    expect(provider.getHome).toHaveBeenCalledTimes(1);
    const originalVisibility = Object.getOwnPropertyDescriptor(document, 'visibilityState');
    vi.useFakeTimers();
    try {
      Object.defineProperty(document, 'visibilityState', {
        configurable: true,
        value: 'hidden',
      });
      act(() => {
        vi.advanceTimersByTime(15 * 60 * 1_000);
      });
      await act(async () => {
        await Promise.resolve();
      });
      expect(provider.getHome).toHaveBeenCalledTimes(1);

      Object.defineProperty(document, 'visibilityState', {
        configurable: true,
        value: 'visible',
      });
      act(() => {
        document.dispatchEvent(new Event('visibilitychange'));
      });
      await act(async () => {
        await Promise.resolve();
        await Promise.resolve();
      });
      expect(provider.getHome).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
      if (originalVisibility) {
        Object.defineProperty(document, 'visibilityState', originalVisibility);
      } else {
        Reflect.deleteProperty(document, 'visibilityState');
      }
    }
  });

  it('preserves a timeout classification and can retry the initial catalog load', async () => {
    const provider = {
      id: 'catalog-timeout-retry',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi
        .fn()
        .mockRejectedValueOnce(new ProviderError('timeout', 'timed out', true))
        .mockResolvedValue(homeFeed),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('error'));
    expect(screen.getByTestId('catalog-message')).toHaveTextContent(
      'The music provider did not respond in time',
    );

    screen.getByRole('button', { name: 'retry catalog' }).click();
    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    expect(provider.getLibrary).toHaveBeenCalledTimes(2);
  });

  it('distinguishes an unsupported catalog from a network failure', async () => {
    const provider = {
      id: 'catalog-unsupported',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi
        .fn()
        .mockRejectedValue(new ProviderError('unsupported-operation', 'not implemented', false)),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('error'));
    expect(screen.getByTestId('catalog-message')).toHaveTextContent(
      'This provider does not offer this catalog page. Use search',
    );
  });

  it('retries a failed catalog once when connectivity returns', async () => {
    const provider = {
      id: 'catalog-online-retry',
      profileId: 'default',
      displayName: 'Catalog fixture',
      getHome: vi
        .fn()
        .mockRejectedValueOnce(new ProviderError('offline', 'offline', true))
        .mockResolvedValue(homeFeed),
      getDiscover: vi.fn(),
      getArea: vi.fn(),
      getSong: vi.fn(),
      getAlbum: vi.fn(),
      getArtist: vi.fn(),
      getArtistCatalog: vi.fn(),
      getPlaylist: vi.fn(),
      getLibrary: vi.fn().mockResolvedValue(librarySnapshot),
      getLyrics: vi.fn(),
      search: vi.fn(),
    } satisfies MusicProvider;

    render(
      <MusicProviderRoot provider={provider}>
        <CatalogProbe />
      </MusicProviderRoot>,
    );

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('error'));
    act(() => window.dispatchEvent(new Event('online')));

    await waitFor(() => expect(screen.getByTestId('catalog-status')).toHaveTextContent('ready'));
    expect(provider.getLibrary).toHaveBeenCalledTimes(2);
  });
});
