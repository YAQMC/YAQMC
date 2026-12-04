import { Fragment, useEffect, useId, useState, type CSSProperties, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  pluginSettingVariables,
  pluginSettingsGet,
  pluginSettingsSet,
} from '../application/plugin-runtime';
import { getYaqmcClient } from '../application/yaqmc-runtime';
import { Toggle } from './ui/Toggle';

type SettingsOption = string | { value: string; label?: string };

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
  options?: SettingsOption[];
  group?: string;
  /** Fields whose value applies, in order, while this one has none of its own. */
  inherits?: string[];
  /** Render a replayable sample that plugin CSS animates (`[data-yaqmc-setting-preview]`). */
  preview?: boolean;
}

interface SettingsGroup {
  id: string;
  label?: string;
  description?: string;
  collapsed?: boolean;
}

const optionValue = (option: SettingsOption) =>
  typeof option === 'string' ? option : option.value;

/** The value in effect for `field` and the field that supplied it (own value, inherited, or a default). */
function resolveSetting(
  field: PluginSettingsField,
  byId: ReadonlyMap<string, PluginSettingsField>,
  values: Record<string, unknown>,
): { value: unknown; source: PluginSettingsField | null } {
  const chain = [field, ...(field.inherits ?? []).flatMap((id) => byId.get(id) ?? [])];
  const set = chain.find((candidate) => values[candidate.id] !== undefined);
  if (set) return { value: values[set.id], source: set };
  const fallback = chain.find((candidate) => candidate.default !== undefined);
  return { value: fallback?.default, source: fallback ?? null };
}

export function PluginSettingsForm({ pluginId, schema }: { pluginId: string; schema: unknown }) {
  const { t, i18n } = useTranslation('settings', { keyPrefix: 'plugins.center' });
  const headingId = useId();
  const shape = (schema ?? {}) as {
    fields?: PluginSettingsField[];
    groups?: SettingsGroup[];
    i18n?: Record<string, Record<string, unknown>>;
  };
  const fields = Array.isArray(shape.fields) ? shape.fields : [];
  const groups = Array.isArray(shape.groups) ? shape.groups : [];
  const [values, setValues] = useState<Record<string, unknown> | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [replays, setReplays] = useState<Record<string, number>>({});
  const settings = values ?? {};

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

  if (fields.length === 0) return null;

  const locale = i18n.resolvedLanguage ?? i18n.language;
  const catalogs = [shape.i18n?.[locale], shape.i18n?.[locale.split('-')[0]!]];
  const text = (source: string) => {
    for (const catalog of catalogs) {
      if (!catalog || typeof catalog !== 'object' || Array.isArray(catalog)) continue;
      const translated = catalog[source];
      if (typeof translated === 'string' && translated.trim()) return translated;
    }
    return source;
  };
  const labelFor = (item: PluginSettingsField | SettingsGroup) => text(item.label ?? item.id);
  const optionLabel = (option: SettingsOption) =>
    text(typeof option === 'string' ? option : (option.label ?? option.value));
  const descriptionId = (field: PluginSettingsField) =>
    field.description ? `plugin-setting-${pluginId}-${field.id}-description` : undefined;
  const byId = new Map(fields.map((field) => [field.id, field]));
  const groupLabel = new Map(groups.map((group) => [group.id, labelFor(group)]));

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

  const describeValue = (field: PluginSettingsField, value: unknown) => {
    const option = field.options?.find((candidate) => optionValue(candidate) === value);
    return option ? optionLabel(option) : String(value ?? '—');
  };
  const describeField = (field: PluginSettingsField) => {
    const label = labelFor(field);
    const group = field.group ? groupLabel.get(field.group) : undefined;
    return group ? `${group} › ${label}` : label;
  };

  const renderPlain = (field: PluginSettingsField) => (
    <PluginSettingRow
      key={field.id}
      field={{
        ...field,
        label: labelFor(field),
        description: field.description && text(field.description),
        options: field.options?.map((option) => ({
          value: optionValue(option),
          label: optionLabel(option),
        })),
      }}
      value={settings[field.id] ?? field.default}
      storedSecretHint={t('storedSecretHint')}
      commit={(value) => commit(field.id, value)}
    />
  );

  /** Select/number rows that can inherit, show where their value comes from, reset, and preview. */
  const renderRule = (field: PluginSettingsField) => {
    const inherits = Array.isArray(field.inherits) && field.inherits.length > 0;
    const own = settings[field.id];
    const { value, source } = resolveSetting(field, byId, settings);
    const controlId = `plugin-setting-${pluginId}-${field.id}`;
    const sourceId = `${controlId}-source`;
    const shown = describeValue(field, value);
    let sourceText: string | null = null;
    if (inherits) {
      sourceText =
        own !== undefined
          ? t('settingSetHere')
          : source
            ? t('settingInheritedFrom', { value: shown, source: describeField(source) })
            : t('settingDefault', { value: shown });
    }
    const describedBy =
      [descriptionId(field), sourceText && sourceId].filter(Boolean).join(' ') || undefined;
    const control =
      field.type === 'select' ? (
        <select
          id={controlId}
          className="plugin-settings-input"
          aria-describedby={describedBy}
          value={own === undefined && inherits ? '' : String(own ?? value ?? '')}
          onChange={(event) =>
            void commit(field.id, event.target.value === '' && inherits ? null : event.target.value)
          }
        >
          {inherits && <option value="">{t('settingInherit', { value: shown })}</option>}
          {(field.options ?? []).map((option) => (
            <option key={optionValue(option)} value={optionValue(option)}>
              {optionLabel(option)}
            </option>
          ))}
        </select>
      ) : (
        <input
          id={controlId}
          className="plugin-settings-input"
          type="number"
          inputMode="numeric"
          aria-describedby={describedBy}
          min={field.min}
          max={field.max}
          step={field.step ?? 1}
          placeholder={inherits ? String(value ?? '') : undefined}
          value={typeof own === 'number' ? own : inherits ? '' : Number(value ?? 0)}
          onChange={(event) => {
            const raw = event.target.value;
            if (raw === '' && inherits) void commit(field.id, null);
            else if (raw !== '' && Number.isFinite(Number(raw))) void commit(field.id, Number(raw));
          }}
        />
      );
    const replay = replays[field.id] ?? 0;
    return (
      <div
        key={field.id}
        className="plugin-settings__field"
        data-inherited={(inherits && own === undefined) || undefined}
      >
        <div className="plugin-settings__label">
          <label htmlFor={controlId}>{labelFor(field)}</label>
          {field.description && <small id={descriptionId(field)}>{text(field.description)}</small>}
          {sourceText && (
            <small id={sourceId} className="plugin-settings__source">
              {sourceText}
            </small>
          )}
        </div>
        <div className="plugin-settings__control">{control}</div>
        <div className="plugin-settings__tools">
          {field.preview && (
            <>
              <span
                key={`${replay}:${String(value)}`}
                className="plugin-settings__preview"
                data-yaqmc-setting-preview={field.id}
                data-value={String(value ?? '')}
                style={pluginSettingVariables(pluginId, settings) as CSSProperties}
                aria-hidden="true"
              >
                <span data-yaqmc-setting-preview-sample="" />
              </span>
              <button
                type="button"
                className="button button--quiet"
                aria-label={t('settingReplayLabel', { field: describeField(field) })}
                onClick={() => setReplays((current) => ({ ...current, [field.id]: replay + 1 }))}
              >
                {t('settingReplay')}
              </button>
            </>
          )}
          {inherits && (
            <button
              type="button"
              className="button button--quiet"
              disabled={own === undefined}
              aria-label={t('settingResetLabel', { field: describeField(field) })}
              onClick={() => void commit(field.id, null)}
            >
              {t('settingReset')}
            </button>
          )}
        </div>
      </div>
    );
  };

  const renderField = (field: PluginSettingsField): ReactNode => {
    if (
      (field.type === 'select' || field.type === 'number') &&
      (field.inherits || field.preview || field.group)
    ) {
      return renderRule(field);
    }
    return renderPlain(field);
  };

  const ungrouped = fields.filter((field) => !field.group || !groupLabel.has(field.group));
  return (
    <section className="plugin-settings plugin-settings-section" aria-labelledby={headingId}>
      <h3 id={headingId}>{t('configuration')}</h3>
      {error && (
        <p className="settings-error" role="alert">
          {error}
        </p>
      )}
      <fieldset className="settings-card plugin-settings-form" disabled={values === null}>
        {ungrouped.map(renderField)}
        {groups.map((group) => {
          const members = fields.filter((field) => field.group === group.id);
          if (members.length === 0) return <Fragment key={group.id} />;
          const overrides = members.filter(
            (field) => field.inherits && settings[field.id] !== undefined,
          ).length;
          return (
            <details key={group.id} className="plugin-settings__group" open={!group.collapsed}>
              <summary>
                <span>{groupLabel.get(group.id)}</span>
                {overrides > 0 && (
                  <small className="plugin-settings__badge">
                    {t('settingOverrides', { count: overrides })}
                  </small>
                )}
              </summary>
              {group.description && (
                <p className="plugin-settings__hint">{text(group.description)}</p>
              )}
              {members.map(renderField)}
            </details>
          );
        })}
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
