import { useEffect, useId, useState, type CSSProperties, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { pluginSettingsGet, pluginSettingsSet } from '../application/plugin-runtime';
import { getYaqmcClient } from '../application/yaqmc-runtime';
import { Toggle } from './ui/Toggle';

export interface PluginSettingsField {
  id: string;
  type?: string;
  label?: string;
  description?: string;
  secret?: boolean;
  default?: unknown;
  min?: number;
  max?: number;
  step?: number;
  options?: Array<string | { value: string; label?: string }>;
}

export function PluginSettingsForm({
  pluginId,
  fields,
}: {
  pluginId: string;
  fields: PluginSettingsField[];
}) {
  const { t } = useTranslation('settings', { keyPrefix: 'plugins.center' });
  const headingId = useId();
  const [values, setValues] = useState<Record<string, unknown> | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    const editing = (value: boolean) =>
      getYaqmcClient()
        .invoke('plugin_update_editing', { id: pluginId, editing: value })
        .catch(() => undefined);
    void editing(true);
    const lease = setInterval(() => {
      void editing(true);
    }, 15000);
    void pluginSettingsGet(pluginId)
      .then((next) => {
        if (active) setValues(next);
      })
      .catch((caught: unknown) => {
        if (active) setError(caught instanceof Error ? caught.message : String(caught));
      });
    return () => {
      active = false;
      clearInterval(lease);
      void editing(false);
    };
  }, [pluginId]);

  const commit = async (id: string, value: unknown) => {
    setError(null);
    try {
      const next = await pluginSettingsSet(pluginId, { [id]: value });
      setValues(next);
      return true;
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      return false;
    }
  };

  return (
    <section className="plugin-settings-section" aria-labelledby={headingId}>
      <h3 id={headingId}>{t('configuration')}</h3>
      {error && (
        <p className="settings-error" role="alert">
          {error}
        </p>
      )}
      <fieldset className="settings-card plugin-settings-form" disabled={values === null}>
        {fields.map((field) => (
          <PluginSettingRow
            key={field.id}
            field={field}
            value={values?.[field.id] ?? field.default}
            storedSecretHint={t('storedSecretHint')}
            commit={(value) => commit(field.id, value)}
          />
        ))}
      </fieldset>
    </section>
  );
}

function PluginSettingRow({
  field,
  value,
  storedSecretHint,
  commit,
}: {
  field: PluginSettingsField;
  value: unknown;
  storedSecretHint: string;
  commit: (value: unknown) => Promise<boolean>;
}) {
  const id = useId();
  const label = field.label ?? field.id;
  const input = { id, 'aria-describedby': field.description ? `${id}-hint` : undefined };
  const [draft, setDraft] = useState<string | null>(null);
  let control: ReactNode;

  if (field.type === 'boolean') {
    control = (
      <Toggle
        {...input}
        label={label}
        checked={value === true}
        onChange={(checked) => void commit(checked)}
      />
    );
  } else if (field.type === 'select' || field.type === 'multiselect') {
    const options = (field.options ?? []).map((option) =>
      typeof option === 'string' ? { value: option, label: option } : option,
    );
    const selected = Array.isArray(value) ? value : [];
    control =
      field.type === 'select' ? (
        <select
          {...input}
          className="plugin-settings-input"
          value={typeof value === 'string' ? value : ''}
          onChange={(event) => void commit(event.target.value)}
        >
          {options.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label ?? option.value}
            </option>
          ))}
        </select>
      ) : (
        <div
          {...input}
          className="plugin-settings-choices"
          role="group"
          aria-labelledby={`${id}-label`}
        >
          {options.map((option) => (
            <label key={option.value}>
              <input
                type="checkbox"
                checked={selected.includes(option.value)}
                onChange={(event) =>
                  void commit(
                    event.target.checked
                      ? [...selected, option.value]
                      : selected.filter((item) => item !== option.value),
                  )
                }
              />
              {option.label ?? option.value}
            </label>
          ))}
        </div>
      );
  } else if (field.type === 'slider') {
    const min = field.min ?? 0;
    const max = field.max ?? 100;
    const shown = Math.max(min, Math.min(max, Number(value ?? 0)));
    const progress = max > min ? (shown - min) / (max - min) : 0;
    control = (
      <div
        className="settings-range"
        style={{ '--range-progress': `${progress * 100}%` } as CSSProperties}
      >
        <input
          {...input}
          type="range"
          min={min}
          max={max}
          step={field.step ?? 1}
          value={shown}
          onChange={(event) => void commit(event.target.valueAsNumber)}
        />
        <output htmlFor={id}>{shown}</output>
      </div>
    );
  } else if (field.type === 'number') {
    control = (
      <input
        {...input}
        className="plugin-settings-input"
        type="number"
        min={field.min}
        max={field.max}
        step={field.step ?? 1}
        value={Number(value ?? 0)}
        onChange={(event) => void commit(Number(event.target.value))}
      />
    );
  } else if (field.type === 'color') {
    const color = typeof value === 'string' ? value : '#ffffff';
    control = (
      <div className="plugin-settings-color">
        <input
          {...input}
          type="color"
          value={color}
          onChange={(event) => void commit(event.target.value.toUpperCase())}
        />
        <output htmlFor={id}>{color.toUpperCase()}</output>
      </div>
    );
  } else {
    const secret = field.type === 'password' || field.secret === true;
    const saved = !secret && typeof value === 'string' ? value : '';
    control = (
      <input
        {...input}
        className="plugin-settings-input"
        type={secret ? 'password' : 'text'}
        autoComplete="off"
        placeholder={secret && value === true ? storedSecretHint : undefined}
        value={draft ?? saved}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => {
          if (draft === null) return;
          if (!secret && draft === saved) {
            setDraft(null);
            return;
          }
          void commit(draft).then((accepted) => {
            if (accepted) setDraft((current) => (current === draft ? null : current));
          });
        }}
      />
    );
  }

  return (
    <div className="settings-row">
      <div>
        {field.type === 'multiselect' ? (
          <strong id={`${id}-label`}>{label}</strong>
        ) : (
          <label htmlFor={id}>
            <strong>{label}</strong>
          </label>
        )}
        {field.description && <span id={input['aria-describedby']}>{field.description}</span>}
      </div>
      {control}
    </div>
  );
}
