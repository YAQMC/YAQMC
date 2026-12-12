import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { LayoutGrid } from 'lucide-react';
import type { AppRoute, PluginsTab } from '../application/navigation';
import { dispatchPluginUiAction } from '../application/plugin-runtime';
import { usePluginNavigation } from '../application/plugin-pages';
import { usePluginUiSnapshot } from '../application/plugin-ui';
import { PluginManager } from '../components/PluginManager';
import { PluginStore } from '../components/PluginStore';
import { PageHeading } from '../components/ui/PageHeading';
import { Tabs } from '../components/ui/Tabs';

const TABS: readonly PluginsTab[] = ['manage', 'store'];

interface PluginsPageProps {
  tab: PluginsTab;
  onNavigate: (route: AppRoute) => void;
}

/** Host plugin center: management of installed plugins and the GitHub-topic store. */
export function PluginsPage({ tab, onNavigate }: PluginsPageProps) {
  const { t } = useTranslation('settings', { keyPrefix: 'plugins.center' });
  // Panels stay mounted once opened so search, filters and scroll survive tab switches.
  const [visited, setVisited] = useState<ReadonlySet<PluginsTab>>(() => new Set([tab]));
  const [focusPluginId, setFocusPluginId] = useState<string | null>(null);
  if (!visited.has(tab)) setVisited(new Set([...visited, tab]));
  const pluginNavigation = usePluginNavigation();
  const pluginActions = usePluginUiSnapshot().sidebar;

  const select = (next: PluginsTab) => {
    if (next !== tab) onNavigate({ page: 'plugins', tab: next });
  };

  return (
    <section className="page standard-page plugins-page" aria-labelledby="plugins-title">
      <PageHeading
        title={t('title')}
        titleId="plugins-title"
        actions={
          <Tabs
            items={TABS.map((id) => ({
              id,
              label: t(id === 'manage' ? 'manageTab' : 'storeTab'),
            }))}
            activeId={tab}
            onSelect={select}
            label={t('title')}
            idPrefix="plugins-tab"
            panelId={(id) => `plugins-panel-${id}`}
            variant="segmented"
          />
        }
      />

      {tab === 'manage' && (pluginNavigation.length > 0 || pluginActions.length > 0) && (
        <nav className="plugins-page__shortcuts" aria-label={t('pluginPages')}>
          <span>{t('pluginPages')}</span>
          {pluginNavigation.map((entry) => (
            <button
              key={`page:${entry.pluginId}:${entry.id}`}
              type="button"
              className="button button--quiet"
              onClick={() =>
                onNavigate({ page: 'plugin-page', pluginId: entry.pluginId, pageId: entry.pageId })
              }
            >
              <LayoutGrid size={14} /> {entry.label}
              <small>{entry.pluginName}</small>
            </button>
          ))}
          {pluginActions.map((action) => (
            <button
              key={`${action.pluginId}:${action.id}`}
              type="button"
              className="button button--quiet"
              onClick={() => dispatchPluginUiAction(action.pluginId, action.id, 'sidebar')}
            >
              <LayoutGrid size={14} /> {action.label}
            </button>
          ))}
        </nav>
      )}

      {TABS.filter((id) => visited.has(id)).map((id) => (
        <div
          key={id}
          id={`plugins-panel-${id}`}
          role="tabpanel"
          aria-labelledby={`plugins-tab-${id}`}
          hidden={tab !== id}
          className="plugins-page__panel"
        >
          {id === 'manage' ? (
            <PluginManager
              focusPluginId={focusPluginId}
              onFocusHandled={() => setFocusPluginId(null)}
            />
          ) : (
            <PluginStore
              onShowInstalled={(pluginId) => {
                setFocusPluginId(pluginId);
                select('manage');
              }}
            />
          )}
        </div>
      ))}
    </section>
  );
}
