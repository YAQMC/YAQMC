import { useCallback, useEffect, useRef, useState } from 'react';
import type {
  AccountListeningStatistics,
  AccountListeningStatisticsDetail,
  AccountListeningStatisticsDetailRequest,
} from '@yaqmc/client';
import { useAccountStore } from './account-runtime';
import { getYaqmcClient } from './yaqmc-runtime';

export type OfficialStatisticsOverviewResource =
  | { status: 'idle'; data: null; error: null }
  | { status: 'loading'; data: AccountListeningStatistics | null; error: null }
  | { status: 'ready'; data: AccountListeningStatistics; error: null }
  | { status: 'error'; data: AccountListeningStatistics | null; error: string };

export type OfficialStatisticsDetailResource =
  | { status: 'loading'; data: AccountListeningStatisticsDetail | null; error: null }
  | { status: 'ready'; data: AccountListeningStatisticsDetail; error: null }
  | { status: 'error'; data: AccountListeningStatisticsDetail | null; error: string };

type ScopedOverview = OfficialStatisticsOverviewResource & {
  scopeKey: string;
};

interface ScopedDetails {
  scopeKey: string;
  entries: Record<string, OfficialStatisticsDetailResource>;
}

const EMPTY_OVERVIEW: OfficialStatisticsOverviewResource = {
  status: 'idle',
  data: null,
  error: null,
};
const EMPTY_DETAILS: Record<string, OfficialStatisticsDetailResource> = {};

function accountScopeKey(
  snapshot: ReturnType<typeof useAccountStore.getState>['snapshot'],
): string {
  return [
    snapshot.providerId ?? 'qqmusic',
    snapshot.profileId,
    snapshot.state,
    snapshot.revision,
  ].join('\u0000');
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function useOfficialStatisticsRuntime(enabled: boolean) {
  const snapshot = useAccountStore((state) => state.snapshot);
  const authenticated = snapshot.state === 'authenticated';
  const accountKey = accountScopeKey(snapshot);
  const [overview, setOverview] = useState<ScopedOverview>({
    scopeKey: '',
    ...EMPTY_OVERVIEW,
  });
  const [details, setDetails] = useState<ScopedDetails>({
    scopeKey: '',
    entries: EMPTY_DETAILS,
  });
  const overviewGeneration = useRef(0);
  const detailGeneration = useRef(0);
  const detailTokens = useRef(new Map<string, number>());
  const attemptedKey = useRef<string | null>(null);
  const previousAccountKey = useRef(accountKey);

  useEffect(() => {
    if (previousAccountKey.current === accountKey) return;
    previousAccountKey.current = accountKey;
    overviewGeneration.current += 1;
    detailGeneration.current += 1;
    detailTokens.current.clear();
    attemptedKey.current = null;
  }, [accountKey]);

  useEffect(
    () => () => {
      overviewGeneration.current += 1;
      detailGeneration.current += 1;
      detailTokens.current.clear();
      attemptedKey.current = null;
    },
    [],
  );

  const loadOverview = useCallback(async (): Promise<AccountListeningStatistics | null> => {
    if (!authenticated) return null;
    const client = getYaqmcClient();
    const requestScope = accountKey;
    const requestGeneration = ++overviewGeneration.current;
    detailGeneration.current += 1;
    detailTokens.current.clear();
    setDetails({ scopeKey: requestScope, entries: {} });
    setOverview((current) => ({
      scopeKey: requestScope,
      status: 'loading',
      data: current.scopeKey === requestScope ? current.data : null,
      error: null,
    }));

    try {
      const data = await client.account.listeningStatistics();
      if (overviewGeneration.current !== requestGeneration) return null;
      setOverview({ scopeKey: requestScope, status: 'ready', data, error: null });
      return data;
    } catch (error) {
      if (overviewGeneration.current !== requestGeneration) return null;
      setOverview((current) => ({
        scopeKey: requestScope,
        status: 'error',
        data: current.scopeKey === requestScope ? current.data : null,
        error: errorMessage(error),
      }));
      return null;
    }
  }, [accountKey, authenticated]);

  useEffect(() => {
    if (!enabled || !authenticated || attemptedKey.current === accountKey) return;
    attemptedKey.current = accountKey;
    void loadOverview();
  }, [accountKey, authenticated, enabled, loadOverview]);

  const refresh = useCallback(async (): Promise<AccountListeningStatistics | null> => {
    attemptedKey.current = accountKey;
    return loadOverview();
  }, [accountKey, loadOverview]);

  const loadDetail = useCallback(
    async (
      cardId: string,
      request: AccountListeningStatisticsDetailRequest,
    ): Promise<AccountListeningStatisticsDetail | null> => {
      if (!authenticated) return null;
      const client = getYaqmcClient();
      const requestScope = accountKey;
      const requestGeneration = ++detailGeneration.current;
      detailTokens.current.set(cardId, requestGeneration);
      setDetails((current) => {
        const entries = current.scopeKey === requestScope ? current.entries : {};
        const previous = entries[cardId];
        return {
          scopeKey: requestScope,
          entries: {
            ...entries,
            [cardId]: {
              status: 'loading',
              data: previous?.data ?? null,
              error: null,
            },
          },
        };
      });

      try {
        const data = await client.account.listeningStatisticsDetail(request);
        if (
          detailGeneration.current !== requestGeneration ||
          detailTokens.current.get(cardId) !== requestGeneration
        ) {
          return null;
        }
        detailTokens.current.delete(cardId);
        setDetails((current) => {
          if (current.scopeKey !== requestScope) return current;
          return {
            ...current,
            entries: {
              ...current.entries,
              [cardId]: { status: 'ready', data, error: null },
            },
          };
        });
        return data;
      } catch (error) {
        if (
          detailGeneration.current !== requestGeneration ||
          detailTokens.current.get(cardId) !== requestGeneration
        ) {
          return null;
        }
        detailTokens.current.delete(cardId);
        setDetails((current) => {
          if (current.scopeKey !== requestScope) return current;
          const previous = current.entries[cardId];
          return {
            ...current,
            entries: {
              ...current.entries,
              [cardId]: {
                status: 'error',
                data: previous?.data ?? null,
                error: errorMessage(error),
              },
            },
          };
        });
        return null;
      }
    },
    [accountKey, authenticated],
  );

  return {
    resource: overview.scopeKey === accountKey ? overview : EMPTY_OVERVIEW,
    details: details.scopeKey === accountKey ? details.entries : EMPTY_DETAILS,
    refresh,
    loadDetail,
  };
}
