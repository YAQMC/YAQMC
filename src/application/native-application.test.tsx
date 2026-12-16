import { act, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import i18n from '../i18n';
import { NativeApplication } from './native-application';
import { resolveNativeProviderProfiles } from './native-provider-profiles';

const runtimeMocks = vi.hoisted(() => {
  const listeners = new Map<string, Set<(payload: unknown) => void>>();
  const invoke = vi.fn();
  return {
    invoke,
    on(channel: string, handler: (payload: unknown) => void) {
      const channelListeners = listeners.get(channel) ?? new Set();
      channelListeners.add(handler);
      listeners.set(channel, channelListeners);
      return () => channelListeners.delete(handler);
    },
    emit(channel: string, payload: unknown) {
      for (const listener of listeners.get(channel) ?? []) listener(payload);
    },
    reset() {
      invoke.mockReset();
      listeners.clear();
    },
  };
});

vi.mock('./yaqmc-runtime', () => ({
  getYaqmcClient: () => ({ invoke: runtimeMocks.invoke, on: runtimeMocks.on }),
}));

const providerMocks = vi.hoisted(() => ({
  createNativeMusicProvider: vi.fn((descriptor: { providerId: string; displayName: string }) => ({
    id: descriptor.providerId,
    displayName: descriptor.displayName,
  })),
}));

vi.mock('../providers/native/native-music-provider', () => ({
  createNativeMusicProvider: providerMocks.createNativeMusicProvider,
}));

vi.mock('../providers/qqmusic/qq-music-provider', () => ({
  qqMusicProvider: { id: 'qqmusic', displayName: 'QQ Music' },
}));

vi.mock('./provider-root', () => ({
  MusicProviderRoot: ({
    children,
    providerOptions,
  }: {
    children: ReactNode;
    providerOptions?: ReadonlyArray<{ id: string }>;
  }) => (
    <div data-testid="provider-options">
      {providerOptions?.map((provider) => provider.id).join(',') ?? 'fallback'}
      {children}
    </div>
  ),
}));

vi.mock('../App', () => ({ default: () => <div>Application ready</div> }));

describe('NativeApplication startup', () => {
  beforeEach(async () => {
    runtimeMocks.reset();
    providerMocks.createNativeMusicProvider.mockClear();
    await i18n.changeLanguage('en-US');
  });

  it('reloads providers when Core becomes ready after an early renderer request', async () => {
    runtimeMocks.invoke
      .mockRejectedValueOnce(new Error('Core is still starting'))
      .mockRejectedValueOnce(new Error('Legacy Core has no profile RPC'))
      .mockResolvedValueOnce([
        {
          providerId: 'provider.test',
          displayName: 'Test provider',
          isDefault: true,
          available: true,
          capabilities: {
            catalog: true,
            playback: true,
            recommendations: false,
            lyrics: false,
            share: false,
            account: false,
          },
        },
      ])
      .mockResolvedValueOnce([]);

    render(<NativeApplication />);
    await waitFor(() =>
      expect(screen.getByTestId('provider-options')).toHaveTextContent('fallback'),
    );

    act(() => runtimeMocks.emit('host://core-status', { status: 'ready' }));

    await waitFor(() =>
      expect(screen.getByTestId('provider-options')).toHaveTextContent('provider.test'),
    );
    expect(runtimeMocks.invoke).toHaveBeenCalledTimes(4);
  });

  it('keeps provider instances when a repeated provider refresh returns the same data', async () => {
    const qqMusic = {
      providerId: 'qqmusic',
      displayName: 'QQ Music',
      isDefault: true,
      available: true,
      capabilities: {
        catalog: true,
        playback: true,
        recommendations: true,
        lyrics: true,
        share: true,
        account: true,
      },
    };
    runtimeMocks.invoke.mockImplementation((method: string) =>
      Promise.resolve(method === 'provider_list' ? [{ ...qqMusic }] : []),
    );
    render(<NativeApplication />);
    await waitFor(() =>
      expect(screen.getByTestId('provider-options')).toHaveTextContent('qqmusic'),
    );
    expect(providerMocks.createNativeMusicProvider).toHaveBeenCalledTimes(1);

    act(() => runtimeMocks.emit('host://core-status', { status: 'ready' }));
    await waitFor(() => expect(runtimeMocks.invoke).toHaveBeenCalledTimes(4));
    await act(async () => {
      await Promise.resolve();
    });
    expect(providerMocks.createNativeMusicProvider).toHaveBeenCalledTimes(1);
  });

  it('keeps an unprofiled plugin provider on its legacy default profile', () => {
    const descriptor = {
      providerId: 'plugin.example',
      displayName: 'Plugin provider',
      isDefault: false,
      available: true,
      capabilities: {
        catalog: true,
        playback: true,
        recommendations: false,
        lyrics: false,
        share: false,
        account: false,
      },
    };
    expect(
      resolveNativeProviderProfiles(descriptor, [
        { providerId: 'qqmusic', profileId: 'default', label: 'QQ', enabled: true },
      ]).map((profile) => profile.profileId),
    ).toEqual(['default']);
  });

  it('refreshes aggregate options in both directions after a committed plugin change', async () => {
    const qqMusic = {
      providerId: 'qqmusic',
      displayName: 'QQ Music',
      isDefault: true,
      available: true,
      capabilities: {
        catalog: true,
        playback: true,
        recommendations: true,
        lyrics: true,
        share: true,
        account: true,
      },
    };
    const aggregate = {
      ...qqMusic,
      providerId: 'plugin.aggregate',
      displayName: 'All platforms',
      isDefault: false,
      capabilities: { ...qqMusic.capabilities, account: false },
    };
    let descriptors = [qqMusic];
    runtimeMocks.invoke.mockImplementation((method: string) =>
      Promise.resolve(method === 'provider_list' ? [...descriptors] : []),
    );
    render(<NativeApplication />);
    await waitFor(() =>
      expect(screen.getByTestId('provider-options')).toHaveTextContent('qqmusic'),
    );

    descriptors = [qqMusic, aggregate];
    act(() => runtimeMocks.emit('plugin://changed', { pluginId: 'plugin', enabled: true }));
    await waitFor(() =>
      expect(screen.getByTestId('provider-options')).toHaveTextContent('plugin.aggregate'),
    );

    descriptors = [qqMusic];
    act(() => runtimeMocks.emit('plugin://changed', { pluginId: 'plugin', enabled: true }));
    await waitFor(() =>
      expect(screen.getByTestId('provider-options')).not.toHaveTextContent('plugin.aggregate'),
    );
    expect(runtimeMocks.invoke).toHaveBeenCalledTimes(6);
  });
});
