import { describe, expect, it, vi } from 'vitest';
import type { OAuthWindowCreateOptions } from './oauth-window';
import {
  openPhoneSecurityWindow,
  parsePhoneSecurityBridgeStatus,
  type PhoneSecurityFrameNavigationEvent,
  type PhoneSecurityNavigationEvent,
  type PhoneSecurityWindowDeps,
  type PhoneSecurityWindowLike,
} from './phone-security-window';

function mockPhoneWindow() {
  const navigateListeners: Array<(event: PhoneSecurityNavigationEvent, url: string) => void> = [];
  const redirectListeners: Array<(event: PhoneSecurityNavigationEvent, url: string) => void> = [];
  const frameListeners: Array<(event: PhoneSecurityFrameNavigationEvent) => void> = [];
  const consoleListeners: Array<(details: unknown, ...legacy: unknown[]) => void> = [];
  const finishedListeners: Array<() => void> = [];
  const closedListeners: Array<() => void> = [];

  const emitClosed = () => {
    for (const listener of closedListeners.splice(0)) listener();
  };

  const window = {
    webContents: {
      on: vi.fn((event: string, listener: (...args: never[]) => void) => {
        if (event === 'will-navigate') navigateListeners.push(listener as never);
        if (event === 'will-redirect') redirectListeners.push(listener as never);
        if (event === 'will-frame-navigate') frameListeners.push(listener as never);
        if (event === 'console-message') consoleListeners.push(listener as never);
        if (event === 'did-finish-load') finishedListeners.push(listener as never);
      }),
      setWindowOpenHandler: vi.fn(),
      executeJavaScript: vi.fn().mockResolvedValue(undefined),
    },
    loadURL: vi.fn(async () => undefined),
    close: vi.fn(() => emitClosed()),
    on: vi.fn((event: 'closed', listener: () => void) => {
      if (event === 'closed') closedListeners.push(listener);
    }),
  } as unknown as PhoneSecurityWindowLike;

  return {
    window,
    emitNavigate: (url: string) => {
      const preventDefault = vi.fn();
      for (const listener of navigateListeners) listener({ preventDefault }, url);
      return preventDefault;
    },
    emitRedirect: (url: string) => {
      const preventDefault = vi.fn();
      for (const listener of redirectListeners) listener({ preventDefault }, url);
      return preventDefault;
    },
    emitFrame: (url: string, isMainFrame: boolean) => {
      const preventDefault = vi.fn();
      for (const listener of frameListeners) listener({ preventDefault, url, isMainFrame });
      return preventDefault;
    },
    emitConsole: (details: unknown, ...legacy: unknown[]) => {
      for (const listener of consoleListeners) listener(details, ...legacy);
    },
    emitFinishedLoad: () => {
      for (const listener of finishedListeners) listener();
    },
    emitClosed,
  };
}

function harness() {
  const mocked = mockPhoneWindow();
  const session = { clearStorageData: vi.fn().mockResolvedValue(undefined) };
  let captured: OAuthWindowCreateOptions | undefined;
  const createWindow = vi.fn((options: OAuthWindowCreateOptions) => {
    captured = options;
    return mocked.window;
  });
  const fromPartition = vi.fn<PhoneSecurityWindowDeps['fromPartition']>(() => session);
  const deps: PhoneSecurityWindowDeps = {
    createWindow,
    fromPartition,
    isPackaged: true,
  };
  return {
    ...mocked,
    deps,
    session,
    createWindow,
    fromPartition,
    options: () => {
      if (!captured) throw new Error('createWindow was not called');
      return captured;
    },
  };
}

const START_URL = 'https://captcha.example.test/verify';
const verifiedUrl = (status: number) =>
  `qqmusic://qq.com/ui/setSecureVerificationStatus?p=${encodeURIComponent(JSON.stringify({ status }))}`;

describe('phone security bridge parsing', () => {
  it('accepts only the QQ Music terminal verification callback', () => {
    expect(parsePhoneSecurityBridgeStatus(verifiedUrl(0))).toBe('verified');
    expect(parsePhoneSecurityBridgeStatus(verifiedUrl(1))).toBe('rejected');
    expect(parsePhoneSecurityBridgeStatus('https://captcha.example.test/verify')).toBeNull();
    expect(
      parsePhoneSecurityBridgeStatus(
        'qqmusic://qq.com/other/setSecureVerificationStatus?p=%7B%22status%22%3A0%7D',
      ),
    ).toBeNull();
  });
});

describe('openPhoneSecurityWindow', () => {
  it('rejects non-HTTPS targets before creating a window', async () => {
    const test = harness();
    await expect(
      openPhoneSecurityWindow({ securityUrl: 'http://captcha.example.test/verify' }, test.deps),
    ).rejects.toThrow('valid HTTPS URL');
    expect(test.fromPartition).not.toHaveBeenCalled();
    expect(test.createWindow).not.toHaveBeenCalled();
  });

  it('uses an isolated ephemeral session without preload or Node access', async () => {
    const test = harness();
    const result = openPhoneSecurityWindow({ securityUrl: START_URL }, test.deps);
    await vi.waitFor(() => expect(test.window.loadURL).toHaveBeenCalledWith(START_URL));

    const partition = test.fromPartition.mock.calls[0]?.[0];
    expect(partition).toMatch(/^phone-security:/u);
    expect(test.fromPartition).toHaveBeenCalledWith(partition, { cache: false });
    expect(String(partition).startsWith('persist:')).toBe(false);
    expect(test.options()).toMatchObject({
      title: 'QQ 音乐安全验证 — YAQMC',
      width: 520,
      height: 680,
      show: true,
    });
    expect(test.options().webPreferences).toEqual({
      session: test.session,
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
      allowRunningInsecureContent: false,
      experimentalFeatures: false,
      spellcheck: false,
      backgroundThrottling: false,
      devTools: false,
    });
    expect(test.options().webPreferences).not.toHaveProperty('preload');
    expect(test.window.webContents.setWindowOpenHandler).toHaveBeenCalledOnce();

    test.emitClosed();
    await expect(result).resolves.toEqual({ status: 'cancelled' });
    expect(test.session.clearStorageData).toHaveBeenCalledOnce();
  });

  it('reports verification from the qqmusic bridge URL and closes the window', async () => {
    const test = harness();
    const result = openPhoneSecurityWindow({ securityUrl: START_URL }, test.deps);
    await vi.waitFor(() => expect(test.window.loadURL).toHaveBeenCalled());

    const preventDefault = test.emitNavigate(verifiedUrl(0));
    expect(preventDefault).toHaveBeenCalledOnce();
    await expect(result).resolves.toEqual({ status: 'verified' });
    expect(test.window.close).toHaveBeenCalledOnce();
    expect(test.session.clearStorageData).toHaveBeenCalledOnce();
  });

  it('reports verification from the official console bridge payload', async () => {
    const test = harness();
    const result = openPhoneSecurityWindow({ securityUrl: START_URL }, test.deps);
    await vi.waitFor(() => expect(test.window.loadURL).toHaveBeenCalled());

    test.emitConsole({
      message: JSON.stringify({
        handlerName: 'ui.setSecureVerificationStatus',
        data: JSON.stringify({ status: 0 }),
      }),
    });
    await expect(result).resolves.toEqual({ status: 'verified' });
  });

  it('blocks insecure navigation and injects the fallback bridge after load', async () => {
    const test = harness();
    const result = openPhoneSecurityWindow({ securityUrl: START_URL }, test.deps);
    await vi.waitFor(() => expect(test.window.loadURL).toHaveBeenCalled());

    expect(test.emitNavigate('http://captcha.example.test/verify')).toHaveBeenCalledOnce();
    expect(test.emitFrame('http://captcha.example.test/frame', false)).toHaveBeenCalledOnce();
    test.emitFinishedLoad();
    await vi.waitFor(() =>
      expect(test.window.webContents.executeJavaScript).toHaveBeenCalledWith(
        expect.stringContaining('isAndroid:true'),
      ),
    );
    expect(test.window.webContents.executeJavaScript).toHaveBeenCalledWith(
      expect.stringContaining('setSecureVerificationStatus'),
    );

    test.emitClosed();
    await expect(result).resolves.toEqual({ status: 'cancelled' });
  });
});
