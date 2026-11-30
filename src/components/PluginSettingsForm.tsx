import { Fragment, useEffect, useState, type CSSProperties, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  pluginSettingVariables,
  pluginSettingsGet,
  pluginSettingsSet,
} from '../application/plugin-runtime';
import { getYaqmcClient } from '../application/yaqmc-runtime';

type SettingsOption = string | { value: string; label?: string };

interface SettingsField {
  id: string;
  type?: string;
  label?: string;
  description?: string;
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
  field: SettingsField,
  byId: ReadonlyMap<string, SettingsField>,
  values: Record<string, unknown>,
): { value: unknown; source: SettingsField | null } {
  const chain = [field, ...(field.inherits ?? []).flatMap((id) => byId.get(id) ?? [])];
  const set = chain.find((candidate) => values[candidate.id] !== undefined);
  if (set) return { value: values[set.id], source: set };
  const fallback = chain.find((candidate) => candidate.default !== undefined);
  return { value: fallback?.default, source: fallback ?? null };
}

export function PluginSettingsForm({ pluginId, schema }: { pluginId: string; schema: unknown }) {
  const { t, i18n } = useTranslation('settings', { keyPrefix: 'plugins.center' });
  const shape = (schema ?? {}) as {
    fields?: SettingsField[];
    groups?: SettingsGroup[];
    i18n?: Record<string, Record<string, unknown>>;
  };
  const fields = Array.isArray(shape.fields) ? shape.fields : [];
  const groups = Array.isArray(shape.groups) ? shape.groups : [];
  const [values, setValues] = useState<Record<string, unknown>>({});
  const [error, setError] = useState<string | null>(null);
  const [replays, setReplays] = useState<Record<string, number>>({});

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
  const labelFor = (item: SettingsField | SettingsGroup) => text(item.label ?? item.id);
  const optionLabel = (option: SettingsOption) =>
    text(typeof option === 'string' ? option : (option.label ?? option.value));
  const descriptionId = (field: SettingsField) =>
    field.description ? `plugin-setting-${pluginId}-${field.id}-description` : undefined;
  const byId = new Map(fields.map((field) => [field.id, field]));
  const groupLabel = new Map(groups.map((group) => [group.id, labelFor(group)]));

  const commit = async (id: string, value: unknown) => {
    setError(null);
    try {
      const next = await pluginSettingsSet(pluginId, { [id]: value });
      setValues(next);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

  const describeValue = (field: SettingsField, value: unknown) => {
    const option = field.options?.find((candidate) => optionValue(candidate) === value);
    return option ? optionLabel(option) : String(value ?? '—');
  };
  const describeField = (field: SettingsField) => {
    const label = labelFor(field);
    const group = field.group ? groupLabel.get(field.group) : undefined;
    return group ? `${group} › ${label}` : label;
  };

  const renderPlain = (field: SettingsField) => {
    const value = values[field.id] ?? field.default;
    const label = labelFor(field);
    const hintId = descriptionId(field);
    if (field.type === 'boolean') {
      return (
        <label key={field.id} className="settings-row">
          <span>{label}</span>
          <input
            type="checkbox"
            aria-describedby={hintId}
            checked={value === true}
            onChange={(event) => void commit(field.id, event.target.checked)}
          />
        </label>
      );
    }
    if (field.type === 'color') {
      return (
        <label key={field.id} className="settings-row">
          <span>{label}</span>
          <input
            type="color"
            aria-describedby={hintId}
            value={typeof value === 'string' ? value : '#ffffff'}
            onChange={(event) => void commit(field.id, event.target.value.toUpperCase())}
          />
        </label>
      );
    }
    if (field.type === 'select') {
      return (
        <label key={field.id} className="settings-row">
          <span>{label}</span>
          <select
            aria-describedby={hintId}
            value={typeof value === 'string' ? value : ''}
            onChange={(event) => void commit(field.id, event.target.value)}
          >
            {(field.options ?? []).map((option) => (
              <option key={optionValue(option)} value={optionValue(option)}>
                {optionLabel(option)}
              </option>
            ))}
          </select>
        </label>
      );
    }
    if (field.type === 'multiselect') {
      const selected = Array.isArray(value) ? value.map(String) : [];
      return (
        <fieldset key={field.id} className="plugin-settings" aria-describedby={hintId}>
          <legend>{label}</legend>
          {(field.options ?? []).map((option) => {
            const current = optionValue(option);
            return (
              <label key={current}>
                <input
                  type="checkbox"
                  checked={selected.includes(current)}
                  onChange={(event) => {
                    const next = event.target.checked
                      ? [...selected, current]
                      : selected.filter((item) => item !== current);
                    void commit(field.id, next);
                  }}
                />
                {optionLabel(option)}
              </label>
            );
          })}
        </fieldset>
      );
    }
    if (field.type === 'slider' || field.type === 'number') {
      return (
        <label key={field.id} className="settings-row">
          <span>{label}</span>
          <input
            type={field.type === 'slider' ? 'range' : 'number'}
            aria-describedby={hintId}
            min={field.min}
            max={field.max}
            step={field.step ?? 1}
            value={typeof value === 'number' ? value : Number(value ?? 0)}
            onChange={(event) => void commit(field.id, Number(event.target.value))}
          />
        </label>
      );
    }
    return (
      <label key={field.id} className="settings-row">
        <span>{label}</span>
        <input
          type={field.type === 'password' ? 'password' : 'text'}
          aria-describedby={hintId}
          value={typeof value === 'string' ? value : ''}
          autoComplete="off"
          onBlur={(event) => void commit(field.id, event.target.value)}
          onChange={(event) =>
            setValues((current) => ({ ...current, [field.id]: event.target.value }))
          }
        />
      </label>
    );
  };

  /** Select/number rows that can inherit, show where their value comes from, reset, and preview. */
  const renderRule = (field: SettingsField) => {
    const inherits = Array.isArray(field.inherits) && field.inherits.length > 0;
    const own = values[field.id];
    const { value, source } = resolveSetting(field, byId, values);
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
                style={pluginSettingVariables(pluginId, values) as CSSProperties}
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

  const renderField = (field: SettingsField): ReactNode => {
    if (
      (field.type === 'select' || field.type === 'number') &&
      (field.inherits || field.preview || field.group)
    ) {
      return renderRule(field);
    }
    if (!field.description) return renderPlain(field);
    return (
      <div key={field.id}>
        {renderPlain(field)}
        <p className="plugin-settings__hint" id={descriptionId(field)}>
          {text(field.description)}
        </p>
      </div>
    );
  };

  const ungrouped = fields.filter((field) => !field.group || !groupLabel.has(field.group));
  return (
    <div className="plugin-settings">
      {error && (
        <p className="settings-error" role="alert">
          {error}
        </p>
      )}
      {ungrouped.map(renderField)}
      {groups.map((group) => {
        const members = fields.filter((field) => field.group === group.id);
        if (members.length === 0) return <Fragment key={group.id} />;
        const overrides = members.filter(
          (field) => field.inherits && values[field.id] !== undefined,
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
    </div>
  );
}
