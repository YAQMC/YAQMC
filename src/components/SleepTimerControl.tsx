import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Toggle } from './ui/Toggle';
import { getYaqmcClient } from '../application/yaqmc-runtime';
import { isNativeRuntime } from '../application/native-player-runtime';
import { usePlayerStore } from '../application/player-store';

function setPreviewTimer(minutes: number | null, finish: boolean) {
  usePlayerStore.setState({
    previewSleepTimer:
      minutes === null ? null : { deadline: Date.now() + minutes * 60_000, finish },
  });
}

export function SleepTimerControl() {
  const { t } = useTranslation('details');
  const [finish, setFinish] = useState(true);
  const [timer, setTimer] = useState<[number, boolean] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const revision = useRef(0);
  const active = timer !== null;
  useEffect(() => {
    let disposed = false;
    const refresh = async () => {
      const rev = revision.current;
      const local = usePlayerStore.getState().previewSleepTimer;
      try {
        const next: [number, boolean] | null = isNativeRuntime
          ? await getYaqmcClient().invoke('player_get_sleep_timer')
          : local && [Math.max(0, local.deadline - Date.now()), local.finish];
        if (!disposed && rev === revision.current) {
          setTimer(next);
          if (next) setFinish(next[1]);
        }
      } catch {
        if (!disposed) setError(true);
      }
    };
    void refresh();
    const interval = active ? window.setInterval(() => void refresh(), 5000) : null;
    return () => {
      disposed = true;
      if (interval !== null) clearInterval(interval);
    };
  }, [active]);
  const set = async (minutes: number | null) => {
    revision.current++;
    setBusy(true);
    setError(false);
    try {
      if (isNativeRuntime)
        await getYaqmcClient().invoke('player_set_sleep_timer', { minutes, finishTrack: finish });
      else setPreviewTimer(minutes, finish);
      revision.current++;
      setTimer(minutes === null ? null : [minutes * 60000, finish]);
    } catch {
      setError(true);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="sleep-controls">
      <div className="sleep-controls__finish">
        <span>{t('finish')}</span>
        <Toggle
          checked={finish}
          disabled={busy || active}
          label={t('finish')}
          onChange={setFinish}
        />
      </div>
      <div className="settings-inline-actions">
        {[15, 30, 60].map((minutes) => (
          <button
            className="button button--secondary"
            key={minutes}
            disabled={busy}
            onClick={() => void set(minutes)}
          >
            {t('minutes', { count: minutes })}
          </button>
        ))}
        {active && (
          <button className="button button--quiet" disabled={busy} onClick={() => void set(null)}>
            {t('off')}
          </button>
        )}
      </div>
      {timer && (
        <span role="status">
          {timer[0] ? t('minutes', { count: Math.ceil(timer[0] / 60000) }) : t('waiting')}
        </span>
      )}
      {error && <span role="alert">{t('timerFailed')}</span>}
    </div>
  );
}
