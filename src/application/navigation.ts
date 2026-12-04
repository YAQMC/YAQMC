import type { AccountPlaylistSummary, EntityId } from '../domain/music';
import type { SettingId } from './setting-shortcuts';

export type AppRoute = Route & { focusTrackId?: string };
export interface PlaybackOrigin {
  route: AppRoute;
  title: string;
}
type Route =
  | { page: 'home' }
  | { page: 'search'; query?: string }
  | { page: 'explore' }
  | { page: 'library' }
  | { page: 'favorites' }
  | { page: 'account-playlists' }
  | { page: 'account-playlist'; playlist: AccountPlaylistSummary }
  | { page: 'account-recent' }
  | { page: 'settings'; setting?: SettingId }
  | { page: 'statistics' }
  /** Host plugin center; distinct from plugin-defined `plugin-page` routes. */
  | { page: 'plugins'; tab?: PluginsTab }
  | { page: 'song'; id: EntityId; providerId?: string }
  | { page: 'artist'; id: EntityId; providerId?: string }
  | { page: 'album'; id: EntityId; providerId?: string }
  | { page: 'playlist'; id: EntityId; providerId?: string }
  | { page: 'mv'; id: EntityId; providerId?: string }
  | { page: 'area'; encArea: string; title: string; providerId?: string }
  /** Plugin API v4 page; rendered by the host from the plugin's declarative document. */
  | { page: 'plugin-page'; pluginId: string; pageId: string };

export type PluginsTab = 'manage' | 'store';

export type ProviderCatalogRoute = Extract<
  AppRoute,
  { page: 'song' | 'artist' | 'album' | 'playlist' | 'mv' | 'area' }
>;

export function isProviderCatalogRoute(route: AppRoute): route is ProviderCatalogRoute {
  return ['song', 'artist', 'album', 'playlist', 'mv', 'area'].includes(route.page);
}

export function scopeCatalogRoute(route: AppRoute, providerId: string): AppRoute {
  if (!isProviderCatalogRoute(route) || route.providerId) return route;
  return { ...route, providerId };
}

export function isPrimaryRoute(route: AppRoute, page: AppRoute['page']): boolean {
  return route.page === page;
}

export function isLibraryRoute(route: AppRoute): boolean {
  return [
    'library',
    'favorites',
    'account-playlists',
    'account-playlist',
    'account-recent',
    'statistics',
  ].includes(route.page);
}
