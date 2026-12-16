import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  ProviderError,
  type AccountSnapshot,
  type HomeFeed,
  type LibrarySnapshot,
} from '../domain/music';
import { useAccountStore } from './account-runtime';
import { useMusicProvider } from './provider-context';

type CatalogDataState =
  | { status: 'loading'; home: null; library: null; message: null }
  | { status: 'ready'; home: HomeFeed; library: LibrarySnapshot; message: null }
  | { status: 'error'; home: null; library: null; message: string };

export type CatalogState = CatalogDataState & {
  retry: () => void;
  /** 手动刷新首页: 走与首屏补刷/定时刷新同一份合并后的强制刷新. */
  refresh: () => void;
  /** 是否有一份强制刷新正在路上 (用来给刷新按钮转圈). */
  refreshing: boolean;
};

const HOME_REFRESH_MS = 15 * 60 * 1_000;

function isTransientAccountState(state: AccountSnapshot['state']): boolean {
  return (
    state === 'restoring-session' ||
    state === 'starting-login' ||
    state === 'waiting-for-scan' ||
    state === 'waiting-for-confirmation'
  );
}

/**
 * 首页缓存键只看"会改变首页内容"的账号信息.
 *
 * `revision` 是账号状态的**发布计数** (登录流程、心跳、以及每 5 分钟一次的定期校验都会
 * 让它 +1), 把它算进 key 会让每次校验都触发一次整页重建 —— 也就是用户看到的"首页老是
 * 自己在刷新". 昵称会出现在推荐标题里, 会员信息决定可用音质, 所以这些仍然保留.
 */
function accountHomeKey(snapshot: AccountSnapshot): string {
  const profile = snapshot.profile;
  const entitlement = snapshot.entitlement;
  return [
    snapshot.state,
    profile?.maskedIdentity ?? '',
    profile?.nickname ?? '',
    profile?.avatarUrl ?? '',
    entitlement?.tier ?? '',
    entitlement?.membership ?? '',
    entitlement?.expiresAtMs ?? '',
    entitlement?.secondaryEntitlements?.join(',') ?? '',
    entitlement?.permittedQualities.join(',') ?? '',
    entitlement?.observedMaximumQuality ?? '',
  ].join('\u0000');
}

export function useCatalog(): CatalogState {
  const { t } = useTranslation('errors');
  const provider = useMusicProvider();
  const accountKey = useAccountStore((current) => accountHomeKey(current.snapshot));
  const accountState = useAccountStore((current) => current.snapshot.state);
  const statusRef = useRef<CatalogDataState['status']>('loading');
  const previousAccount = useRef<{
    provider: typeof provider;
    key: string;
    state: AccountSnapshot['state'];
  } | null>(null);
  // 换 provider / 重试都会换代: 上一代发出的响应不再写回状态.
  const epoch = useRef(0);
  // 首屏落地与上一次强制刷新完成的时间, 用来判断回到前台时缓存是否已经过期.
  const refreshedAt = useRef(0);
  // 强制刷新同一时刻只跑一份, 期间再来的请求合并成"跑完再补一次".
  const refreshInFlight = useRef<Promise<void> | null>(null);
  const refreshQueued = useRef(false);
  const requestSignal = useRef(new AbortController());
  const [attempt, setAttempt] = useState(0);
  const [refreshing, setRefreshing] = useState(false);
  const [state, setState] = useState<CatalogDataState>({
    status: 'loading',
    home: null,
    library: null,
    message: null,
  });
  const retry = useCallback(() => {
    statusRef.current = 'loading';
    setState({ status: 'loading', home: null, library: null, message: null });
    setAttempt((current) => current + 1);
  }, []);

  /**
   * 后台强制刷新首页.
   *
   * 账号变化、定时刷新和手动刷新都会走这里: 同时只允许一份在跑 (账号切换 + 定时器撞在
   * 一起时不会叠加两次整页重建), 期间再来的请求会在这一份结束后补跑一次.
   */
  const refreshHome = useCallback(() => {
    const inFlight = refreshInFlight.current;
    if (inFlight) {
      refreshQueued.current = true;
      return inFlight;
    }
    const run = async (): Promise<void> => {
      const startedIn = epoch.current;
      do {
        refreshQueued.current = false;
        try {
          const home = await provider.getHome(requestSignal.current.signal, true);
          if (startedIn !== epoch.current) return;
          refreshedAt.current = Date.now();
          setState((current) => (current.status === 'ready' ? { ...current, home } : current));
        } catch {
          // 刷新失败保留当前 feed: 账号变更或下一次定时刷新会重试.
        }
      } while (refreshQueued.current && startedIn === epoch.current);
    };
    // `run` 至少会在第一次 await 处让出, 所以这里登记到 ref 一定早于 finally 清空.
    setRefreshing(true);
    const refresh = run().finally(() => {
      refreshInFlight.current = null;
      setRefreshing(false);
    });
    refreshInFlight.current = refresh;
    return refresh;
  }, [provider]);

  useEffect(() => {
    epoch.current += 1;
    statusRef.current = 'loading';
    const controller = new AbortController();
    requestSignal.current = controller;

    void Promise.all([provider.getHome(controller.signal), provider.getLibrary(controller.signal)])
      .then(([home, library]) => {
        if (controller.signal.aborted) return;
        refreshedAt.current = Date.now();
        statusRef.current = 'ready';
        setState({ status: 'ready', home, library, message: null });
      })
      .catch((error: unknown) => {
        if (error instanceof DOMException && error.name === 'AbortError') return;
        statusRef.current = 'error';
        const message =
          error instanceof ProviderError
            ? error.code === 'unsupported-operation'
              ? t('catalogUnsupported')
              : error.code === 'offline'
                ? t('offline')
                : error.code === 'timeout'
                  ? t('timeout')
                  : error.code === 'rate-limited'
                    ? t('rateLimited')
                    : t('catalogFailed')
            : t('catalogFailed');
        setState({
          status: 'error',
          home: null,
          library: null,
          message,
        });
      });

    return () => {
      epoch.current += 1;
      controller.abort();
    };
  }, [attempt, provider, refreshHome, t]);

  useEffect(() => {
    const previous = previousAccount.current;
    previousAccount.current = { provider, key: accountKey, state: accountState };
    if (previous === null || previous.provider !== provider || previous.key === accountKey) {
      return;
    }
    // 恢复/登录过程中的中间态不代表首页内容已经变化, 不触发整页重建.
    if (isTransientAccountState(accountState)) return;
    // 启动恢复的落点 (restoring-session -> authenticated, 或界面没来得及展示
    // restoring-session 时的 guest -> authenticated) 已经由首页构建等待恢复完成
    // (见 provider `home()`), 首屏就是恢复后的内容, 不再补刷.
    if (previous.state === 'restoring-session' || previous.state === 'guest') return;
    if (statusRef.current !== 'ready') return;

    // 账号内容真的变了 (登录/登出/昵称/会员): 立刻强制刷新首页.
    void refreshHome();
  }, [accountKey, accountState, provider, refreshHome]);

  useEffect(() => {
    const refreshIfStale = () => {
      // 回到前台时才补: 只有缓存确实过期 (>= 15 分钟) 才重建, 避免切窗口就整页刷新.
      if (document.visibilityState !== 'visible') return;
      if (Date.now() - refreshedAt.current < HOME_REFRESH_MS) return;
      void refreshHome();
    };
    const interval = window.setInterval(() => {
      // 窗口不可见时后台照跑只会白白消耗请求配额, 留到回到前台再补.
      if (document.visibilityState !== 'visible') return;
      void refreshHome();
    }, HOME_REFRESH_MS);
    document.addEventListener('visibilitychange', refreshIfStale);
    window.addEventListener('focus', refreshIfStale);

    return () => {
      window.clearInterval(interval);
      document.removeEventListener('visibilitychange', refreshIfStale);
      window.removeEventListener('focus', refreshIfStale);
    };
  }, [refreshHome]);

  useEffect(() => {
    if (state.status !== 'error') return;
    let retried = false;
    const retryAfterConnectivityChange = () => {
      if (retried || document.visibilityState !== 'visible') return;
      retried = true;
      retry();
    };
    window.addEventListener('online', retryAfterConnectivityChange);
    document.addEventListener('visibilitychange', retryAfterConnectivityChange);
    return () => {
      window.removeEventListener('online', retryAfterConnectivityChange);
      document.removeEventListener('visibilitychange', retryAfterConnectivityChange);
    };
  }, [retry, state.status]);

  const refresh = useCallback(() => {
    void refreshHome();
  }, [refreshHome]);

  return { ...state, retry, refresh, refreshing };
}
