import type { PhoneSecurityVerificationResult } from '@yaqmc/client';
import { randomUUID } from 'node:crypto';
import type { OAuthWindowCreateOptions } from './oauth-window';

export const PHONE_SECURITY_PARTITION_PREFIX = 'phone-security:';
export const PHONE_SECURITY_WINDOW_WIDTH = 520;
export const PHONE_SECURITY_WINDOW_HEIGHT = 680;
const PHONE_SECURITY_BRIDGE_METHOD = 'setSecureVerificationStatus';
const PHONE_SECURITY_BRIDGE_URL = /(?:^|[\s"'`])(qqmusic:\/\/[^\s"'<>`]+)/i;
const PHONE_SECURITY_TEXT_LIMIT = 16_384;

export type PhoneSecurityNavigationEvent = {
  preventDefault(): void;
};

export type PhoneSecurityFrameNavigationEvent = PhoneSecurityNavigationEvent & {
  url: string;
  isMainFrame: boolean;
};

export type PhoneSecurityWebContents = {
  on(
    event: 'will-navigate' | 'will-redirect',
    listener: (event: PhoneSecurityNavigationEvent, url: string) => void,
  ): void;
  on(
    event: 'will-frame-navigate',
    listener: (event: PhoneSecurityFrameNavigationEvent) => void,
  ): void;
  on(event: 'console-message', listener: (details: unknown, ...legacy: unknown[]) => void): void;
  on(event: 'did-finish-load', listener: () => void): void;
  setWindowOpenHandler(handler: (details: { url: string }) => { action: 'deny' }): void;
  executeJavaScript(code: string): Promise<unknown>;
};

export type PhoneSecurityWindowLike = {
  webContents: PhoneSecurityWebContents;
  loadURL(url: string): Promise<void> | void;
  close(): void;
  on(event: 'closed', listener: () => void): void;
};

export type PhoneSecurityWindowDeps = {
  createWindow: (options: OAuthWindowCreateOptions) => PhoneSecurityWindowLike;
  fromPartition: (partition: string, options?: { cache: boolean }) => unknown;
  isPackaged: boolean;
};

type PhoneSecuritySession = {
  clearStorageData?: () => Promise<void>;
};

export function phoneSecurityPartitionName(id = randomUUID()): string {
  return `${PHONE_SECURITY_PARTITION_PREFIX}${id}`;
}

/** Only bounded HTTPS URLs without embedded credentials may open the verification window. */
export function safePhoneSecurityUrl(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  if (trimmed.length === 0 || trimmed.length > 2_048 || /\s/u.test(trimmed)) return null;
  try {
    const parsed = new URL(trimmed);
    if (
      parsed.protocol !== 'https:' ||
      parsed.hostname.length === 0 ||
      parsed.username.length > 0 ||
      parsed.password.length > 0
    ) {
      return null;
    }
    return trimmed;
  } catch {
    return null;
  }
}

function parseJson(value: string): unknown {
  try {
    return JSON.parse(value) as unknown;
  } catch {
    return null;
  }
}

function normalizeBridgeData(value: unknown): Record<string, unknown> | null {
  if (typeof value === 'string') {
    const parsed = parseJson(value.trim());
    return parsed === value ? null : normalizeBridgeData(parsed);
  }
  if (Array.isArray(value)) return normalizeBridgeData(value[0]);
  return value !== null && typeof value === 'object' ? (value as Record<string, unknown>) : null;
}

function bridgeStatusFromPayload(value: unknown): 'verified' | 'rejected' | null {
  const payload = normalizeBridgeData(value);
  if (!payload || !Object.hasOwn(payload, 'status')) return null;
  const raw = payload.status;
  if (typeof raw === 'number') {
    return Number.isFinite(raw) ? (raw === 0 ? 'verified' : 'rejected') : null;
  }
  if (typeof raw === 'string' && /^-?\d+$/u.test(raw.trim())) {
    return Number.parseInt(raw.trim(), 10) === 0 ? 'verified' : 'rejected';
  }
  return null;
}

function parsePhoneSecurityConsolePayload(value: string): 'verified' | 'rejected' | null {
  if (!value.startsWith('{')) return null;
  const payload = parseJson(value);
  if (!payload || typeof payload !== 'object' || Array.isArray(payload)) return null;
  const record = payload as Record<string, unknown>;
  const handler = record.handlerName;
  if (
    handler !== PHONE_SECURITY_BRIDGE_METHOD &&
    handler !== `ui.${PHONE_SECURITY_BRIDGE_METHOD}`
  ) {
    return null;
  }
  return bridgeStatusFromPayload(record.data);
}

function parsePhoneSecurityBridgeUrl(value: string): 'verified' | 'rejected' | null {
  try {
    const parsed = new URL(value);
    if (parsed.protocol !== 'qqmusic:' || parsed.hostname.toLowerCase() !== 'qq.com') return null;
    const segments = parsed.pathname
      .replace(/^\/+|\/+$/gu, '')
      .split('/')
      .filter(Boolean);
    if (
      segments.length !== 2 ||
      segments[0]?.toLowerCase() !== 'ui' ||
      segments[1]?.toLowerCase() !== PHONE_SECURITY_BRIDGE_METHOD.toLowerCase()
    ) {
      return null;
    }
    const encoded = parsed.searchParams.get('p');
    if (!encoded) return null;
    return bridgeStatusFromPayload(encoded);
  } catch {
    return null;
  }
}

/**
 * Parses the completion signal emitted by QQ Music's security verification page.
 * Status 0 means verification passed; any other integer status is a terminal rejection.
 */
export function parsePhoneSecurityBridgeStatus(raw: string): 'verified' | 'rejected' | null {
  const message = raw.trim();
  if (message.length === 0 || message.length > PHONE_SECURITY_TEXT_LIMIT) return null;
  const consoleStatus = parsePhoneSecurityConsolePayload(message);
  if (consoleStatus) return consoleStatus;
  const marker = PHONE_SECURITY_BRIDGE_URL.exec(message)?.[1];
  return marker ? parsePhoneSecurityBridgeUrl(marker) : null;
}

function phoneSecurityWindowCreateOptions(input: {
  session: unknown;
  isPackaged: boolean;
}): OAuthWindowCreateOptions {
  return {
    title: 'QQ 音乐安全验证 — YAQMC',
    width: PHONE_SECURITY_WINDOW_WIDTH,
    height: PHONE_SECURITY_WINDOW_HEIGHT,
    show: true,
    webPreferences: {
      session: input.session,
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webSecurity: true,
      allowRunningInsecureContent: false,
      experimentalFeatures: false,
      spellcheck: false,
      backgroundThrottling: false,
      devTools: !input.isPackaged,
    },
  };
}

function isAllowedMainNavigation(url: string): boolean {
  if (url === 'about:blank') return true;
  try {
    return new URL(url).protocol === 'https:';
  } catch {
    return false;
  }
}

function isAllowedSubframeNavigation(url: string): boolean {
  try {
    return ['https:', 'about:', 'blob:', 'data:'].includes(new URL(url).protocol);
  } catch {
    return false;
  }
}

/**
 * Injects the minimal bridge used by the official verification page when it runs in
 * Electron instead of the native Android client. Existing page bridges are preserved.
 */
const PHONE_SECURITY_BRIDGE_FALLBACK = String.raw`
(function(){
  function normalize(data){
    if(typeof data==='string'){try{data=JSON.parse(data);}catch(e){}}
    if(Object.prototype.toString.call(data)==='[object Array]')data=data[0]||{};
    return data&&typeof data==='object'?data:{};
  }
  function notify(data){
    var payload=JSON.stringify(normalize(data));
    try{console.log(JSON.stringify({handlerName:'ui.setSecureVerificationStatus',data:payload}));}catch(e){}
    try{
      var frame=document.createElement('iframe');
      frame.style.cssText='display:none;width:0;height:0;';
      frame.src='qqmusic://qq.com/ui/setSecureVerificationStatus?p='+encodeURIComponent(payload)+'#0';
      (document.body||document.documentElement).appendChild(frame);
      setTimeout(function(){if(frame.parentNode)frame.parentNode.removeChild(frame);},1500);
    }catch(e){}
  }
  if(typeof window.M!=='object'||!window.M)window.M={};
  if(!window.M.client)window.M.client={};
  if(typeof window.M.client.invoke!=='function'){
    window.M.client.invoke=function(obj,method,data,callback){
      if(typeof data==='function'){callback=data;data={};}
      if(obj==='ui'&&method==='setSecureVerificationStatus'){
        notify(data);
        if(typeof callback==='function')setTimeout(function(){callback({r:0,data:{code:0}});},0);
      }
      return null;
    };
  }
  if(!window.M.client.ui)window.M.client.ui={};
  if(typeof window.M.client.ui.setSecureVerificationStatus!=='function'){
    window.M.client.ui.setSecureVerificationStatus=function(data){notify(data);};
  }
  if(typeof window.MusicJsbridge==='undefined'){
    window.MusicJsbridge={
      isAndroid:true,
      callbackDict:{},
      call:function(handler,data,callback){
        if(typeof data==='function'){callback=data;data={};}
        if(handler==='ui.setSecureVerificationStatus'||handler==='setSecureVerificationStatus'){
          notify(data);
          if(typeof callback==='function')setTimeout(function(){callback({code:0,data:{code:0}});},0);
        }else if(typeof callback==='function'){
          setTimeout(function(){callback({code:-1,msg:'unsupported'});},0);
        }
        return null;
      },
      callHandler:function(){return window.MusicJsbridge.call.apply(window.MusicJsbridge,arguments);},
      onAPP:function(){},offApp:function(){},bind:function(){},unbind:function(){},
      _appCallWeb:function(){},_appTriggerWeb:function(){},_openScheme:function(){},updateViewport:function(){}
    };
    window.WebViewJavascriptBridge=window.MusicJsbridge;
  }
})();
`;

/**
 * Opens QQ Music's phone-login security check in an isolated, ephemeral BrowserWindow.
 * The temporary renderer has no preload or Node access, denies popups, and only
 * accepts HTTPS main-frame navigation.
 */
export function openPhoneSecurityWindow(
  input: { securityUrl: string },
  deps: PhoneSecurityWindowDeps,
): Promise<PhoneSecurityVerificationResult> {
  const securityUrl = safePhoneSecurityUrl(input.securityUrl);
  if (!securityUrl) {
    return Promise.reject(new Error('phone security verification requires a valid HTTPS URL'));
  }

  const session = deps.fromPartition(phoneSecurityPartitionName(), { cache: false }) as
    PhoneSecuritySession | undefined;
  const window = deps.createWindow(
    phoneSecurityWindowCreateOptions({ session, isPackaged: deps.isPackaged }),
  );

  const clearSession = () => {
    void Promise.resolve(session?.clearStorageData?.()).catch(() => undefined);
  };

  return new Promise<PhoneSecurityVerificationResult>((resolve) => {
    let settled = false;
    let closing = false;

    const settle = (status: PhoneSecurityVerificationResult['status']): void => {
      if (settled) return;
      settled = true;
      resolve({ status });
      clearSession();
      if (!closing) {
        closing = true;
        window.close();
      }
    };

    const onNavigation = (event: PhoneSecurityNavigationEvent, url: string): void => {
      const status = parsePhoneSecurityBridgeStatus(url);
      if (status) {
        event.preventDefault();
        settle(status);
        return;
      }
      if (!isAllowedMainNavigation(url)) event.preventDefault();
    };

    window.webContents.on('will-navigate', onNavigation);
    window.webContents.on('will-redirect', onNavigation);
    window.webContents.on('will-frame-navigate', (event) => {
      const status = parsePhoneSecurityBridgeStatus(event.url);
      if (status) {
        event.preventDefault();
        settle(status);
        return;
      }
      if (
        !event.isMainFrame &&
        event.url !== 'about:blank' &&
        !isAllowedSubframeNavigation(event.url)
      ) {
        event.preventDefault();
      }
    });
    window.webContents.on('console-message', (details, ...legacy) => {
      const record = details as { message?: unknown } | undefined;
      const message =
        typeof record?.message === 'string'
          ? record.message
          : typeof legacy[1] === 'string'
            ? legacy[1]
            : typeof details === 'string'
              ? details
              : '';
      const status = parsePhoneSecurityBridgeStatus(message);
      if (status) settle(status);
    });
    window.webContents.on('did-finish-load', () => {
      void window.webContents
        .executeJavaScript(PHONE_SECURITY_BRIDGE_FALLBACK)
        .catch(() => undefined);
    });
    window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
    window.on('closed', () => {
      if (!settled) {
        settled = true;
        resolve({ status: 'cancelled' });
        clearSession();
      }
    });

    try {
      void Promise.resolve(window.loadURL(securityUrl)).catch(() => settle('rejected'));
    } catch {
      settle('rejected');
    }
  });
}
