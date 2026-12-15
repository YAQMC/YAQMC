import { useCallback, useEffect, useRef, useState } from 'react';
import type { PlayReportStatus } from '@yaqmc/client';
import { getYaqmcClient } from './yaqmc-runtime';

export function usePlayReportSetting(providerId: string, profileId: string) {
  const supported = providerId === 'qqmusic';
  const [status, setStatus] = useState<PlayReportStatus | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState(false);
  const request = useRef(0);
  const busy = useRef(false);

  useEffect(() => {
    request.current += 1;
    setStatus(null);
    setError(false);
    if (!supported) return;
    let disposed = false;
    const id = request.current;
    void getYaqmcClient()
      .invoke('provider_play_report', { providerId, profileId })
      .then((value) => {
        if (!disposed && id === request.current) {
          setStatus(value);
          setError(false);
        }
      })
      .catch(() => {
        if (!disposed && id === request.current) setError(true);
      });
    return () => {
      disposed = true;
    };
  }, [supported, providerId, profileId]);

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
          setStatus(value);
          setError(false);
        }
      } catch {
        if (id === request.current) setError(true);
      } finally {
        busy.current = false;
        setPending(false);
      }
    },
    [supported, providerId, profileId],
  );

  return { supported, status, pending, error, configure };
}
