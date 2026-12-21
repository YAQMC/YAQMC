import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { resetAccountRuntimeForTest, useAccountStore } from '../application/account-runtime';
import { ProviderContext } from '../application/provider-context';
import { ProviderError, type AccountSnapshot } from '../domain/music';
import type { AccountMusicProvider, MusicProvider } from '../providers/music-provider';
import { AccountDialog } from './AccountDialog';

const capabilities = {
  qrLogin: true,
  favoriteRead: false,
  favoriteWrite: false,
  playlistRead: false,
  playlistWrite: false,
  recentHistoryRead: false,
};

const base = { profileId: 'default', revision: 1, capabilities };
const profile = {
  avatarUrl: 'https://qpic.y.qq.com/synthetic-avatar.png',
  nickname: 'Synthetic Listener',
  maskedIdentity: '10******01',
};
const entitlement = {
  tier: 'green-diamond' as const,
  membership: 'active' as const,
  expiresAtMs: 1_800_000_000_000,
  permittedQualities: ['standard' as const],
  observedMaximumQuality: 'standard' as const,
  restrictions: [],
};

function stateSnapshot(state: AccountSnapshot['state']): AccountSnapshot {
  switch (state) {
    case 'guest':
    case 'restoring-session':
      return { ...base, state, profile: null, entitlement: null };
    case 'starting-login':
      return {
        ...base,
        state,
        attemptId: 'attempt-a',
        ownerLeaseId: 'lease-a',
        pollAfterMs: 2_000,
        profile: null,
        entitlement: null,
      };
    case 'waiting-for-scan':
      return {
        ...base,
        state,
        attemptId: 'attempt-a',
        ownerLeaseId: 'lease-a',
        qrImageDataUri: 'data:image/png;base64,AA==',
        expiresAtMs: 1_800_000_000_000,
        pollAfterMs: 2_000,
        profile: null,
        entitlement: null,
      };
    case 'waiting-for-confirmation':
      return {
        ...base,
        state,
        attemptId: 'attempt-a',
        ownerLeaseId: 'lease-a',
        expiresAtMs: 1_800_000_000_000,
        pollAfterMs: 2_000,
        profile: null,
        entitlement: null,
      };
    case 'authenticated':
      return { ...base, state, profile, entitlement };
    case 'session-expired':
    case 'reauthentication-required':
    case 'secure-store-unavailable':
      return { ...base, state, profile, entitlement };
    default:
      return {
        ...base,
        state,
        attemptId: 'attempt-a',
        profile: null,
        entitlement: null,
      };
  }
}

function provider() {
  const getAccountSnapshot = vi.fn().mockResolvedValue(stateSnapshot('guest'));
  const cancelQrLogin = vi.fn().mockResolvedValue(stateSnapshot('cancelled'));
  const startWebLogin = vi.fn().mockResolvedValue(stateSnapshot('waiting-for-confirmation'));
  const startQrLogin = vi.fn().mockResolvedValue(stateSnapshot('waiting-for-scan'));
  const refreshQrLogin = vi.fn().mockResolvedValue(stateSnapshot('waiting-for-scan'));
  const sendPhoneLoginCode = vi.fn().mockResolvedValue({
    status: 'sent',
    attemptId: 'attempt-phone',
    expiresAtMs: Date.now() + 300_000,
  });
  const verifyPhoneLogin = vi.fn().mockResolvedValue(stateSnapshot('authenticated'));
  const verifyPhoneLoginSecurity = vi.fn().mockResolvedValue({ status: 'verified' });
  const fallback = vi.fn().mockRejectedValue(new Error('unused test provider method'));
  const account = Object.fromEntries(
    [
      'getHome',
      'getAlbum',
      'getPlaylist',
      'getLibrary',
      'getLyrics',
      'search',
      'refreshAccount',
      'heartbeatQrLogin',
      'signOut',
      'getFavoriteSongs',
      'getAccountPlaylists',
      'getAccountPlaylistTracks',
      'getAccountRecentlyPlayed',
      'setFavorite',
      'createPlaylist',
      'renamePlaylist',
      'addPlaylistTrack',
      'removePlaylistTrack',
      'deletePlaylist',
      'setPlaylistCollected',
    ].map((name) => [name, fallback]),
  );
  return {
    value: {
      id: 'account-test',
      displayName: 'Account Test',
      ...account,
      getAccountSnapshot,
      cancelQrLogin,
      startWebLogin,
      startQrLogin,
      refreshQrLogin,
      sendPhoneLoginCode,
      verifyPhoneLogin,
      verifyPhoneLoginSecurity,
    } as unknown as MusicProvider & AccountMusicProvider,
    getAccountSnapshot,
    cancelQrLogin,
    startWebLogin,
    startQrLogin,
    refreshQrLogin,
    sendPhoneLoginCode,
    verifyPhoneLogin,
    verifyPhoneLoginSecurity,
  };
}

function renderDialog(snapshot: AccountSnapshot, displayedQrImageDataUri: string | null = null) {
  const account = provider();
  useAccountStore.setState({ snapshot, displayedQrImageDataUri, dialogOpen: true });
  const view = render(
    <ProviderContext.Provider value={account.value}>
      <AccountDialog />
    </ProviderContext.Provider>,
  );
  return { ...view, ...account };
}

describe('AccountDialog', () => {
  beforeEach(() => {
    resetAccountRuntimeForTest();
  });

  it('shows the specific mobile-login requirement and keeps QR login available', async () => {
    const account = provider();
    Object.assign(account.value, {
      id: 'org.yaqmc.providers.music.kugou',
      displayName: 'KuGou Music',
      getLoginMethods: vi
        .fn()
        .mockResolvedValue([{ id: 'qr', label: 'KuGou QR login', flow: 'qr' }]),
    });
    useAccountStore.setState({
      snapshot: stateSnapshot('guest'),
      dialogOpen: true,
      error: 'mobile-login-required',
    });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      'KuGou requires login with its mobile app',
    );
    await act(async () => Promise.resolve());
    fireEvent.click(screen.getByRole('button', { name: 'Sign in with QR code' }));
    expect(account.startQrLogin).toHaveBeenCalledOnce();
    view.unmount();
  });

  it.each([
    ['guest', 'Choose an authorization method for Account Test'],
    ['restoring-session', 'Restoring your account session'],
    ['starting-login', 'Opening the official authorization window'],
    ['waiting-for-confirmation', 'Complete sign-in in the provider authorization window'],
    ['expired', 'This authorization attempt expired'],
    ['rejected', 'Account Test rejected this sign-in'],
    ['cancelled', 'Sign-in was cancelled'],
    ['network-error', 'Account Test could not be reached'],
    ['protocol-error', 'Account Test returned an unexpected response'],
    ['authenticated', 'Signed in as Synthetic Listener'],
    ['session-expired', 'Your Account Test session expired'],
    ['reauthentication-required', 'Authorize this account again'],
    ['secure-store-unavailable', 'The secure credential store is unavailable'],
  ] as const)('renders the %s state without raw native errors', (state, message) => {
    const { unmount } = renderDialog(stateSnapshot(state));
    expect(screen.getByRole('dialog', { name: 'Account Test sign in' })).toBeInTheDocument();
    expect(screen.getByText(message)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Close' })).toBeVisible();
    expect(document.body.textContent).not.toContain('private native detail');
    unmount();
  });

  it('renders only the sanitized projected QR image without cancelling on unmount', () => {
    const waiting = stateSnapshot('waiting-for-scan');
    if (waiting.state !== 'waiting-for-scan') throw new Error('invalid test fixture');
    const { container, unmount, cancelQrLogin } = renderDialog(waiting, waiting.qrImageDataUri);

    expect(screen.getByRole('img', { name: 'Scan to sign in to Account Test' })).toHaveAttribute(
      'src',
      'data:image/png;base64,AA==',
    );
    expect(container.innerHTML).not.toMatch(
      /qrsig|ptqrtoken|qm_keyst|cookie|https?:\/\/|attempt-a|lease-a|qrImageDataUri/i,
    );
    unmount();
    expect(cancelQrLogin).not.toHaveBeenCalled();
  });

  it('refuses a non-data QR projection even when the native state is waiting', () => {
    renderDialog(stateSnapshot('waiting-for-scan'), 'https://untrusted.example/qr.png');
    expect(
      screen.queryByRole('img', { name: 'Scan to sign in to Account Test' }),
    ).not.toBeInTheDocument();
    expect(screen.getByText('Account Test returned an unexpected response.')).toBeInTheDocument();
  });

  it('routes QQ and WeChat OAuth, cancel, and close through the account store', async () => {
    const guest = renderDialog(stateSnapshot('guest'));
    fireEvent.click(screen.getByRole('button', { name: 'Continue with QQ' }));
    expect(guest.startWebLogin).toHaveBeenCalledWith('qq', undefined);
    expect(guest.startQrLogin).not.toHaveBeenCalled();
    guest.unmount();

    resetAccountRuntimeForTest();
    const wechat = renderDialog(stateSnapshot('expired'));
    fireEvent.click(screen.getByRole('button', { name: 'Continue with WeChat' }));
    expect(wechat.startWebLogin).toHaveBeenCalledWith('wechat', undefined);
    expect(wechat.refreshQrLogin).not.toHaveBeenCalled();
    wechat.unmount();

    resetAccountRuntimeForTest();
    const waiting = renderDialog(stateSnapshot('waiting-for-scan'), 'data:image/png;base64,AA==');
    fireEvent.click(screen.getByRole('button', { name: 'Cancel sign-in' }));
    expect(waiting.cancelQrLogin).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(useAccountStore.getState().displayedQrImageDataUri).toBeNull();
    expect(waiting.cancelQrLogin).toHaveBeenCalledOnce();
  });

  it('renders provider-declared login methods without assuming QQ routes', async () => {
    const account = provider();
    const getLoginMethods = vi
      .fn()
      .mockResolvedValue([
        { id: 'browser-oauth', label: 'Continue with Example ID', flow: 'oauth' },
      ]);
    Object.assign(account.value, { getLoginMethods });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Continue with Example ID' }));
    expect(getLoginMethods).toHaveBeenCalledOnce();
    expect(account.startWebLogin).toHaveBeenCalledWith('browser-oauth', undefined);
    expect(screen.queryByRole('button', { name: 'Continue with QQ' })).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Sign in with phone number' }),
    ).not.toBeInTheDocument();
    view.unmount();
  });

  it('uses the provider QR capability when no OAuth method is declared', async () => {
    const account = provider();
    const getLoginMethods = vi.fn().mockResolvedValue([]);
    Object.assign(account.value, { getLoginMethods });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Sign in with QR code' }));
    expect(getLoginMethods).toHaveBeenCalledOnce();
    expect(account.startQrLogin).toHaveBeenCalledWith(undefined);
    expect(account.startWebLogin).not.toHaveBeenCalled();
    view.unmount();
  });

  it('routes provider-declared QR methods to the QR login flow', async () => {
    const account = provider();
    const getLoginMethods = vi
      .fn()
      .mockResolvedValue([{ id: 'qr', label: 'NetEase Cloud Music QR login', flow: 'qr' }]);
    Object.assign(account.value, { getLoginMethods });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    await act(async () => Promise.resolve());
    fireEvent.click(screen.getByRole('button', { name: 'Sign in with QR code' }));
    expect(getLoginMethods).toHaveBeenCalledOnce();
    expect(account.startQrLogin).toHaveBeenCalledWith(undefined);
    expect(account.startWebLogin).not.toHaveBeenCalled();
    view.unmount();
  });

  it.each([
    ['org.yaqmc.providers.netease', 'NetEase Cloud Music'],
    ['org.yaqmc.providers.kugou', 'KuGou Music'],
  ] as const)('keeps %s QR login visible when capability discovery fails', async (id, name) => {
    const account = provider();
    Object.assign(account.value, {
      id,
      displayName: name,
      getLoginMethods: vi.fn().mockRejectedValue(new Error('backend unavailable')),
    });
    useAccountStore.setState({
      snapshot: {
        ...stateSnapshot('guest'),
        capabilities: { ...capabilities, qrLogin: false },
      },
      dialogOpen: true,
    });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Sign in with QR code' }));
    expect(account.startQrLogin).toHaveBeenCalledWith(undefined);
    expect(account.startWebLogin).not.toHaveBeenCalled();
    view.unmount();
  });

  it.each([
    ['org.yaqmc.providers.netease', 'NetEase Cloud Music'],
    ['org.yaqmc.providers.kugou', 'KuGou Music'],
  ])('does not treat %s QR launch metadata as QQ mobile authorization', (id, name) => {
    const account = provider();
    Object.assign(account.value, { id, displayName: name });
    const snapshot = {
      ...stateSnapshot('waiting-for-scan'),
      launchUrl: 'https://example.com/login',
    };
    useAccountStore.setState({
      snapshot,
      displayedQrImageDataUri: 'data:image/png;base64,AA==',
      dialogOpen: true,
    });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(name);
    expect(screen.queryByRole('button', { name: 'Open QQ Music again' })).toBeNull();
    expect(screen.getByRole('dialog')).not.toHaveTextContent('Signing in to QQ Music itself');
    view.unmount();
  });

  it('keeps Spotify OAuth available when method discovery fails', async () => {
    const account = provider();
    const getLoginMethods = vi.fn().mockRejectedValue(new Error('backend unavailable'));
    Object.assign(account.value, {
      id: 'org.yaqmc.providers.spotify',
      displayName: 'Spotify',
      getLoginMethods,
    });
    useAccountStore.setState({
      snapshot: { ...stateSnapshot('guest'), capabilities: { ...capabilities, qrLogin: false } },
      dialogOpen: true,
    });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Spotify browser login (PKCE)' }));
    expect(account.startWebLogin).toHaveBeenCalledWith('browser-oauth', undefined);
    expect(account.startQrLogin).not.toHaveBeenCalled();
    view.unmount();
  });

  it('does not cancel an active attempt when the dialog component remounts', () => {
    const waiting = stateSnapshot('waiting-for-scan');
    const first = renderDialog(
      waiting,
      waiting.state === 'waiting-for-scan' ? waiting.qrImageDataUri : null,
    );
    first.unmount();
    expect(first.cancelQrLogin).not.toHaveBeenCalled();
  });

  it.each(['expired', 'network-error', 'protocol-error', 'rejected'] as const)(
    'never exposes a stale QR or reopen action in %s',
    (state) => {
      renderDialog(stateSnapshot(state), 'data:image/png;base64,AA==');
      expect(screen.queryByRole('img')).not.toBeInTheDocument();
      expect(screen.queryByRole('button', { name: 'Open QQ Music again' })).not.toBeInTheDocument();
    },
  );

  it('contains keyboard focus and closes on Escape', () => {
    const { cancelQrLogin } = renderDialog(stateSnapshot('guest'));
    const close = screen.getByRole('button', { name: 'Close' });
    const qq = screen.getByRole('button', { name: 'Continue with QQ' });
    const wechat = screen.getByRole('button', { name: 'Continue with WeChat' });
    expect(close).toHaveFocus();

    fireEvent.keyDown(close, { key: 'Tab', shiftKey: true });
    expect(wechat).toHaveFocus();
    fireEvent.keyDown(wechat, { key: 'Tab' });
    expect(close).toHaveFocus();
    expect(qq).toBeVisible();
    fireEvent.keyDown(close, { key: 'Escape' });

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(cancelQrLogin).not.toHaveBeenCalled();
  });

  it('keeps QQ OAuth intact and exposes QQ Music QR login separately', async () => {
    const account = provider();
    Object.assign(account.value, {
      id: 'qqmusic',
      displayName: 'QQ Music',
      getLoginMethods: vi.fn().mockResolvedValue([
        { id: 'qq', label: 'QQ', flow: 'oauth' },
        { id: 'qqmusic', label: 'QQ Music', flow: 'qr' },
        { id: 'wechat', label: 'WeChat', flow: 'oauth' },
      ]),
    });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    expect(screen.getByRole('button', { name: 'Continue with QQ' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Continue with WeChat' })).toBeVisible();
    fireEvent.click(await screen.findByRole('button', { name: 'Scan with QQ Music' }));
    await waitFor(() => expect(account.startQrLogin).toHaveBeenCalledWith(undefined));
    expect(account.startWebLogin).not.toHaveBeenCalled();
    view.unmount();
  });

  it('sends a phone login code and verifies the entered code', async () => {
    const account = provider();
    Object.assign(account.value, { id: 'qqmusic', displayName: 'QQ Music' });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sign in with phone number' }));
    fireEvent.change(screen.getByLabelText('Phone number'), {
      target: { value: '138 0013 8000' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send code' }));

    await waitFor(() => expect(account.sendPhoneLoginCode).toHaveBeenCalledWith('13800138000', 86));
    expect(await screen.findByText('Verification code sent. Check your messages.')).toBeVisible();
    const code = screen.getByLabelText('Verification code');
    expect(code).toBeEnabled();
    fireEvent.change(code, { target: { value: '12 34 56' } });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));

    await waitFor(() =>
      expect(account.verifyPhoneLogin).toHaveBeenCalledWith('attempt-phone', '123456'),
    );
    view.unmount();
  });

  it('keeps the phone attempt active after an invalid verification code', async () => {
    const account = provider();
    Object.assign(account.value, { id: 'qqmusic', displayName: 'QQ Music' });
    account.verifyPhoneLogin.mockRejectedValueOnce(
      new ProviderError('verification-code-invalid', 'Invalid code', false),
    );
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sign in with phone number' }));
    fireEvent.change(screen.getByLabelText('Phone number'), {
      target: { value: '13800138000' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send code' }));
    await waitFor(() => expect(account.sendPhoneLoginCode).toHaveBeenCalledWith('13800138000', 86));
    const code = await screen.findByLabelText('Verification code');
    await waitFor(() => expect(code).toBeEnabled());
    fireEvent.change(code, { target: { value: '123456' } });
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));

    expect(
      await screen.findByText('The verification code is incorrect. Check it and try again.'),
    ).toBeVisible();
    expect(code).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Change number' })).toBeVisible();
    view.unmount();
  });

  it('opens the security check automatically and sends the code after verification', async () => {
    const account = provider();
    Object.assign(account.value, { id: 'qqmusic', displayName: 'QQ Music' });
    const securityUrl = 'https://captcha.example.test/verify';
    account.sendPhoneLoginCode
      .mockResolvedValueOnce({ status: 'captcha-required', securityUrl })
      .mockResolvedValueOnce({
        status: 'sent',
        attemptId: 'attempt-after-security',
        expiresAtMs: Date.now() + 300_000,
      });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sign in with phone number' }));
    fireEvent.change(screen.getByLabelText('Phone number'), {
      target: { value: '13800138000' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send code' }));

    await waitFor(() => expect(account.verifyPhoneLoginSecurity).toHaveBeenCalledWith(securityUrl));
    await waitFor(() => expect(account.sendPhoneLoginCode).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.getByLabelText('Verification code')).toBeEnabled());
    view.unmount();
  });

  it('does not resend the code when security verification is rejected', async () => {
    const account = provider();
    Object.assign(account.value, { id: 'qqmusic', displayName: 'QQ Music' });
    const securityUrl = 'https://captcha.example.test/verify';
    account.sendPhoneLoginCode.mockResolvedValueOnce({
      status: 'captcha-required',
      securityUrl,
    });
    account.verifyPhoneLoginSecurity.mockResolvedValueOnce({ status: 'rejected' });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sign in with phone number' }));
    fireEvent.change(screen.getByLabelText('Phone number'), {
      target: { value: '13800138000' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send code' }));

    expect(await screen.findByText('The security check was rejected.')).toBeVisible();
    expect(account.sendPhoneLoginCode).toHaveBeenCalledOnce();
    expect(screen.getByRole('button', { name: 'Open security check' })).toBeVisible();
    view.unmount();
  });

  it('cancels the active phone attempt when changing numbers', async () => {
    const account = provider();
    Object.assign(account.value, { id: 'qqmusic', displayName: 'QQ Music' });
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sign in with phone number' }));
    fireEvent.change(screen.getByLabelText('Phone number'), {
      target: { value: '13800138000' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send code' }));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Change number' })).toBeVisible(),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Change number' }));

    expect(account.cancelQrLogin).toHaveBeenCalledWith('attempt-phone');
    await waitFor(() => expect(screen.getByLabelText('Phone number')).toBeEnabled());
    view.unmount();
  });

  it('cancels a phone attempt once when closing the dialog', async () => {
    const account = provider();
    Object.assign(account.value, { id: 'qqmusic', displayName: 'QQ Music' });
    const waiting = {
      ...stateSnapshot('waiting-for-confirmation'),
      attemptId: 'attempt-phone',
    };
    account.getAccountSnapshot.mockResolvedValue(waiting);
    useAccountStore.setState({ snapshot: stateSnapshot('guest'), dialogOpen: true });
    const view = render(
      <ProviderContext.Provider value={account.value}>
        <AccountDialog />
      </ProviderContext.Provider>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sign in with phone number' }));
    fireEvent.change(screen.getByLabelText('Phone number'), {
      target: { value: '13800138000' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Send code' }));
    await waitFor(() =>
      expect(useAccountStore.getState().snapshot.state).toBe('waiting-for-confirmation'),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));

    await waitFor(() => expect(account.cancelQrLogin).toHaveBeenCalled());
    expect(account.cancelQrLogin).toHaveBeenCalledWith('attempt-phone', undefined);
    expect(account.cancelQrLogin).toHaveBeenCalledOnce();
    view.unmount();
  });
});
