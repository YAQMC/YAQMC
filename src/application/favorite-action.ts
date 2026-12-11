import { useContext } from 'react';
import { useTranslation } from 'react-i18next';
import { useAccountStore, useFavoriteState } from './account-runtime';
import { ProviderContext } from './provider-context';
import type { Song } from '../domain/music';
import { isAccountMusicProvider } from '../providers/music-provider';

export interface FavoriteAction {
  favorite: boolean;
  pending: boolean;
  /** 当前账号 & 歌曲引用是否允许写收藏 (只读账号或外站歌曲为 false). */
  available: boolean;
  /** 无障碍标签, 已包含歌名与状态. */
  label: string;
  toggle: () => void;
}

/**
 * 收藏动作的唯一来源.
 *
 * 收藏是「一键」动作, 因此各页面都提供独立的红心按钮, 而不是塞进「三个点」菜单;
 * 这里集中判定可写性、乐观状态与无障碍标签, 避免每个页面各写一遍而出现差异
 * (例如有的页面允许点击, 有的按 `numericId` 判定).
 */
export function useFavoriteAction(track: Song | null | undefined): FavoriteAction {
  const { t } = useTranslation('player');
  const provider = useContext(ProviderContext);
  const accountProvider = provider && isAccountMusicProvider(provider) ? provider : null;
  const snapshot = useAccountStore((state) => state.snapshot);
  const setFavorite = useAccountStore((state) => state.setFavorite);
  const { favorite, pending } = useFavoriteState(track?.id, track?.isFavorite ?? false);

  const hasWritableProviderReference =
    track?.provider?.providerId === accountProvider?.id && Boolean(track?.provider?.trackId.trim());
  const available =
    Boolean(track) &&
    accountProvider !== null &&
    (snapshot.state !== 'authenticated' ||
      (snapshot.capabilities.favoriteWrite && hasWritableProviderReference));

  const label = !track
    ? t('favorite')
    : pending
      ? t('favoritePending', { title: track.title })
      : favorite
        ? t('removeFavorite', { title: track.title })
        : t('addFavorite', { title: track.title });

  const toggle = () => {
    if (!accountProvider || !track) return;
    void setFavorite(accountProvider, track, !favorite);
  };

  return { favorite, pending, available, label, toggle };
}
