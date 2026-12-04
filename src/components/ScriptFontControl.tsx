import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { fontScripts } from '../application/script-fonts';
import { usePreferencesStore } from '../application/preferences';
import { Select } from './ui/Select';

const samples = { zh: '山川与月光', ja: '月明かりの夜', ko: '달빛 아래', latin: 'Moonlight' };

export function ScriptFontControl() {
  const { t } = useTranslation('details');
  const fonts = usePreferencesStore((state) => state.appearance.scriptFonts);
  const update = usePreferencesStore((state) => state.updateAppearance);
  const id = useId();
  const [available, setAvailable] = useState<string[]>([]);
  const [unavailable, setUnavailable] = useState(false);
  const [filter, setFilter] = useState<{
    script: (typeof fontScripts)[number];
    text: string;
  } | null>(null);
  const api = window as Window & { queryLocalFonts?: () => Promise<{ fullName: string }[]> };
  const save = (script: (typeof fontScripts)[number], name: string) => {
    const current = usePreferencesStore.getState().appearance.scriptFonts;
    if ((current[script] ?? '') !== name) update({ scriptFonts: { ...current, [script]: name } });
  };
  return (
    <div className="settings-script-fonts">
      {fontScripts.map((key) => (
        <div
          key={key}
          className="settings-script-font"
          onBlur={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget)) setFilter(null);
          }}
        >
          <label htmlFor={`${id}-${key}`}>{t(key)}</label>
          <div className="script-font-field">
            <input
              id={`${id}-${key}`}
              className="settings-text-input"
              maxLength={96}
              key={fonts[key] ?? ''}
              defaultValue={fonts[key] ?? ''}
              onChange={(event) =>
                setFilter({ script: key, text: event.currentTarget.value.trim().toLowerCase() })
              }
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.nativeEvent.isComposing)
                  event.currentTarget.blur();
              }}
              onBlur={(event) => {
                save(key, event.currentTarget.value);
                event.currentTarget.value =
                  usePreferencesStore.getState().appearance.scriptFonts[key] ?? '';
              }}
            />
            {available.length > 0 && (
              <Select
                ariaLabel={t('chooseFont', { language: t(key) })}
                className="script-font-picker"
                value={fonts[key] ?? ''}
                options={[
                  { value: '', label: t('defaultFont') },
                  ...available
                    .filter(
                      (name) => filter?.script !== key || name.toLowerCase().includes(filter.text),
                    )
                    .map((name) => ({ value: name, label: name })),
                ]}
                onChange={(name) => {
                  save(key, name);
                  setFilter(null);
                }}
              />
            )}
          </div>
          <span
            aria-hidden="true"
            lang={key === 'latin' ? 'en' : key}
            className="script-font-sample"
          >
            {samples[key]}
          </span>
        </div>
      ))}
      {api.queryLocalFonts && available.length === 0 && !unavailable && (
        <button
          type="button"
          className="button button--secondary"
          onClick={async () => {
            try {
              const names = Array.from(
                new Set((await api.queryLocalFonts!()).map((font) => font.fullName)),
              ).sort();
              setAvailable(names);
              setUnavailable(names.length === 0);
            } catch {
              setUnavailable(true);
            }
          }}
        >
          {t('listFonts')}
        </button>
      )}
      {unavailable && <span role="status">{t('fontFallback')}</span>}
    </div>
  );
}
