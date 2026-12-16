import { useCallback, useEffect, useRef, useState } from 'react';
import type { PlayReportStatus } from '@yaqmc/client';
import { getYaqmcClient } from './yaqmc-runtime';

interface PlayReportState {
  key: string;
  status: PlayReportStatus | null;
  error: boolean;
}

export function usePlayReportSetting(providerId: string, profileId: string) {
  const supported = providerId === 'qqmusic';
  const scopeKey = `${providerId}\u0000${profileId}`;
  const [state, setState] = useState<PlayReportState>({
    key: '',
    status: null,
    error: false,
  });
  const [pending, setPending] = useState(false);
  const request = useRef(0);
  const busy = useRef(false);

  useEffect(() => {
    request.current += 1;
    if (!supported) return;
    let disposed = false;
    const id = request.current;
    void getYaqmcClient()
      .invoke('provider_play_report', { providerId, profileId })
      .then((value) => {
        if (!disposed && id === request.current) {
          setState({ key: scopeKey, status: value, error: false });
        }
      })
      .catch(() => {
        if (!disposed && id === request.current) {
          setState((previous) => ({ key: scopeKey, status: previous.status, error: true }));
        }
      });
    return () => {
      disposed = true;
    };
  }, [scopeKey, supported, providerId, profileId]);

  const configure = useCallback(
    async (enabled: boolean) => {
      if (busy.current || !supported) return;
      busy.current = true;
      setPending(true);
      const id = ++request.current;
      try {
        const value = await getYaqmcClient().invoke('provider_play_report', {
          providerId,
          profileId,
          enabled,
        });
        if (id === request.current) {
          setState({ key: scopeKey, status: value, error: false });
        }
      } catch {
        if (id === request.current) {
          setState((previous) => ({ key: scopeKey, status: previous.status, error: true }));
        }
      } finally {
        busy.current = false;
        setPending(false);
      }
    },
    [scopeKey, supported, providerId, profileId],
  );

  const current = state.key === scopeKey;
  return {
    supported,
    status: current ? state.status : null,
    pending,
    error: current ? state.error : false,
    configure,
  };
}
